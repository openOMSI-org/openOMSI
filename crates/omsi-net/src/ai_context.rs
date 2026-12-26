//! The host's AI script context: complete timetable pages and current system values.
//! Pages repeat in rotation; loss and reordering never expose a partial timetable.
//!
//! Only the static trip (line, terminus, stops) is paged and hashed. Values that move while
//! the bus runs (`active`, the stop index, the delay, the system values) ride in every
//! page's header, so they never make the client start a long timetable over (#3957). While
//! a new version of the trip is still coming in, the client keeps the last complete one.
use std::collections::HashMap;

/// The current AI-context wire format: 25 system values, a 136-byte header.
///
/// `LEGACY_MAGIC` identified the 124-byte header (22 system values). The two formats cannot be
/// mixed: a packet of one generation would make the other read floating-point bytes as lengths,
/// and a peer of the other generation would lose the whole context. So the change goes with LAN
/// `PROTOCOL` 19: a host turns away a game of 18 at its hello, with a message saying both
/// players need the same version. The magic is the second gate: an old packet that still
/// arrives is dropped at the network boundary, before any header or trip is decoded.
pub const MAGIC: u8 = 0xC7;
pub const LEGACY_MAGIC: u8 = 0xB7;
const CHUNK: usize = 1000;
pub const HEADER: usize = 136;
#[cfg(test)]
const LEGACY_HEADER: usize = 124;
const MAX_BYTES: usize = 256 * 1024;

/// Whether a datagram belongs to this AI-context format and has a whole header. Shared by the
/// session's receive queue and [`Receiver`], so both the game and a dedicated server drop
/// legacy or truncated packets before decoding them.
pub fn is_ours(data: &[u8]) -> bool {
    data.first() == Some(&MAGIC) && data.len() >= HEADER
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Context {
    pub active: f32,
    pub line: String,
    pub terminus: i32,
    pub stops: Vec<(i64, String, f32, f32)>,
    pub index: i32,
    pub delay: f32,
    /// `omsi_script::SysVar::ALL` order.
    pub system: [f32; 25],
}

fn string(out: &mut Vec<u8>, s: &str) -> Option<()> {
    out.extend_from_slice(&u16::try_from(s.len()).ok()?.to_le_bytes());
    out.extend_from_slice(s.as_bytes());
    Some(())
}

impl Context {
    fn layout(&self) -> Option<Vec<u8>> {
        if self.stops.len() > 4096 {
            return None;
        }
        let mut out = Vec::new();
        out.extend_from_slice(&self.terminus.to_le_bytes());
        string(&mut out, &self.line)?;
        out.extend_from_slice(&(self.stops.len() as u16).to_le_bytes());
        for (id, name, arrival, departure) in &self.stops {
            if !arrival.is_finite() || !departure.is_finite() {
                return None;
            }
            out.extend_from_slice(&id.to_le_bytes());
            out.extend_from_slice(&arrival.to_le_bytes());
            out.extend_from_slice(&departure.to_le_bytes());
            string(&mut out, name)?;
            if out.len() > MAX_BYTES {
                return None;
            }
        }
        Some(out)
    }

    /// The hash of the paged trip and how many pages it takes; a sender sends all of them
    /// quickly whenever the hash changes.
    pub fn pages(&self) -> Option<(u64, usize)> {
        Some(self.trip()?.pages())
    }

    /// The static trip, laid out and hashed once (`Trip`): a host keeps it while the car's
    /// trip stays the same and sends only the moving values with it (#4019).
    pub fn trip(&self) -> Option<Trip> {
        let layout = self.layout()?;
        Some(Trip {
            hash: hash(&layout),
            layout,
        })
    }

    /// The values that move while the bus runs, sent in every page's header.
    pub fn live(&self) -> Live {
        Live {
            active: self.active,
            index: self.index,
            delay: self.delay,
            system: self.system,
        }
    }

    pub fn packet(&self, protocol: u8, id: u32, seq: u32, page: usize) -> Option<Vec<u8>> {
        self.trip()?.packet(&self.live(), protocol, id, seq, page)
    }
}

/// A trip's paged part (line, terminus, stops), laid out and hashed (`Context::trip`).
#[derive(Clone, Debug, PartialEq)]
pub struct Trip {
    layout: Vec<u8>,
    hash: u64,
}

/// The moving part of a context (`Context::live`).
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Live {
    pub active: f32,
    pub index: i32,
    pub delay: f32,
    pub system: [f32; 25],
}

impl Trip {
    /// Its hash and how many pages it takes (`Context::pages`).
    pub fn pages(&self) -> (u64, usize) {
        (self.hash, self.layout.len().div_ceil(CHUNK))
    }

    /// Page `page` of the trip with `live`'s values in its header.
    pub fn packet(
        &self,
        live: &Live,
        protocol: u8,
        id: u32,
        seq: u32,
        page: usize,
    ) -> Option<Vec<u8>> {
        if id > crate::world::MAX_ID
            || !live.active.is_finite()
            || !live.delay.is_finite()
            || live.system.iter().any(|x| !x.is_finite())
        {
            return None;
        }
        let layout = &self.layout;
        let count = layout.len().div_ceil(CHUNK);
        let part = page % count;
        let mut out = vec![MAGIC, protocol];
        out.extend_from_slice(&id.to_le_bytes());
        out.extend_from_slice(&seq.to_le_bytes());
        out.extend_from_slice(&self.hash.to_le_bytes());
        out.extend_from_slice(&(layout.len() as u32).to_le_bytes());
        out.extend_from_slice(&(part as u16).to_le_bytes());
        out.extend_from_slice(&live.active.to_le_bytes());
        out.extend_from_slice(&live.index.to_le_bytes());
        out.extend_from_slice(&live.delay.to_le_bytes());
        for v in live.system {
            out.extend_from_slice(&v.to_le_bytes());
        }
        debug_assert_eq!(out.len(), HEADER);
        out.extend_from_slice(&layout[part * CHUNK..((part + 1) * CHUNK).min(layout.len())]);
        Some(out)
    }
}

fn hash(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ *b as u64).wrapping_mul(0x100_0000_01b3)
    })
}

struct Read<'a>(&'a [u8]);
impl<'a> Read<'a> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let out = self.0.get(..N)?.try_into().ok()?;
        self.0 = &self.0[N..];
        Some(out)
    }
    fn u16(&mut self) -> Option<u16> {
        Some(u16::from_le_bytes(self.take()?))
    }
    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take()?))
    }
    fn f32(&mut self) -> Option<f32> {
        let v = f32::from_le_bytes(self.take()?);
        v.is_finite().then_some(v)
    }
    fn string(&mut self) -> Option<String> {
        let n = self.u16()? as usize;
        let s = std::str::from_utf8(self.0.get(..n)?).ok()?.to_owned();
        self.0 = &self.0[n..];
        Some(s)
    }
}

#[derive(Default)]
pub struct Receiver {
    entries: HashMap<u32, Assembly>,
}
struct Assembly {
    hash: u64,
    seq: u32,
    bytes: Vec<u8>,
    parts: Vec<bool>,
    dynamic: Context,
    layout: Option<Context>,
    /// The last complete trip of an older version, shown until this one is whole.
    previous: Option<Context>,
}

fn newer(seq: u32, old: u32) -> bool {
    seq != old && seq.wrapping_sub(old) < 0x8000_0000
}

impl Receiver {
    pub fn retain(&mut self, ids: &[u32]) {
        self.entries.retain(|id, _| ids.contains(id));
    }

    pub fn receive(&mut self, packet: &[u8], protocol: u8) -> Option<(u32, Context)> {
        if !is_ours(packet) || packet.get(1) != Some(&protocol) {
            return None;
        }
        let mut r = Read(&packet[2..]);
        let id = r.u32()?;
        if id > crate::world::MAX_ID {
            return None;
        }
        let seq = r.u32()?;
        let version = u64::from_le_bytes(r.take()?);
        let len = r.u32()? as usize;
        let part = r.u16()? as usize;
        if len == 0 || len > MAX_BYTES || part >= len.div_ceil(CHUNK) {
            return None;
        }
        // Exact size before any of the variable data is interpreted: a short page, a padded
        // packet or a 124-byte header spoofing the new magic never reaches the f32 readers.
        let page = CHUNK.min(len - part * CHUNK);
        if packet.len() != HEADER + page {
            return None;
        }
        let active = r.f32()?;
        let index = i32::from_le_bytes(r.take()?);
        let delay = r.f32()?;
        let mut system = [0.0; 25];
        for v in &mut system {
            *v = r.f32()?;
        }
        let replace = match self.entries.get(&id) {
            Some(a) if a.hash != version => {
                if !newer(seq, a.seq) {
                    return None;
                }
                true
            }
            None => true,
            _ => false,
        };
        if replace {
            let reserved: usize = self.entries.values().map(|a| a.bytes.len()).sum();
            let old = self.entries.get(&id).map_or(0, |a| a.bytes.len());
            if reserved - old + len > 16 * 1024 * 1024
                || (self.entries.len() >= 1024 && !self.entries.contains_key(&id))
            {
                return None;
            }
            // Only once the new version is accepted, or a rejected one loses the old trip.
            let previous = self
                .entries
                .get_mut(&id)
                .and_then(|a| a.layout.take().or_else(|| a.previous.take()));
            self.entries.insert(
                id,
                Assembly {
                    hash: version,
                    seq,
                    bytes: vec![0; len],
                    parts: vec![false; len.div_ceil(CHUNK)],
                    dynamic: Context {
                        active,
                        index,
                        delay,
                        system,
                        ..Default::default()
                    },
                    layout: None,
                    previous,
                },
            );
        }
        let a = self.entries.get_mut(&id)?;
        if a.bytes.len() != len {
            return None;
        }
        if newer(seq, a.seq) {
            a.seq = seq;
            a.dynamic.active = active;
            a.dynamic.index = index;
            a.dynamic.delay = delay;
            a.dynamic.system = system;
        }
        if a.layout.is_none() {
            a.bytes[part * CHUNK..part * CHUNK + r.0.len()].copy_from_slice(r.0);
            a.parts[part] = true;
            if !a.parts.iter().all(|p| *p) {
                return a.previous.as_ref().map(|c| (id, a.dynamic.with(c)));
            }
            if hash(&a.bytes) != a.hash {
                a.parts.fill(false);
                return a.previous.as_ref().map(|c| (id, a.dynamic.with(c)));
            }
            let mut r = Read(&a.bytes);
            let terminus = i32::from_le_bytes(r.take()?);
            let line = r.string()?;
            let count = r.u16()?;
            if count > 4096 {
                return None;
            }
            let mut stops = Vec::new();
            for _ in 0..count {
                let id = i64::from_le_bytes(r.take()?);
                let arrival = r.f32()?;
                let departure = r.f32()?;
                stops.push((id, r.string()?, arrival, departure));
            }
            if !r.0.is_empty() {
                return None;
            }
            a.previous = None;
            a.layout = Some(Context {
                terminus,
                line,
                stops,
                ..Default::default()
            });
        }
        Some((id, a.dynamic.with(a.layout.as_ref()?)))
    }
}

impl Context {
    fn with(&self, layout: &Context) -> Context {
        Context {
            active: self.active,
            index: self.index,
            delay: self.delay,
            system: self.system,
            ..layout.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_kept_trip_sends_the_same_pages_as_the_whole_context() {
        // (#4019: a host lays the trip out once and sends the moving values with it)
        let mut c = super::Context {
            active: 1.0,
            line: "N30".into(),
            terminus: 2,
            stops: (0..300)
                .map(|i| {
                    (
                        i,
                        format!("Stop number {i}"),
                        i as f32 * 60.0,
                        i as f32 * 60.0 + 20.0,
                    )
                })
                .collect(),
            index: 3,
            delay: -12.5,
            ..Default::default()
        };
        let trip = c.trip().unwrap();
        assert_eq!(Some(trip.pages()), c.pages());
        assert!(trip.pages().1 > 1, "a trip of several pages");
        for page in 0..trip.pages().1 {
            assert_eq!(
                trip.packet(&c.live(), 19, 7, 42, page),
                c.packet(19, 7, 42, page)
            );
        }
        // the bus moves on: the kept trip goes out with the new values, its hash unchanged
        c.index = 4;
        c.delay = 30.0;
        assert_eq!(trip.packet(&c.live(), 19, 7, 43, 0), c.packet(19, 7, 43, 0));
        assert_eq!(c.trip().unwrap().pages(), trip.pages());
    }

    use super::*;
    fn context() -> Context {
        Context {
            active: 1.0,
            line: "042".into(),
            terminus: 3,
            stops: (0..100)
                .map(|i| {
                    (
                        i,
                        format!("árvíztűrő megálló {i}"),
                        i as f32 * 60.0,
                        i as f32 * 60.0 + 10.0,
                    )
                })
                .collect(),
            index: 5,
            delay: -12.5,
            system: [42.0; 25],
        }
    }
    /// The 124-byte header this code had before the 25th system variable: same fields, only
    /// 22 floats, and the old magic.
    fn legacy_packet(c: &Context, protocol: u8, id: u32, seq: u32, page: usize) -> Vec<u8> {
        let layout = c.layout().unwrap();
        let part = page % layout.len().div_ceil(CHUNK);
        let mut out = vec![LEGACY_MAGIC, protocol];
        out.extend_from_slice(&id.to_le_bytes());
        out.extend_from_slice(&seq.to_le_bytes());
        out.extend_from_slice(&hash(&layout).to_le_bytes());
        out.extend_from_slice(&(layout.len() as u32).to_le_bytes());
        out.extend_from_slice(&(part as u16).to_le_bytes());
        out.extend_from_slice(&c.active.to_le_bytes());
        out.extend_from_slice(&c.index.to_le_bytes());
        out.extend_from_slice(&c.delay.to_le_bytes());
        for v in c.system.iter().take(22) {
            out.extend_from_slice(&v.to_le_bytes());
        }
        debug_assert_eq!(out.len(), LEGACY_HEADER);
        out.extend_from_slice(&layout[part * CHUNK..((part + 1) * CHUNK).min(layout.len())]);
        out
    }

    #[test]
    fn legacy_124_byte_header_packets_are_rejected_before_decoding() {
        let legacy = legacy_packet(&context(), 9, 7, 1, 0);
        assert_eq!(legacy[0], LEGACY_MAGIC);
        assert!(!is_ours(&legacy));
        let mut rx = Receiver::default();
        assert!(rx.receive(&legacy, 9).is_none());
        assert!(rx.entries.is_empty());

        // Spoofing the magic must not make the old header readable as 25 floats.
        let mut spoofed = legacy;
        spoofed[0] = MAGIC;
        assert!(rx.receive(&spoofed, 9).is_none());
        assert!(rx.entries.is_empty());
    }

    #[test]
    fn truncated_and_padded_packets_are_rejected_before_decoding() {
        let p = context().packet(9, 7, 1, 0).unwrap();
        for n in [0, 1, 2, HEADER - 1] {
            assert!(!is_ours(&p[..n]));
        }
        let mut rx = Receiver::default();
        for n in [0, 1, 2, HEADER - 1, HEADER, p.len() - 1] {
            assert!(rx.receive(&p[..n], 9).is_none(), "length {n}");
        }
        assert!(rx.entries.is_empty());
    }

    #[test]
    fn current_136_byte_packets_round_trip_and_check_magic_and_protocol() {
        let c = context();
        let p = c.packet(9, 7, 1, 0).unwrap();
        assert_eq!(p.len(), HEADER + CHUNK.min(c.layout().unwrap().len()));
        assert!(is_ours(&p));
        let (_, count) = c.pages().unwrap();
        let mut rx = Receiver::default();
        let mut got = None;
        for part in 0..count {
            got = rx.receive(&c.packet(9, 7, 100 + part as u32, part).unwrap(), 9);
        }
        assert_eq!(got.unwrap().1, c);

        let mut wrong_magic = p.clone();
        wrong_magic[0] = LEGACY_MAGIC;
        assert!(rx.receive(&wrong_magic, 9).is_none());
        let mut wrong_protocol = p;
        wrong_protocol[1] = 8;
        assert!(rx.receive(&wrong_protocol, 9).is_none());
    }

    #[test]
    fn lost_reordered_pages_restore_a_complete_trip_and_latest_runtime() {
        let mut c = context();
        let count = c.layout().unwrap().len().div_ceil(CHUNK);
        let mut rx = Receiver::default();
        for p in (1..count).rev() {
            assert!(
                rx.receive(&c.packet(9, 7, p as u32, p).unwrap(), 9)
                    .is_none()
            );
        }
        c.index = 9;
        c.delay = 5.0;
        c.system[0] = 0.025;
        let (id, got) = rx.receive(&c.packet(9, 7, 100, 0).unwrap(), 9).unwrap();
        assert_eq!((id, got), (7, c.clone()));
        assert_eq!(rx.receive(&c.packet(9, 7, 1, 1).unwrap(), 9).unwrap().1, c);
    }
    #[test]
    fn changed_trips_reject_old_generations_and_inactive_context_clears_schedule() {
        let old = context();
        let mut rx = Receiver::default();
        for p in 0..10 {
            rx.receive(&old.packet(9, 7, p as u32, p).unwrap(), 9);
        }
        let cleared = Context::default();
        assert_eq!(
            rx.receive(&cleared.packet(9, 7, 100, 0).unwrap(), 9)
                .unwrap()
                .1,
            cleared
        );
        assert!(rx.receive(&old.packet(9, 7, 5, 0).unwrap(), 9).is_none());
        rx.retain(&[]);
        assert!(rx.entries.is_empty());
    }
    #[test]
    fn moving_values_never_restart_a_long_trip() {
        // #3957: schedule_active and the stop index change while the pages trickle in.
        let mut c = context();
        let (_, count) = c.pages().unwrap();
        assert!(count > 3);
        let mut rx = Receiver::default();
        let mut got = None;
        for p in 0..count {
            c.active = if p % 2 == 0 { 1.0 } else { 0.0 };
            c.index = p as i32;
            got = rx.receive(&c.packet(9, 7, p as u32, p).unwrap(), 9);
        }
        assert_eq!(got.unwrap().1, c);
    }
    #[test]
    fn a_changed_trip_keeps_the_last_whole_one_until_it_is_complete() {
        let old = context();
        let mut rx = Receiver::default();
        let (_, count) = old.pages().unwrap();
        for p in 0..count {
            rx.receive(&old.packet(9, 7, p as u32, p).unwrap(), 9);
        }
        let mut new = context();
        new.stops[3].2 += 30.0;
        new.index = 6;
        let (_, got) = rx.receive(&new.packet(9, 7, 50, 1).unwrap(), 9).unwrap();
        assert_eq!(got.stops, old.stops);
        assert_eq!(got.index, 6);
        let mut last = None;
        for p in 0..count {
            last = rx.receive(&new.packet(9, 7, 60 + p as u32, p).unwrap(), 9);
        }
        assert_eq!(last.unwrap().1, new);
    }
    #[test]
    fn a_rejected_replacement_keeps_the_last_whole_trip() {
        let old = context();
        let mut rx = Receiver::default();
        let (_, count) = old.pages().unwrap();
        for p in 0..count {
            rx.receive(&old.packet(9, 7, p as u32, p).unwrap(), 9);
        }
        let used = rx.entries[&7].bytes.len();
        rx.entries.insert(
            8,
            Assembly {
                hash: 0,
                seq: 0,
                bytes: vec![0; 16 * 1024 * 1024 - used],
                parts: Vec::new(),
                dynamic: Context::default(),
                layout: None,
                previous: None,
            },
        );
        let mut bigger = context();
        bigger.stops.push((100, "one more stop".into(), 0.0, 0.0));
        assert!(
            rx.receive(&bigger.packet(9, 7, 50, 0).unwrap(), 9)
                .is_none()
        );
        assert_eq!(rx.entries[&7].layout.as_ref().unwrap().stops, old.stops);
        let got = rx.receive(&old.packet(9, 7, 51, 0).unwrap(), 9).unwrap().1;
        assert_eq!(got.stops, old.stops);
    }
    #[test]
    fn invalid_protocol_lengths_and_nonfinite_values_are_rejected() {
        let mut c = context();
        let p = c.packet(9, 7, 1, 0).unwrap();
        assert!(p.len() <= crate::MAX_DATAGRAM);
        assert!(Receiver::default().receive(&p, 8).is_none());
        assert!(Receiver::default().receive(&p[..p.len() - 1], 9).is_none());
        c.system[1] = f32::NAN;
        assert!(c.packet(9, 7, 1, 0).is_none());
    }
}
