//! Reliable, ordered, owner-authored sound events. Only names and paths, never audio.
use std::collections::{BTreeMap, HashMap, VecDeque};

pub const MAGIC: u8 = 0xB9;
const HEAD: usize = 36;
const CHUNK: usize = 1024;
const MAX_SIZE: usize = 64 * 1024;
const WINDOW: u64 = 64;
/// What waits for the game at most: the rest stays unacknowledged and comes again.
const MAX_WAITING: (usize, usize) = (1024, 8 * 1024 * 1024);

#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    /// Zero denotes the owner's player bus; otherwise the host's AI world vehicle ID.
    pub ai: u64,
    /// Vehicle path prevents delayed events being played on a replacement bus.
    pub bus: String,
    pub trigger: String,
    pub file: Option<String>,
    /// Numeric sound curve values at T.L execution, mapped by name across bus variants.
    pub values: Vec<(String, f32)>,
}
#[derive(Debug)]
pub struct Incoming {
    pub owner: u32,
    pub event: Event,
}
#[derive(Clone, Copy)]
pub(crate) struct Address {
    pub from: u32,
    pub to: u32,
}
struct Packet<'a> {
    addr: Address,
    ack: bool,
    epoch: u64,
    seq: u64,
    part: usize,
    count: usize,
    size: usize,
    data: &'a [u8],
}
fn packet(data: &[u8], proto: u8) -> Option<Packet<'_>> {
    if data.len() < HEAD || data[0] != MAGIC || data[1] != proto || data[2] > 1 || data[3] != 0 {
        return None;
    }
    let p = Packet {
        addr: Address {
            from: u32::from_le_bytes(data[4..8].try_into().ok()?),
            to: u32::from_le_bytes(data[8..12].try_into().ok()?),
        },
        ack: data[2] == 1,
        epoch: u64::from_le_bytes(data[12..20].try_into().ok()?),
        seq: u64::from_le_bytes(data[20..28].try_into().ok()?),
        part: u16::from_le_bytes(data[28..30].try_into().ok()?) as usize,
        count: u16::from_le_bytes(data[30..32].try_into().ok()?) as usize,
        size: u32::from_le_bytes(data[32..36].try_into().ok()?) as usize,
        data: &data[HEAD..],
    };
    if p.seq == 0 || p.epoch == 0 || p.addr.from == 0 || p.addr.to == 0 {
        return None;
    }
    if p.ack {
        if data.len() != HEAD || p.part != 0 || p.count != 0 || p.size != 0 {
            return None;
        }
    } else if p.size == 0
        || p.size > MAX_SIZE
        || p.count != p.size.div_ceil(CHUNK)
        || p.part >= p.count
        || p.data.len() != (p.size - p.part * CHUNK).min(CHUNK)
    {
        return None;
    }
    Some(p)
}
/// Is `data` an acknowledgement (a header and nothing else)?
pub(crate) fn is_ack(data: &[u8], proto: u8) -> bool {
    packet(data, proto).is_some_and(|p| p.ack)
}
pub(crate) fn address(data: &[u8], proto: u8) -> Option<Address> {
    Some(packet(data, proto)?.addr)
}
fn header(proto: u8, from: u32, to: u32, epoch: u64, seq: u64, ack: bool) -> Vec<u8> {
    let mut v = vec![MAGIC, proto, ack as u8, 0];
    v.extend(from.to_le_bytes());
    v.extend(to.to_le_bytes());
    v.extend(epoch.to_le_bytes());
    v.extend(seq.to_le_bytes());
    v.resize(HEAD, 0);
    v
}
fn encode(e: &Event) -> Option<Vec<u8>> {
    if e.values.iter().any(|(_, v)| !v.is_finite()) {
        return None;
    }
    let mut v = e.ai.to_le_bytes().to_vec();
    v.push(e.file.is_some() as u8);
    for s in [&e.bus, &e.trigger, e.file.as_deref().unwrap_or("")] {
        let n = u16::try_from(s.len()).ok()?;
        v.extend(n.to_le_bytes());
        v.extend(s.as_bytes());
    }
    v.extend(u16::try_from(e.values.len()).ok()?.to_le_bytes());
    for (name, value) in &e.values {
        v.extend(u16::try_from(name.len()).ok()?.to_le_bytes());
        v.extend(name.as_bytes());
        v.extend(value.to_le_bytes());
    }
    (v.len() <= MAX_SIZE && !e.bus.is_empty() && !e.trigger.is_empty()).then_some(v)
}
fn decode(v: &[u8]) -> Option<Event> {
    let ai = u64::from_le_bytes(v.get(..8)?.try_into().ok()?);
    let has_file = *v.get(8)?;
    if has_file > 1 {
        return None;
    }
    let mut pos = 9;
    let mut read = || {
        let len = u16::from_le_bytes(v.get(pos..pos + 2)?.try_into().ok()?) as usize;
        pos += 2;
        let s = std::str::from_utf8(v.get(pos..pos + len)?).ok()?.to_owned();
        pos += len;
        Some(s)
    };
    let bus = read()?;
    let trigger = read()?;
    let file = read()?;
    let count = u16::from_le_bytes(v.get(pos..pos + 2)?.try_into().ok()?) as usize;
    pos += 2;
    let mut values = Vec::new();
    for _ in 0..count {
        let len = u16::from_le_bytes(v.get(pos..pos + 2)?.try_into().ok()?) as usize;
        pos += 2;
        let name = std::str::from_utf8(v.get(pos..pos + len)?).ok()?.to_owned();
        pos += len;
        let value = f32::from_le_bytes(v.get(pos..pos + 4)?.try_into().ok()?);
        pos += 4;
        if !value.is_finite() {
            return None;
        }
        values.push((name, value));
    }
    if pos != v.len() || bus.is_empty() || trigger.is_empty() || (has_file == 0 && !file.is_empty())
    {
        return None;
    }
    Some(Event {
        ai,
        bus,
        trigger,
        file: (has_file == 1).then_some(file),
        values,
    })
}
struct Tx {
    seq: u64,
    data: Vec<u8>,
    wait: f32,
    /// Times sent: each resend waits twice as long as the last (`RESEND`), so a slow or
    /// throttled link is not answered with ever more of the same packets.
    tries: u32,
}
/// The first resend of an unacknowledged event, and the longest wait between resends. A
/// fixed 0.1 s through a tunnel of a few hundred ms sent every event several times over to
/// every player; past the host's sound rate those were dropped, acknowledgements with them,
/// and every drop made more resends.
const RESEND: (f32, f32) = (0.1, 2.0);
#[derive(Default)]
struct Sender {
    next: u64,
    queue: VecDeque<Tx>,
    full: bool,
    /// The stream's generation, in the low 16 bits of its epoch: a restart is a new stream
    /// the peer's receiver tells from the old one, never old numbers counted again.
    generation: u64,
}
struct Assembly {
    size: usize,
    parts: Vec<Option<Vec<u8>>>,
}
struct Receiver {
    epoch: u64,
    /// The peer's sessions before this one (an epoch's high bits), whose late packets are
    /// not taken for a new stream.
    retired: Vec<u64>,
    next: u64,
    pending: BTreeMap<u64, Assembly>,
}
/// How many of a peer's earlier sessions a receiver remembers (one per reconnect).
const RETIRED_SESSIONS: usize = 16;
/// Whether `new` is a later stream of the peer than `cur`: a later generation of the same
/// session (forward on the 16-bit circle, wrapping), or a session not retired before.
fn newer_stream(cur: u64, new: u64, retired: &[u64]) -> bool {
    if cur >> 16 == new >> 16 {
        let ahead = new.wrapping_sub(cur) & 0xFFFF;
        ahead != 0 && ahead < 0x8000
    } else {
        !retired.contains(&(new >> 16))
    }
}
impl Sender {
    /// Start the stream to the peer again from 1 (#2858). `new` gives it a new epoch, for a
    /// receiver that still follows the old stream; a new receiver (the peer reconnected)
    /// takes the old epoch from 1 as well.
    fn restart(&mut self, new: bool) {
        self.queue.clear();
        self.next = 0;
        self.generation = (self.generation + u64::from(new)) & 0xFFFF;
    }
}
pub(crate) struct Sync {
    epoch: u64,
    tx: HashMap<u32, Sender>,
    rx: HashMap<u32, Receiver>,
    incoming: Waiting,
}
/// Events the game has not taken yet, each with its size as it came, and the sum of these.
#[derive(Default)]
struct Waiting {
    events: Vec<(usize, Incoming)>,
    bytes: usize,
}
impl Waiting {
    fn full(&self) -> bool {
        self.events.len() >= MAX_WAITING.0 || self.bytes >= MAX_WAITING.1
    }
}
impl Default for Sync {
    fn default() -> Self {
        Self {
            epoch: (crate::random_session_id() << 16).max(1 << 16),
            tx: HashMap::new(),
            rx: HashMap::new(),
            incoming: Waiting::default(),
        }
    }
}
impl Sync {
    pub fn publish(&mut self, peers: &[u32], event: Event) {
        let Some(data) = encode(&event) else {
            log::warn!("LAN sound event exceeds protocol limits");
            return;
        };
        for &peer in peers {
            let s = self.tx.entry(peer).or_default();
            // 512 events nobody acknowledged: the peer's receiver no longer follows this
            // stream. A new one (a new epoch) starts from 1, which its receiver takes at once;
            // warned of once until an acknowledgement shows the peer following again (#2858).
            if s.queue.len() >= 512 {
                if !std::mem::replace(&mut s.full, true) {
                    log::warn!(
                        "LAN sound events awaiting acknowledgement from {peer}: queue full, the stream starts again"
                    );
                }
                s.restart(true);
            }
            s.next += 1;
            s.queue.push_back(Tx {
                seq: s.next,
                data: data.clone(),
                wait: 0.0,
                tries: 0,
            });
        }
    }
    pub fn retain_peers(&mut self, peers: &[u32]) {
        self.tx.retain(|id, _| peers.contains(id));
        self.rx.retain(|id, _| peers.contains(id));
        let waiting = &mut self.incoming;
        waiting.events.retain(|(size, s)| {
            let here = peers.contains(&s.owner);
            if !here {
                waiting.bytes -= size;
            }
            here
        });
    }
    pub fn tick(&mut self, proto: u8, me: u32, dt: f32) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        for (&peer, s) in &mut self.tx {
            let mut budget = 128;
            let first = s.queue.front().map(|t| t.seq).unwrap_or(0);
            for t in &mut s.queue {
                if t.seq >= first + WINDOW || budget < t.data.len().div_ceil(CHUNK) {
                    break;
                }
                t.wait -= dt.max(0.0);
                if t.wait > 0.0 {
                    continue;
                }
                t.wait = (RESEND.0 * 2f32.powi(t.tries.min(8) as i32)).min(RESEND.1);
                t.tries += 1;
                budget -= t.data.len().div_ceil(CHUNK);
                for (part, data) in t.data.chunks(CHUNK).enumerate() {
                    let mut v = header(proto, me, peer, self.epoch | s.generation, t.seq, false);
                    v[28..30].copy_from_slice(&(part as u16).to_le_bytes());
                    v[30..32].copy_from_slice(&(t.data.len().div_ceil(CHUNK) as u16).to_le_bytes());
                    v[32..36].copy_from_slice(&(t.data.len() as u32).to_le_bytes());
                    v.extend(data);
                    out.push(v);
                }
            }
        }
        out
    }
    pub fn receive(&mut self, proto: u8, me: u32, data: &[u8]) -> Option<Vec<u8>> {
        let p = packet(data, proto)?;
        if p.addr.to != me || p.addr.from == me {
            return None;
        }
        if p.ack {
            if let Some(s) = self.tx.get_mut(&p.addr.from)
                && p.epoch == self.epoch | s.generation
            {
                s.queue.retain(|t| t.seq != p.seq);
                s.full = false;
            }
            return None;
        }
        let r = self.rx.entry(p.addr.from).or_insert_with(|| Receiver {
            epoch: p.epoch,
            retired: Vec::new(),
            next: 1,
            pending: BTreeMap::new(),
        });
        // Another epoch is the peer's stream started again (#2858), taken at the stream's
        // start only. Within one session (the high bits) the generation (the low 16) only
        // moves forward: one less than half the 16-bit circle ahead of ours, so it wraps
        // from 0xFFFF to 0 and a delayed packet of an earlier generation is dropped. Another
        // session is the peer's game reconnected, never one retired before: its receiver for
        // our stream is new as well, so ours starts again too. (An older peer keeps one epoch
        // for its whole session, so it never gets here.)
        if r.epoch != p.epoch {
            if p.seq >= WINDOW || !newer_stream(r.epoch, p.epoch, &r.retired) {
                return None;
            }
            let old = std::mem::replace(&mut r.epoch, p.epoch);
            r.next = 1;
            r.pending.clear();
            if old >> 16 != p.epoch >> 16 {
                r.retired.push(old >> 16);
                if r.retired.len() > RETIRED_SESSIONS {
                    r.retired.remove(0);
                }
                if let Some(s) = self.tx.get_mut(&p.addr.from) {
                    s.restart(false);
                }
            }
        }
        if p.seq >= r.next + WINDOW {
            return None;
        }
        if p.seq >= r.next {
            if self.incoming.full() {
                return None;
            }
            let a = r.pending.entry(p.seq).or_insert_with(|| Assembly {
                size: p.size,
                parts: vec![None; p.count],
            });
            if a.size != p.size {
                return None;
            }
            a.parts[p.part].get_or_insert_with(|| p.data.to_vec());
            if a.parts.iter().any(Option::is_none) {
                return None;
            }
            let bytes: Vec<u8> = a
                .parts
                .iter()
                .flat_map(|v| v.as_ref().unwrap().iter().copied())
                .collect();
            decode(&bytes)?;
            drain_ready(p.addr.from, r, &mut self.incoming);
        }
        Some(header(proto, me, p.addr.from, p.epoch, p.seq, true))
    }
    pub fn take_incoming(&mut self) -> Vec<Incoming> {
        for (&owner, r) in &mut self.rx {
            drain_ready(owner, r, &mut self.incoming);
        }
        let taken = std::mem::take(&mut self.incoming);
        taken.events.into_iter().map(|(_, s)| s).collect()
    }
}

fn drain_ready(owner: u32, r: &mut Receiver, out: &mut Waiting) {
    while !out.full() {
        let Some(a) = r.pending.get(&r.next) else {
            break;
        };
        if a.parts.iter().any(Option::is_none) {
            break;
        }
        let bytes: Vec<u8> = a
            .parts
            .iter()
            .flat_map(|v| v.as_ref().unwrap().iter().copied())
            .collect();
        let Some(event) = decode(&bytes) else {
            break;
        };
        out.bytes += bytes.len();
        out.events.push((bytes.len(), Incoming { owner, event }));
        r.pending.remove(&r.next);
        r.next += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn event(n: &str, file: Option<&str>) -> Event {
        Event {
            ai: 0,
            bus: "Vehicles/test.bus".into(),
            trigger: n.into(),
            file: file.map(str::to_owned),
            values: vec![("doorSpeed".into(), 0.42)],
        }
    }
    #[test]
    fn lost_reordered_fragments_and_acks_deliver_once_in_order() {
        let mut a = Sync::default();
        let mut b = Sync::default();
        let long = "ä/".repeat(1000);
        a.publish(&[2], event("door", None));
        a.publish(&[2], event("announce", Some(&long)));
        let packets = a.tick(11, 1, 0.0);
        // Lose first event and a fragment, reorder the remaining fragments.
        for v in packets.iter().skip(2).rev() {
            b.receive(11, 2, v);
        }
        assert!(b.take_incoming().is_empty());
        for v in a.tick(11, 1, 0.11).iter().rev() {
            b.receive(11, 2, v);
        }
        let received = b.take_incoming();
        assert_eq!(
            received.iter().map(|i| i.event.clone()).collect::<Vec<_>>(),
            vec![event("door", None), event("announce", Some(&long))]
        );
        // Lost ACK: retry is acknowledged again without replaying anything.
        for v in a.tick(11, 1, 0.21) {
            let ack = b.receive(11, 2, &v).unwrap();
            a.receive(11, 1, &ack);
        }
        assert!(b.take_incoming().is_empty());
        assert!(a.tick(11, 1, 1.0).is_empty());
    }
    #[test]
    fn an_unacknowledged_event_is_sent_again_ever_less_often() {
        let mut a = Sync::default();
        a.publish(&[2], event("door", None));
        assert_eq!(a.tick(11, 1, 0.0).len(), 1);
        // 0.1 s, then 0.2, 0.4 ... up to 2 s between sends: over 10 s a handful, not a hundred
        let mut sent = 1;
        for _ in 0..1000 {
            sent += a.tick(11, 1, 0.01).len();
        }
        assert!((5..=12).contains(&sent), "{sent} sends in 10 s");
    }
    #[test]
    fn an_acknowledgement_is_told_from_an_event() {
        let (mut a, mut b) = (Sync::default(), Sync::default());
        a.publish(&[2], event("door", None));
        let data = a.tick(11, 1, 0.0).remove(0);
        let ack = b.receive(11, 2, &data).unwrap();
        assert!(is_ack(&ack, 11) && !is_ack(&data, 11) && !is_ack(&ack, 10));
    }
    #[test]
    fn validates_bounds_protocol_and_recipient() {
        let mut a = Sync::default();
        let mut b = Sync::default();
        a.publish(&[2], event("horn", None));
        let packet = a.tick(11, 1, 0.0).remove(0);
        assert!(b.receive(10, 2, &packet).is_none());
        assert!(b.receive(11, 3, &packet).is_none());
        for n in 0..packet.len() {
            assert!(b.receive(11, 2, &packet[..n]).is_none());
        }
        assert!(b.take_incoming().is_empty());
        assert!(b.receive(11, 2, &packet).is_some());
        assert_eq!(b.take_incoming().len(), 1);
    }
    /// Deliver every packet `a` sends now to `b`, and `b`'s acknowledgements back.
    fn exchange(a: &mut Sync, b: &mut Sync, dt: f32) {
        for v in a.tick(11, 1, dt) {
            if let Some(ack) = b.receive(11, 2, &v) {
                a.receive(11, 1, &ack);
            }
        }
    }
    #[test]
    fn a_stream_moves_only_forward_within_a_session() {
        let s = 7 << 16;
        assert!(newer_stream(s | 3, s | 4, &[]));
        assert!(
            !newer_stream(s | 4, s | 3, &[]),
            "a delayed earlier generation"
        );
        assert!(!newer_stream(s | 4, s | 4, &[]));
        assert!(newer_stream(s | 0xFFFF, s, &[]), "wraps to 0");
        assert!(!newer_stream(s, s | 0xFFFF, &[]));
        assert!(newer_stream(s | 9, 8 << 16, &[]), "the peer reconnected");
        assert!(!newer_stream(s | 9, 8 << 16 | 2, &[8]), "a retired session");
    }
    #[test]
    fn an_overflowed_stream_starts_anew_and_its_events_are_played() {
        let (mut a, mut b) = (Sync::default(), Sync::default());
        for n in 0..100 {
            a.publish(&[2], event(&format!("e{n}"), None));
            exchange(&mut a, &mut b, 1.0);
        }
        assert_eq!(b.take_incoming().len(), 100);
        // Nothing gets through for a while: 600 events overflow the queue (#2858).
        for n in 0..600 {
            a.publish(&[2], event(&format!("late{n}"), None));
        }
        assert!(a.tx[&2].full, "warned of");
        for _ in 0..20 {
            exchange(&mut a, &mut b, 3.0);
        }
        let played = b.take_incoming();
        assert_eq!(played.len(), 600 - 512);
        assert_eq!(played[0].event.trigger, "late512");
        assert!(!a.tx[&2].full, "acknowledged again");
        // b's own stream to a is not started again by a's new generation.
        b.publish(&[1], event("b", None));
        for v in b.tick(11, 2, 0.0) {
            a.receive(11, 1, &v);
        }
        assert_eq!(a.take_incoming().len(), 1);
    }
    /// A peer whose game reconnected starts a new session: its stream is taken from
    /// 1 at once, a late packet of the retired session arriving after it is dropped,
    /// and our own stream to that peer starts again too (#2858).
    #[test]
    fn a_reconnecting_peers_stream_is_taken_from_its_start_and_its_late_packets_dropped() {
        let (mut a, mut b) = (Sync::default(), Sync::default());
        a.publish(&[2], event("before", None));
        exchange(&mut a, &mut b, 1.0);
        assert_eq!(b.take_incoming().len(), 1);
        // our stream to the peer, so its restart at the reconnect can be seen
        b.publish(&[1], event("reply", None));
        assert_eq!(b.tick(11, 2, 0.0).len(), 1);
        assert_eq!(b.tx[&1].next, 1);
        // a packet of the old session, held back past the reconnect (reordered)
        a.publish(&[2], event("stale", None));
        let stale = a.tick(11, 1, 0.0).remove(0);

        let mut back = Sync::default();
        back.publish(&[2], event("back", None));
        let packets = back.tick(11, 1, 0.0);
        assert_eq!(packets.len(), 1);
        let ack = b
            .receive(11, 2, &packets[0])
            .expect("the new session is taken");
        assert!(
            b.receive(11, 2, &stale).is_none(),
            "a retired session's late packet is dropped, not even acknowledged"
        );
        let played: Vec<String> = b
            .take_incoming()
            .iter()
            .map(|i| i.event.trigger.clone())
            .collect();
        assert_eq!(played, ["back"]);
        assert_eq!(b.tx[&1].next, 0, "our stream to the peer starts again");
        assert!(b.tx[&1].queue.is_empty());

        back.receive(11, 1, &ack);
        assert!(back.tx[&2].queue.is_empty(), "acknowledged");
        back.publish(&[2], event("again", None));
        exchange(&mut back, &mut b, 1.0);
        let played: Vec<String> = b
            .take_incoming()
            .iter()
            .map(|i| i.event.trigger.clone())
            .collect();
        assert_eq!(played, ["again"]);
    }
    /// A peer running the older build keeps one epoch for its session (no generation
    /// in its low bits, its numbers counted from 1): its stream is taken as it comes
    /// and its acknowledgements still clear our queue.
    #[test]
    fn a_legacy_peers_stream_is_taken_as_it_comes() {
        let (mut a, mut b) = (Sync::default(), Sync::default());
        a.epoch = 0x4d2a_9f31;
        a.publish(&[2], event("door", None));
        let packet = a.tick(11, 1, 0.0).remove(0);
        let ack = b
            .receive(11, 2, &packet)
            .expect("the legacy stream is taken");
        assert_eq!(b.take_incoming().len(), 1);
        a.receive(11, 1, &ack);
        assert!(a.tx[&2].queue.is_empty(), "acknowledged");
        a.publish(&[2], event("horn", None));
        exchange(&mut a, &mut b, 1.0);
        assert_eq!(b.take_incoming().len(), 1);
    }

    #[test]
    fn events_waiting_for_the_game_are_limited_in_bytes_and_the_rest_comes_later() {
        let mut a = Sync::default();
        let mut b = Sync::default();
        let long = "x".repeat(60_000);
        let mut told = 0;
        let round = |a: &mut Sync, b: &mut Sync| {
            for v in a.tick(11, 1, 2.0) {
                if let Some(ack) = b.receive(11, 2, &v) {
                    a.receive(11, 1, &ack);
                }
            }
        };
        for _ in 0..300 {
            a.publish(&[2], event("announce", Some(&long)));
            told += 1;
            round(&mut a, &mut b);
        }
        assert!(b.incoming.bytes < MAX_WAITING.1 + MAX_SIZE);
        let mut heard = b.take_incoming().len();
        assert!(heard < 150, "{heard}");
        for _ in 0..200 {
            round(&mut a, &mut b);
            heard += b.take_incoming().len();
        }
        assert_eq!(heard, told);
        a.publish(&[2], event("door", None));
        round(&mut a, &mut b);
        b.retain_peers(&[]);
        assert_eq!((b.incoming.events.len(), b.incoming.bytes), (0, 0));
    }
}
