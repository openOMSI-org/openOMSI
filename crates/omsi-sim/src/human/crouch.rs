//! A person on foot going down on one knee, walking bent low, and jumping: what the player's
//! figure does when its eyes do (C and Space on foot). Nobody of the passengers does.

use super::*;

/// How much lower the hips are walking bent (m, an adult's).
const BENT: f32 = 0.2;
/// How far the knees give, landing from a jump (m, an adult's).
const DIP: f32 = 0.13;
/// How far the ankle of the foot behind a kneeling person is bent (degrees, on the toes).
const ON_TOES: f32 = -68.0;

/// Where somebody is between standing, kneeling and being in the air.
#[derive(Debug, Clone, Default)]
pub(super) struct Low {
    /// Down on a knee (or bent low, walking) is wanted, and how far they are (0 … 1).
    wants: bool,
    down: f32,
    /// Off the ground, and how far the body has taken that in (0 … 1).
    flies: bool,
    air: f32,
    /// Where the feet are under the body meanwhile (model frame).
    feet: [Vec3; 2],
    /// The highest of this jump (m), and what is left of the give in the knees after it.
    height: f32,
    dip: f32,
}

impl Low {
    fn down(&self) -> f32 {
        smoothstep(0.0, 1.0, self.down)
    }

    /// Standing up or on the way there: nothing of this module shows.
    pub(super) fn upright(&self) -> bool {
        self.down <= 0.0 && self.air <= 0.0 && self.dip <= 0.0 && !self.wants && !self.flies
    }

    pub(super) fn wants(&self) -> bool {
        self.wants
    }

    /// How far the legs hang in the air.
    pub(super) fn air(&self) -> f32 {
        smoothstep(0.0, 1.0, self.air)
    }

    /// The give in the knees after a landing (0 … 1).
    pub(super) fn dip(&self) -> f32 {
        (PI * (1.0 - self.dip).powf(0.7)).sin().max(0.0) * (self.height / 0.6).clamp(0.25, 1.0)
    }
}

impl Pose {
    /// On one knee (0 … 1): crouching and not walking.
    pub(super) fn kneels(&self) -> f32 {
        self.low.down() * (1.0 - smoothstep(0.05, 0.6, self.walk)) * (1.0 - self.low.air())
    }

    /// Walking bent low (0 … 1).
    pub(super) fn bends(&self) -> f32 {
        self.low.down() - self.kneels()
    }

    /// How much lower than standing the hips are (m).
    pub(super) fn lower(&self, rig: &Rig) -> f32 {
        // (kneeling, the thigh of the knee on the floor stands upright on it)
        let knee = (rig.hip[1].z - rig.thigh * 0.99 - 0.07 * rig.scale).max(0.0);
        knee * self.kneels()
            + BENT * rig.scale * self.bends()
            + DIP * rig.scale * self.low.dip() * (1.0 - self.low.down())
    }

    /// Where a kneeling person's foot belongs, from under the body (to the right, forward):
    /// the left one in front under its knee, the right one behind on its toes.
    pub(super) fn knelt_foot(&self, rig: &Rig, side: usize) -> (f32, f32) {
        let x = rig.rest_foot(side).x;
        match side {
            0 => (x - 0.02 * rig.scale, rig.thigh * 0.88),
            _ => (x, -rig.shin * 0.93 - rig.ball * 1.1),
        }
    }

    /// The pitch of a foot standing at `pos` that takes no steps: flat, or on its toes behind
    /// a kneeling person.
    pub(super) fn rest_pitch(&self, rig: &Rig, pos: DVec3) -> f32 {
        if self.low.down <= 0.0 {
            return 0.0;
        }
        let behind = -self.to_local(pos).y / rig.shin.max(0.1);
        ON_TOES * self.low.down() * smoothstep(0.3, 0.95, behind)
    }

    /// `dt` seconds on. In the air the feet come along under the body, whatever floor they
    /// left; true while they do.
    pub(super) fn crouch_and_jump(&mut self, rig: &Rig, input: &PoseInput, dt: f32) -> bool {
        let up = self.sit <= 0.0 && input.activity != Activity::Sit;
        self.low.wants = input.crouch && up;
        self.low.down = approach(self.low.down, self.low.wants as u8 as f32, dt / 0.45);
        self.low.dip = approach(self.low.dip, 0.0, dt / 0.5);
        let flies = input.air.is_finite() && input.air > 0.015 && up;
        if flies && !self.low.flies {
            for side in 0..2 {
                let f = &self.feet[side];
                let at = if f.planted {
                    f.pos
                } else {
                    let s = smoothstep(0.0, 1.0, f.t) as f64;
                    let left = f.from_ankle - DVec3::Z * rig.ankle_h as f64;
                    left + (f.to.truncate().extend(f.land_z) - left) * s
                };
                // (up with the body at once: left on the floor for a moment, they pulled the
                // hips down as it rose)
                let at = self.to_local(at);
                self.low.feet[side] = at.with_z(at.z.max(0.0));
            }
            self.low.height = 0.0;
        }
        if flies {
            self.low.height = self.low.height.max(input.air);
            // (running, one leg stays in front)
            let apart = 0.2 * rig.scale * (self.speed / 3.0).min(1.0);
            let k = ease_k(dt, 0.09);
            for side in 0..2 {
                let ahead = if self.low.feet[0].y >= self.low.feet[1].y {
                    -SIDE[side]
                } else {
                    SIDE[side]
                };
                let to = Vec3::new(rig.rest_foot(side).x, ahead * apart, 0.0);
                let at = self.low.feet[side] + (to - self.low.feet[side]) * k;
                self.low.feet[side] = at;
                let mut f = Foot::new();
                f.pos = Self::place(self.origin, self.heading, at);
                f.yaw = self.heading + SIDE[side] as f64 * 6.0;
                self.feet[side] = f;
            }
        } else if self.low.flies {
            // down again
            for side in 0..2 {
                let at = Self::place(self.origin, self.heading, self.low.feet[side]);
                let z = Self::sample_floor(input, at.truncate(), self.origin.z);
                self.feet[side].pos = at.with_z(z);
            }
            self.landed = true;
            self.low.dip = 1.0;
        }
        self.low.flies = flies;
        self.low.air = approach(self.low.air, flies as u8 as f32, dt / 0.14);
        flies
    }

    /// What the legs do in the air: the ankle of `side` from where it would stand (m), and the
    /// foot's pitch (degrees).
    pub(super) fn hangs(&self, rig: &Rig, side: usize) -> (Vec3, f32) {
        let a = self.low.air();
        let tuck = [0.11, 0.17][side.min(1)];
        (
            Vec3::new(0.0, -0.05, tuck) * rig.scale * a,
            -24.0 * a - 6.0 * a * side as f32,
        )
    }

    /// Where the hands of a kneeling person go: both on the knee in front.
    pub(super) fn on_the_knee(&self, rig: &Rig, posed: &Posed, side: usize) -> (Vec3, Vec3) {
        let at = match side {
            0 => Vec3::new(-0.02, -0.12, 0.09),
            _ => Vec3::new(0.05, -0.07, 0.115),
        };
        (
            posed.knee[0] + at * rig.scale,
            Vec3::new(SIDE[side.min(1)], -0.7, -0.5),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::rig;
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    fn stands(crouch: bool) -> PoseInput<'static> {
        PoseInput {
            crouch,
            ..Default::default()
        }
    }

    /// Down on the right knee, the left foot flat in front, and up again as before.
    #[test]
    fn kneeling_puts_one_knee_on_the_floor() {
        let r = rig();
        for seed in 1..8 {
            let mut p = Pose::new(seed);
            for _ in 0..120 {
                p.advance(&r, &stands(false), DT);
            }
            let before = p.bones(&r);
            let mut last = before.clone();
            for i in 0..240 {
                p.advance(&r, &stands(true), DT);
                let now = p.bones(&r);
                assert!(now.ok);
                for k in 0..2 {
                    let hip = (now.hip[k] - last.hip[k]).length() / DT;
                    let ankle = (now.ankle[k] - last.ankle[k]).length() / DT;
                    assert!(hip < 2.2, "{seed}, frame {i}: a hip at {hip} m/s");
                    assert!(ankle < 4.0, "{seed}, frame {i}: an ankle at {ankle} m/s");
                }
                last = now;
            }
            assert!(
                last.knee[1].z > 0.02 && last.knee[1].z < 0.14,
                "{seed}: the knee at {}",
                last.knee[1].z
            );
            assert!(last.knee[0].z > 0.35, "{}", last.knee[0].z);
            assert!(before.neck.z - last.neck.z > 0.3);
            for s in last.sole {
                assert!(s > -0.02 && s < 0.05, "{seed}: a sole at {s}");
            }
            assert!(p.feet.iter().all(|f| f.planted), "{seed}: still stepping");
            for _ in 0..240 {
                p.advance(&r, &stands(false), DT);
            }
            let after = p.bones(&r);
            assert!((after.neck.z - before.neck.z).abs() < 0.03);
            assert!(after.sole.iter().all(|s| s.abs() < 0.02));
        }
    }

    /// Bent low, walking: the head well below standing, the feet still on the floor.
    #[test]
    fn walking_bent_low_keeps_to_the_floor() {
        let r = rig();
        let mut p = Pose::new(5);
        let mut at = DVec3::ZERO;
        let mut necks = Vec::new();
        for i in 0..420 {
            at.y += 1.3 * DT as f64;
            let input = PoseInput {
                activity: Activity::Walk,
                origin: at,
                velocity: DVec2::new(0.0, 1.3),
                crouch: i >= 180,
                ..Default::default()
            };
            p.advance(&r, &input, DT);
            let b = p.bones(&r);
            assert!(b.ok);
            assert!(b.sole.iter().all(|s| *s > -0.03), "{i}: {:?}", b.sole);
            necks.push(b.neck.z);
        }
        assert!(
            necks[170] - necks[400] > 0.18,
            "{} {}",
            necks[170],
            necks[400]
        );
    }

    /// A jump: the feet leave the floor with the body, and it goes on standing after it.
    #[test]
    fn a_jump_takes_the_feet_along() {
        let r = rig();
        for speed in [0.0, 1.4, 4.0] {
            let mut p = Pose::new(3);
            let (mut at, mut y, mut vz) = (DVec3::ZERO, 0.0f64, 0.0f64);
            let mut last: Option<Posed> = None;
            for i in 0..300 {
                if i == 120 {
                    vz = 4.0;
                }
                vz -= 9.81 * DT as f64;
                y = (y + vz * DT as f64).max(0.0);
                if y == 0.0 {
                    vz = 0.0;
                }
                at.y += speed * DT as f64;
                at.z = y;
                let input = PoseInput {
                    activity: match speed > 0.0 {
                        true => Activity::Walk,
                        false => Activity::Stand,
                    },
                    origin: at,
                    velocity: DVec2::new(0.0, speed),
                    air: y as f32,
                    ..Default::default()
                };
                p.advance(&r, &input, DT);
                let b = p.bones(&r);
                assert!(b.ok);
                // (over the ground: the pose's own frame goes up with the body)
                let ground = -(y as f32);
                for s in b.sole {
                    assert!(
                        s > ground - 0.03,
                        "{speed}, {i}: a shoe {} deep",
                        ground - s
                    );
                    if y > 0.4 {
                        assert!(s < 0.35, "{speed}, {i}: a foot left behind, {s}");
                    }
                }
                if let Some(l) = &last {
                    let hip = (b.hip[0] - l.hip[0]).length() / DT;
                    assert!(hip < 2.6, "{speed}, {i}: the hips at {hip} m/s in the body");
                }
                last = Some(b);
            }
            let b = last.unwrap();
            assert!(
                b.sole.iter().any(|s| s.abs() < 0.03),
                "{speed}: {:?}",
                b.sole
            );
            assert!(p.low.upright());
        }
    }
}
