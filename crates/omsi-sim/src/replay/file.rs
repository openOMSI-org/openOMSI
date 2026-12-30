//! A recording in a file (#5346): a line that says what it is, one of JSON with the names (the
//! map, the bus, its variables, the traffic's vehicles), and the shots after it, compressed.
//! Nothing of the game's content is in it. The files are passed on between players, so
//! nothing in one is trusted: every number is looked at before it is used.

use super::{Recorder, Shot};
use crate::VehicleInstance;
use crate::tick::BodyPose;
use anyhow::{Context, Result, bail, ensure};
use glam::DVec3;
use hashbrown::HashMap;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};

/// The first line; the number goes up when older games could not read the file any more.
const MAGIC: &str = "openOMSI replay 1";
const SUFFIX: &str = "omsireplay";
/// More than the longest recording of a bus with thousands of variables takes.
const MOST: u64 = 512 << 20;
const MOST_SHOTS: usize = 4 * (super::LENGTH / super::EVERY) as usize;
const MOST_VARS: usize = 100_000;
const MOST_CARS: usize = 2_000;

/// What the list of the saved replays and the one who opens one need to know first.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Header {
    /// The game that wrote it.
    pub version: String,
    /// The map's `global.cfg` below the installation, and its name.
    pub map: String,
    pub map_name: String,
    /// The bus's file from its `Vehicles` folder on, and its name.
    pub bus: String,
    pub bus_name: String,
}

/// Why a replay cannot be shown.
#[derive(Debug, PartialEq)]
pub enum Lacks {
    Map,
    OtherMap,
    Bus,
    OtherBus,
}

impl Header {
    /// What a drive on `map` in `bus` lacks to show it; `there`: a file is installed.
    pub fn lacks(&self, map: &str, bus: &str, there: impl Fn(&str) -> bool) -> Option<Lacks> {
        let plain = |s: &str| s.replace('\\', "/").to_lowercase();
        let there = |f: &str| !f.contains("..") && there(f);
        if plain(&self.map) != plain(map) {
            let there = there(&self.map);
            return Some(if there { Lacks::OtherMap } else { Lacks::Map });
        }
        if plain(&self.bus) != plain(bus) {
            let there = there(&self.bus);
            return Some(if there { Lacks::OtherBus } else { Lacks::Bus });
        }
        None
    }

    /// The name of its file: the map, the bus, and `now` (year, month, day, second).
    pub fn file_name(&self, now: Option<(i64, u32, u32, u32)>) -> String {
        let stamp = now.map_or_else(String::new, |(y, month, d, s)| {
            let (h, m, s) = (s / 3600, s % 3600 / 60, s % 60);
            format!(", {y:04}-{month:02}-{d:02} {h:02}.{m:02}.{s:02}")
        });
        let bad = |c: char| c.is_control() || r#"\/:*?"<>|"#.contains(c);
        let name = format!("{}, {}{stamp}", self.map_name, self.bus_name);
        let name: String = (name.chars().map(|c| if bad(c) { '-' } else { c })).collect();
        format!("{name}.{SUFFIX}")
    }
}

/// The replays in `dir` with their names, the newest first.
pub fn saved(dir: &Path) -> Vec<(String, PathBuf)> {
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == SUFFIX))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    files.sort_by(|a, b| b.cmp(a));
    (files.into_iter())
        .map(|(_, f)| {
            (
                f.file_stem().unwrap_or_default().to_string_lossy().into(),
                f,
            )
        })
        .collect()
}

/// A car of the traffic: its file from its `Vehicles` folder on, and its repaint's name.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Car {
    pub file: String,
    pub paint: String,
}

impl Recorder {
    /// Writes the recording of `bus` to `path`: half a file is none.
    pub fn save(&self, head: &Header, bus: &VehicleInstance, path: &Path) -> Result<()> {
        path.parent().map_or(Ok(()), std::fs::create_dir_all)?;
        let done = self.write(head, &var_names(bus), std::fs::File::create(path)?);
        if done.is_err() {
            let _ = std::fs::remove_file(path);
        }
        done
    }

    /// The recording in `path`, to be shown with `bus`.
    pub fn open(path: &Path, bus: &VehicleInstance) -> Result<Recorder> {
        let f = BufReader::new(std::fs::File::open(path)?);
        Recorder::read(f, &var_names(bus), &bus.state.vars)
    }

    /// The recording as a file. `vars`: the names of the bus's variables in their order.
    pub fn write(&self, head: &Header, vars: &[String], out: impl Write) -> Result<()> {
        let mut out = std::io::BufWriter::new(out);
        let cars: serde_json::Map<String, Value> = self
            .shots
            .iter()
            .flat_map(|s| s.cars.iter().map(|c| c.0))
            .filter_map(|id| {
                let c = self.seen.get(&id)?;
                Some((id.to_string(), json!([c.file, c.paint])))
            })
            .collect();
        let head = json!({
            "version": head.version,
            "map": head.map,
            "map_name": head.map_name,
            "bus": head.bus,
            "bus_name": head.bus_name,
            "vars": vars,
            "cars": cars,
        });
        writeln!(out, "{MAGIC}\n{head}")?;
        let mut z = flate2::write::DeflateEncoder::new(out, flate2::Compression::default());
        let start = self.shots.front().map_or(0.0, |s| s.t);
        let mut before: &[f32] = &[];
        put_n(&mut z, self.shots.len())?;
        for s in &self.shots {
            z.write_all(&(s.t - start).to_le_bytes())?;
            put_n(&mut z, s.bus.len())?;
            for b in &s.bus {
                put_pose(&mut z, b)?;
            }
            // (most variables stand still from one shot to the next)
            let changed: Vec<usize> = (0..s.vars.len())
                .filter(|&k| {
                    before
                        .get(k)
                        .is_none_or(|x| x.to_bits() != s.vars[k].to_bits())
                })
                .collect();
            put_n(&mut z, changed.len())?;
            for k in changed {
                put_n(&mut z, k)?;
                z.write_all(&s.vars[k].to_le_bytes())?;
            }
            before = &s.vars;
            put_n(&mut z, s.cars.len())?;
            for &(id, from, to) in &s.cars {
                z.write_all(&id.to_le_bytes())?;
                put_n(&mut z, to - from)?;
                for p in &s.parts[from..to] {
                    put_pose(&mut z, &super::body(p))?;
                }
            }
        }
        z.finish()?.flush()?;
        Ok(())
    }

    /// A file's recording, for a bus whose variables are now `now` with these names: one the
    /// bus of the recording did not have keeps its value, one this bus lacks is left out.
    pub fn read(input: impl BufRead, names: &[String], now: &[f32]) -> Result<Recorder> {
        let (mut input, head) = head_of(input)?;
        let index: HashMap<&str, usize> = names
            .iter()
            .enumerate()
            .filter(|(_, n)| !n.is_empty())
            .map(|(k, n)| (n.as_str(), k))
            .collect();
        let to: Vec<Option<usize>> = head["vars"]
            .as_array()
            .context("no variables")?
            .iter()
            .map(|n| index.get(n.as_str()?).copied().filter(|&k| k < now.len()))
            .collect();
        ensure!(to.len() <= MOST_VARS, "too many variables");
        let mut out = Recorder::default();
        for (id, c) in head["cars"].as_object().into_iter().flatten() {
            let (Ok(id), Some(file)) = (id.parse(), c[0].as_str()) else {
                continue;
            };
            let paint = c[1].as_str().unwrap_or_default().to_string();
            // (a vehicle, not a way out of the game's folders)
            if file.to_ascii_lowercase().starts_with("vehicles/") && !file.contains("..") {
                let file = file.to_string();
                out.seen.insert(id, Car { file, paint });
            }
        }
        let z = &mut flate2::bufread::DeflateDecoder::new(&mut input).take(MOST);
        let mut vars = now.to_vec();
        for _ in 0..get_n(z, MOST_SHOTS)? {
            let mut shot = Shot {
                t: f64::from_le_bytes(get(z)?),
                ..Default::default()
            };
            let last = out.shots.back().map_or(0.0, |s| s.t);
            ensure!(
                shot.t.is_finite() && shot.t >= last,
                "a time that goes back"
            );
            for _ in 0..get_n(z, 64)? {
                shot.bus.push(get_pose(z)?);
            }
            ensure!(!shot.bus.is_empty(), "a shot without its bus");
            for _ in 0..get_n(z, to.len())? {
                let k = get_n(z, to.len())?;
                let x = f32::from_le_bytes(get(z)?);
                if let Some(k) = to.get(k).copied().flatten() {
                    vars[k] = x;
                }
            }
            shot.vars.clone_from(&vars);
            for _ in 0..get_n(z, MOST_CARS)? {
                let id = u64::from_le_bytes(get(z)?);
                let from = shot.parts.len();
                for _ in 0..get_n(z, 64)? {
                    shot.parts.push(super::part(&get_pose(z)?));
                }
                if shot.parts.len() > from {
                    shot.cars.push((id, from, shot.parts.len()));
                }
            }
            out.shots.push_back(shot);
        }
        ensure!(!out.shots.is_empty(), "nothing recorded");
        Ok(out)
    }

    /// The cars recorded, each with its first place.
    pub fn cars(&self) -> Vec<(u64, Car, DVec3)> {
        let mut first = HashMap::new();
        for s in &self.shots {
            for &(id, from, _) in &s.cars {
                first.entry(id).or_insert(s.parts[from].0);
            }
        }
        let mut out: Vec<_> = (first.into_iter())
            .filter_map(|(id, at)| Some((id, self.seen.get(&id)?.clone(), at)))
            .collect();
        out.sort_by_key(|c| c.0);
        out
    }

    /// Gives the cars other ids; those without one are left out.
    pub fn rename_cars(&mut self, ids: &HashMap<u64, u64>) {
        for s in &mut self.shots {
            s.cars.retain_mut(|c| match ids.get(&c.0) {
                Some(&id) => {
                    c.0 = id;
                    true
                }
                None => false,
            });
        }
    }
}

/// The names of a bus's variables in their order ("" for one without).
pub fn var_names(v: &VehicleInstance) -> Vec<String> {
    let mut out = vec![String::new(); v.state.vars.len()];
    for name in v.ty.program.var_names() {
        let at = v.ty.program.var(&name).map(|k| k as usize);
        if let Some(slot) = at.and_then(|k| out.get_mut(k)) {
            *slot = name;
        }
    }
    out
}

/// What the file at `path` says of itself.
pub fn open(path: &Path) -> Result<Header> {
    header(BufReader::new(std::fs::File::open(path)?))
}

/// What a file says of itself, without its shots.
pub fn header(input: impl BufRead) -> Result<Header> {
    let (_, v) = head_of(input)?;
    let s = |k: &str| v[k].as_str().unwrap_or_default().to_string();
    Ok(Header {
        version: s("version"),
        map: s("map"),
        map_name: s("map_name"),
        bus: s("bus"),
        bus_name: s("bus_name"),
    })
}

fn head_of<R: BufRead>(mut input: R) -> Result<(R, Value)> {
    let mut line = String::new();
    input.by_ref().take(64).read_line(&mut line)?;
    if line.trim_end() != MAGIC {
        bail!("not a replay this game can read: {:?}", line.trim_end());
    }
    line.clear();
    input.by_ref().take(16 << 20).read_line(&mut line)?;
    Ok((input, serde_json::from_str(&line)?))
}

fn put_n(out: &mut impl Write, n: usize) -> std::io::Result<()> {
    out.write_all(&(n as u32).to_le_bytes())
}

fn put_pose(out: &mut impl Write, b: &BodyPose) -> std::io::Result<()> {
    for x in [b.position.x, b.position.y, b.position.z, b.heading] {
        out.write_all(&x.to_le_bytes())?;
    }
    out.write_all(&b.pitch.to_le_bytes())?;
    out.write_all(&b.bank.to_le_bytes())
}

fn get<const N: usize>(input: &mut impl Read) -> std::io::Result<[u8; N]> {
    let mut b = [0; N];
    input.read_exact(&mut b)?;
    Ok(b)
}

fn get_n(input: &mut impl Read, most: usize) -> Result<usize> {
    let n = u32::from_le_bytes(get(input)?) as usize;
    ensure!(n <= most, "{n} of something there are {most} of at most");
    Ok(n)
}

fn get_pose(input: &mut impl Read) -> Result<BodyPose> {
    let mut x = [0.0; 4];
    for x in &mut x {
        *x = f64::from_le_bytes(get(input)?);
    }
    let b = BodyPose {
        position: DVec3::new(x[0], x[1], x[2]),
        heading: x[3],
        pitch: f32::from_le_bytes(get(input)?),
        bank: f32::from_le_bytes(get(input)?),
    };
    let sound = x.iter().all(|x| x.abs() < 1e8) && b.pitch.is_finite() && b.bank.is_finite();
    ensure!(sound, "a place that is none");
    Ok(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(n: &[&str]) -> Vec<String> {
        n.iter().map(|s| s.to_string()).collect()
    }

    fn head() -> Header {
        Header {
            version: "0.3.66".into(),
            map: "maps/M/global.cfg".into(),
            map_name: "Müsterstadt".into(),
            bus: "Vehicles/A/A.bus".into(),
            bus_name: "A 1".into(),
        }
    }

    fn recorded() -> Recorder {
        let pose = |y: f64| BodyPose {
            position: DVec3::new(1.0, y, 3.0),
            heading: 90.0,
            pitch: 0.5,
            bank: -0.5,
        };
        let mut r = Recorder::default();
        for k in 0..20 {
            let y = k as f64;
            r.shots.push_back(Shot {
                t: 100.0 + y * 0.1,
                bus: vec![pose(y), pose(y - 8.0)],
                vars: vec![7.0, k as f32],
                cars: vec![(5, 0, 1), (6, 1, 2)],
                parts: vec![super::super::part(&pose(y + 50.0)); 2],
            });
        }
        let car = |file: &str| Car {
            file: file.into(),
            paint: "Red".into(),
        };
        r.seen.insert(5, car("Vehicles/C/C.ovh"));
        r.seen.insert(6, car("../secret.txt"));
        r
    }

    fn written() -> Vec<u8> {
        let mut out = Vec::new();
        let vars = names(&["door_0", "speed"]);
        recorded().write(&head(), &vars, &mut out).unwrap();
        out
    }

    #[test]
    fn a_recording_comes_back_from_its_file() {
        let file = written();
        assert_eq!(header(&file[..]).unwrap(), head());
        // (the bus has its variables in another order now, and one more)
        let now = names(&["speed", "new", "door_0"]);
        let r = Recorder::read(&file[..], &now, &[0.0, 4.0, 0.0]).unwrap();
        let (from, to) = r.span().unwrap();
        assert!(from == 0.0 && (to - 1.9).abs() < 1e-9);
        let v = r.at(1.0).unwrap();
        assert!((v.bus[1].position.y - 2.0).abs() < 1e-6, "{:?}", v.bus[1]);
        assert_eq!(v.vars, [10.0, 4.0, 7.0]);
        // the car outside the vehicles' folder is not asked for
        let cars = r.cars();
        assert_eq!(cars.len(), 1);
        assert_eq!((cars[0].0, cars[0].1.paint.as_str()), (5, "Red"));
    }

    #[test]
    fn a_header_names_its_file_and_what_is_lacking() {
        let h = Header {
            map_name: "A/B".into(),
            ..head()
        };
        let name = h.file_name(Some((2026, 12, 29, 3_723)));
        assert_eq!(name, "A-B, A 1, 2026-12-29 01.02.03.omsireplay");
        let (map, bus) = ("Maps\\M\\global.cfg", "vehicles/a/a.bus");
        assert_eq!(h.lacks(map, bus, |_| true), None);
        assert_eq!(
            h.lacks("maps/N/global.cfg", bus, |_| true),
            Some(Lacks::OtherMap)
        );
        assert_eq!(
            h.lacks("maps/N/global.cfg", bus, |_| false),
            Some(Lacks::Map)
        );
        assert_eq!(h.lacks(map, "", |_| true), Some(Lacks::OtherBus));
        assert_eq!(h.lacks(map, "", |_| false), Some(Lacks::Bus));
    }

    #[test]
    fn cars_without_a_new_id_are_left_out() {
        let mut r = recorded();
        r.rename_cars(&HashMap::from_iter([(5, 900)]));
        let cars = r.at(100.5).unwrap().cars;
        assert_eq!(cars.keys().copied().collect::<Vec<_>>(), [900]);
    }

    #[test]
    fn a_broken_file_is_an_error_and_no_crash() {
        let file = written();
        let read = |f: &[u8]| Recorder::read(f, &[], &[]);
        // (the last bytes only say that nothing follows)
        for n in 0..file.len() - 16 {
            assert!(read(&file[..n]).is_err(), "cut at {n}");
        }
        assert!(read(b"openOMSI replay 2\n{}\n").is_err());
        let start = file.iter().rposition(|b| *b == b'}').unwrap() + 2;
        for k in start..file.len() {
            let mut bad = file.clone();
            bad[k] ^= 0x55;
            let _ = read(&bad);
        }
    }
}
