//! The relay by interest: a host passes each player's state on at the full rate only to
//! the players near it (`NEAR_M`); a player farther away gets it `FAR_HZ` times a second.
//! A game that says in its hello that it reads them (`BATCH_V1`) gets the states due to it
//! in one datagram (`BATCH_MAGIC`) instead of one each: near one another, 16 drivers had
//! cost the server 4,800 datagrams a second, each with its own 28 bytes of IP and UDP.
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

/// The hello's word for a game that reads several states in one datagram.
pub(crate) const BATCH_V1: &str = "batch-v1";
/// A datagram of states: this byte, their count, then each as `u16` length (LE) and the
/// state datagram as it came.
pub const BATCH_MAGIC: u8 = 0xC8;

/// The longest batch: as the traffic's datagrams, short of `MAX_DATAGRAM`, so that with the
/// encryption and a VPN's or a relay's header around it nothing is cut in fragments.
const BATCH_ROOM: usize = crate::traffic_table::wire::MAX_DATAGRAM;

/// The states of `queued` in as few datagrams as `BATCH_ROOM` allows (a state too big for a
/// batch goes alone, as it came).
pub(crate) fn batches(queued: &[Vec<u8>]) -> Vec<Vec<u8>> {
    let mut out: Vec<Vec<u8>> = Vec::new();
    let mut cur: Vec<u8> = Vec::new();
    for state in queued {
        if 4 + state.len() > BATCH_ROOM || state.len() > u16::MAX as usize {
            out.push(state.clone());
            continue;
        }
        if !cur.is_empty() && (cur.len() + 2 + state.len() > BATCH_ROOM || cur[1] == u8::MAX) {
            out.push(std::mem::take(&mut cur));
        }
        if cur.is_empty() {
            cur = vec![BATCH_MAGIC, 0];
        }
        cur[1] += 1;
        cur.extend_from_slice(&(state.len() as u16).to_le_bytes());
        cur.extend_from_slice(state);
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// The states a batch holds (None: not a whole batch).
pub(crate) fn unbatch(data: &[u8]) -> Option<Vec<&[u8]>> {
    let (&magic, rest) = data.split_first()?;
    let (&n, mut rest) = rest.split_first()?;
    if magic != BATCH_MAGIC {
        return None;
    }
    let mut states = Vec::with_capacity(n as usize);
    for _ in 0..n {
        let len = u16::from_le_bytes([*rest.first()?, *rest.get(1)?]) as usize;
        let state = rest.get(2..2 + len)?;
        states.push(state);
        rest = &rest[2 + len..];
    }
    rest.is_empty().then_some(states)
}

/// Where the player is: on foot, or in the bus. (A state with neither says nothing of it.)
fn place(peer: &Peer) -> Option<(f64, f64)> {
    let p = &peer.pose;
    let at = match &p.walker {
        Some(w) => Some((w.x, w.y)),
        None => p.has_vehicle().then_some((p.x, p.y)),
    };
    at.filter(|_| peer.has_pose)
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
            if peer.batch {
                peer.outbox.push(data.to_vec());
            } else {
                to.push(addr);
            }
        }
        self.relay_held += held;
        for addr in to {
            self.send(data, addr);
        }
    }

    /// The states queued for the games that read batches, sent (host; after the datagrams
    /// that came in were taken).
    pub(super) fn flush_relayed(&mut self) {
        let due: Vec<(SocketAddr, Vec<Vec<u8>>)> = self
            .peers
            .values_mut()
            .filter(|p| !p.outbox.is_empty())
            .filter_map(|p| {
                let queued = std::mem::take(&mut p.outbox);
                p.addr.map(|a| (a, queued))
            })
            .collect();
        for (addr, queued) in due {
            if queued.len() == 1 {
                self.send(&queued[0], addr);
                continue;
            }
            for datagram in batches(&queued) {
                self.send(&datagram, addr);
            }
        }
    }

    /// A state, or a batch of them from the host.
    pub(super) fn on_states(&mut self, data: &[u8], from: SocketAddr) {
        if data[0] != BATCH_MAGIC {
            return self.on_state(data, from);
        }
        if self.role != Role::Client || Some(from) != self.host {
            return;
        }
        let Some(states) = unbatch(data) else { return };
        for state in states {
            if state.first() == Some(&wire::STATE_MAGIC) {
                self.on_state(state, from);
            }
        }
    }

    /// States a host held back from players far away since the session began.
    pub fn relay_held(&self) -> u64 {
        self.relay_held
    }

    /// The other players' states taken in since the session began.
    pub fn states_in(&self) -> u64 {
        self.states_in
    }

    /// Whether to ask the host for states in batches (on unless OMSI_NO_STATE_BATCH; before
    /// joining: the hello asks).
    pub fn set_reads_batches(&mut self, on: bool) {
        self.reads_batches = on;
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

    #[test]
    fn a_player_on_foot_is_where_they_walk_not_where_their_bus_is() {
        let mut peer = Peer::new(None, Pose::default());
        assert_eq!(place(&peer), None);
        peer.has_pose = true;
        assert_eq!(place(&peer), None, "neither a bus nor on foot");
        let walker = Walker {
            x: 40_000.0,
            y: 9_000.0,
            ..Default::default()
        };
        peer.pose.walker = Some(walker);
        assert_eq!(place(&peer), Some((40_000.0, 9_000.0)), "no bus at all");
        peer.pose.flags = FLAG_VEHICLE;
        peer.pose.bus = "Vehicles/A/a.bus".into();
        (peer.pose.x, peer.pose.y) = (30_000.0, 9_000.0);
        assert_eq!(place(&peer), Some((40_000.0, 9_000.0)), "far from the bus");
        peer.pose.walker = None;
        assert_eq!(place(&peer), Some((30_000.0, 9_000.0)));
    }

    #[test]
    fn states_go_in_batches_that_fit_a_datagram_and_come_out_as_they_went() {
        let states: Vec<Vec<u8>> = (0..100u8)
            .map(|i| {
                let mut s = vec![wire::STATE_MAGIC];
                s.extend(std::iter::repeat_n(i, 40 + i as usize % 7));
                s
            })
            .collect();
        let out = batches(&states);
        assert!(out.len() >= 3 && out.len() <= 5, "{} datagrams", out.len());
        assert!(out.iter().all(|d| d.len() <= BATCH_ROOM));
        let back: Vec<Vec<u8>> = out
            .iter()
            .flat_map(|d| unbatch(d).unwrap())
            .map(|s| s.to_vec())
            .collect();
        assert_eq!(back, states);
        // a cut or padded batch is no batch
        let one = &out[0];
        assert!(unbatch(&one[..one.len() - 1]).is_none());
        let mut longer = one.clone();
        longer.push(0);
        assert!(unbatch(&longer).is_none());
        // a state too big for a batch goes alone
        let big = vec![wire::STATE_MAGIC; BATCH_ROOM - 2];
        assert_eq!(batches(std::slice::from_ref(&big)), vec![big]);
    }
}
