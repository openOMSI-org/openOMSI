//! A braked tyre that stands sticks to the road (the realistic model; OMSI 2's holds a
//! standing body as a whole, see `stand`).
//!
//! Its tread holds on to the point of the road it stands on; the tyre gives a little, as a
//! spring, and pulls the wheel back towards that point with up to what the road's grip and
//! (along the tyre) the brake bear. Only beyond that does the tread slide, and the point it
//! holds goes with it. That is a hold on where the tyre stands, not on how fast it moves.
//!
//! The standing tyres' holds took away speed alone: along the body all standing tyres
//! together (`step_slice`), across each tyre on its own (`slip_across`), one after the other.
//! On a turned wheel the two act along different lines, each left the other a little speed
//! every substep, and the distance that speed covered was never taken back: a braked bus with
//! its wheels at full lock crept 7-8 mm a minute down a 6 % grade, and turned as it went
//! (14 mm a minute with a 6 % crossfall as well). Solving the two together took most of that
//! away but not all of it (a speed hold still leaves what its last pass did not reach). The
//! spring to the point of the road holds where the tyre stands, whatever is left.
//!
//! The spring is the tyre's own: across, the stiffness of the patch its side force comes from
//! (`tyre::patch_stiffness`, its axle side's cornering stiffness over its relaxation length,
//! at its load); along the tyre twice what the patch gave across before the measured tyre
//! (`ALONG`, `tyre::tread_spring_before_compliance`). The damper is the one that patch has at
//! a standstill.
//! Both are solved as a soft constraint over the substep (the spring and the damper taken
//! implicitly, after Catto's soft constraints and ODE's ERP and CFM), so that a stiff tyre
//! stays stable at any substep. What the tyre holds along and across together is no more than
//! the grip, `mu N`: the hold across gets what the hold along leaves of it (the friction
//! circle).
//!
//! The point the tyre holds on to is the body's point that stood on it when it stuck, so the
//! hold never sees a sway of the body as the tyre slipping. Not the point under the tyre where
//! the ground carries it: on setts that jumps from stone to stone, and every jump pulled the
//! body.
//!
//! The point goes when the brake is let off, when the wheel turns (faster than `STANDING`),
//! slips, leaves the ground, and when the body is put somewhere (`place`). It is not saved: a
//! bus reloaded or a ride continued sticks anew where it stands.

use super::*;

/// How much stiffer a tread is along the tyre than across: about twice (Lex 2015, p. 60-61,
/// after Hirschberg 2009; a car tyre's ratio, there is none for a bus tyre at hand). Of the
/// tread alone (`tyre::tread_spring_before_compliance`): across, the hold has the
/// measured tyre and the steering's give, so along it is about 4 (a twin pair) to 6 times (a
/// steer axle's tyre) as stiff.
const ALONG: f32 = 2.0;

/// One standing braked tyre's hold along it this substep: a soft constraint on the speed of
/// its point along the tyre, beyond what the hold along the body already gives.
pub(super) struct Along {
    /// The contact.
    k: usize,
    /// Its lever (body frame) and the inverse of the mass it moves along the tyre.
    rn: Vec3,
    inv: f32,
    /// What the hold along the body already gives (an impulse over the substep) and how far
    /// beyond that the brake and the road let it go (lo..hi).
    held: f32,
    lo: f32,
    hi: f32,
    /// The soft constraint: the spring (N/m), its give per impulse, its pull (m/s).
    stiff: f32,
    gamma: f32,
    bias: f32,
}

impl Along {
    /// The force along the tyre with the solver's impulse `j`, within the brake's and the
    /// road's limit (N).
    fn force(&self, j: f32, h: f32) -> f32 {
        let limit = (self.hi - self.lo) / 2.0;
        ((self.held + j) / h).clamp(-limit / h, limit / h)
    }
}

/// The same tyre's hold across: its lever (body frame), the inverse of the mass it moves
/// across, its soft constraint, and which `Along` is its hold along.
pub(super) struct Across {
    k: usize,
    rn: Vec3,
    inv: f32,
    stiff: f32,
    gamma: f32,
    bias: f32,
    along: usize,
}

impl Across {
    /// How much it may hold (an impulse over the substep): what its hold along, with the
    /// impulse `j`, leaves of the grip.
    fn cap(&self, contacts: &[Contact], along: &[Along], j: &[f32], h: f32) -> f32 {
        let c = &contacts[self.k];
        let (grip, f) = (c.mu * c.grip, along[self.along].force(j[self.along], h));
        (grip * grip - f * f).max(0.0).sqrt() * h
    }
}

/// A soft constraint's give per impulse (m/s per N·s) and pull back (m/s) for a spring `k`
/// and a damper `c` stretched by `e` over a substep `h`.
fn soft(k: f32, c: f32, e: f32, h: f32) -> (f32, f32) {
    let d = k * h + c;
    (1.0 / (h * d), k * e / d)
}

/// One pass of a soft constraint: the impulse `j` given the speed `v` it holds, within
/// `lo..hi`; `held` is what acts on that speed besides it. Returns by how much `j` changed.
#[allow(clippy::too_many_arguments)]
fn solve(v: f32, held: f32, inv: f32, gamma: f32, bias: f32, lo: f32, hi: f32, j: &mut f32) -> f32 {
    let before = *j;
    *j = (before - (v + bias + gamma * (held + before)) / (inv + gamma)).clamp(lo, hi);
    *j - before
}

impl RigidBody {
    /// Where the body's point that stood on the wheel's point of the road is now, if it holds
    /// on to one: how far it has gone from it (world).
    pub(super) fn stuck_by(&self, i: usize, rot: Quat) -> Option<Vec3> {
        self.wheels[i]
            .anchor
            .map(|(at, o)| (self.position + rot.mul_vec3(o).as_dvec3() - at).as_vec3())
    }

    /// The inverse of the body's mass against a push `p` (world): the towed mass goes along
    /// the body only.
    fn lin(&self, p: Vec3, body_fwd: Vec3, towed: f32) -> Vec3 {
        let along = p.dot(body_fwd);
        (p - body_fwd * along) / self.mass + body_fwd * (along / (self.mass + towed))
    }

    /// The standing braked tyres' holds this substep: along each tyre, and across it. A tyre
    /// that comes to stand braked sticks where its tread is; one that no longer does lets go.
    pub(super) fn stick(
        &mut self,
        contacts: &[Contact],
        longs: &[f32],
        rot: Quat,
        body_fwd: Vec3,
        towed: f32,
        h: f32,
    ) -> (Vec<Along>, Vec<Across>) {
        let n = contacts.len().max(1) as f32;
        let mut stuck = vec![false; self.wheels.len()];
        let (mut along, mut across) = (Vec::new(), Vec::new());
        for (k, c) in contacts.iter().enumerate() {
            let Some(i) = c
                .wheel
                .filter(|&i| c.braked && c.v_long.abs() <= STANDING && !self.wheels[i].slipping)
            else {
                continue;
            };
            stuck[i] = true;
            let w = &mut self.wheels[i];
            // (the tread lags behind the wheel by the patch's deflection across)
            let tread = self.position + (c.r - c.right * w.lat_defl).as_dvec3();
            w.anchor.get_or_insert((tread, rot.inverse().mul_vec3(c.r)));
            let e = self.stuck_by(i, rot).unwrap_or(Vec3::ZERO);
            let w = &self.wheels[i];
            let stiff = tyre::patch_stiffness(c.grip, w);
            let stiff_along =
                ALONG * tyre::tread_spring_before_compliance(c.grip, w.max_force, w.radius);
            let spring = |k: f32, e: f32| soft(k, tyre::standstill_damper(k, self.mass / n), e, h);
            let lever = |dir: Vec3| {
                let rn = rot
                    .inverse()
                    .mul_vec3(c.r)
                    .cross(rot.inverse().mul_vec3(dir));
                let inv = dir.dot(self.lin(dir, body_fwd, towed)) + (rn / self.inertia).dot(rn);
                (rn, inv.max(1e-9))
            };
            if c.lateral && c.grip > 0.0 {
                let ((rn, inv), (gamma, bias)) = (lever(c.right), spring(stiff, e.dot(c.right)));
                let along = along.len();
                across.push(Across {
                    k,
                    rn,
                    inv,
                    stiff,
                    gamma,
                    bias,
                    along,
                });
            }
            let held = (longs.get(k).copied().unwrap_or(0.0) - c.drive) * h;
            let limit = c.brake.min(c.mu * c.grip) * h;
            let ((rn, inv), (gamma, bias)) = (lever(c.fwd), spring(stiff_along, e.dot(c.fwd)));
            along.push(Along {
                k,
                rn,
                inv,
                held,
                lo: -limit - held,
                hi: limit - held,
                stiff: stiff_along,
                gamma,
                bias,
            });
        }
        for (w, s) in self.wheels.iter_mut().zip(stuck) {
            if !s {
                w.anchor = None;
            }
        }
        (along, across)
    }

    /// The stuck tyres' holds along and across (`stick`), solved together over this substep
    /// with everything else that pushes the body (`force`, world; `torque`, body frame); a tyre
    /// held at its limit slides (`slide`).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn hold_stuck(
        &mut self,
        contacts: &[Contact],
        (along, across): (Vec<Along>, Vec<Across>),
        mut force: Vec3,
        mut torque: Vec3,
        rot: Quat,
        body_fwd: Vec3,
        towed: f32,
        h: f32,
    ) -> (Vec3, Vec3) {
        if along.is_empty() {
            return (force, torque);
        }
        let mut v = self.velocity + self.lin(force, body_fwd, towed) * h;
        let mut w =
            self.omega + (torque - self.omega.cross(self.inertia * self.omega)) / self.inertia * h;
        let (mut jl, mut ja) = (vec![0.0f32; along.len()], vec![0.0f32; across.len()]);
        for _ in 0..8 {
            for (a, j) in along.iter().zip(jl.iter_mut()) {
                let c = &contacts[a.k];
                let v_lng = (v + rot.mul_vec3(w).cross(c.r)).dot(c.fwd);
                let dj = solve(v_lng, a.held, a.inv, a.gamma, a.bias, a.lo, a.hi, j);
                v += self.lin(c.fwd, body_fwd, towed) * dj;
                w += a.rn / self.inertia * dj;
            }
            for (s, j) in across.iter().zip(ja.iter_mut()) {
                let c = &contacts[s.k];
                let v_lat = (v + rot.mul_vec3(w).cross(c.r)).dot(c.right);
                let cap = s.cap(contacts, &along, &jl, h);
                let dj = solve(v_lat, 0.0, s.inv, s.gamma, s.bias, -cap, cap, j);
                v += self.lin(c.right, body_fwd, towed) * dj;
                w += s.rn / self.inertia * dj;
            }
        }
        for (a, &j) in along.iter().zip(&jl) {
            force += contacts[a.k].fwd * (j / h);
            torque += a.rn * (j / h);
        }
        for (s, &j) in across.iter().zip(&ja) {
            force += contacts[s.k].right * (j / h);
            torque += s.rn * (j / h);
        }
        self.slide(contacts, rot, &along, &jl, &across, &ja, h);
        (force, torque)
    }

    /// A tyre held at its limit slides: the point of the road it holds on to goes along with
    /// it, to where its spring gives that limit. `jl` / `ja`: the impulses along / across.
    #[allow(clippy::too_many_arguments)]
    fn slide(
        &mut self,
        contacts: &[Contact],
        rot: Quat,
        along: &[Along],
        jl: &[f32],
        across: &[Across],
        ja: &[f32],
        h: f32,
    ) {
        let mut give = |k: usize, dir: Vec3, stiff: f32, f: f32| {
            let i = contacts[k].wheel.unwrap();
            if let (Some(e), Some((at, o))) = (self.stuck_by(i, rot), self.wheels[i].anchor) {
                let to = at + (dir * (e.dot(dir) + f / stiff)).as_dvec3();
                self.wheels[i].anchor = Some((to, o));
            }
        };
        for (a, &j) in along.iter().zip(jl) {
            if j <= a.lo || j >= a.hi {
                give(a.k, contacts[a.k].fwd, a.stiff, a.force(j, h));
            }
        }
        for (s, &j) in across.iter().zip(ja) {
            let cap = s.cap(contacts, along, jl, h);
            if j.abs() >= cap {
                give(s.k, contacts[s.k].right, s.stiff, j.signum() * cap / h);
            }
        }
    }
}
