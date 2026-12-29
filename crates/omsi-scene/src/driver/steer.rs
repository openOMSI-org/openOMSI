//! Steering-hand kinematics shared by `driver.rs` and unit tests.
//!
//! Combines two realistic bus-driving styles with smooth hysteresis between them:
//! - Calm two-hand hold near centre (`REST`, gentle push-pull when slightly off-centre).
//! - One-hand open-palm spin (`palm_blend` -> 1.0) on larger or faster turns: one hand opens
//!   flat onto the face of the rim and rotates smoothly around the full 360° circle with the
//!   wheel while the other hand rests calmly just off the rim, never jumping across the hub.

use glam::{Mat3, Quat, Vec3};

/// Where the hands rest on the rim, from the top, clockwise seen by the driver (degrees):
/// a little above the sides, ten to two as bus drivers hold a flat wheel.
pub(super) const REST: [f32; 2] = [-70.0, 70.0];
/// Where each hand can hold the rim in calm two-hand driving (degrees from the top).
pub(super) const RANGE: [(f32, f32); 2] = [(-150.0, -20.0), (20.0, 150.0)];
/// A hand lets go this far (degrees) past its range at most before the rim slides.
pub(super) const SLIP: f32 = 25.0;
/// Minimum angular separation kept between the two hands when choosing a new hold (degrees).
pub(super) const MIN_HAND_GAP: f32 = 42.0;
/// How far a fist rolls round the rim (degrees) and its plain fallback.
pub(super) const ROLL: (f32, f32) = (-30.0, 120.0);
pub(super) const ROLL_PLAIN: f32 = 30.0;
/// A hand starts anticipating its release by this many seconds of wheel turn (capped).
pub(super) const REGRIP_LEAD_TIME: f32 = 0.12;
pub(super) const LEAD_MAX: f32 = 24.0;
/// A lone hand (the other at the gear lever) goes this far (degrees) past its range before
/// it lets go.
pub(super) const ONE_HAND_OVER: f32 = 15.0;
/// How long (s) the wheel is held still before the hands settle back toward `REST`.
pub(super) const SETTLE_AFTER: f32 = 0.65;
/// How far from `REST` (degrees) a hand must be before settling sends it back.
pub(super) const SETTLE_EPS: f32 = 18.0;
/// Maximum acceleration factor applied to a hand in mid-air when the holding hand is about
/// to run out of range.
pub(super) const URGENCY_MAX: f32 = 1.5;

/// Thresholds for entering and leaving one-hand open-palm steering (with hysteresis).
pub(super) const PALM_ENTER_THETA: f32 = 45.0;
pub(super) const PALM_ENTER_RATE: f32 = 65.0;
pub(super) const PALM_EXIT_RATE: f32 = 34.0;
pub(super) const PALM_EXIT_CENTER_THETA: f32 = 28.0;
pub(super) const PALM_EXIT_CENTER_WAIT: f32 = 0.65;
pub(super) const PALM_EXIT_HOLD_WAIT: f32 = 1.35;
/// Transition durations (s) into and out of one-hand palm spin (calm and deliberate).
pub(super) const PALM_ENTER_TIME: f32 = 0.36;
pub(super) const PALM_EXIT_TIME: f32 = 0.48;
/// Finger openness while spinning with an open palm (flat hand) and while the free hand rests.
/// A relaxed resting hand sits gently half-open (~0.66), never a stiff claw.
pub(super) const PALM_OPEN_SPIN: f32 = 0.92;
pub(super) const PALM_OPEN_REST: f32 = 0.66;
/// Time constants (s) for organically opening and closing fingers.
pub(super) const OPEN_EASE_UP: f32 = 0.24;
pub(super) const OPEN_EASE_DOWN: f32 = 0.18;

/// Ease in and out with no jolt at either end (smootherstep).
pub(super) fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// Normalise an angle in degrees to `-180..180`.
pub(super) fn wrap_deg(a: f32) -> f32 {
    (a + 540.0).rem_euclid(360.0) - 180.0
}

/// A hand on the rim: the point it holds, as an angle on the wheel (the angle seen from the
/// seat less the wheel's), or its way to a new hold.
#[derive(Clone, Copy, Default, Debug)]
pub(super) struct Hand {
    pub(super) on_rim: f32,
    pub(super) mv: Option<Regrip>,
}

/// A hand that has let go of the rim and is moving monotonically to a new hold: from and to
/// angles seen from the seat (degrees), normalised progress `t` in `0..=1`, and duration (s).
#[derive(Clone, Copy, Debug)]
pub(super) struct Regrip {
    pub(super) from: f32,
    pub(super) to: f32,
    pub(super) t: f32,
    pub(super) dur: f32,
}

impl Regrip {
    /// Start a monotonic regrip arc whose duration stays calm and human.
    pub(super) fn new(from: f32, to: f32, rate: f32) -> Regrip {
        let travel = (to - from).abs();
        let dur = ((0.34 + travel / 440.0) / (1.0 + rate.abs() / 600.0)).clamp(0.24, 0.62);
        Regrip {
            from,
            to,
            t: 0.0,
            dur,
        }
    }

    /// A relaxed regrip used when returning to `REST` with the wheel held still.
    pub(super) fn settle(from: f32, to: f32) -> Regrip {
        let dur = (0.40 + (to - from).abs() / 340.0).clamp(0.36, 0.78);
        Regrip {
            from,
            to,
            t: 0.0,
            dur,
        }
    }

    /// Lift/open scale (0.45..=1.0) so short repositions stay close to the rim while long
    /// sweeps clear it comfortably.
    pub(super) fn arc_scale(&self) -> f32 {
        ((self.to - self.from).abs() / 90.0).clamp(0.45, 1.0)
    }
}

impl Hand {
    /// The angle the hand is at, seen from the seat, and how far it is lifted off the rim
    /// (0..=1). The angle uses smootherstep so it never overshoots or reverses mid-air.
    pub(super) fn seen(&self, theta: f32) -> (f32, f32) {
        match self.mv {
            Some(m) => {
                let t = m.t.clamp(0.0, 1.0);
                let a = m.from + (m.to - m.from) * smooth(t);
                let lift = (t * std::f32::consts::PI).sin().powi(2) * m.arc_scale();
                (a, lift)
            }
            None => (self.on_rim + theta, 0.0),
        }
    }

    /// How far the fingers open while repositioning (0 closed round the rim).
    pub(super) fn open(&self) -> f32 {
        self.mv
            .map(|m| {
                (m.t.clamp(0.0, 1.0) * std::f32::consts::PI).sin().powi(2) * 0.40 * m.arc_scale()
            })
            .unwrap_or(0.0)
    }
}

/// Persistent steering state for the two hands on the wheel rim.
#[derive(Clone, Copy, Debug)]
pub(super) struct SteerState {
    pub(super) hands: [Hand; 2],
    pub(super) placed: bool,
    pub(super) last_theta: f32,
    pub(super) still: f32,
    pub(super) rate: f32,
    /// One-hand open-palm spin mode: whether active, blend 0..=1, which hand spins (0 left,
    /// 1 right), the wheel-relative angle of the spinning palm, and calm timer for exiting.
    pub(super) palm_active: bool,
    pub(super) palm: f32,
    pub(super) palm_hand: usize,
    pub(super) palm_on_rim: f32,
    pub(super) palm_calm: f32,
    /// Independently smoothed finger openness (0 closed .. 1 open) for natural motion.
    pub(super) open_eased: [f32; 2],
}

impl Default for SteerState {
    fn default() -> Self {
        SteerState {
            hands: [Hand::default(); 2],
            placed: false,
            last_theta: 0.0,
            still: 0.0,
            rate: 0.0,
            palm_active: false,
            palm: 0.0,
            palm_hand: 0,
            palm_on_rim: REST[0],
            palm_calm: 0.0,
            open_eased: [0.0; 2],
        }
    }
}

impl SteerState {
    pub(super) fn reset(&mut self) {
        *self = Self::default();
    }

    /// Eased weight (0..=1) of one-hand open-palm mode.
    pub(super) fn palm_blend(&self) -> f32 {
        smooth(self.palm)
    }

    /// Raw target finger openness for hand `k` before organic easing.
    fn open_target(&self, k: usize) -> f32 {
        let base = self.hands[k].open();
        let p = self.palm_blend();
        if p <= 1e-4 {
            return base;
        }
        let target = if k == self.palm_hand {
            PALM_OPEN_SPIN
        } else {
            PALM_OPEN_REST
        };
        base + (target - base) * p
    }

    /// Finger openness for hand `k`, smoothly eased for natural opening/closing.
    pub(super) fn open_for(&self, k: usize) -> f32 {
        self.open_eased[k].clamp(0.0, 1.0)
    }

    /// Advance the smoothed finger openness values for both hands.
    fn step_open(&mut self, dt: f32) {
        if dt <= 0.0 {
            for k in 0..2 {
                self.open_eased[k] = self.open_target(k);
            }
            return;
        }
        for k in 0..2 {
            let target = self.open_target(k);
            let cur = self.open_eased[k];
            let tau = if target > cur {
                OPEN_EASE_UP
            } else {
                OPEN_EASE_DOWN
            };
            self.open_eased[k] = cur + (target - cur) * (1.0 - (-dt / tau).exp());
        }
    }

    /// Advance both hands for a wheel turned to `theta` (degrees clockwise seen from the
    /// driver). When `one_hand_steer` is enabled, large or fast turns transition into the
    /// one-hand open-palm spin pose; when `false`, both hands stay on the rim using the
    /// default two-hand steering motion. `preferred_palm` chooses the fallback hand (the one
    /// not used for the gear lever, typically left on LHD buses). `away[k]` marks a hand off
    /// at the gear lever or waving; `freeze` prevents starting a new regrip while a shift is
    /// waiting for the holding hand.
    pub(super) fn update(
        &mut self,
        theta: f32,
        dt: f32,
        away: [bool; 2],
        freeze: bool,
        preferred_palm: usize,
        one_hand_steer: bool,
    ) {
        if !self.placed {
            for k in 0..2 {
                self.hands[k] = Hand {
                    on_rim: REST[k] - theta,
                    mv: None,
                };
            }
            self.placed = true;
            self.last_theta = theta;
            self.still = 0.0;
            self.rate = 0.0;
            self.palm_active = false;
            self.palm = 0.0;
            self.palm_hand = preferred_palm.min(1);
            self.palm_on_rim = REST[self.palm_hand] - theta;
            self.palm_calm = 0.0;
            return;
        }
        let turned = theta - self.last_theta;
        self.last_theta = theta;
        if dt > 0.0 {
            let inst_rate = turned / dt;
            let tau = if inst_rate * self.rate < 0.0 {
                0.08
            } else {
                0.14
            };
            self.rate += (inst_rate - self.rate) * (dt / tau).min(1.0);
        }
        if turned.abs() < 12.0 * dt.max(1e-3) {
            self.still += dt;
        } else {
            self.still = 0.0;
        }

        // Choose which hand takes over in one-hand open-palm spin mode: when neither is away,
        // pick the hand on the side of the turn (clockwise/right -> right hand, as in real
        // open-palm wheel spinning; counter-clockwise/left -> left hand). Fall back to the
        // free hand if one is on the gear lever or waving.
        let desired_hand = if self.rate.abs() >= 25.0 {
            if self.rate > 0.0 { 1 } else { 0 }
        } else if theta.abs() >= 15.0 {
            if theta > 0.0 { 1 } else { 0 }
        } else {
            preferred_palm.min(1)
        };
        let spin_hand = if away[desired_hand] && !away[1 - desired_hand] {
            1 - desired_hand
        } else {
            desired_hand
        };
        let want_enter = one_hand_steer
            && !away[spin_hand]
            && (theta.abs() >= PALM_ENTER_THETA || self.rate.abs() >= PALM_ENTER_RATE);
        if self.palm_active {
            if !one_hand_steer || away[self.palm_hand] {
                self.palm_active = false;
                self.palm_calm = 0.0;
            } else if self.rate.abs() < PALM_EXIT_RATE {
                self.palm_calm += dt;
                let near_centre = theta.abs() < PALM_EXIT_CENTER_THETA;
                let wait = if near_centre {
                    PALM_EXIT_CENTER_WAIT
                } else {
                    PALM_EXIT_HOLD_WAIT
                };
                if self.palm_calm >= wait {
                    self.palm_active = false;
                    self.palm_calm = 0.0;
                }
            } else {
                self.palm_calm = 0.0;
            }
        } else if want_enter {
            self.palm_active = true;
            self.palm_hand = spin_hand;
            self.palm_calm = 0.0;
            // Lock onto the hand's current rim angle so entering palm spin never jumps.
            let (cur, _) = self.hands[spin_hand].seen(theta);
            self.palm_on_rim = cur - theta;
            self.hands[spin_hand] = Hand {
                on_rim: self.palm_on_rim,
                mv: None,
            };
            // Cancel any frantic regrip on the resting hand so it eases straight out calmly.
            let other = 1 - spin_hand;
            if self.hands[other].mv.is_some() {
                let (at, _) = self.hands[other].seen(theta);
                self.hands[other] = Hand {
                    on_rim: at - theta,
                    mv: None,
                };
            }
        }

        let prev_palm = self.palm;
        if self.palm_active {
            self.palm = (self.palm + dt / PALM_ENTER_TIME).min(1.0);
        } else {
            self.palm = (self.palm - dt / PALM_EXIT_TIME).max(0.0);
        }

        // While in one-hand open-palm spin, the spinning hand tracks the wheel smoothly around
        // the full 360° circle and the resting hand stays calm just off the rim.
        if self.palm_active || self.palm > 0.0 {
            let ph = self.palm_hand;
            let other = 1 - ph;
            // Keep the spinning hand glued continuously to the wheel rim.
            self.hands[ph] = Hand {
                on_rim: self.palm_on_rim,
                mv: None,
            };
            // Keep the resting hand anchored stably to REST (no coupling to wheel jitter).
            if self.palm_active {
                self.hands[other] = Hand {
                    on_rim: REST[other] - theta,
                    mv: None,
                };
            } else if prev_palm > 0.0 && self.palm == 0.0 {
                // Finished returning to two-hand mode: place active hand cleanly into a calm
                // regrip back to REST if its wrapped angle ended up outside RANGE.
                let wrapped = wrap_deg(self.palm_on_rim + theta);
                let (lo, hi) = RANGE[ph];
                if wrapped < lo || wrapped > hi {
                    self.hands[ph] = Hand {
                        on_rim: wrapped - theta,
                        mv: Some(Regrip::settle(wrapped, REST[ph])),
                    };
                } else {
                    self.hands[ph] = Hand {
                        on_rim: wrapped - theta,
                        mv: None,
                    };
                }
                self.hands[other] = Hand {
                    on_rim: REST[other] - theta,
                    mv: None,
                };
                self.still = 0.0;
            }
            self.step_open(dt);
            return;
        }

        // Calm two-hand driving near centre (gentle push-pull when slightly turned).
        for k in 0..2 {
            if self.hands[k].mv.is_none() {
                continue;
            }
            let other = 1 - k;
            let urgency = if !away[other] && self.hands[other].mv.is_none() {
                let oa = self.hands[other].on_rim + theta;
                let (olo, ohi) = RANGE[other];
                let over = (olo - oa).max(oa - ohi);
                1.0 + (URGENCY_MAX - 1.0) * smooth((over + 15.0) / 25.0)
            } else {
                1.0
            };
            if let Some(m) = &mut self.hands[k].mv {
                m.t = (m.t + (dt * urgency) / m.dur).clamp(0.0, 1.0);
                if m.t >= 1.0 {
                    self.hands[k] = Hand {
                        on_rim: m.to - theta,
                        mv: None,
                    };
                }
            }
        }

        let inside = |k: usize, a: f32| a >= RANGE[k].0 && a <= RANGE[k].1;
        let lead = (self.rate * REGRIP_LEAD_TIME).clamp(-LEAD_MAX, LEAD_MAX);
        let mut order = [0usize, 1];
        let urgency_of = |h: &Hand, k: usize| {
            let a = h.on_rim + theta;
            let ahead = a + lead;
            (RANGE[k].0 - a)
                .max(a - RANGE[k].1)
                .max(RANGE[k].0 - ahead)
                .max(ahead - RANGE[k].1)
        };
        if urgency_of(&self.hands[1], 1) > urgency_of(&self.hands[0], 0) {
            order = [1, 0];
        }

        for k in order {
            if self.hands[k].mv.is_some() || away[k] {
                continue;
            }
            let a = self.hands[k].on_rim + theta;
            let ahead = a + lead;
            if inside(k, a) && inside(k, ahead) {
                continue;
            }
            let (lo, hi) = RANGE[k];
            let other = 1 - k;
            let lone = away[other];
            let can_regrip = self.hands[other].mv.is_none()
                && !freeze
                && (!lone || a > hi + ONE_HAND_OVER || a < lo - ONE_HAND_OVER);

            if can_regrip {
                let up = if a > hi {
                    true
                } else if a < lo {
                    false
                } else {
                    ahead > hi
                };
                let from = a.clamp(lo - SLIP, hi + SLIP);
                let other_a = self.hands[other].on_rim + theta;
                let to = pick_landing_angle(k, up, self.rate, other_a, !away[other]);
                self.hands[k] = Hand {
                    on_rim: from - theta,
                    mv: Some(Regrip::new(from, to, self.rate)),
                };
            } else {
                let before = self.hands[k].on_rim + theta - turned;
                let over = (lo - before).max(before - hi).max(0.0);
                let outward = (before > hi && turned > 0.0) || (before < lo && turned < 0.0);
                let follow = if outward {
                    1.0 - smooth(over / SLIP)
                } else {
                    1.0
                };
                let now = (before + turned * follow).clamp(lo - SLIP, hi + SLIP);
                self.hands[k].on_rim = now - theta;
            }
        }

        if self.still > SETTLE_AFTER
            && self.hands.iter().all(|h| h.mv.is_none())
            && !away.iter().any(|&a| a)
        {
            let far = |k: usize| (self.hands[k].on_rim + theta - REST[k]).abs();
            let k = if far(0) >= far(1) { 0 } else { 1 };
            if far(k) > SETTLE_EPS {
                let from = self.hands[k].on_rim + theta;
                self.hands[k].mv = Some(Regrip::settle(from, REST[k]));
                self.still = 0.0;
            }
        }
        self.step_open(dt);
    }

    /// Angle seen from the seat (degrees) and lift (0..=1) for hand `k`.
    /// During one-hand palm spin, the spinning hand tracks the wheel around the full 360°
    /// circle seamlessly with zero jumps.
    pub(super) fn seen_for(&self, k: usize, theta: f32) -> (f32, f32) {
        if (self.palm_active || self.palm > 0.0) && k == self.palm_hand {
            (wrap_deg(self.palm_on_rim + theta), 0.0)
        } else {
            self.hands[k].seen(theta)
        }
    }
}

/// Choose a realistic push-pull landing angle inside `RANGE[k]`.
pub(super) fn pick_landing_angle(
    k: usize,
    up: bool,
    rate: f32,
    other_angle: f32,
    other_on_rim: bool,
) -> f32 {
    let (lo, hi) = RANGE[k];
    let speed = (rate.abs() / 360.0).clamp(0.0, 1.0);
    let margin = 42.0 - 20.0 * speed;
    let mut to = if up { lo + margin } else { hi - margin };
    if (to - REST[k]).abs() > 95.0 {
        to = REST[k];
    }
    if other_on_rim {
        if k == 0 {
            to = to.min(other_angle - MIN_HAND_GAP);
        } else {
            to = to.max(other_angle + MIN_HAND_GAP);
        }
    }
    to.clamp(lo + 6.0, hi - 6.0)
}

/// Compute a discontinuity-free fist roll round the rim (degrees).
pub(super) fn continuous_roll(
    fore: Vec3,
    along: Vec3,
    radial: Vec3,
    axis: Vec3,
    prev: Option<f32>,
) -> f32 {
    let (e1, e2) = (radial, -axis);
    let proj = fore - along * along.dot(fore);
    let proj_len = proj.length();
    if proj_len < 1e-4 {
        return prev.unwrap_or(ROLL_PLAIN).clamp(ROLL.0, ROLL.1);
    }
    let dir = proj / proj_len;
    let raw = dir.dot(e2).atan2(dir.dot(e1)).to_degrees();
    let unwrapped = match prev {
        Some(p) => {
            let mut d = (raw - p + 540.0).rem_euclid(360.0) - 180.0;
            if d.abs() > 170.0 {
                d = 0.0;
            }
            p + d
        }
        None => raw,
    };
    let clamped = unwrapped.clamp(ROLL.0, ROLL.1);
    let len_w = smooth((proj_len - 0.2) / 0.4);
    let front_w = smooth((dir.dot(e1) + 0.35) / 0.55);
    let w = len_w * front_w;
    ROLL_PLAIN + (clamped - ROLL_PLAIN) * w
}

/// Build an orthonormal rotation quaternion from a hand's `(dir, palm)` axes.
pub(super) fn frame_quat(d: Vec3, p: Vec3) -> Quat {
    let d = d.normalize_or(Vec3::X);
    let p = (p - d * d.dot(p)).normalize_or(Vec3::Y);
    let z = d.cross(p).normalize_or(Vec3::Z);
    Quat::from_mat3(&Mat3::from_cols(d, p, z)).normalize()
}

/// Shortest-arc slerp between two hand frames, guaranteeing orthonormal output axes.
pub(super) fn slerp_frame(d0: Vec3, p0: Vec3, d1: Vec3, p1: Vec3, alpha: f32) -> (Vec3, Vec3) {
    let q0 = frame_quat(d0, p0);
    let mut q1 = frame_quat(d1, p1);
    if q0.dot(q1) < 0.0 {
        q1 = -q1;
    }
    let q = q0.slerp(q1, alpha.clamp(0.0, 1.0)).normalize();
    (q * Vec3::X, q * Vec3::Y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regrip_is_monotonic_with_no_overshoot() {
        for (from, to, rate) in [
            (-25.0, -115.0, 360.0),
            (145.0, 35.0, 480.0),
            (-145.0, -35.0, -520.0),
            (25.0, 115.0, -300.0),
        ] {
            let mut h = Hand {
                on_rim: 0.0,
                mv: Some(Regrip::new(from, to, rate)),
            };
            let dir = (to - from).signum();
            let mut prev = from;
            for step in 1..=40 {
                let t = step as f32 / 40.0;
                h.mv.as_mut().unwrap().t = t;
                let (a, lift) = h.seen(0.0);
                assert!(
                    (a - prev) * dir >= -1e-4,
                    "reversed from {prev:.2} to {a:.2} (target {to:.2})"
                );
                assert!(
                    (a - from) * dir <= (to - from).abs() + 1e-4,
                    "overshot {a:.2} past {to:.2}"
                );
                assert!((0.0..=1.0).contains(&lift));
                prev = a;
            }
            assert!((prev - to).abs() < 1e-3);
        }
    }

    #[test]
    fn palm_spin_enters_tracks_full_circle_and_exits_calmly() {
        let mut s = SteerState::default();
        let dt = 1.0 / 60.0;
        let mut theta = 0.0f32;
        s.update(theta, dt, [false; 2], false, 0, true);
        assert!(!s.palm_active);

        // Turn strongly through more than a full revolution (+420 deg).
        for _ in 0..140 {
            theta += 180.0 * dt;
            s.update(theta, dt, [false; 2], false, 0, true);
        }
        assert!(s.palm_active, "should enter palm-spin mode on large turn");
        assert!(s.palm > 0.99);
        assert_eq!(s.palm_hand, 1, "clockwise turn should spin with right hand");
        // Active hand rotates continuously with the rim, open-palm.
        assert!(s.open_for(1) > 0.85);
        // Resting hand is calm and never in a regrip jump.
        assert!(s.hands[0].mv.is_none());
        let expected = wrap_deg(s.palm_on_rim + theta);
        assert!((s.seen_for(1, theta).0 - expected).abs() < 1e-3);

        // Verify zero jumps while rotating another 360 deg.
        let mut prev_a = s.seen_for(1, theta).0;
        for _ in 0..120 {
            theta += 180.0 * dt;
            s.update(theta, dt, [false; 2], false, 0, true);
            let a = s.seen_for(1, theta).0;
            let step = wrap_deg(a - prev_a).abs();
            assert!(step < 4.5, "palm angle jumped by {step:.2} deg");
            prev_a = a;
        }

        // Return to centre and hold still: both hands settle calmly back to REST.
        while theta > 0.0 {
            theta = (theta - 200.0 * dt).max(0.0);
            s.update(theta, dt, [false; 2], false, 0, true);
        }
        for _ in 0..240 {
            s.update(theta, dt, [false; 2], false, 0, true);
        }
        assert!(!s.palm_active);
        assert!(s.palm < 1e-3);
        for k in 0..2 {
            assert!(s.hands[k].mv.is_none());
            let a = s.seen_for(k, theta).0;
            assert!(
                (a - REST[k]).abs() < 5.0,
                "hand {k} settled at {a:.2} instead of {}",
                REST[k]
            );
        }
    }

    #[test]
    fn palm_spin_uses_free_hand_when_preferred_is_away() {
        let mut s = SteerState::default();
        let dt = 1.0 / 60.0;
        s.update(0.0, dt, [false; 2], false, 0, true);
        for i in 1..=30 {
            s.update(i as f32 * 3.0, dt, [false, true], false, 0, true);
        }
        assert!(s.palm_active);
        assert_eq!(s.palm_hand, 0);
    }

    #[test]
    fn default_two_hand_mode_never_enters_palm_spin() {
        let mut s = SteerState::default();
        let dt = 1.0 / 60.0;
        let mut theta = 0.0f32;
        s.update(theta, dt, [false; 2], false, 0, false);
        for _ in 0..180 {
            theta += 200.0 * dt;
            s.update(theta, dt, [false; 2], false, 0, false);
            assert!(!s.palm_active);
            assert_eq!(s.palm, 0.0);
            let both_airborne = s.hands[0].mv.is_some() && s.hands[1].mv.is_some();
            assert!(!both_airborne);
        }
    }

    #[test]
    fn continuous_roll_has_no_snap_across_rear_singularity() {
        let radial = Vec3::X;
        let axis = Vec3::Y;
        let along = Vec3::Z;
        let mut prev = None;
        for i in 0..=180 {
            let deg = i as f32 * 2.0 - 90.0;
            let rad = deg.to_radians();
            let fore = radial * rad.cos() - axis * rad.sin();
            let r = continuous_roll(fore, along, radial, axis, prev);
            if let Some(p) = prev {
                let jump = (r - p).abs();
                assert!(jump < 20.0, "roll snapped by {jump:.2} deg at {deg:.0} deg");
            }
            assert!(r >= ROLL.0 && r <= ROLL.1);
            prev = Some(r);
        }
    }

    #[test]
    fn slerp_frame_takes_shortest_arc_and_stays_orthonormal() {
        let d0 = Vec3::X;
        let p0 = Vec3::Y;
        let d1 = Vec3::new(0.8, 0.6, 0.0).normalize();
        let p1 = Vec3::new(-0.6, 0.8, 0.0).normalize();
        let (d, p) = slerp_frame(d0, p0, d1, p1, 0.5);
        assert!((d.length() - 1.0).abs() < 1e-5);
        assert!((p.length() - 1.0).abs() < 1e-5);
        assert!(d.dot(p).abs() < 1e-5);
        assert!(d.x > 0.9 && p.y > 0.9);
    }

    #[test]
    fn landing_angle_respects_range_and_separation() {
        for rate in [-450.0, -120.0, 0.0, 120.0, 450.0] {
            let l = pick_landing_angle(0, rate >= 0.0, rate, 20.0, true);
            assert!(l >= RANGE[0].0 && l <= RANGE[0].1);
            assert!(20.0 - l >= MIN_HAND_GAP - 1e-3);

            let r = pick_landing_angle(1, rate >= 0.0, rate, -20.0, true);
            assert!(r >= RANGE[1].0 && r <= RANGE[1].1);
            assert!(r - (-20.0) >= MIN_HAND_GAP - 1e-3);
        }
    }
}
