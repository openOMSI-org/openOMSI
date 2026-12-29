//! Announcements the game plays itself (#4793, `announce_universal`), on a bus whose IBIS it
//! cannot press on (`super::auto_announce`): one without the `IBIS_vor` key or the
//! `IBIS_busstop` counter. The duty says which stop is next, the depot file which recording is
//! its own, and the file is played from `Vehicles\Announcements\<depot>` as the scripts do.
//! Displays and counters are not touched.
//!
//! A bus that announces by itself keeps its own voice: every recording waits a moment, and once
//! the scripts have played one the game is silent for the rest of the trip, or for as long as the
//! bus is driven where that one was a stop's.

use super::announce::{self, LayoutStatus, Policy, TwoRecordings};
use super::{PlayerDuty, ibis_stop_index, trip_terminus};
use crate::VehicleInstance;
use crate::host::file_triggers::FileTriggers;
use omsi_vehicle::Hof;
use std::path::PathBuf;

/// How long the scripts have to announce an arrival or the way in by themselves (s).
const OWN_VOICE: f64 = 1.5;

/// The recordings of a trip, as the depot file keeps them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Recordings {
    route: usize,
    /// None: one recording per stop, the "next stop is …" one.
    two: Option<TwoRecordings>,
}

impl Recordings {
    /// Those of a trip of `line` to `terminus` through `stops`; None where the depot file has
    /// no such route, or one whose list cannot be told apart.
    pub(super) fn of(hof: &Hof, line: &str, terminus: &str, stops: &[&str]) -> Option<Self> {
        let route = trip_terminus(hof, line, terminus, stops)?.1?;
        let two = match announce::layout_status(hof, route)? {
            LayoutStatus::Two(l) => Some(announce::align_layout(hof, route, stops, l)),
            LayoutStatus::Single => None,
            LayoutStatus::Unsupported => return None,
        };
        Some(Recordings { route, two })
    }

    /// The recording of the trip's `k`th stop, `name`: its arrival one, or "next stop is …".
    /// None where the depot file has none: the stop stays silent, the others keep their own.
    pub(super) fn of_stop<'a>(
        self,
        hof: &'a Hof,
        name: &str,
        k: usize,
        arrival: bool,
    ) -> Option<&'a str> {
        let entry = match (self.two, arrival) {
            (Some(l), true) => l.arrival_entry(hof, self.route, name, k),
            (Some(l), false) => l.preview_entry(hof, self.route, name, k),
            (None, true) => None,
            (None, false) => ibis_stop_index(hof, self.route, name, k),
        }?;
        Some(hof.info_busstop_lists.get(self.route)?.get(entry)?.trim())
    }
}

/// A recording to play unless the bus announces first.
struct Due {
    stop: usize,
    arrival: bool,
    since: f64,
    /// Where the bus left the stop before: played as it pulls out (`departure::due`).
    left_at: Option<glam::DVec3>,
}

#[derive(Default)]
pub(super) struct Spoken {
    trip: Option<usize>,
    ibis: bool,
    recordings: Option<Recordings>,
    at_stop: Option<bool>,
    /// The stop announced last: at it, and on the way to it.
    arrived: Option<usize>,
    approached: Option<usize>,
    due: Option<Due>,
    /// How many recordings of their own the scripts had played last step.
    heard: u64,
}

impl Spoken {
    /// One frame of the duty. False where the IBIS can be pressed on: its announcements are
    /// the scripts', which `auto_announce` works.
    pub(super) fn step(
        &mut self,
        d: &PlayerDuty,
        bus: &mut VehicleInstance,
        now: f64,
        policy: Policy,
    ) -> bool {
        let hof = bus.host.hof.clone();
        let own = self.listen(&mut bus.host.file_triggers, hof.as_deref());
        if self.trip != Some(d.trip_index) {
            let ibis = bus.has_trigger("IBIS_vor") && bus.var("IBIS_busstop").is_some();
            *self = Spoken {
                trip: Some(d.trip_index),
                recordings: (!ibis && !bus.host.file_triggers.names_stops)
                    .then(|| recordings(d, bus))
                    .flatten(),
                ibis,
                heard: self.heard,
                ..Default::default()
            };
        } else if own && self.recordings.take().is_some() {
            log::info!("announcements: this bus plays its own, the game is silent");
        }
        if !self.ibis {
            self.announce(d, bus, now, policy);
        }
        !self.ibis
    }

    /// Whether the scripts have played a recording of their own since the last step. One of a
    /// stop is remembered with the bus: it names the stops on its next trips too. Another one (a
    /// key's "please move down the bus") is not.
    fn listen(&mut self, own: &mut FileTriggers, hof: Option<&Hof>) -> bool {
        if std::mem::replace(&mut self.heard, own.announcements) == own.announcements {
            return false;
        }
        own.names_stops |= names_a_stop(hof, &own.last_announcement);
        true
    }

    fn announce(&mut self, d: &PlayerDuty, bus: &mut VehicleInstance, now: f64, policy: Policy) {
        let Some(recordings) = self.recordings else {
            return;
        };
        let at = d.at_stop();
        let left = self.at_stop.replace(at) == Some(true) && !at;
        let stop = d.next_stop;
        let due = |arrival, left_at| {
            Some(Due {
                stop,
                arrival,
                since: now,
                left_at,
            })
        };
        if at && stop > 0 && self.arrived != Some(stop) {
            self.arrived = Some(stop);
            if policy.arrival {
                self.due = due(true, None);
            }
        } else if left && policy.departure {
            self.due = due(false, Some(bus.position));
        } else if !at && policy.approach && stop > 0 && self.approached != Some(stop) {
            let near = d.leg_distances().is_some_and(|(left, gap)| {
                left <= announce::approach_metres(policy.approach_m, gap)
            });
            if near {
                self.approached = Some(stop);
                self.due = due(false, None);
            }
        }
        let ready = self.due.as_ref().is_some_and(|w| match w.left_at {
            Some(from) => {
                let past = (bus.position - from).truncate().length() as f32;
                let kmh = bus.physics.velocity_kmh().abs();
                super::departure::due(now - w.since, Some(past), kmh)
            }
            None => now - w.since >= OWN_VOICE,
        });
        if !ready {
            return;
        }
        let Some(due) = self.due.take() else { return };
        // (skipped or driven past meanwhile: not announced any more)
        let Some(planned) = d.trip().stops.get(due.stop).filter(|s| s.stops) else {
            return;
        };
        if due.stop != d.next_stop || still_there(due.left_at, planned.position) {
            return;
        }
        let Some(hof) = bus.host.hof.clone() else {
            return;
        };
        let last = due.stop + 1 == d.trip().stops.len();
        let ident = recordings.of_stop(&hof, &planned.name, due.stop, due.arrival);
        match ident.and_then(|ident| file(bus, &hof, ident, last)) {
            Some(file) => bus.host.announce(&file),
            None => log::info!(
                "announcements: no recording for '{}' ({})",
                planned.name.trim(),
                if due.arrival { "arrival" } else { "next stop" }
            ),
        }
    }
}

/// Whether the bus is still due at the stop it "left": the duty was set anew while it stood
/// there (a trip beginning, say), so "next stop is …" would name the stop it is at.
fn still_there(left_at: Option<glam::DVec3>, due: Option<glam::DVec3>) -> bool {
    let near = |(a, b): (glam::DVec3, glam::DVec3)| (a - b).truncate().length() <= super::AT_STOP;
    left_at.zip(due).is_some_and(near)
}

fn recordings(d: &PlayerDuty, bus: &VehicleInstance) -> Option<Recordings> {
    let trip = d.trip();
    let stops: Vec<&str> = trip.stops.iter().map(|s| s.name.as_str()).collect();
    let found = Recordings::of(bus.host.hof.as_deref()?, &trip.line, &trip.terminus, &stops);
    log::info!("announcements: played by the game on this trip: {found:?}");
    found
}

/// The recording `ident` as the stock scripts name it, from the folder of the vehicle's sounds:
/// the terminus's own (`…_#terminus.wav`) at the last stop where there is one. None without a
/// file.
fn file(bus: &VehicleInstance, hof: &Hof, ident: &str, last: bool) -> Option<String> {
    let depot = hof.global_strings.first()?.trim();
    let vehicle = bus.ty.def.path.parent()?;
    names(ident, last).into_iter().find_map(|name| {
        let from_vehicles = format!("Announcements\\{depot}\\{name}.wav");
        let path: PathBuf = omsi_cfg::resolve_path(vehicle, &format!("..\\{from_vehicles}"));
        path.is_file().then(|| format!("..\\..\\{from_vehicles}"))
    })
}

/// Is `file` the recording of a stop: one of the depot file's, or from a folder of stops?
fn names_a_stop(hof: Option<&Hof>, file: &str) -> bool {
    let file = file.trim().to_lowercase().replace('/', "\\");
    let name = file.rsplit('\\').next().unwrap_or_default();
    let name = name.strip_suffix(".wav").unwrap_or(name);
    let mut stops = hof
        .iter()
        .flat_map(|h| h.info_busstop_lists.iter().flatten());
    file.contains("\\stops\\")
        || stops.any(|ident| {
            let ident = ident.trim().to_lowercase();
            names(&ident, true).iter().any(|n| n == name)
        })
}

fn names(ident: &str, last: bool) -> Vec<String> {
    // (as the sounds are opened: `%` for what a file name cannot have)
    let ident = ident.replace(['/', '?', '*', '"', '<', '>', '|'], "%");
    let mut names = Vec::new();
    if last && !ident.contains("#terminus") {
        names.push(format!("{ident}_#terminus"));
    }
    names.push(ident);
    names
}

#[cfg(test)]
mod tests {
    use super::*;
    use omsi_vehicle::hof::{InfoTrip, Terminus};

    fn hof(list: &[&str]) -> Hof {
        Hof {
            termini: vec![Terminus {
                code: 7,
                texture_id: "Hafen".into(),
                ..Default::default()
            }],
            info_trips: vec![InfoTrip {
                code: "501".into(),
                route: "7".into(),
                line: "5".into(),
                ..Default::default()
            }],
            info_busstop_lists: vec![list.iter().map(|s| s.to_string()).collect()],
            ..Default::default()
        }
    }

    const STOPS: [&str; 5] = ["Markt", "Rathaus", "Museum", "Brauerei", "Hafen"];

    #[test]
    fn one_recording_per_stop_is_the_next_stop_s() {
        // (the Museum is not in the depot file: it stays silent, the later stops keep theirs)
        let hof = hof(&["Markt", "Rathaus", "Brauerei", "Hafen"]);
        let r = Recordings::of(&hof, "5", "Hafen", &STOPS).expect("the line's route");
        assert_eq!(r.two, None);
        assert_eq!(r.of_stop(&hof, "Rathaus", 1, false), Some("Rathaus"));
        assert_eq!(r.of_stop(&hof, "Museum", 2, false), None);
        assert_eq!(r.of_stop(&hof, "Hafen", 4, false), Some("Hafen"));
        assert_eq!(r.of_stop(&hof, "Rathaus", 1, true), None);
    }

    #[test]
    fn two_recordings_per_stop_are_told_apart() {
        let hof = hof(&[
            "Markt",
            "Rathaus",
            "Rathaus1",
            "Museum",
            "Museum1",
            "Brauerei",
            "Brauerei1",
            "Hafen",
            "Hafen1",
        ]);
        let r = Recordings::of(&hof, "5", "Hafen", &STOPS).expect("the line's route");
        assert!(r.two.is_some());
        assert_eq!(r.of_stop(&hof, "Museum", 2, false), Some("Museum"));
        assert_eq!(r.of_stop(&hof, "Museum", 2, true), Some("Museum1"));
        assert_eq!(r.of_stop(&hof, "Hafen", 4, true), Some("Hafen1"));
    }

    #[test]
    fn the_stop_the_bus_stands_at_is_not_the_next_one() {
        let at = |x| Some(glam::DVec3::new(x, 0.0, 0.0));
        assert!(still_there(at(5.0), at(0.0)));
        assert!(!still_there(at(5.0), at(400.0)));
        assert!(!still_there(None, at(0.0)), "an arrival");
    }

    /// A key's recording silences the game for one trip, a stop's for as long as the bus is driven.
    #[test]
    fn only_a_stop_s_recording_is_a_voice_of_the_bus() {
        let hof = hof(&["Markt", "Ch/Str", "Hafen"]);
        let depot = "..\\..\\Announcements\\Depot\\";
        for (file, stop) in [
            (format!("{depot}Bitte durchgehen.wav"), false),
            ("gong.wav".to_string(), false),
            (format!("{depot}MARKT.wav"), true),
            (format!("{depot}Ch%Str.wav"), true),
            (format!("{depot}Hafen_#terminus.wav"), true),
            ("sound\\stops\\11.wav".to_string(), true),
        ] {
            let (mut spoken, mut own) = (Spoken::default(), FileTriggers::default());
            assert!(!spoken.listen(&mut own, Some(&hof)));
            own.count("ev_Ansage", &file, 1.0);
            assert!(spoken.listen(&mut own, Some(&hof)), "{file}: heard");
            assert!(!spoken.listen(&mut own, Some(&hof)), "{file}: once");
            assert_eq!(own.names_stops, stop, "{file}");
        }
    }

    #[test]
    fn the_terminus_has_its_own_file_first() {
        assert_eq!(names("Ch/Str", false), ["Ch%Str"]);
        assert_eq!(names("Hafen", true), ["Hafen_#terminus", "Hafen"]);
        assert_eq!(names("Hafen_#terminus", true), ["Hafen_#terminus"]);
    }
}
