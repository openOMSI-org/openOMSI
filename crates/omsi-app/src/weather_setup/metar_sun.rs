//! Optional solar location from the selected METAR station's metadata.

use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

type Coordinates = (f64, f64);

#[derive(Default)]
pub(crate) struct MetarSun {
    station: Option<String>,
    pending: Option<Receiver<Option<Coordinates>>>,
    retry_at: Option<Instant>,
    coordinates: Option<Coordinates>,
}

impl MetarSun {
    pub(crate) fn update(&mut self, station: Option<String>) {
        if self.station != station {
            // A response for the previous station must never change the new station's sky.
            self.station = station;
            self.pending = None;
            self.retry_at = None;
            self.coordinates = None;
            self.request();
        }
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
mod tests {
    use super::*;

    #[test]
    fn station_coordinates_are_signed_and_match_the_selected_icao() {
        let body = r#"[{"icaoId":"EDDB","lat":52.37,"lon":13.52},{"icaoId":"SBSV","lat":-12.91,"lon":-38.33}]"#;
        assert_eq!(coordinates_from_json(body, "SBSV"), Some((-12.91, -38.33)));
        assert_eq!(coordinates_from_json(body, "SBGL"), None);
    }

    #[test]
    fn malformed_or_missing_coordinates_are_not_used() {
        for body in [
            "[]",
            r#"[{"icaoId":"SBSV","lat":91,"lon":-38.33}]"#,
            r#"[{"icaoId":"SBSV","lon":-38.33}]"#,
            "invalid",
        ] {
            assert_eq!(coordinates_from_json(body, "SBSV"), None);
        }
        assert_eq!(
            coordinates_from_json(r#"[{"icaoId":"TEST","lat":0,"lon":0}]"#, "TEST"),
            Some((0.0, 0.0))
        );
    }
}
