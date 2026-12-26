//! Who of the others a host passes on what a player sends to (`LanSession::relay`).
//!
//! All of it went to everybody. A player far away sees nothing of a bus's script variables,
//! and little of where it is. And a long string (the names of a bus's variables: 24 kB) is
//! sent on and on by its owner, for whoever joins or lost it: each of the others got it again
//! every two seconds and acknowledged every fragment. From eight players on those
//! acknowledgements were more variable datagrams than a player may send, and the host
//! dropped them along with the player's variables.

use super::{Peer, traffic_table};
use std::time::{Duration, Instant};

/// Players farther apart than this (m) are passed on one state in `FAR_STATES` (four a second
/// of a moving bus, for the map and the horizon).
pub(super) const NEAR_STATES: f64 = 2_000.0;
pub(super) const FAR_STATES: u16 = 5;
/// Farther apart than this (m; as far as each is told of the host's traffic), neither sounds
/// nor script variables: their key frames bring them within seconds to who comes near.
pub(super) const NEAR_DETAILS: f64 = traffic_table::server::DEFAULT_RADIUS_IN;
/// How long a player is taken to hold a long string it acknowledged. Then its fragments are
/// passed on to it until it acknowledges one again: the first, when it still holds the
/// string, and if it lost it (its owner out of its sight for a while) it gets it back.
const HELD_FOR: Duration = Duration::from_secs(30);
/// (what a player can make the host remember of it)
const HELD_MAX: usize = 512;

/// How far apart players at `a` and `b` are (m): not at all when one of them is nowhere
/// (still loading, or a server without a bus of its own).
pub(super) fn apart(a: Option<[f64; 3]>, b: Option<[f64; 3]>) -> f64 {
    a.zip(b).map_or(0.0, |(a, b)| {
        (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt()
    })
}

/// A long string as its fragments and acknowledgements name it: its owner's connection, the
/// channel and the index, then the table and the version.
#[derive(Clone, Copy)]
pub(super) struct LongString {
    pub owner: u64,
    pub channel: u8,
    pub index: u16,
    pub table: u32,
    pub version: u64,
}

impl Peer {
    /// Host: this player acknowledged the string `s`.
    pub(super) fn hold(&mut self, s: LongString) {
        let key = (s.owner, s.channel, s.index);
        if self.held.len() >= HELD_MAX && !self.held.contains_key(&key) {
            self.held.retain(|_, held| held.2.elapsed() < HELD_FOR);
        }
        if self.held.len() < HELD_MAX || self.held.contains_key(&key) {
            self.held.insert(key, (s.table, s.version, Instant::now()));
        }
    }

    pub(super) fn holds(&self, s: LongString) -> bool {
        self.held
            .get(&(s.owner, s.channel, s.index))
            .is_some_and(|held| {
                (held.0, held.1) == (s.table, s.version) && held.2.elapsed() < HELD_FOR
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Pose;

    #[test]
    fn players_are_as_far_apart_as_they_stand_and_never_from_nowhere() {
        let at = |x: f64| Some([x, 0.0, 0.0]);
        assert_eq!(apart(at(100.0), at(5100.0)), 5000.0);
        assert_eq!(apart(Some([0.0; 3]), Some([300.0, 400.0, 0.0])), 500.0);
        assert_eq!(
            (apart(None, at(5000.0)), apart(at(5000.0), None)),
            (0.0, 0.0)
        );
    }

    #[test]
    fn a_string_is_held_in_the_version_acknowledged_for_a_while() {
        let mut peer = Peer::new(None, Pose::default());
        let s = LongString {
            owner: 7,
            channel: 1,
            index: 0,
            table: 99,
            version: 3,
        };
        assert!(!peer.holds(s));
        peer.hold(s);
        assert!(peer.holds(s));
        assert!(!peer.holds(LongString { version: 4, ..s }));
        assert!(!peer.holds(LongString { owner: 8, ..s }));
        assert!(!peer.holds(LongString { channel: 0, ..s }));
        peer.hold(LongString { version: 4, ..s });
        assert!(!peer.holds(s) && peer.holds(LongString { version: 4, ..s }));

        if let Some(long_ago) = Instant::now().checked_sub(HELD_FOR) {
            peer.held.insert((7, 1, 0), (99, 4, long_ago));
            assert!(!peer.holds(LongString { version: 4, ..s }));
        }
    }

    #[test]
    fn a_player_cannot_make_the_host_remember_strings_without_end() {
        let mut peer = Peer::new(None, Pose::default());
        let string = |index| LongString {
            owner: 7,
            channel: 0,
            index,
            table: 99,
            version: 1,
        };
        for index in 0..=u16::MAX {
            peer.hold(string(index));
        }
        assert_eq!(peer.held.len(), HELD_MAX);
        assert!(peer.holds(string(0)) && !peer.holds(string(u16::MAX)));
        peer.hold(LongString {
            version: 2,
            ..string(0)
        });
        assert!(peer.holds(LongString {
            version: 2,
            ..string(0)
        }));
    }
}
