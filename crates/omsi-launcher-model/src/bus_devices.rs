//! The equipment fitted into a bus (ticket printers, validators, on-board computers, displays):
//! the `.device` files installed, what is being chosen in the game's panel, and the file that
//! keeps it for each bus (`bus-devices.json`).

use omsi_sim::vehicle::{Fitting, Place};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The kinds of equipment: `[device_kind]` in the file, and the name the player reads. A file
/// without one is of the last.
pub const KINDS: [(&str, &str); 5] = [
    ("printer", "Ticket printer"),
    ("validator", "Validator"),
    ("computer", "On-board computer"),
    ("display", "Passenger display"),
    ("other", "Other equipment"),
];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Choice {
    /// Under the content folders, as `Vehicles/<pack>/<name>.device`.
    pub device: String,
    pub pos: [f32; 3],
    pub turn: f32,
    pub tilt: f32,
    /// The bus's own parts taken out for it.
    pub hidden: Vec<String>,
}

impl Choice {
    pub fn place(&self) -> Place {
        Place {
            pos: self.pos,
            turn: self.turn,
            tilt: self.tilt,
        }
    }
}

fn key(bus: &Path) -> String {
    bus.to_string_lossy()
        .replace('\\', "/")
        .to_ascii_lowercase()
}

type Kept = BTreeMap<String, Vec<Choice>>;

/// The equipment kept for a bus file.
fn saved(store: &Path, bus: &Path) -> Vec<Choice> {
    let mut all: Kept = omsi_launcher_lib::read_json(store).unwrap_or_else(|e| {
        log::warn!("the buses' equipment: {e:#}");
        Kept::new()
    });
    all.remove(&key(bus)).unwrap_or_default()
}

/// The equipment kept for a bus file, as the bus is read with it.
pub fn fittings(store: &Path, root: &Path, bus: &Path) -> Vec<Fitting> {
    let fitting = |c: Choice| Fitting {
        device: omsi_cfg::resolve_path(root, &c.device),
        place: c.place(),
        hidden: c.hidden,
    };
    saved(store, bus).into_iter().map(fitting).collect()
}

fn remember(store: &Path, bus: &Path, choices: &[Choice]) {
    let write = || -> anyhow::Result<()> {
        let mut all: Kept = omsi_launcher_lib::read_json(store)?;
        let before = all.remove(&key(bus)).unwrap_or_default();
        if before == choices {
            return Ok(());
        }
        if !choices.is_empty() {
            all.insert(key(bus), choices.to_vec());
        }
        Ok(omsi_cfg::write_whole(
            store,
            &serde_json::to_vec_pretty(&all)?,
        )?)
    };
    if let Err(e) = write() {
        log::warn!("cannot save the equipment of {}: {e:#}", bus.display());
    }
}

struct Installed {
    /// Its place in [`KINDS`].
    kind: usize,
    name: String,
    /// Under the content folders.
    rel: String,
}

/// The `.device` files of the vehicle folders.
fn installed(root: &Path) -> Vec<Installed> {
    let mut found: BTreeMap<String, Installed> = BTreeMap::new();
    for vehicles in omsi_cfg::mirrored_dirs(&omsi_cfg::resolve_path(root, "Vehicles")) {
        for (pack, is_dir) in omsi_cfg::vfs::list_dir(&vehicles).unwrap_or_default() {
            if !is_dir {
                continue;
            }
            let dir = vehicles.join(&pack);
            for (file, _) in omsi_cfg::vfs::list_dir(&dir).unwrap_or_default() {
                let path = dir.join(&file);
                let device = (path.extension()).is_some_and(|e| e.eq_ignore_ascii_case("device"));
                let read = device.then(|| omsi_vehicle::Vehicle::load(&path).ok());
                let Some(def) = read.flatten() else {
                    continue;
                };
                let (pack, file) = (pack.to_string_lossy(), file.to_string_lossy());
                let rel = format!("Vehicles/{pack}/{file}");
                let name = format!("{} {}", def.manufacturer.trim(), def.type_name.trim());
                let name = match name.trim() {
                    "" => file.into_owned(),
                    n => n.to_string(),
                };
                let kind = def.device_kind.trim();
                let kind = KINDS.iter().position(|(k, _)| k.eq_ignore_ascii_case(kind));
                let kind = kind.unwrap_or(KINDS.len() - 1);
                // (the first folder that has a file is the one the game reads it from)
                (found.entry(rel.to_ascii_lowercase())).or_insert(Installed { kind, name, rel });
            }
        }
    }
    let mut all: Vec<Installed> = found.into_values().collect();
    all.sort_by_key(|d| (d.kind, d.name.to_lowercase()));
    all
}

/// One device in the panel.
pub struct Item {
    pub choice: Choice,
    /// The middle of the sliders.
    pub middle: [f32; 3],
    /// Its number in the bus as it was last read; None: chosen since.
    pub fitted: Option<usize>,
}

/// What the panel shows and changes.
pub struct Editor {
    bus: PathBuf,
    /// Which bus of that file (`Player::uid`); None: the one being read again.
    uid: Option<u64>,
    store: PathBuf,
    installed: Vec<Installed>,
    pub items: Vec<Item>,
    pub selected: usize,
    /// What the bus was last read with.
    fitted: Vec<Choice>,
    /// Where new equipment stands at first: in front of the driver, on the side of the aisle.
    beside_driver: [f32; 3],
    pub driver_right: bool,
    /// The clicks beside the panel take parts out of the bus.
    pub taking_out: bool,
    /// The last click was on a part that stays.
    pub refused: bool,
}

impl Editor {
    pub fn new(store: PathBuf, root: &Path, bus: &omsi_vehicle::Vehicle, uid: u64) -> Self {
        let [x, y, z] = driver(bus);
        let driver_right = x > 0.0;
        let aisle = if driver_right { -0.45 } else { 0.45 };
        let mut e = Self {
            bus: bus.path.clone(),
            uid: Some(uid),
            fitted: saved(&store, &bus.path),
            store,
            installed: installed(root),
            items: Vec::new(),
            selected: 0,
            beside_driver: [x + aisle, y + 0.45, z - 0.45],
            driver_right,
            taking_out: false,
            refused: false,
        };
        e.take_fitted();
        e
    }

    fn take_fitted(&mut self) {
        let items = self.fitted.iter().enumerate().map(|(n, choice)| Item {
            middle: choice.pos,
            choice: choice.clone(),
            fitted: Some(n),
        });
        self.items = items.collect();
    }

    fn of(&self, item: &Item) -> Option<usize> {
        let same = |d: &Installed| d.rel.eq_ignore_ascii_case(&item.choice.device);
        self.installed.iter().position(same)
    }

    /// The kind and the name of a device; the file's name when it is gone.
    pub fn describe<'a>(&'a self, item: &'a Item) -> (&'static str, &'a str) {
        match self.of(item).map(|i| &self.installed[i]) {
            Some(d) => (KINDS[d.kind].1, &d.name),
            None => (KINDS[KINDS.len() - 1].1, &item.choice.device),
        }
    }

    pub fn has_kind(&self, kind: usize) -> bool {
        self.installed.iter().any(|d| d.kind == kind)
    }

    /// Put the first installed device of a kind in.
    pub fn add(&mut self, kind: usize) {
        let Some(d) = self.installed.iter().find(|d| d.kind == kind) else {
            return;
        };
        self.items.push(Item {
            choice: Choice {
                device: d.rel.clone(),
                pos: self.beside_driver,
                ..Default::default()
            },
            middle: self.beside_driver,
            fitted: None,
        });
        self.select(self.items.len() - 1);
    }

    pub fn select(&mut self, item: usize) {
        self.selected = item;
        (self.taking_out, self.refused) = (false, false);
    }

    /// Take the selected device out again: the parts of the bus come back.
    pub fn remove(&mut self) {
        if self.selected < self.items.len() {
            self.items.remove(self.selected);
            self.select(self.selected.saturating_sub(1));
        }
    }

    pub fn current(&mut self) -> Option<&mut Item> {
        self.items.get_mut(self.selected)
    }

    /// Whether the panel is about the bus driven now.
    pub fn is_about(&mut self, bus: &Path, uid: u64) -> bool {
        self.bus == bus && *self.uid.get_or_insert(uid) == uid
    }

    /// The next or the previous installed device of the selected one's kind.
    pub fn step(&mut self, forward: bool) {
        let Some(at) = self.items.get(self.selected).and_then(|i| self.of(i)) else {
            return;
        };
        let kind = self.installed[at].kind;
        let alike = |d: &&Installed| d.kind == kind;
        let before = self.installed[..at].iter();
        let after = self.installed[at + 1..].iter();
        let next = if forward {
            after.chain(before).find(alike)
        } else {
            before.rev().chain(after.rev()).find(alike)
        };
        if let Some(rel) = next.map(|d| d.rel.clone()) {
            self.items[self.selected].choice.device = rel;
        }
    }

    /// A part was clicked: its files and its middle (`VehicleType::part_to_take_out`). The
    /// device goes where the first one was.
    pub fn take_out(&mut self, part: Option<(Vec<String>, [f32; 3])>) {
        self.refused = part.is_none();
        let (Some((files, middle)), Some(item)) = (part, self.current()) else {
            return;
        };
        if item.choice.hidden.is_empty() {
            (item.choice.pos, item.middle) = (middle, middle);
        }
        for f in files {
            if !item.choice.hidden.contains(&f) {
                item.choice.hidden.push(f);
            }
        }
    }

    /// Keep the choices: the bus is read again with them.
    pub fn fit(&mut self) {
        (self.taking_out, self.uid) = (false, None);
        self.fitted = self.items.iter().map(|i| i.choice.clone()).collect();
        self.take_fitted();
        remember(&self.store, &self.bus, &self.fitted);
    }

    /// Keep where the fitted devices were moved to; what was chosen without fitting it is
    /// forgotten.
    pub fn close(mut self) {
        for item in self.items {
            let Some(old) = item.fitted.and_then(|n| self.fitted.get_mut(n)) else {
                continue;
            };
            if old.device == item.choice.device && old.hidden == item.choice.hidden {
                *old = item.choice;
            }
        }
        remember(&self.store, &self.bus, &self.fitted);
    }
}

/// Where the driver's eyes are.
fn driver(bus: &omsi_vehicle::Vehicle) -> [f32; 3] {
    let camera = (bus.cameras_driver.get(bus.camera_std)).or(bus.cameras_driver.first());
    camera.map_or([-0.6, 5.0, 2.0], |c| c.pos)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bus_keeps_the_equipment_fitted_and_where_it_was_moved_to() {
        let dir = std::env::temp_dir().join(format!("oo_bus_devices_{}", std::process::id()));
        std::fs::create_dir_all(dir.join("Vehicles/Pack")).unwrap();
        for (file, kind) in [("p1", "printer"), ("p2", "Printer"), ("v", "validator")] {
            let text = format!("[friendlyname]\nACME\n{file}\n\n[device_kind]\n{kind}\n");
            std::fs::write(dir.join(format!("Vehicles/Pack/{file}.device")), text).unwrap();
        }
        std::fs::write(dir.join("Vehicles/Pack/other.txt"), "").unwrap();
        let store = dir.join("bus-devices.json");
        let bus = omsi_vehicle::Vehicle {
            path: dir.join("Vehicles/Bus/a.bus"),
            ..Default::default()
        };
        let open = || Editor::new(store.clone(), &dir, &bus, 7);
        let names = |e: &Editor| -> Vec<String> {
            let name = |i| format!("{} {}", e.describe(i).0, e.describe(i).1);
            e.items.iter().map(name).collect()
        };

        let mut e = open();
        assert!(e.has_kind(0) && e.has_kind(1) && !e.has_kind(2));
        e.add(2);
        assert!(e.items.is_empty());
        e.add(0);
        e.step(true);
        e.add(1);
        e.step(true);
        assert_eq!(names(&e), ["Ticket printer ACME p2", "Validator ACME v"]);
        e.select(0);
        e.step(false);
        e.take_out(None);
        assert!(e.refused);
        let part = |files: &[&str], at| {
            let files = files.iter().map(|f| f.to_string()).collect();
            Some((files, at))
        };
        e.take_out(part(&["old.o3d", "key.o3d"], [0.1, 5.0, 1.2]));
        e.take_out(part(&["old.o3d"], [9.0; 3]));
        assert_eq!(e.items[0].choice.pos, [0.1, 5.0, 1.2]);
        e.fit();
        e.items[1].choice.turn = 20.0;
        e.add(1);
        e.close();
        let f = fittings(&store, &dir, &bus.path);
        assert_eq!(f.len(), 2, "the third was not fitted");
        assert_eq!(f[0].hidden, ["old.o3d", "key.o3d"]);
        assert_eq!(f[1].place.turn, 20.0);
        assert!(f.iter().all(|f| f.device.is_file()));

        let mut e = open();
        assert_eq!(names(&e), ["Ticket printer ACME p1", "Validator ACME v"]);
        assert!(e.is_about(&bus.path, 7) && !e.is_about(&bus.path, 8));
        e.remove();
        e.remove();
        e.fit();
        assert!(fittings(&store, &dir, &bus.path).is_empty());
        assert!(e.is_about(&bus.path, 8), "read again");
        assert!(!e.is_about(&bus.path, 9));

        std::fs::write(&store, "{ damaged").unwrap();
        let mut e = open();
        e.add(0);
        e.fit();
        e.close();
        assert_eq!(fittings(&store, &dir, &bus.path).len(), 1);
        let aside = dir.join("bus-devices.json.damaged");
        assert_eq!(std::fs::read_to_string(aside).unwrap(), "{ damaged");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
