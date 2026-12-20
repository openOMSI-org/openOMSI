//! The relay by interest: a host passes each player's state on at the full rate only to
//! the players near it (`NEAR_M`); a player farther away gets it `FAR_HZ` times a second.
//! Measured on the dedicated server (`relay_traffic_by_player_count`): with 16 drivers it
//! sent every state to everyone, some 4,800 datagrams a second, whether they drove side by
//! side or 5 km apart. Nothing changes on the wire: the states are the same, only fewer of
//! them go to whoever cannot see the bus; the others' games draw it between two of them as
//! they draw any state.

use super::*;

/// Within this distance (m) a player's state goes on at the rate it came.
pub const NEAR_M: f64 = 2_000.0;
/// Farther away, this many times a second (the city map and the players list still follow,
/// and a bus coming closer is at the full rate again with its next state).
pub const FAR_HZ: f64 = 4.0;

/// Whether a player at `to` needs every state of one at `from` (None: not known yet, as
/// before a first state: it gets them all).
pub(crate) fn near(from: Option<(f64, f64)>, to: Option<(f64, f64)>) -> bool {
    match (from, to) {
        (Some(a), Some(b)) => (a.0 - b.0).hypot(a.1 - b.1) <= NEAR_M,
        _ => true,
    }
}

fn place(peer: &Peer) -> Option<(f64, f64)> {
    peer.has_pose.then_some((peer.pose.x, peer.pose.y))
}

impl LanSession {
    /// Pass player `id`'s state on (host): to every other player near it, and to the rest
    /// at `FAR_HZ`.
    pub(super) fn relay_state(&mut self, data: &[u8], id: u32) {
        let from = self.peers.get(&id).and_then(place);
        let now = Instant::now();
        let gap = Duration::from_secs_f64(1.0 / FAR_HZ);
        let known = self.peers.len();
        let mut to = Vec::with_capacity(known);
        let mut held = 0u64;
        for (pid, peer) in self.peers.iter_mut() {
            if *pid == id {
                continue;
            }
            let Some(addr) = peer.addr else { continue };
            if !near(from, place(peer)) {
                let due = peer
                    .relayed
                    .get(&id)
                    .is_none_or(|t| now.duration_since(*t) >= gap);
                if !due {
                    held += 1;
                    continue;
                }
                // (the entries of players who left go with the next that come in)
                if peer.relayed.len() > 2 * known + 8 {
                    peer.relayed.clear();
                }
                peer.relayed.insert(id, now);
            }
            to.push(addr);
        }
        self.relay_held += held;
        for addr in to {
            self.send(data, addr);
        }
    }

    /// States a host held back from players far away since the session began.
    pub fn relay_held(&self) -> u64 {
        self.relay_held
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_known_distance_beyond_near_counts_as_far() {
        assert!(near(Some((0.0, 0.0)), Some((1_999.0, 0.0))));
        assert!(!near(Some((0.0, 0.0)), Some((1_500.0, 1_500.0))));
        assert!(near(None, Some((9_000.0, 0.0))));
        assert!(near(Some((0.0, 0.0)), None));
    }
}
