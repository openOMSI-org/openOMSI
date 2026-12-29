//! The players of the session who are friends (`omsi_net::friend_seat`).

use hashbrown::HashSet;
use omsi_net::{LanSession, friend_seat};

static SEATS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Read what the launcher wrote (on the thread that writes the status: the disk may be slow).
pub(super) fn read() {
    let seats = friend_seat::file()
        .and_then(|f| std::fs::read(f).ok())
        .and_then(|b| serde_json::from_slice(&b).ok());
    *SEATS.lock().unwrap_or_else(|e| e.into_inner()) = seats.unwrap_or_default();
}

pub(super) fn among_players(lan: &LanSession) -> HashSet<u32> {
    among(&SEATS.lock().unwrap_or_else(|e| e.into_inner()), lan)
}

pub(super) fn among(seats: &[String], lan: &LanSession) -> HashSet<u32> {
    if seats.is_empty() {
        return HashSet::new();
    }
    lan.peers()
        .map(|p| p.pose.id)
        .filter(|id| lan.friend_seat(*id).is_some_and(|s| seats.contains(&s)))
        .collect()
}
