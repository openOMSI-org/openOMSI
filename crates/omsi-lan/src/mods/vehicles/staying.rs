//! The buses the session's players drive but whose games do not send them: no word of the author,
//! a player who shares nothing. The server is told (`STAYS`, `upload::stays`), so whoever asks
//! for one is told at once instead of waiting for a bus that never comes, and draws another.
//!
//! Anybody can say so about any bus, so it only cuts a wait short: a bus that is here, or on its
//! way in, goes as ever.

use super::*;

/// At most this many are remembered.
const MOST: usize = 1024;

pub(in crate::mods) fn stays_with_player(fp: &str) {
    buses().stays_with_player(fp)
}

pub(in crate::mods) fn stays_away(fp: &str) -> bool {
    buses().stays_away(fp)
}

impl Buses {
    pub(super) fn stays_with_player(&self, fp: &str) {
        let mut staying = self.staying.lock().unwrap_or_else(|e| e.into_inner());
        if staying.len() >= MOST && !staying.contains_key(fp) {
            let oldest = staying.iter().min_by_key(|(_, at)| **at);
            if let Some(old) = oldest.map(|(k, _)| k.clone()) {
                staying.remove(&old);
            }
        }
        staying.insert(fp.to_string(), std::time::Instant::now());
        drop(staying);
        // (who waits for it already is told now)
        self.arrived.1.notify_all();
    }

    /// Did a player's game say that it does not send the bus `fp`, and nobody else sends it?
    pub(super) fn stays_away(&self, fp: &str) -> bool {
        let staying = self.staying.lock().unwrap_or_else(|e| e.into_inner());
        staying.contains_key(fp) && !self.leased(fp)
    }
}
