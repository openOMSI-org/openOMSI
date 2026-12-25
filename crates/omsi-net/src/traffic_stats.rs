//! What a session sends and receives, counted by kind of message: the measure to take
//! before the relay is changed (who gets what, how often). A text message counts under its
//! first word (`INFO`, `CLAIM` ...), a binary one under its magic byte (`state`, `world` ...).
//! Counting is a lookup in a small map per datagram; `OMSI_NET_STATS=<s>` has the host (the
//! game's or the dedicated server's) log the counts every that many seconds.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// The kind of a datagram: its text message's first word or its magic byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Kind {
    word: [u8; 12],
    len: u8,
}

impl Kind {
    /// The kind of `data` (unframed: without the session's secret in front).
    pub fn of(data: &[u8]) -> Kind {
        let mut word = [0u8; 12];
        let text = data
            .iter()
            .take_while(|b| **b != b'|')
            .take(word.len() + 1)
            .count();
        let is_word = text > 0
            && text <= word.len()
            && data[..text]
                .iter()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || *b == b'_');
        if is_word {
            word[..text].copy_from_slice(&data[..text]);
            return Kind {
                word,
                len: text as u8,
            };
        }
        word[0] = data.first().copied().unwrap_or(0);
        Kind { word, len: 0 }
    }

    /// What the logs call it.
    pub fn name(&self) -> String {
        if self.len > 0 {
            return String::from_utf8_lossy(&self.word[..self.len as usize]).into_owned();
        }
        let b = self.word[0];
        let named = match b {
            crate::wire::STATE_MAGIC => "state",
            crate::world::WORLD_MAGIC => "world",
            crate::vars::VARS_MAGIC => "vars",
            crate::vars::CAR_VARS_MAGIC => "car-vars",
            crate::var_schema::MAGIC => "var-schema",
            crate::sounds::MAGIC => "sounds",
            crate::scripttex::MAGIC => "script-tex",
            crate::freetex::MAGIC => "free-tex",
            crate::voice_net::MAGIC => "voice",
            crate::traffic_table::wire::MAGIC => "traffic",
            crate::traffic_table::wire::ACK_MAGIC => "traffic-ack",
            crate::ai_context::MAGIC => "ai-context",
            crate::interest::BATCH_MAGIC => "state-batch",
            0xEB => "string-ack",
            _ => return format!("0x{b:02x}"),
        };
        named.to_string()
    }
}

/// Datagrams and bytes of one kind.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Count {
    pub packets: u64,
    pub bytes: u64,
}

/// The counts since the last `take`.
#[derive(Clone, Debug)]
pub struct TrafficStats {
    pub sent: BTreeMap<Kind, Count>,
    pub received: BTreeMap<Kind, Count>,
    pub since: Instant,
}

impl Default for TrafficStats {
    fn default() -> Self {
        TrafficStats {
            sent: BTreeMap::new(),
            received: BTreeMap::new(),
            since: Instant::now(),
        }
    }
}

/// Kinds counted apart; the words are the sender's, whoever that is.
const MOST_KINDS: usize = 64;

fn add(map: &mut BTreeMap<Kind, Count>, data: &[u8], bytes: usize) {
    let mut kind = Kind::of(data);
    if map.len() >= MOST_KINDS && !map.contains_key(&kind) {
        kind = Kind::of(b"OTHER");
    }
    let c = map.entry(kind).or_default();
    c.packets += 1;
    c.bytes += bytes as u64;
}

impl TrafficStats {
    /// A datagram sent: `data` unframed, `bytes` as it went on the wire.
    pub fn count_sent(&mut self, data: &[u8], bytes: usize) {
        add(&mut self.sent, data, bytes);
    }

    /// A datagram received.
    pub fn count_received(&mut self, data: &[u8], bytes: usize) {
        add(&mut self.received, data, bytes);
    }

    /// The counts so far, starting over.
    pub fn take(&mut self) -> TrafficStats {
        std::mem::take(self)
    }

    /// One way's total.
    pub fn total(map: &BTreeMap<Kind, Count>) -> Count {
        map.values().fold(Count::default(), |a, c| Count {
            packets: a.packets + c.packets,
            bytes: a.bytes + c.bytes,
        })
    }

    /// One log line: each way's rate and its `top` kinds by bytes, per second over
    /// `elapsed`.
    pub fn summary(&self, elapsed: Duration, top: usize) -> String {
        let secs = elapsed.as_secs_f64().max(0.001);
        let way = |map: &BTreeMap<Kind, Count>| {
            let t = Self::total(map);
            let mut kinds: Vec<(&Kind, &Count)> = map.iter().collect();
            kinds.sort_by(|a, b| b.1.bytes.cmp(&a.1.bytes).then(a.0.cmp(b.0)));
            let list: Vec<String> = kinds
                .iter()
                .take(top)
                .map(|(k, c)| {
                    format!(
                        "{} {:.1} KB/s {:.0}/s",
                        k.name(),
                        c.bytes as f64 / secs / 1000.0,
                        c.packets as f64 / secs
                    )
                })
                .collect();
            format!(
                "{:.1} KB/s, {:.0} datagrams/s ({})",
                t.bytes as f64 / secs / 1000.0,
                t.packets as f64 / secs,
                list.join(", ")
            )
        };
        format!("sent {}; received {}", way(&self.sent), way(&self.received))
    }
}

impl crate::LanSession {
    /// With `OMSI_NET_STATS=<s>`, a host logs what it sent and received every that many
    /// seconds, by kind (the ten largest each way).
    pub(crate) fn log_traffic_stats(&mut self) {
        if self.role != crate::Role::Host {
            return;
        }
        let Some(every) = omsi_cfg::flags::OMSI_NET_STATS
            .var()
            .and_then(|v| v.trim().parse::<f64>().ok())
            .filter(|s| *s > 0.0)
        else {
            return;
        };
        let elapsed = self.stats.get_mut().since.elapsed();
        if elapsed.as_secs_f64() < every {
            return;
        }
        let peers = self.peer_count();
        let stats = self.stats.get_mut().take();
        log::info!(
            "LAN traffic, {peers} players, {:.0} s: {}",
            elapsed.as_secs_f64(),
            stats.summary(elapsed, 10)
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_message_counts_under_its_first_word_and_a_binary_one_under_its_magic() {
        assert_eq!(Kind::of(b"INFO|3|Anna|bus").name(), "INFO");
        assert_eq!(Kind::of(b"PAXBOARD|1|2").name(), "PAXBOARD");
        assert_eq!(Kind::of(&[crate::wire::STATE_MAGIC, 1, 2]).name(), "state");
        assert_eq!(Kind::of(&[0x01, b'|']).name(), "0x01");
        // a word too long or not upper case is no message's word
        assert_eq!(Kind::of(b"VERYLONGWORDNOTOURS|x").name(), "0x56");
        assert_eq!(Kind::of(b"info|x").name(), "0x69");
        assert_eq!(Kind::of(b"").name(), "0x00");
    }

    #[test]
    fn a_sender_who_makes_words_up_does_not_fill_the_memory() {
        let mut s = TrafficStats::default();
        for i in 0..5000 {
            s.count_received(format!("X{i}|").as_bytes(), 10);
        }
        assert!(s.received.len() <= MOST_KINDS + 1, "{}", s.received.len());
        assert_eq!(TrafficStats::total(&s.received).packets, 5000);
    }

    #[test]
    fn the_counts_add_up_and_start_over_when_taken() {
        let mut s = TrafficStats::default();
        s.count_sent(b"INFO|1", 40);
        s.count_sent(b"INFO|2", 60);
        s.count_sent(&[crate::wire::STATE_MAGIC], 120);
        s.count_received(b"CLAIM|1", 30);
        let t = s.take();
        assert_eq!(
            TrafficStats::total(&t.sent),
            Count {
                packets: 3,
                bytes: 220
            }
        );
        assert_eq!(t.sent[&Kind::of(b"INFO|")].packets, 2);
        assert!(s.sent.is_empty() && s.received.is_empty());
        let line = t.summary(Duration::from_secs(2), 1);
        assert!(
            line.starts_with("sent 0.1 KB/s, 2 datagrams/s (state 0.1 KB/s 0/s)"),
            "{line}"
        );
        assert!(
            line.contains("received 0.0 KB/s, 0 datagrams/s (CLAIM"),
            "{line}"
        );
    }
}
