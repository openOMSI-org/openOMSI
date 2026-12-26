//! LAN play (host, dedicated server): the tours the other players drive, and how far they have
//! got on them.

use omsi_net::{LanSession, Role};
use omsi_sim::people::PeopleSim;
use omsi_sim::timetable_run::ScheduleSim;

/// The tours the others drive (line and tour): theirs, not the timetable's
/// (`ScheduleSim::set_lan_tours`).
pub fn tours(lan: &LanSession) -> hashbrown::HashSet<(String, String)> {
    lan.peers()
        .filter_map(|p| p.pose.tour.split_once('/'))
        .map(|(l, t)| (l.trim().to_lowercase(), t.trim().to_lowercase()))
        .filter(|(l, t)| !l.is_empty() && !t.is_empty())
        .collect()
}

/// A player's game tells the host which tour it drives, not which stop it makes for: each
/// stop their bus has stood at and left goes to the timetable, so that their trip brings
/// nobody there any more (`ScheduleSim::lan_bus_left`).
pub fn progress(lan: &LanSession, people: &mut PeopleSim, timetable: &mut ScheduleSim) {
    if lan.role != Role::Host {
        return;
    }
    for p in lan.peers() {
        let left = people.remote_stops_left(p.pose.id);
        if let Some((line, tour)) = p.pose.tour.split_once('/') {
            for stop in left {
                timetable.lan_bus_left(line.trim(), tour.trim(), stop);
            }
        }
    }
}
