//! The horns of the buses people drive, as one stream of presses for everybody who answers
//! them (the waiting passengers who step back, #3440; the double-parked cars that move on,
//! #2372). The player's presses are counted where they are made (`VehicleHost::count_horn`:
//! a key or a click on the cab's button); a LAN player's are the starts of their horn as
//! their game sends it. Each listener keeps the number of the last press it took (`since`),
//! so none is lost between steps of different rates and none is taken twice.

use glam::DVec3;
use std::collections::{HashMap, VecDeque};

/// The presses kept for listeners that have not taken them yet (a few seconds of honking).
const KEPT: usize = 32;

/// One press of a horn: the bus (`key`), where it stood and its outline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HornPress {
    /// The bus: the player's `uid`, or [`HornEvents::remote_key`] of a LAN player's.
    pub key: u64,
    pub position: DVec3,
    /// Degrees, clockwise from north.
    pub heading: f64,
    /// As `[bounding_box]`: width, length, height, then the centre's x, y, z.
    pub bounding_box: [f32; 6],
}

impl HornPress {
    /// A bus's outline: its own box, or a city bus's without one.
    pub fn outline(bb: Option<[f32; 6]>) -> [f32; 6] {
        bb.unwrap_or([2.5, 12.0, 3.0, 0.0, 0.0, 1.5])
    }

    /// Half its length and half its width (m).
    pub fn half(&self) -> (f64, f64) {
        (
            self.bounding_box[1] as f64 * 0.5,
            self.bounding_box[0] as f64 * 0.5,
        )
    }

    /// The middle of its box on the ground (the box's centre need not be the origin).
    pub fn centre(&self) -> DVec3 {
        let h = self.heading.to_radians();
        let (cx, cy) = (self.bounding_box[3] as f64, self.bounding_box[4] as f64);
        self.position
            + DVec3::new(
                cx * h.cos() + cy * h.sin(),
                -cx * h.sin() + cy * h.cos(),
                0.0,
            )
    }
}

/// The horn presses heard, numbered from 1.
#[derive(Debug, Default)]
pub struct HornEvents {
    /// Per bus: its count of presses (the player's) or whether its horn sounds (a LAN
    /// player's, 0 or 1), as last seen.
    seen: HashMap<u64, u32>,
    /// The number of the last press.
    last: u64,
    recent: VecDeque<(u64, HornPress)>,
}

impl HornEvents {
    /// The key of LAN player `player`'s bus (apart from the players' own `uid`s).
    pub fn remote_key(player: u32) -> u64 {
        1 << 63 | player as u64
    }

    /// The player's bus `press.key` has been honked `count` times: the presses since it was
    /// last seen. A bus seen for the first time (a change of bus) is no press.
    pub fn note_count(&mut self, count: u32, press: HornPress) {
        let before = self.seen.insert(press.key, count);
        for _ in 0..count.saturating_sub(before.unwrap_or(count)) {
            self.push(press);
        }
    }

    /// A LAN player's horn sounds (`on`) or not: a press when it starts.
    pub fn note_sounding(&mut self, on: bool, press: HornPress) {
        if self.seen.insert(press.key, on as u32) == Some(0) && on {
            self.push(press);
        }
    }

    fn push(&mut self, press: HornPress) {
        self.last += 1;
        self.recent.push_back((self.last, press));
        while self.recent.len() > KEPT {
            self.recent.pop_front();
        }
    }

    /// The number of the last press (0: none yet).
    pub fn last(&self) -> u64 {
        self.last
    }

    /// The presses after number `after`, with their numbers.
    pub fn since(&self, after: u64) -> impl Iterator<Item = (u64, &HornPress)> {
        self.recent
            .iter()
            .filter(move |(n, _)| *n > after)
            .map(|(n, p)| (*n, p))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(key: u64, y: f64) -> HornPress {
        HornPress {
            key,
            position: DVec3::new(0.0, y, 0.0),
            heading: 0.0,
            bounding_box: HornPress::outline(None),
        }
    }

    /// The player's presses: a fresh bus (or a change back to one) is no press, a higher
    /// count is one press each; a LAN player's: the start of the horn, not its holding.
    #[test]
    fn presses_of_the_player_and_of_a_lan_player_in_one_stream() {
        let mut h = HornEvents::default();
        h.note_count(5, at(1, 0.0));
        assert_eq!(h.last(), 0, "a bus seen first is no press");
        h.note_count(6, at(1, 1.0));
        h.note_count(6, at(1, 2.0));
        assert_eq!(h.last(), 1);
        h.note_count(0, at(2, 0.0));
        h.note_count(5, at(1, 3.0));
        assert_eq!(h.last(), 1, "back to bus 1, a lower count is no press");
        let remote = HornEvents::remote_key(7);
        h.note_sounding(false, at(remote, 50.0));
        h.note_sounding(true, at(remote, 50.0));
        h.note_sounding(true, at(remote, 51.0));
        h.note_sounding(false, at(remote, 52.0));
        h.note_sounding(true, at(remote, 53.0));
        assert_eq!(h.last(), 3, "two starts of the remote horn");
        let ys: Vec<f64> = h.since(1).map(|(_, p)| p.position.y).collect();
        assert_eq!(ys, vec![50.0, 53.0]);
        assert_eq!(h.since(h.last()).count(), 0);
    }
}
