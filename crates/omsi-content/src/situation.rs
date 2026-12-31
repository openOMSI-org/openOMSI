//! `.osn` situations (unit `mc_situation`).

use omsi_cfg::CfgFile;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Default)]
pub struct SituationVehicle {
    pub file: String,
    pub pos: [f64; 3],
    /// The seven numbers after the position: the body's rotation as a quaternion (x, y, z,
    /// w; Direct3D frame, y up) and three more (0 for a standing vehicle). Nine slots.
    pub orientation: [f64; 9],
    pub tile: (i32, i32),
    /// Total odometer kilometres, after the tile coordinates: Omsi.exe 0x64207E writes
    /// the starting reading plus the distance driven, and 0x643DF3 restores it.
    pub odometer_km: f64,
    pub paint: String,
    pub coupled_with: Option<i32>,
    pub is_my_vehicle: bool,
    pub vars: Vec<(String, f64)>,
    pub string_vars: Vec<(String, String)>,
    pub timetable: Vec<String>,
    pub riders: usize,
    /// The bus of the player's depot it is, by its id there.
    pub depot: Option<String>,
    /// The coupled cars that run scripts of their own (a tram's rear cab), each with its
    /// own variables (`[openOMSI_car]`; Omsi.exe keeps one set for the whole train).
    pub cars: Vec<SituationCar>,
}

/// One coupled car's own script variables in a saved vehicle (see `SituationVehicle::cars`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SituationCar {
    /// Its place among the vehicle's coupled parts (0: the first behind the leading one).
    pub car: usize,
    pub vars: Vec<(String, f64)>,
    pub string_vars: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Situation {
    pub path: PathBuf,
    pub name: String,
    pub description: String,
    pub name_chosen: bool,
    pub map: String,
    pub weather: Option<String>,
    /// year, day of year, hour, minute, second
    pub time: (i32, i32, i32, i32, f64),
    pub center_tile: (i32, i32),
    pub map_cam: Vec<f64>,
    pub ego_pos: Vec<f64>,
    pub timetable_active: bool,
    pub my_vehicle: i32,
    pub view: i32,
    pub vehicles: Vec<SituationVehicle>,
}

pub const NAME_CHOSEN: &str = "[openomsi_name_chosen]";

impl Situation {
    /// Write the situation the way OMSI does (UTF-16 LE with a BOM, CR LF).
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let mut t = String::new();
        t.push_str(&format!("[name]\r\n{}\r\n", self.name));
        if self.name_chosen {
            t.push_str(&format!("{NAME_CHOSEN}\r\n"));
        }
        t.push_str(&format!(
            "[description]\r\n{}\r\n[end]\r\n\r\n",
            self.description
        ));
        t.push_str(&format!("[map]\r\n{}\r\n\r\n", self.map));
        if let Some(w) = &self.weather {
            // (`[actuWeather]` as OMSI writes and reads it; `[weather]` was never read back)
            t.push_str(&format!("[actuWeather]\r\n{w}\r\n\r\n"));
        }
        let (y, doy, hh, mm, ss) = self.time;
        t.push_str(&format!(
            "[time]\r\n{y}\r\n{doy}\r\n{hh}\r\n{mm}\r\n{ss:.6}\r\n\r\n"
        ));
        t.push_str(&format!(
            "[centerkachel]\r\n{}\r\n{}\r\n\r\n",
            self.center_tile.0, self.center_tile.1
        ));
        if self.map_cam.len() == 6 {
            t.push_str("[mapcam]\r\n");
            for v in &self.map_cam {
                t.push_str(&format!("{v:.6}\r\n"));
            }
        }
        if self.ego_pos.len() == 5 {
            t.push_str("[egopos]\r\n");
            for v in &self.ego_pos {
                t.push_str(&format!("{v:.6}\r\n"));
            }
        }
        if self.timetable_active {
            t.push_str("\r\n[TT_active]\r\n");
        }
        for (i, v) in self.vehicles.iter().enumerate() {
            t.push_str(&format!("\r\n---------------------------------------------\r\n\r\nFahrzeug Nr. {i}:\r\n\r\n[vehicle]\r\n{}\r\n", v.file));
            for k in 0..3 {
                t.push_str(&format!("{:.3}\r\n", v.pos[k]));
            }
            for k in 0..7 {
                t.push_str(&format!("{:.3}\r\n", v.orientation[k]));
            }
            t.push_str(&format!(
                "{}\r\n{}\r\n{:.3}\r\n{}\r\n",
                v.tile.0, v.tile.1, v.odometer_km, v.paint
            ));
            if let Some(c) = v.coupled_with {
                t.push_str(&format!("\r\n[coupledWith]\r\n{c}\r\n"));
            }
            if v.is_my_vehicle {
                t.push_str("\r\n[ismyVehicle]\r\n");
            }
            if v.riders > 0 {
                t.push_str(&format!("\r\n[openOMSI_riders]\r\n{}\r\n", v.riders));
            }
            if let Some(id) = &v.depot {
                t.push_str(&format!("\r\n[openOMSI_depot]\r\n{id}\r\n"));
            }
            t.push_str(&format!("\r\n[vars]\r\n{}\r\n", v.vars.len()));
            for (n, x) in &v.vars {
                t.push_str(&format!("{n}\r\n{x}\r\n"));
            }
            t.push_str(&format!("\r\n[stringvars]\r\n{}\r\n", v.string_vars.len()));
            for (n, x) in &v.string_vars {
                t.push_str(&format!("{n}\r\n{x}\r\n"));
            }
            for c in &v.cars {
                t.push_str(&format!(
                    "\r\n[openOMSI_car]\r\n{}\r\n{}\r\n",
                    c.car,
                    c.vars.len()
                ));
                for (n, x) in &c.vars {
                    t.push_str(&format!("{n}\r\n{x}\r\n"));
                }
                t.push_str(&format!("{}\r\n", c.string_vars.len()));
                for (n, x) in &c.string_vars {
                    t.push_str(&format!("{n}\r\n{x}\r\n"));
                }
            }
            if !v.timetable.is_empty() {
                t.push_str("\r\n[settimetable]\r\n");
                for l in &v.timetable {
                    t.push_str(&format!("{l}\r\n"));
                }
            }
        }
        t.push_str(&format!(
            "\r\n[myvehicle]\r\n{}\r\n\r\n[view]\r\n{}\r\n",
            self.my_vehicle, self.view
        ));
        let mut bytes = vec![0xFF, 0xFE];
        for u in t.encode_utf16() {
            bytes.extend_from_slice(&u.to_le_bytes());
        }
        omsi_cfg::write_whole(path, &bytes)
    }

    pub fn load(path: &Path) -> Result<Situation, omsi_cfg::CfgError> {
        let f = CfgFile::read(path)?;
        let mut s = Situation {
            path: f.path.clone(),
            my_vehicle: -1,
            ..Default::default()
        };
        let mut r = f.reader();
        while let Some(k) = r.next_keyword() {
            match k.as_str() {
                "name" => s.name = r.str().to_string(),
                "openomsi_name_chosen" => s.name_chosen = true,
                "description" => s.description = r.until("[end]").join("\n"),
                "map" => s.map = r.str().to_string(),
                "actuweather" => s.weather = Some(r.str().to_string()),
                "time" => s.time = (r.i32(), r.i32(), r.i32(), r.i32(), r.f64()),
                "centerkachel" => s.center_tile = (r.i32(), r.i32()),
                "mapcam" => s.map_cam = (0..6).map(|_| r.f64()).collect(),
                "egopos" => s.ego_pos = (0..5).map(|_| r.f64()).collect(),
                "tt_active" => s.timetable_active = true,
                "myvehicle" => s.my_vehicle = r.i32(),
                "view" => s.view = r.i32(),
                "vehicle" => {
                    let file = r.str().to_string();
                    // x, height, y in the tile, then 7 orientation numbers (a quaternion and
                    // three more) before the tile coordinates
                    let pos = r.f64s::<3>();
                    let mut orientation = [0.0; 9];
                    for v in orientation.iter_mut().take(7) {
                        *v = r.f64();
                    }
                    let tile = (r.i32(), r.i32());
                    let odometer_km = r.f64();
                    let paint = r.str().to_string();
                    s.vehicles.push(SituationVehicle {
                        file,
                        pos,
                        orientation,
                        tile,
                        odometer_km,
                        paint,
                        ..Default::default()
                    });
                }
                "coupledwith" => {
                    let v = r.i32();
                    if let Some(veh) = s.vehicles.last_mut() {
                        veh.coupled_with = Some(v);
                    }
                }
                "ismyvehicle" => {
                    if let Some(veh) = s.vehicles.last_mut() {
                        veh.is_my_vehicle = true;
                    }
                }
                "openomsi_riders" => {
                    let n = r.usize();
                    if let Some(veh) = s.vehicles.last_mut() {
                        veh.riders = n;
                    }
                }
                "openomsi_depot" => {
                    let id = r.str().to_string();
                    if let Some(veh) = s.vehicles.last_mut() {
                        veh.depot = Some(id).filter(|id| !id.is_empty());
                    }
                }
                "vars" => {
                    let n = r.count();
                    let mut vars = Vec::with_capacity(n);
                    for _ in 0..n {
                        let name = r.str().to_string();
                        let v = r.f64();
                        vars.push((name, v));
                    }
                    if let Some(veh) = s.vehicles.last_mut() {
                        veh.vars = vars;
                    }
                }
                "stringvars" => {
                    let n = r.count();
                    let mut vars = Vec::with_capacity(n);
                    for _ in 0..n {
                        let name = r.str().to_string();
                        let v = r.line().to_string();
                        vars.push((name, v));
                    }
                    if let Some(veh) = s.vehicles.last_mut() {
                        veh.string_vars = vars;
                    }
                }
                "openomsi_car" => {
                    let car = r.usize();
                    let vars = (0..r.count())
                        .map(|_| (r.str().to_string(), r.f64()))
                        .collect();
                    let string_vars = (0..r.count())
                        .map(|_| (r.str().to_string(), r.line().to_string()))
                        .collect();
                    if let Some(veh) = s.vehicles.last_mut() {
                        veh.cars.push(SituationCar {
                            car,
                            vars,
                            string_vars,
                        });
                    }
                }
                "settimetable" => {
                    let v: Vec<String> = (0..6).map(|_| r.str().to_string()).collect();
                    if let Some(veh) = s.vehicles.last_mut() {
                        veh.timetable = v;
                    }
                }
                _ => {}
            }
        }
        Ok(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn situation_round_trips_padded_device_strings_duty_identity_and_riders() {
        let path =
            std::env::temp_dir().join(format!("omsi_situation_strings_{}.osn", std::process::id()));
        let sit = Situation {
            vehicles: vec![SituationVehicle {
                file: "Vehicles/Test.bus".into(),
                odometer_km: 75556.639,
                vars: vec![("power".into(), 1.0)],
                string_vars: vec![
                    ("line".into(), " 109  ".into()),
                    ("blank".into(), "     ".into()),
                    ("destination".into(), "  Central  ".into()),
                ],
                timetable: ["109", "65104", "16", "7", "0", "0"]
                    .map(String::from)
                    .to_vec(),
                riders: 23,
                depot: Some("b7".into()),
                cars: vec![SituationCar {
                    car: 1,
                    vars: vec![("cabin_active".into(), 1.0), ("power".into(), 0.0)],
                    string_vars: vec![("destination".into(), "  Depot  ".into())],
                }],
                ..Default::default()
            }],
            name: "Slot 3: Depot run, 09:00".into(),
            name_chosen: true,
            ..Default::default()
        };
        sit.save(&path).unwrap();
        let loaded = Situation::load(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        assert_eq!(loaded.vehicles, sit.vehicles);
        assert_eq!(
            (loaded.name.as_str(), loaded.name_chosen),
            ("Slot 3: Depot run, 09:00", true)
        );
    }

    #[test]
    fn situation_round_trips_tiny_script_variables() {
        let path =
            std::env::temp_dir().join(format!("omsi_situation_tiny_{}.osn", std::process::id()));
        let tiny = 1.5e-7f64;
        let sit = Situation {
            vehicles: vec![SituationVehicle {
                file: "Vehicles/Test.bus".into(),
                vars: vec![
                    ("Matrix_Fehlerpixel".into(), tiny),
                    ("even_tinier".into(), 1e-12),
                    ("ordinary".into(), 591295.5),
                ],
                ..Default::default()
            }],
            ..Default::default()
        };
        sit.save(&path).unwrap();
        let loaded = Situation::load(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        let vars = &loaded.vehicles[0].vars;
        assert_eq!(vars[0].1, tiny);
        assert_ne!(vars[0].1, 0.0);
        assert_eq!(vars[1].1, 1e-12);
        assert_eq!(vars[2].1, 591295.5);
        assert_eq!(loaded.vehicles, sit.vehicles);
    }
}
