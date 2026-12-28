//! How somebody carries themself: a man, a woman or a child stands, sits and steps a little
//! differently. Tendencies only - each person still draws a way of their own (`Pose::style`),
//! and every kind of person does most of what the others do, only more or less often.

use super::{Human, Idle, SIDE, Seated};
use glam::Vec2;

/// Who somebody is, as far as their animation goes. The default is a man.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Manner {
    pub female: bool,
    pub child: bool,
}

/// Words in the file name of a human without a `[voice]` that tell a woman.
const WOMEN: [&str; 9] = [
    "woman", "women", "frau", "female", "girl", "lady", "madchen", "mädchen", "dame",
];

impl Manner {
    /// Of a content human or an avatar: a woman by her voice set (`F…`), else by her file's
    /// name; a child by the age or the height.
    pub fn of(def: &Human) -> Manner {
        let voice = def.voice.trim().to_ascii_uppercase();
        let female = if voice.starts_with(['F', 'W']) {
            true
        } else if voice.starts_with('M') {
            false
        } else {
            let name = def
                .path
                .file_stem()
                .map(|s| s.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            WOMEN.iter().any(|w| name.contains(w))
        };
        Manner {
            female,
            child: def.age.is_some_and(|a| a < 15) || (def.height > 0.5 && def.height < 1.45),
        }
    }

    /// The feet of somebody standing, further out than the hips (m), for the habit `style`
    /// (-1 … 1).
    pub(super) fn stance(self, style: f32) -> f32 {
        match (self.child, self.female) {
            (true, _) => 0.012 + 0.03 * style,
            (_, true) => 0.002 + 0.02 * style,
            _ => 0.028 + 0.035 * style,
        }
    }

    /// How far the toes point out standing (degrees).
    pub(super) fn toe_out(self, style: f32) -> f32 {
        let mid = if self.female || self.child { 6.0 } else { 11.0 };
        mid + 4.0 * style
    }

    /// How far apart the feet are set walking, as a share of the hips' width. (Closer than
    /// this the shoes would go through each other.)
    pub(super) fn track(self) -> f32 {
        match (self.child, self.female) {
            (true, _) => 0.64,
            (_, true) => 0.54,
            _ => 0.68,
        }
    }

    /// How much the hips go over to the leg that carries the weight, standing.
    pub(super) fn hip_shift(self) -> f32 {
        match (self.child, self.female) {
            (true, _) => 0.8,
            (_, true) => 1.2,
            _ => 1.0,
        }
    }

    /// How long somebody keeps still, against an adult: children do not.
    pub(super) fn patience(self) -> f32 {
        if self.child { 0.55 } else { 1.0 }
    }

    /// A way of standing for the random number `r` (0 … 1), as often as people stand so.
    pub(super) fn idle(self, r: f32) -> Idle {
        use Idle::*;
        let ways: &[(f32, Idle)] = match (self.child, self.female) {
            (true, _) => &[
                (0.46, Hang),
                (0.16, Clasped),
                (0.16, Behind),
                (0.1, Pockets),
                (0.08, Phone),
                (0.04, Hair),
            ],
            (_, true) => &[
                (0.2, Hang),
                (0.2, Clasped),
                (0.05, Behind),
                (0.16, Crossed),
                (0.12, HandOnHip),
                (0.13, Phone),
                (0.04, Watch),
                (0.05, Call),
                (0.02, Chin),
                (0.03, Hair),
            ],
            _ => &[
                (0.2, Hang),
                (0.1, Clasped),
                (0.14, Behind),
                (0.12, Crossed),
                (0.06, HandOnHip),
                (0.16, Pockets),
                (0.1, Phone),
                (0.04, Watch),
                (0.04, Call),
                (0.03, Chin),
                (0.01, Hair),
            ],
        };
        draw(ways, r)
    }

    /// A way of sitting, the same.
    pub(super) fn seated(self, r: f32) -> Seated {
        use Seated::*;
        let ways: &[(f32, Seated)] = match (self.child, self.female) {
            (true, _) => &[(0.5, Thighs), (0.3, Clasped), (0.2, Phone)],
            (_, true) => &[
                (0.2, Thighs),
                (0.4, Clasped),
                (0.14, Crossed),
                (0.22, Phone),
                (0.04, Call),
            ],
            _ => &[
                (0.34, Thighs),
                (0.14, Elbows),
                (0.14, Clasped),
                (0.14, Crossed),
                (0.2, Phone),
                (0.04, Call),
            ],
        };
        draw(ways, r)
    }

    /// Where the legs go, sitting: `r` which way, `a` and `b` how much of it (0 … 1 each).
    pub(super) fn legs(self, r: f32, a: f32, b: f32) -> Legs {
        // (each foot drawn back by its own few centimetres; hardly forward, where the seat in
        // front is)
        let back = [0.12 * a - 0.02, 0.12 * b - 0.02];
        let apart = |knee: f32, foot: f32, toe: f32| Legs {
            knee: [knee; 2],
            foot: [Vec2::new(foot, back[0]), Vec2::new(foot, back[1])],
            toe: [toe; 2],
        };
        // the ankles crossed, one in front of the other
        let crossed = |knee: f32| {
            let front = (b > 0.5) as usize;
            let mut l = apart(knee, -0.118, 3.0);
            l.foot[front].y = 0.01 + 0.03 * a;
            l.foot[1 - front].y = l.foot[front].y + 0.11;
            l
        };
        match (self.child, self.female) {
            (true, _) => match r {
                r if r < 0.25 => crossed(0.01),
                r if r < 0.65 => apart(0.0 + 0.03 * a, 0.02 * b, 5.0),
                _ => apart(-0.02, -0.02, -2.0),
            },
            // knees together, the feet beside each other or both to one side
            (_, true) => match r {
                r if r < 0.42 => Legs {
                    foot: back.map(|y| Vec2::new(-0.035, back[0] * 0.8 + 0.2 * y)),
                    ..apart(-0.035, 0.0, 1.0 + 3.0 * b)
                },
                r if r < 0.68 => {
                    let to = if b > 0.5 { 1.0 } else { -1.0 };
                    let aside = 0.05 + 0.05 * a;
                    Legs {
                        knee: SIDE.map(|s| -0.035 - 0.25 * aside * to * s),
                        foot: SIDE.map(|s| Vec2::new(-0.035 + aside * to * s, back[0].max(0.03))),
                        toe: SIDE.map(|s| 10.0 * to * s),
                    }
                }
                r if r < 0.9 => crossed(-0.028),
                _ => apart(0.0, 0.0, 5.0),
            },
            // knees apart, the feet under them
            _ => match r {
                r if r < 0.62 => apart(0.045 + 0.055 * a, 0.02 + 0.035 * b, 9.0 + 6.0 * a),
                r if r < 0.8 => crossed(0.055),
                _ => apart(0.015, 0.005, 7.0),
            },
        }
    }
}

/// Where the legs of somebody sitting go, left and right, against thighs and shins straight
/// from the hips (m, for a grown-up): the knee out to its side, the foot out to its side and
/// drawn back, the toes turned out (degrees).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(super) struct Legs {
    pub knee: [f32; 2],
    pub foot: [Vec2; 2],
    pub toe: [f32; 2],
}

impl Legs {
    /// On the way (`m`, 0 … 1) to `to`.
    pub(super) fn mix(self, to: Legs, m: f32) -> Legs {
        let f = |a: f32, b: f32| a + (b - a) * m;
        Legs {
            knee: [0, 1].map(|k| f(self.knee[k], to.knee[k])),
            foot: [0, 1].map(|k| self.foot[k].lerp(to.foot[k], m)),
            toe: [0, 1].map(|k| f(self.toe[k], to.toe[k])),
        }
    }
}

/// One of `ways`, by their shares, for the random number `r` (0 … 1).
fn draw<T: Copy>(ways: &[(f32, T)], mut r: f32) -> T {
    for (share, way) in ways {
        if r < *share {
            return *way;
        }
        r -= share;
    }
    ways[0].1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn human(voice: &str, file: &str, height: f32) -> Human {
        Human {
            voice: voice.into(),
            path: file.into(),
            height,
            ..Default::default()
        }
    }

    #[test]
    fn a_human_file_tells_who_it_is() {
        let of = |v, f, h| {
            let m = Manner::of(&human(v, f, h));
            (m.female, m.child)
        };
        assert_eq!(of("F2", "x/man01.hum", 1.7), (true, false));
        assert_eq!(of("M1", "x/woman01.hum", 1.7), (false, false));
        assert_eq!(of("", "x/Frau_03.hum", 1.7), (true, false));
        assert_eq!(of("", "x/girl.hum", 1.3), (true, true));
        assert_eq!(of("", "x/man02.hum", 0.0), (false, false));
        let mut h = human("M1", "x/a.hum", 1.6);
        h.age = Some(12);
        assert!(Manner::of(&h).child);
    }

    #[test]
    fn the_shares_make_a_whole() {
        for (female, child) in [(false, false), (true, false), (false, true), (true, true)] {
            let m = Manner { female, child };
            // (the last way of each list is reached, and nothing past it)
            let last = m.idle(0.9999);
            assert_ne!(last, Idle::Hang, "{m:?}");
            assert_ne!(m.seated(0.9999), Seated::Thighs, "{m:?}");
        }
    }
}
