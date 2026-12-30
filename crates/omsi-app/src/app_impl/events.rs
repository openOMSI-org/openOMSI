//! Events near a stop in the game (#5340, `omsi_sim::people::events`): today's in the pause
//! menu, where the player may have one end on the way, and told of when the drive begins.

use super::*;
use omsi_sim::people::events::Event;
use omsi_sim::timetable_run::hhmm;
use omsi_ui::i18n::tr_fill;

/// How many people the player's own events may have.
const SIZES: [u32; 4] = [20, 40, 80, 150];

/// What the page has chosen.
#[derive(Default)]
pub(crate) struct OwnEvents {
    size: usize,
}

fn told(e: &Event) -> String {
    let what = tr_fill(
        "{stop}, {begin} to {end}, {people} people",
        &[
            ("{stop}", &e.stops.join(", ")),
            ("{begin}", &hhmm(e.begin)),
            ("{end}", &hhmm(e.end)),
            ("{people}", &e.people),
        ],
    );
    match e.name.as_str() {
        "" => what,
        name => format!("{name}: {what}"),
    }
}

/// The stops ahead of the player's bus, with when an event there is to end so that they meet
/// its people: a little before the bus comes.
fn ahead(app: &App) -> Vec<(String, f64)> {
    let Some(d) = app.session.duty.as_ref().filter(|d| !d.trip_done()) else {
        return Vec::new();
    };
    let now = app.clock.time;
    let late = d.delay(now).max(0.0);
    (d.trip().stops.iter().skip(d.next_stop))
        .filter(|s| s.calls())
        .map(|s| (s.name.trim().to_string(), (s.arr + late - 240.0).max(now)))
        .collect()
}

/// Whether this player is a LAN guest whose stops are mirrored from the host.
pub(crate) fn lan_guest(app: &App) -> bool {
    app.net
        .lan
        .as_ref()
        .is_some_and(|l| l.role == omsi_net::Role::Client)
        || app.session.humans.as_ref().is_some_and(|h| h.mirror)
}

pub(crate) fn rows(app: &App) -> Vec<(String, String)> {
    if lan_guest(app) {
        return Vec::new();
    }
    let Some(h) = app.session.humans.as_ref() else {
        return Vec::new();
    };
    let today = h.events.today();
    let mut out: Vec<_> = (today.iter())
        .map(|e| {
            // (the player's own are taken back with the same Enter that sets them)
            let id = if e.own { &e.stops[0] } else { "" };
            (told(e), format!("event {id}"))
        })
        .collect();
    let stops = ahead(app);
    if !stops.is_empty() {
        let people = SIZES[app.menus.game_panels.events.size % SIZES.len()];
        let size = tr_fill("People: {people}", &[("{people}", &people)]);
        out.push((size, "event size".into()));
    }
    let set = |s: &str| today.iter().any(|e| e.own && e.stops[0] == s);
    for (stop, _) in stops.iter().filter(|s| !set(&s.0)) {
        let label = tr_fill("An event ends at {stop}", &[("{stop}", stop)]);
        out.push((label, format!("event at {stop}")));
    }
    out
}

pub(crate) fn run(app: &mut App, arg: &str) {
    if lan_guest(app) {
        return;
    }
    let size = &mut app.menus.game_panels.events.size;
    if arg == "size" {
        *size = (*size + 1) % SIZES.len();
        return;
    }
    let people = SIZES[*size % SIZES.len()];
    let (stop, end) = match arg.strip_prefix("at ") {
        Some(stop) => match ahead(app).into_iter().find(|s| s.0 == stop) {
            Some(s) => s,
            None => return,
        },
        None if arg.is_empty() => return,
        None => (arg.to_string(), 0.0),
    };
    if let Some(h) = app.session.humans.as_mut() {
        h.events.set_own(&stop, end, people);
    }
}

impl App {
    /// Once a frame: the player is told of today's events.
    pub(crate) fn step_events(&mut self) {
        if self.service_msg.is_some() || lan_guest(self) {
            return;
        }
        let Some(h) = self.session.humans.as_mut() else {
            return;
        };
        if let Some(e) = h.events.take_news() {
            let text = tr_fill("Event today: {event}", &[("{event}", &told(&e))]);
            self.service_msg = Some((text, 10.0));
        }
    }
}
