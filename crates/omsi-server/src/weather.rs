//! Server-only asynchronous METAR weather updates.
//!
//! A slow weather service never blocks the simulation tick.

use omsi_content::weather::Weather;
use omsi_content::weather_choice::CustomWeather;
use omsi_net::LanSession;
use omsi_weather::weather_cycle::{self, Cycle};
use std::sync::mpsc::Receiver;
use std::time::Instant;

pub fn tick_metar(
    l: &mut LanSession,
    icao: Option<&String>,
    rx: &mut Option<Receiver<Option<Weather>>>,
    due: &mut Instant,
    weather_name: &mut String,
) {
    if let Some(icao) = icao {
        if rx.is_some() {
            let got = rx.as_ref().map(|rx| rx.try_recv());
            match got {
                Some(Ok(report)) => {
                    *rx = None;
                    // (a failed download is tried again in a minute)
                    let wait = if report.is_some() { 600 } else { 60 };
                    *due = std::time::Instant::now() + std::time::Duration::from_secs(wait);
                    if let Some(w) = report {
                        if let Some(wire) = crate::metar::report_wire(&w) {
                            if wire != l.weather() {
                                log::info!(
                                    "server: weather now the METAR report of {icao}: {wire}"
                                );
                                l.set_weather(&wire);
                            }
                            *weather_name = w.name.clone();
                        }
                    }
                }
                Some(Err(std::sync::mpsc::TryRecvError::Disconnected)) => {
                    *rx = None;
                    *due = std::time::Instant::now() + std::time::Duration::from_secs(60);
                }
                _ => {}
            }
        } else if std::time::Instant::now() >= *due {
            let (tx, receiver) = std::sync::mpsc::channel();
            *rx = Some(receiver);
            let icao = icao.clone();
            std::thread::spawn(move || {
                let _ = tx.send(crate::metar::try_metar(&icao));
            });
        }
    }
}

/// `weather = cycle`: one weather after another through the day, chosen here for every
/// player. (Each player's own game was left to make something of the word `cycle`.)
struct DayCycle {
    cycle: Cycle,
    /// The weather it left the players with: another one is an admin's choice.
    set: String,
}

impl DayCycle {
    fn new(set: &str) -> Self {
        Self {
            cycle: Cycle::new(seed()),
            set: set.to_owned(),
        }
    }

    /// `secs` seconds of the day went by: the next weather, when its time has come. One that
    /// an admin chose stays for as long as any other.
    fn step(&mut self, now: &str, month: i32, secs: f64) -> Option<String> {
        if self.set != now {
            self.set = now.to_owned();
            self.cycle.next_in = self.cycle.interval();
        }
        self.cycle.next_in -= secs.max(0.0);
        if self.cycle.next_in > 0.0 {
            return None;
        }
        self.cycle.next_in = self.cycle.interval();
        let r = self.cycle.rand();
        let next = omsi_content::own_weather::told(&choose(now, month, r)?);
        self.set.clone_from(&next);
        Some(next)
    }
}

fn seed() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(7, |d| d.as_nanos() as u64)
}

/// An installed weather to follow `now` in this month.
fn choose(now: &str, month: i32, r: f32) -> Option<String> {
    let all = weather_cycle::installed();
    let current = all
        .iter()
        .find(|(file, _)| file.eq_ignore_ascii_case(now))
        .map(|(_, weather)| weather.clone())
        .or_else(|| CustomWeather::parse(now).map(|c| c.to_weather()))
        .unwrap_or_else(|| Weather {
            fog: (50_000.0, 1.0),
            ..Default::default()
        });
    weather_cycle::pick(&all, &current, now, month, r)
}

/// The weather the server starts with where `server.cfg` says `cycle`: an installed one that
/// suits the month (1 to 12).
pub fn first_of_cycle(month: i32) -> Option<String> {
    let first = choose("", month, Cycle::new(seed()).rand());
    log::info!("server: weather cycle, starting with {first:?}");
    first
}

/// Server-owned state for asynchronous METAR requests, never a UI dependency.
pub struct NativeWeather {
    station: Option<String>,
    due: Instant,
    receiver: Option<Receiver<Option<Weather>>>,
    name: String,
    cycle: Option<DayCycle>,
}

impl NativeWeather {
    /// `cycle`: `server.cfg` asks for one weather after another (a station's reports win).
    pub fn new(station: Option<String>, initial: &str, cycle: bool) -> Self {
        Self {
            cycle: (cycle && station.is_none()).then(|| DayCycle::new(initial)),
            station,
            due: Instant::now(),
            receiver: None,
            name: initial.to_owned(),
        }
    }

    /// Once a step: `month` of the session's date, `secs` of its day since the last one.
    pub fn tick(&mut self, session: &mut LanSession, month: i32, secs: f64) {
        tick_metar(
            session,
            self.station.as_ref(),
            &mut self.receiver,
            &mut self.due,
            &mut self.name,
        );
        if let Some(next) = self
            .cycle
            .as_mut()
            .and_then(|c| c.step(session.weather(), month, secs))
        {
            log::info!("server: weather cycle, now {next}");
            session.set_weather(&next);
        }
        // (a station's report has a name of its own; any other weather is told as the players
        // have it, so one an admin chose too)
        if self.station.is_none() && self.name != session.weather() {
            self.name = session.weather().to_string();
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn station(&self) -> Option<&str> {
        self.station.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(weather: &str) -> crate::transport::HostTransport {
        let world = omsi_net::WorldInfo {
            map: "maps/Grundorf/global.cfg".into(),
            date: "1989-05-30".into(),
            weather: weather.into(),
            ..Default::default()
        };
        crate::transport::HostTransport::bind(0, "Dedicated", world, 4).unwrap()
    }

    /// The panel, the admins' menu and the public list went on naming the weather the server
    /// started with after an admin had changed it.
    #[test]
    fn the_status_names_the_weather_an_admin_chose() {
        let mut host = session("Weather/Sommer.owt");
        let mut weather = NativeWeather::new(None, "Weather/Sommer.owt", false);
        host.session_mut().set_weather("Weather/Rain.owt");
        weather.tick(host.session_mut(), 5, 1.0);
        assert_eq!(weather.name(), "Weather/Rain.owt");
    }

    #[test]
    fn an_admins_weather_stays_for_a_turn_of_the_cycle() {
        let mut c = DayCycle::new("Weather/a.owt");
        c.cycle.next_in = 10.0;
        assert_eq!(c.step("Weather/b.owt", 5, 11.0), None);
        // (25 minutes of the day at least)
        assert!(c.cycle.next_in >= 25.0 * 60.0 - 11.0, "{}", c.cycle.next_in);
    }

    #[test]
    fn a_station_wins_over_the_cycle() {
        assert!(
            NativeWeather::new(Some("EDDB".into()), "", true)
                .cycle
                .is_none()
        );
        assert!(NativeWeather::new(None, "", true).cycle.is_some());
    }
}
