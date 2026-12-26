//! Several datagrams for one player in one. A host passes on what each player sends to all the
//! others: with a datagram of its own for each, 64 players' states were 80 000 system calls a
//! second, more than the host's step has time for, and each cost the wire 53 bytes (IP, UDP,
//! encryption) around a state of 60. Host to client only, to the games whose hello says
//! `BUNDLE_V1` (the others get each datagram on its own), inside the encryption:
//!
//! ```text
//! 0xE9 (<length, 2 bytes LE> <datagram>)*
//! ```

use super::*;

/// The hello's word for a game that reads bundles.
pub const BUNDLE_V1: &str = "bundle-v1";
pub const MAGIC: u8 = 0xE9;
/// What a bundle may weigh: encrypted, it passes where 1280 bytes do (IPv6's least, a VPN's).
pub const ROOM: usize = 1200;

/// Adds the datagram made of `parts` to the bundle `out` (empty: a new one). False, and `out`
/// as it was, when it has no room for it.
pub fn push(out: &mut Vec<u8>, parts: &[&[u8]]) -> bool {
    let len: usize = parts.iter().map(|p| p.len()).sum();
    if len == 0 || out.len().max(1) + 2 + len > ROOM {
        return false;
    }
    if out.is_empty() {
        out.push(MAGIC);
    }
    out.extend_from_slice(&(len as u16).to_le_bytes());
    for p in parts {
        out.extend_from_slice(p);
    }
    true
}

/// What is sent of the bundle `out`: its only datagram goes as it is.
pub fn wire(out: &[u8]) -> &[u8] {
    let mut all = datagrams(out);
    match (all.next(), all.next()) {
        (Some(only), None) => only,
        _ => out,
    }
}

/// The datagrams of a bundle, in the order they were added. A broken one ends it.
pub fn datagrams(bundle: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut rest = bundle.get(1..).unwrap_or_default();
    std::iter::from_fn(move || {
        let (len, tail) = rest.split_first_chunk::<2>()?;
        let (datagram, tail) = tail.split_at_checked(u16::from_le_bytes(*len) as usize)?;
        rest = tail;
        (!datagram.is_empty()).then_some(datagram)
    })
    .fuse()
}

impl LanSession {
    /// Host: `data`, which the player `from` sent, for each of the others that `wanted` says
    /// yes to (the player, and how far it is from `from`: `interest`). It leaves with the
    /// bundles of this `receive` (`flush_relays`), in the order it came.
    pub(super) fn relay(&mut self, data: &[u8], from: u32, wanted: impl Fn(&Peer, f64) -> bool) {
        let at = |p: &Peer| voice_net::place_of(&p.pose);
        let sender = self.peers.get(&from).and_then(at);
        self.bundle(data, |id, peer| {
            id != from && wanted(peer, interest::apart(sender, at(peer)))
        });
    }

    /// Host: `data` for the player `to` alone, with its next bundle.
    pub(super) fn pass(&mut self, data: &[u8], to: u32) {
        self.bundle(data, |id, _| id == to);
    }

    fn bundle(&mut self, data: &[u8], wanted: impl Fn(u32, &Peer) -> bool) {
        let bound = session_sync::session_bound(data);
        let (peers, mut out) = self.outgoing();
        for (id, peer) in peers.iter_mut() {
            let Some(to) = peer.addr.filter(|_| wanted(*id, peer)) else {
                continue;
            };
            let framed = [&[0xEA][..], &peer.secret[..], data];
            let parts = if bound { &framed[..] } else { &framed[2..] };
            if peer.bundles && push(&mut peer.outbox, parts) {
                continue;
            }
            if !peer.outbox.is_empty() {
                out.send(wire(&peer.outbox), to);
                peer.outbox.clear();
            }
            // (larger than a bundle: alone, as it always went)
            if !peer.bundles || !push(&mut peer.outbox, parts) {
                out.send(&parts.concat(), to);
            }
        }
    }

    pub(super) fn flush_relays(&mut self) {
        let (peers, mut out) = self.outgoing();
        for peer in peers.values_mut() {
            if let (Some(to), false) = (peer.addr, peer.outbox.is_empty()) {
                out.send(wire(&peer.outbox), to);
                peer.outbox.clear();
            }
        }
    }

    /// The players, and what sends to them while they are borrowed.
    fn outgoing(&mut self) -> (&mut HashMap<u32, Peer>, Outgoing<'_>) {
        let plain = self.keyless();
        let out = Outgoing {
            socket: &self.socket,
            secure: self.secure.get_mut(),
            sent: &self.sent,
            stats: self.stats.get_mut(),
            plain,
        };
        (&mut self.peers, out)
    }

    /// Whether to ask the host for bundles (on unless OMSI_NO_STATE_BATCH; before joining:
    /// the hello asks).
    pub fn set_reads_batches(&mut self, on: bool) {
        self.reads_batches = on;
    }

    /// The other players' states taken in since the session began.
    pub fn states_in(&self) -> u64 {
        self.states_in
    }
}

struct Outgoing<'a> {
    socket: &'a UdpSocket,
    secure: &'a mut secure::Secure,
    sent: &'a Cell<u64>,
    stats: &'a mut traffic_stats::TrafficStats,
    plain: bool,
}

impl Outgoing<'_> {
    fn send(&mut self, data: &[u8], to: SocketAddr) {
        let bytes = session_sync::post(self.socket, self.secure, self.sent, self.plain, data, to);
        if bytes > 0 {
            // (by its kind, without the secret in front)
            let framed = data[0] == 0xEA && data.len() > 17;
            self.stats
                .count_sent(if framed { &data[17..] } else { data }, bytes);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bundle_gives_back_its_datagrams_in_order_and_one_alone_goes_as_it_is() {
        let mut out = Vec::new();
        assert!(push(&mut out, &[b"one"]));
        assert_eq!(wire(&out), b"one");
        assert!(push(&mut out, &[&[0xEA], b"two"]));
        assert_eq!(wire(&out), &out[..]);
        assert_eq!(
            datagrams(&out).collect::<Vec<_>>(),
            [&b"one"[..], &b"\xEAtwo"[..]]
        );
    }

    #[test]
    fn a_bundle_never_outgrows_its_room_and_a_broken_one_ends_early() {
        let mut out = Vec::new();
        assert!(!push(&mut out, &[]));
        assert!(!push(&mut out, &[&[0; ROOM - 2]]));
        assert!(out.is_empty());
        assert!(push(&mut out, &[&[7; ROOM - 3]]));
        assert_eq!(out.len(), ROOM);
        assert!(!push(&mut out, &[b"x"]));
        assert_eq!(out.len(), ROOM);

        let cut = [MAGIC, 1, 0, 9, 5, 0, 1];
        assert_eq!(datagrams(&cut).collect::<Vec<_>>(), [&[9][..]]);
        assert_eq!(datagrams(&[MAGIC, 0, 0, 1, 0, 9]).count(), 0);
        assert_eq!(datagrams(&[]).count(), 0);
    }
}
