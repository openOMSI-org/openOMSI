//! Optional solar location from the selected METAR station's metadata.

use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

type Coordinates = (f64, f64);

struct Selection {
    station: String,
    weather: Option<String>,
    root: std::path::PathBuf,
    map: String,
}

impl Selection {
    fn matches(
        &self,
        station: &str,
        weather: Option<&str>,
        root: &std::path::Path,
        map: &str,
    ) -> bool {
        self.station == station
            && self.weather.as_deref() == weather
            && self.root == root
            && self.map == map
    }
}

/// Resolve the station only when a caller actually needs an owned airport code.
pub(crate) fn selected_station(
    station: &str,
    weather: Option<&str>,
    root: &std::path::Path,
    map: &str,
) -> String {
    if !station.trim().is_empty() {
        return station.trim().to_ascii_uppercase();
    }
    match weather.and_then(|w| {
        let (kind, value) = w.trim().split_once(':')?;
        if kind.eq_ignore_ascii_case("metar") {
            Some(value)
        } else if kind.eq_ignore_ascii_case("metar-report") {
            value.split_whitespace().next()
        } else {
            None
        }
    }) {
        Some(code) if !code.trim().is_empty() => code.trim().to_ascii_uppercase(),
        _ => omsi_launcher_lib::nearest_airport(&root.to_string_lossy(), map),
    }
}

#[derive(Default)]
pub(crate) struct MetarSun {
    station: Option<String>,
    selection: Option<Selection>,
    pending: Option<Receiver<Option<Coordinates>>>,
    retry_at: Option<Instant>,
    coordinates: Option<Coordinates>,
}

impl MetarSun {
    pub(crate) fn update(
        &mut self,
        enabled: bool,
        station: &str,
        weather: Option<&str>,
        root: &std::path::Path,
        map: &str,
    ) {
        let changed = enabled
            && self
                .selection
                .as_ref()
                .is_none_or(|selected| !selected.matches(station, weather, root, map));
        let next = if changed {
            self.selection = Some(Selection {
                station: station.to_owned(),
                weather: weather.map(str::to_owned),
                root: root.to_owned(),
                map: map.to_owned(),
            });
            Some(selected_station(station, weather, root, map))
        } else if !enabled {
            self.selection = None;
            None
        } else {
            // Only poll the pending response or retry timer on an unchanged frame.
            self.poll();
            return;
        };
        if self.station != next {
            self.station = next;
            // A response for the previous station must never change the new station's sky.
            self.pending = None;
            self.retry_at = None;
            self.coordinates = None;
            self.request();
        }
        self.poll();
    }

    fn poll(&mut self) {
        if let Some(rx) = self.pending.as_ref() {
            match rx.try_recv() {
                Ok(Some(coords)) => {
                    self.pending = None;
                    self.retry_at = None;
                    self.coordinates = Some(coords);
                    log::info!(
                        "METAR solar location: {} ({:.4}, {:.4})",
                        self.station.as_deref().unwrap_or_default(),
                        coords.0,
                        coords.1
                    );
                }
                Ok(None) | Err(TryRecvError::Disconnected) => {
                    self.pending = None;
                    self.retry_at = Some(Instant::now() + Duration::from_secs(60));
                    log::warn!("METAR solar location unavailable; using the map's coordinates");
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        if self.retry_at.is_some_and(|at| Instant::now() >= at) {
            self.retry_at = None;
            self.request();
        }
    }

    pub(crate) fn coordinates(&self) -> Option<Coordinates> {
        self.coordinates
    }

    fn request(&mut self) {
        let Some(station) = self.station.clone() else {
            return;
        };
        let (tx, rx) = std::sync::mpsc::channel();
        self.pending = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(fetch_coordinates(&station));
        });
    }
}

fn fetch_coordinates(station: &str) -> Option<Coordinates> {
    let code = station.trim().to_ascii_uppercase();
    let code = match code.as_str() {
        "EDDT" | "EDDI" => "EDDB",
        other => other,
    };
    if code.len() != 4 || !code.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    let url = format!("https://aviationweather.gov/api/data/stationinfo?ids={code}&format=json");
    let body = ureq::get(&url)
        .timeout(Duration::from_secs(6))
        .call()
        .ok()?
        .into_string()
        .ok()?;
    coordinates_from_json(&body, code)
}

fn coordinates_from_json(body: &str, code: &str) -> Option<Coordinates> {
    let data: serde_json::Value = serde_json::from_str(body).ok()?;
    let station = data.as_array()?.iter().find(|s| {
        s.get("icaoId")
            .and_then(|v| v.as_str())
            .is_some_and(|id| id.eq_ignore_ascii_case(code))
    })?;
    let lat = station.get("lat")?.as_f64()?;
    let lon = station.get("lon")?.as_f64()?;
    (lat.abs() <= 90.0 && lon.abs() <= 180.0).then_some((lat, lon))
}

#[cfg(test)]
#[path = "metar_sun_tests.rs"]
mod tests;
