//! What the hands do besides swinging: the ways of standing and sitting that fit what they
//! carry, a phone that goes on being looked at while its owner walks, and a standing rider's
//! hand on the back of the seat beside them.

use super::*;

/// A backpack, as the arms have to know of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Pack {
    #[default]
    None,
    /// On the back, by its straps.
    Back,
    /// On the lap, sitting in a bus.
    Lap,
}

/// The arms' own state.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Arms {
    /// A hand that has something in it (left, right), and how far its arm has left the
    /// person's way of standing for that (0 … 1).
    busy: [bool; 2],
    away: [f32; 2],
    /// Holding on: which hand, how far (0 … 1) and where.
    rail: f32,
    rail_side: usize,
    rail_at: Vec3,
    reads: bool,
}

/// The ways of standing that go on while somebody walks.
fn walks(w: Idle) -> bool {
    matches!(w, Idle::Phone | Idle::Call | Idle::Straps)
}

/// How far from the shoulder somebody still holds on without leaning over (of the arm's
/// length), and how near (m).
const RAIL_FAR: f32 = 0.93;
const RAIL_NEAR: f32 = 0.24;

/// The place to hold on to, among `rails` (in the person's frame), and the hand for it: the
/// one that is easiest to reach with a hand that is free.
pub fn rail_for(
    rig: &Rig,
    busy: [bool; 2],
    rails: impl Iterator<Item = Vec3>,
) -> Option<(usize, Vec3)> {
    let arm = rig.upper_arm + rig.forearm;
    let mut best: Option<(f32, usize, Vec3)> = None;
    for at in rails {
        for side in (0..2).filter(|s| !busy[*s]) {
            let v = at - rig.shoulder[side];
            let ahead = Vec2::new(v.x * SIDE[side], v.y);
            // (not across the body, nor behind the back)
            if !(RAIL_NEAR..arm * RAIL_FAR).contains(&v.length())
                || ahead.x < -0.12
                || ahead.y < -0.12
            {
                continue;
            }
            // (best a little ahead and out, the elbow bent)
            let cost = (v.length() - arm * 0.75).abs() + (0.15 - ahead.y).max(0.0);
            if best.is_none_or(|b| cost < b.0) {
                best = Some((cost, side, at));
            }
        }
    }
    best.map(|(_, side, at)| (side, at))
}

impl Pose {
    /// Whether the hands `busy` leave the way of standing `w` to somebody.
    fn stands_so(&self, w: Idle, busy: [bool; 2]) -> bool {
        let [left, right] = busy;
        match w {
            Idle::Hang => true,
            Idle::Clasped | Idle::Behind | Idle::Crossed | Idle::Chin | Idle::Straps => {
                !left && !right
            }
            Idle::Pockets => !(left && right),
            Idle::HandOnHip => !busy[(self.style[2] > 0.0) as usize],
            Idle::Phone | Idle::Call | Idle::Hair => !right,
            Idle::Watch => !left,
        }
    }

    fn sits_so(w: Seated, busy: [bool; 2]) -> bool {
        let [left, right] = busy;
        match w {
            Seated::Thighs | Seated::Clasped | Seated::Pack => true,
            Seated::Elbows | Seated::Crossed => !left && !right,
            Seated::Phone | Seated::Call => !right,
        }
    }

    /// The next way of standing, or of holding the arms walking.
    fn next_idle(&mut self, input: &PoseInput, busy: [bool; 2], walking: bool) -> Idle {
        if walking {
            // (most let the arms swing)
            return match self.rand() {
                r if !input.phone_walking || busy[1] || r > 0.2 => Idle::Hang,
                r if r > 0.07 => Idle::Phone,
                _ => Idle::Call,
            };
        }
        let mut next = self.manner.idle(self.rand());
        if input.pack == Pack::Back && matches!(next, Idle::Clasped | Idle::Behind) {
            next = Idle::Straps;
        }
        if self.stands_so(next, busy) {
            next
        } else {
            Idle::Hang
        }
    }

    /// The ways of standing and sitting: each kept a while, then another, changed over a
    /// second; at once when the hands are needed for something else.
    pub(super) fn arm_ways(&mut self, input: &PoseInput, dt: f32) {
        self.hold_on(input, dt);
        self.arms.reads = input.reads;
        let mut busy = input.busy;
        busy[self.arms.rail_side] |= self.arms.rail > 0.0;
        self.arms.busy = busy;
        for (away, busy) in self.arms.away.iter_mut().zip(busy) {
            *away = approach(*away, busy as u8 as f32, dt / 0.6);
        }
        // (longer where the hands go round the body)
        let round = (self.idle_from == Idle::Behind) != (self.idle_to == Idle::Behind);
        self.idle_mix = approach(self.idle_mix, 1.0, dt / if round { 1.7 } else { 1.1 });
        let walking = self.walk >= 0.2;
        let runs = self.speed > 2.2;
        if self.sit <= 0.0 {
            self.idle_t -= dt;
            let unfit =
                !self.stands_so(self.idle_to, busy) || walking && runs && walks(self.idle_to);
            if (self.idle_t <= 0.0 || unfit) && self.idle_mix >= 1.0 {
                self.idle_t = (12.0 + self.rand() * 28.0) * self.manner.patience();
                let next = match walking && runs {
                    true => Idle::Hang,
                    false => self.next_idle(input, busy, walking),
                };
                if matches!(next, Idle::Watch | Idle::Hair) {
                    self.idle_t = 2.6;
                }
                if next != self.idle_to {
                    // (walking, the arms come from their swing, whatever they did standing)
                    self.idle_from = match walking && !walks(self.idle_to) {
                        true => Idle::Hang,
                        false => self.idle_to,
                    };
                    self.idle_to = next;
                    self.idle_mix = 0.0;
                }
            }
        }
        // (the arms swing out of a walk and hang before they do anything else, and go down
        // before somebody sits: crossed within a blink of the last step, it was a robot's)
        let goes_on = walks(self.idle_to) || self.idle_mix < 1.0 && walks(self.idle_from);
        if (self.walk < 0.12 || goes_on)
            && self.sit <= 0.0
            && input.activity != Activity::Sit
            && self.low.upright()
        {
            self.arms_wait -= dt;
            if self.arms_wait <= 0.0 {
                self.arms_rest = approach(self.arms_rest, 1.0, dt / 1.1);
            }
        } else {
            self.arms_wait = 0.6 + 0.9 * (1.0 + self.style[1]);
            self.arms_rest = approach(self.arms_rest, 0.0, dt / 0.4);
        }
        // the way of sitting, the same way, a little slower
        self.seated_mix = approach(self.seated_mix, 1.0, dt / 1.5);
        let lap = input.pack == Pack::Lap;
        if self.sit < 0.3 && lap && self.seated_to != Seated::Pack {
            // (sits down with it: the hands go straight there)
            (self.seated_from, self.seated_to) = (Seated::Pack, Seated::Pack);
        }
        if self.sit >= 1.0 {
            self.seated_t -= dt;
            let unfit =
                !Self::sits_so(self.seated_to, busy) || lap != (self.seated_to == Seated::Pack);
            if (self.seated_t <= 0.0 || unfit) && self.seated_mix >= 1.0 {
                self.seated_t = (15.0 + self.rand() * 40.0) * self.manner.patience();
                if self.legs_mix >= 1.0 {
                    self.legs_from = self.legs_to;
                    self.legs_to = self.draw_legs();
                    self.legs_mix = 0.0;
                }
                let next = match self.manner.seated(self.rand()) {
                    _ if lap => Seated::Pack,
                    w if Self::sits_so(w, busy) => w,
                    _ => Seated::Thighs,
                };
                if next != self.seated_to {
                    self.seated_from = self.seated_to;
                    self.seated_to = next;
                    self.seated_mix = 0.0;
                }
            }
        }
        self.legs_mix = approach(self.legs_mix, 1.0, dt / 1.1);
    }

    /// A standing rider's hand on its way to something to hold on to, and back.
    fn hold_on(&mut self, input: &PoseInput, dt: f32) {
        let wants = input
            .rail
            .filter(|(side, at)| *side < 2 && at.is_finite() && self.hold > 0.0 && self.sit <= 0.0);
        let a = &mut self.arms;
        match wants {
            Some((side, at)) if a.rail <= 0.0 || side == a.rail_side => {
                // (the hand stays on it while the body sways)
                a.rail_at = if a.rail <= 0.0 {
                    at
                } else {
                    a.rail_at + (at - a.rail_at) * ease_k(dt, 0.12)
                };
                a.rail_side = side;
                a.rail = approach(a.rail, 1.0, dt / 0.8);
            }
            // (the other hand, or none: this one lets go first)
            _ => a.rail = approach(a.rail, 0.0, dt / 0.7),
        }
    }

    /// No hand is on its way to something to hold on to, or back.
    pub(super) fn settled_arms(&self) -> bool {
        self.arms.rail == 0.0 || self.arms.rail == 1.0
    }

    /// The hand (0 left, 1 right) on something to hold on to, how far (0 … 1) and where.
    pub(super) fn rail_target(&self, side: usize) -> Option<(f32, Vec3)> {
        (side == self.arms.rail_side && self.arms.rail > 0.0)
            .then(|| (smoothstep(0.0, 1.0, self.arms.rail), self.arms.rail_at))
    }

    /// How far the arm `side` is in the person's way of standing (0 … 1). It leaves it at a
    /// pace of its own as they set off (`arms_rest`): dropped with the first step, crossed
    /// arms flew apart.
    pub(super) fn at_rest(&self, side: usize) -> f32 {
        smoothstep(0.0, 1.0, self.arms_rest) * (1.0 - smoothstep(0.0, 1.0, self.arms.away[side]))
    }

    /// How much of the way of standing `idle` and of sitting `seated` there is in the hand
    /// `side` now (0 … 1).
    fn in_way(&self, side: usize, idle: Idle, seated: Option<Seated>) -> f32 {
        let m = smoothstep(0.0, 1.0, self.idle_mix);
        let is = |w: Idle| (w == idle) as u8 as f32;
        let stands = (is(self.idle_from) * (1.0 - m) + is(self.idle_to) * m)
            * self.at_rest(side)
            * (1.0 - smoothstep(0.0, 0.35, self.sit));
        let sits = seated.map_or(0.0, |w| self.seated_weight(w)) * smoothstep(0.35, 1.0, self.sit);
        let reach = if side == 1 { self.reach } else { 0.0 };
        let other = reach.max(self.grip).max(self.kneels()).max(self.low.air());
        (stands + sits).min(1.0) * (1.0 - other).max(0.0)
    }

    /// Looking at a phone in the right hand, and holding it to the ear (0 … 1 each).
    pub fn phone(&self) -> [f32; 2] {
        [
            self.in_way(1, Idle::Phone, Some(Seated::Phone)),
            self.in_way(1, Idle::Call, Some(Seated::Call)),
        ]
    }

    /// How the hand `side` lies where it matters - a phone in it, at the chin, in the hair,
    /// round a strap: how far (0 … 1), which way its fingers point and which way its palm
    /// faces, in the body's frame.
    pub(super) fn hand_lies(&self, side: usize) -> Option<(f32, Vec3, Vec3)> {
        let v = Vec3::new;
        let mut sum = (0.0, Vec3::ZERO, Vec3::ZERO);
        let mut add = |w: f32, fingers: Vec3, palm: Vec3| {
            sum = (sum.0 + w, sum.1 + fingers * w, sum.2 + palm * w);
        };
        if side == 1 {
            let [looks, calls] = self.phone();
            // (the fingers up behind a book, or across behind a phone; or up along the head)
            let fingers = match self.arms.reads {
                true => v(-0.35, 0.6, 0.62),
                false => v(-0.9, 0.26, 0.33),
            };
            add(looks, fingers, v(0.0, -0.78, 0.62));
            add(calls, v(-0.05, 0.22, 0.97), v(-1.0, 0.1, 0.0));
            add(
                self.in_way(1, Idle::Chin, None),
                v(-0.25, -0.35, 0.9),
                v(-0.2, -0.95, -0.2),
            );
            add(
                self.in_way(1, Idle::Hair, None),
                v(-0.65, -0.6, 0.45),
                v(-0.5, -0.1, -0.85),
            );
        }
        let s = SIDE[side];
        add(
            self.in_way(side, Idle::Straps, None),
            v(-s * 0.25, 0.1, 0.95),
            v(-s * 0.3, -0.95, 0.0),
        );
        let (w, fingers, palm) = sum;
        (w > 1e-3).then(|| {
            (
                w.min(1.0),
                fingers.normalize_or(Vec3::Y),
                palm.normalize_or(-Vec3::Z),
            )
        })
    }
}

#[cfg(test)]
#[path = "arms_tests.rs"]
mod tests;
