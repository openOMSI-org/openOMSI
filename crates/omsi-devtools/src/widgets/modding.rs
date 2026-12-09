//! The tools for those who build buses: the bus's script variables (watched, set, held),
//! the overlays of its files over the picture, its mirrors moved while it drives, and its
//! files read again when they change. The reading itself is the game's (`reload <what>`);
//! what is kept here is the watch list, the files looked at and what was done.

use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};

use glam::Vec2;
use omsi_ui::kit::{ButtonKind, Ui};
use omsi_ui::paint::Align;
use omsi_ui::theme::th;
use omsi_ui::{Rect, Weight};

use super::bus_overlay::{self, PartFiles};
use super::{Ctx, LINE, PX, empty, heading};
use crate::commands::{assignment, fail, say};
use crate::{Bus, DevTools, World};

/// At most this many variables are listed for a search (a bus has thousands).
const LISTED: usize = 300;
const ROW: f32 = 34.0;

/// What is read again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// paths.cfg and `[passengercabin]`.
    Paths,
    Sound,
    /// The `.bus` file: physics, cameras, mirrors, bounding box.
    Bus,
    /// model.cfg, softly.
    Model,
    Constfiles,
    /// A script or a variable list: not read again (the bus must be placed anew), only said.
    Scripts,
}

impl Kind {
    pub const BUTTONS: [(Kind, &'static str); 5] = [
        (Kind::Paths, "paths.cfg and passenger cabin"),
        (Kind::Sound, "sound.cfg"),
        (Kind::Bus, ".bus (physics, cameras, mirrors, box)"),
        (Kind::Model, "model.cfg (animations, lights)"),
        (Kind::Constfiles, "constfiles"),
    ];

    pub fn from_name(s: &str) -> Option<Kind> {
        Some(match s {
            "paths" | "cabin" => Kind::Paths,
            "sound" => Kind::Sound,
            "bus" => Kind::Bus,
            "model" => Kind::Model,
            "const" | "constfiles" => Kind::Constfiles,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Kind::Paths => "paths",
            Kind::Sound => "sound",
            Kind::Bus => "bus",
            Kind::Model => "model",
            Kind::Constfiles => "const",
            Kind::Scripts => "scripts",
        }
    }

    pub fn label(self) -> &'static str {
        Kind::BUTTONS
            .iter()
            .find(|b| b.0 == self)
            .map_or("scripts", |b| b.1)
    }
}

/// The definitions of the bus's parts, front first.
pub fn part_defs(v: &omsi_sim::VehicleInstance) -> Vec<&omsi_vehicle::Vehicle> {
    std::iter::once(&v.ty.def)
        .chain(v.trailers.iter().map(|t| &t.ty.def))
        .collect()
}

fn modified(p: &Path) -> Option<SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

/// The files of the bus that are looked at for changes (loose files: one in an archive does
/// not change while the game runs).
pub fn watched_files(v: &omsi_sim::VehicleInstance) -> Vec<(Kind, PathBuf, Option<SystemTime>)> {
    let mut out: Vec<(Kind, PathBuf)> = Vec::new();
    for def in part_defs(v) {
        let at = |rel: &Option<String>| rel.as_ref().map(|r| omsi_cfg::resolve_path(def.dir(), r));
        out.push((Kind::Bus, def.path.clone()));
        out.extend(at(&def.paths).map(|p| (Kind::Paths, p)));
        out.extend(at(&def.passenger_cabin).map(|p| (Kind::Paths, p)));
        out.extend(at(&def.sound).map(|p| (Kind::Sound, p)));
        out.extend(at(&def.model).map(|p| (Kind::Model, p)));
    }
    let s = &v.ty.def.scripts;
    out.extend(s.constfiles.iter().map(|p| (Kind::Constfiles, p.clone())));
    out.extend(
        s.scripts
            .iter()
            .chain(&s.varlists)
            .chain(&s.stringvarlists)
            .map(|p| (Kind::Scripts, p.clone())),
    );
    out.sort_by(|a, b| a.1.cmp(&b.1));
    out.dedup_by(|a, b| a.1 == b.1);
    out.into_iter()
        .filter(|(_, p)| p.is_file())
        .map(|(k, p)| {
            let t = modified(&p);
            (k, p, t)
        })
        .collect()
}

/// A variable on the watch list: its name, whether it is a string variable, and the value
/// it is held at (None: it goes as the scripts make it).
#[derive(Clone, Debug, PartialEq)]
pub struct Watch {
    pub name: String,
    pub string: bool,
    pub hold: Option<String>,
}

/// Where the watch lists are kept: `~/.openomsi/devtools/<bus file>.watch`.
fn watch_file(bus: &Path) -> Option<PathBuf> {
    let name = bus.file_name()?.to_string_lossy().to_string();
    Some(crate::data_dir().join(format!("{name}.watch")))
}

/// A watch list as its file has it: a name per line, a string variable's after `$`.
pub fn parse_watch(text: &str) -> Vec<Watch> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| {
            let (name, string) = name_of(l);
            Watch {
                name,
                string,
                hold: None,
            }
        })
        .collect()
}

pub fn watch_text(list: &[Watch]) -> String {
    let mut out = String::from(
        "# openOMSI developer tools: the variables watched for this bus ($: a string variable)\n",
    );
    for w in list {
        out.push_str(&format!("{}{}\n", if w.string { "$" } else { "" }, w.name));
    }
    out
}

/// `$name` is a string variable.
fn name_of(s: &str) -> (String, bool) {
    match s.strip_prefix('$') {
        Some(n) => (n.trim().to_string(), true),
        None => (s.trim().to_string(), false),
    }
}

pub struct Modding {
    /// The bus the watch list and the files are of.
    pub bus: PathBuf,
    pub watch: Vec<Watch>,
    /// The watched variable being edited, and the value typed for it.
    pub selected: Option<usize>,
    pub edit: String,
    /// The search through all the variables.
    pub filter: String,
    pub mirror: usize,
    /// The files of each part of the bus the overlays show (front first).
    pub parts: Vec<PartFiles>,
    /// The files looked at for changes: (what they are, file, when it was last changed).
    pub files: Vec<(Kind, PathBuf, Option<SystemTime>)>,
    pub auto_reload: bool,
    last_check: Instant,
    /// What was done last, newest last.
    pub messages: Vec<String>,
    /// A script or a variable list changed: the constfiles wait for the bus to be placed
    /// anew too (compiled again they would bring the changed scripts along).
    pub scripts_changed: bool,
}

impl Default for Modding {
    fn default() -> Self {
        Modding {
            bus: PathBuf::new(),
            watch: Vec::new(),
            selected: None,
            edit: String::new(),
            filter: String::new(),
            mirror: 0,
            parts: Vec::new(),
            files: Vec::new(),
            auto_reload: true,
            last_check: Instant::now(),
            messages: Vec::new(),
            scripts_changed: false,
        }
    }
}

impl Modding {
    /// Follow the player's bus: a new one brings its own watch list and files.
    pub fn sync(&mut self, v: Option<&omsi_sim::VehicleInstance>) {
        let same = match v {
            Some(v) => v.ty.def.path == self.bus,
            None => self.bus.as_os_str().is_empty(),
        };
        if same {
            return;
        }
        self.bus = v.map(|v| v.ty.def.path.clone()).unwrap_or_default();
        self.watch = watch_file(&self.bus)
            .and_then(|f| std::fs::read_to_string(f).ok())
            .map(|t| parse_watch(&t))
            .unwrap_or_default();
        self.selected = None;
        self.scripts_changed = false;
        match v {
            Some(v) => self.refresh(v),
            None => {
                self.parts.clear();
                self.files.clear();
            }
        }
    }

    /// The overlays' files and the files looked at, as the bus has them now (after a
    /// reload).
    pub fn refresh(&mut self, v: &omsi_sim::VehicleInstance) {
        self.parts = part_defs(v).iter().map(|d| PartFiles::load(d)).collect();
        self.files = watched_files(v);
    }

    /// Once a second: the kinds of files that changed and are to be read again.
    pub fn changed_files(&mut self) -> Vec<Kind> {
        if self.last_check.elapsed().as_secs_f32() < 1.0 {
            return Vec::new();
        }
        self.last_check = Instant::now();
        let mut changed: Vec<Kind> = Vec::new();
        for (kind, path, when) in self.files.iter_mut() {
            let now = modified(path);
            if now != *when {
                *when = now;
                if !changed.contains(kind) {
                    changed.push(*kind);
                }
            }
        }
        if !self.auto_reload {
            return Vec::new();
        }
        if changed.contains(&Kind::Scripts) {
            self.scripts_changed = true;
            self.say("a script or a variable list changed: place the bus anew to run it");
            changed.retain(|k| *k != Kind::Constfiles && *k != Kind::Scripts);
        }
        changed
    }

    pub fn say(&mut self, msg: impl Into<String>) {
        let msg = msg.into();
        crate::logbus::push(crate::logbus::Level::Info, "devtools", &msg);
        self.messages.push(msg);
        if self.messages.len() > 12 {
            self.messages.remove(0);
        }
    }

    fn save_watch(&self) {
        let Some(f) = watch_file(&self.bus) else {
            return;
        };
        let _ = std::fs::create_dir_all(f.parent().unwrap_or(&f));
        if let Err(e) = std::fs::write(&f, watch_text(&self.watch)) {
            log::warn!("devtools: {}: {e}", f.display());
        }
    }

    /// Put `name` on the watch list (once) and choose it.
    pub fn add_watch(&mut self, name: &str, string: bool) -> usize {
        let k = match self
            .watch
            .iter()
            .position(|w| w.name.eq_ignore_ascii_case(name) && w.string == string)
        {
            Some(k) => k,
            None => {
                self.watch.push(Watch {
                    name: name.to_string(),
                    string,
                    hold: None,
                });
                self.save_watch();
                self.watch.len() - 1
            }
        };
        self.selected = Some(k);
        k
    }

    pub fn remove_watch(&mut self, k: usize) {
        if k < self.watch.len() {
            self.watch.remove(k);
            self.selected = None;
            self.save_watch();
        }
    }

    /// The variables held, written into the bus (the game calls it before its scripts run
    /// and after: what the scripts make of them in between is not seen).
    pub fn apply_holds(&self, v: &mut omsi_sim::VehicleInstance) {
        for w in &self.watch {
            if let Some(h) = &w.hold {
                set_value(v, &w.name, w.string, h);
            }
        }
    }

    pub fn holds_any(&self) -> bool {
        self.watch.iter().any(|w| w.hold.is_some())
    }
}

/// Set variable `name` of `v` to the text `value` (a number for a numeric one); false when
/// the bus has no such variable or the text is no number.
pub fn set_value(v: &mut omsi_sim::VehicleInstance, name: &str, string: bool, value: &str) -> bool {
    if string {
        match v.ty.program.str_var(name) {
            Some(i) => {
                if let Some(s) = v.state.str_vars.get_mut(i as usize) {
                    if s != value {
                        *s = value.to_string();
                    }
                }
                true
            }
            None => false,
        }
    } else {
        match value
            .trim()
            .replace(',', ".")
            .parse::<f32>()
            .ok()
            .filter(|x| x.is_finite())
        {
            Some(x) => v.set_var(name, x),
            None => false,
        }
    }
}

/// A variable's value as the lists show it.
pub fn shown(v: f32) -> String {
    if v.fract() == 0.0 && v.abs() < 1e7 {
        format!("{v:.0}")
    } else {
        format!("{v:.4}")
    }
}

pub fn value_of(v: Option<&omsi_sim::VehicleInstance>, name: &str, string: bool) -> String {
    let Some(v) = v else { return "-".into() };
    if string {
        match v
            .ty
            .program
            .str_var(name)
            .and_then(|i| v.state.str_vars.get(i as usize))
        {
            Some(s) => format!("\"{s}\""),
            None => "(none)".into(),
        }
    } else {
        v.var(name).map(shown).unwrap_or_else(|| "(none)".into())
    }
}

/// A mirror camera as it has been moved and turned, as the `.bus` would give it: the
/// `[add_camera_reflexion_2]` block (position, distance, field of view, yaw, pitch,
/// radius).
pub fn mirror_block(b: &Bus, i: usize) -> Option<String> {
    let c = b.vehicle.ty.def.cameras_reflexion.get(i)?;
    let c = omsi_scene::camera_util::adjusted(
        c,
        b.mirror_shifts.get(i).copied().unwrap_or([0.0; 3]),
        b.mirror_fovs.get(i).copied().unwrap_or(0.0),
    );
    let off = b.mirror_offsets.get(i).copied().unwrap_or([0.0; 2]);
    let n = |v: f32| {
        let s = format!("{v:.3}");
        let s = s.trim_end_matches('0').trim_end_matches('.').to_string();
        if s == "-0" { "0".to_string() } else { s }
    };
    Some(format!(
        "[add_camera_reflexion_2]\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n",
        n(c.pos[0]),
        n(c.pos[1]),
        n(c.pos[2]),
        n(c.dist),
        n(c.fov),
        n(c.yaw + off[0]),
        n(c.pitch + off[1]),
        n(c.extra.unwrap_or(0.0)),
    ))
}

/// Mirror `i` moved by `shift` (m, bus frame), turned by `turn` (yaw, pitch degrees) and
/// widened by `dfov` degrees, from what the `.bus` gives.
pub fn adjust_mirror(b: &mut Bus, i: usize, shift: [f32; 3], turn: [f32; 2], dfov: f32) {
    let n = b.vehicle.ty.def.cameras_reflexion.len();
    if i >= n {
        return;
    }
    b.mirror_shifts
        .resize(n.max(b.mirror_shifts.len()), [0.0; 3]);
    b.mirror_offsets
        .resize(n.max(b.mirror_offsets.len()), [0.0; 2]);
    b.mirror_fovs.resize(n.max(b.mirror_fovs.len()), 0.0);
    b.mirror_shifts[i] = shift;
    b.mirror_offsets[i] = turn;
    b.mirror_fovs[i] = dfov;
    *b.mirrors_dirty = true;
}

// --- the console's bus.* ------------------------------------------------------------------

pub fn command(d: &mut DevTools, world: &mut World, name: &str, args: &[String], rest: &str) {
    let m = &mut d.modding;
    let bus = world.bus.as_mut();
    match name {
        "bus.watch" => {
            let (n, s) = name_of(rest);
            if n.is_empty() {
                return fail("bus.watch <name|$name>");
            }
            m.add_watch(&n, s);
            say(&format!("watching {}{n}", if s { "$" } else { "" }));
        }
        "bus.unwatch" => {
            let (n, s) = name_of(rest);
            match m
                .watch
                .iter()
                .position(|w| w.name.eq_ignore_ascii_case(&n) && w.string == s)
            {
                Some(k) => m.remove_watch(k),
                None => fail(&format!("{rest} is not watched")),
            }
        }
        "bus.set" | "bus.hold" => {
            let Some((n, v)) = assignment(rest) else {
                return fail(&format!("{name} <name>=<value>"));
            };
            let (n, s) = name_of(&n);
            let Some(b) = bus else {
                return fail("no bus of one's own");
            };
            if !set_value(b.vehicle, &n, s, &v) {
                return fail(&format!("the bus has no variable {n}, or {v} is no number"));
            }
            let k = m.add_watch(&n, s);
            if name == "bus.hold" {
                m.watch[k].hold = Some(v.clone());
                say(&format!("{n} held at {v}"));
            } else {
                say(&format!("{n} = {v}"));
            }
        }
        "bus.release" => {
            let (n, s) = name_of(rest);
            match m
                .watch
                .iter_mut()
                .find(|w| w.name.eq_ignore_ascii_case(&n) && w.string == s)
            {
                Some(w) => {
                    w.hold = None;
                    say(&format!("{n} let go"));
                }
                None => fail(&format!("{rest} is not watched")),
            }
        }
        "bus.vars" => {
            let Some(b) = bus else {
                return fail("no bus of one's own");
            };
            let (q, strings) = name_of(&rest.to_ascii_lowercase());
            let prog = &b.vehicle.ty.program;
            let names = if strings {
                &prog.str_var_names
            } else {
                &prog.var_names
            };
            let mut n = 0;
            for v in names.iter().filter(|v| v.to_ascii_lowercase().contains(&q)) {
                if n < 400 {
                    say(&format!(
                        "{v:<36} {}",
                        value_of(Some(b.vehicle), v, strings)
                    ));
                }
                n += 1;
            }
            say(&format!("{n} variables"));
        }
        "bus.mirror" => {
            let i = args
                .first()
                .and_then(|x| x.parse::<usize>().ok())
                .unwrap_or(0);
            let v: Vec<f32> = args
                .get(1)
                .map(String::as_str)
                .unwrap_or("")
                .split(',')
                .filter_map(|x| x.trim().parse().ok())
                .collect();
            let Some(b) = bus else {
                return fail("no bus of one's own");
            };
            m.mirror = i;
            if v.len() != 6 {
                return fail("bus.mirror <n> <dx>,<dy>,<dz>,<dyaw>,<dpitch>,<dfov>");
            }
            adjust_mirror(b, i, [v[0], v[1], v[2]], [v[3], v[4]], v[5]);
        }
        "bus.mirror_block" => {
            let i = args
                .first()
                .and_then(|x| x.parse::<usize>().ok())
                .unwrap_or(m.mirror);
            match bus.and_then(|b| mirror_block(b, i)) {
                Some(block) => {
                    say(&block);
                    d.clipboard = Some(block);
                }
                None => fail(&format!("no mirror {i}")),
            }
        }
        "bus.overlay" => match rest {
            "all" | "none" => {
                for k in bus_overlay::KEYS {
                    let _ = d.vars.set(
                        &format!("ov.bus.{k}"),
                        if rest == "all" { "1" } else { "0" },
                    );
                }
            }
            k if bus_overlay::KEYS.contains(&k) => {
                let _ = d.vars.toggle(&format!("ov.bus.{k}"));
            }
            k => fail(&format!(
                "no overlay {k} (one of {})",
                bus_overlay::KEYS.join(", ")
            )),
        },
        "bus.auto_reload" => {
            m.auto_reload = match rest {
                "on" | "1" => true,
                "off" | "0" => false,
                _ => !m.auto_reload,
            };
            say(&format!(
                "bus files read again when they change: {}",
                if m.auto_reload { "on" } else { "off" }
            ));
        }
        _ => fail(&format!("unknown command {name}")),
    }
}

// --- the widgets ---------------------------------------------------------------------------

fn bus_line(ui: &mut Ui, c: &Ctx, r: Rect, y: &mut f32) {
    let name = c
        .world
        .bus
        .as_ref()
        .map(|b| {
            b.vehicle
                .ty
                .def
                .path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string()
        })
        .unwrap_or_else(|| "no bus of one's own".into());
    ui.text_in(
        &name,
        Rect::new(r.x, *y, r.w, 18.0),
        12.0,
        Weight::Regular,
        th().text_dim,
        Align::Left,
    );
    *y += 22.0;
}

/// The watch list (click a line to edit it), the chosen variable's value, and the search
/// through all of them.
pub fn variables(ui: &mut Ui, c: &mut Ctx, r: Rect) {
    let mut y = r.y;
    bus_line(ui, c, r, &mut y);
    let m = &mut *c.modding;
    heading(ui, r, &mut y, "Watched");
    let watch_h = (m.watch.len().max(1) as f32 * LINE).min(r.h * 0.4);
    let mut remove = None;
    let mut choose = None;
    {
        let pv = c.world.bus.as_ref().map(|b| &*b.vehicle);
        let (watch, selected) = (&m.watch, m.selected);
        ui.scroll_area(
            "bv-watch",
            Rect::new(r.x, y, r.w, watch_h),
            &mut |ui, area| {
                if watch.is_empty() {
                    ui.text_in(
                        "Nothing watched: pick variables from the list below",
                        Rect::new(area.x, area.y, area.w, LINE),
                        PX,
                        Weight::Regular,
                        th().text_faint,
                        Align::Left,
                    );
                    return LINE;
                }
                for (k, w) in watch.iter().enumerate() {
                    let row = Rect::new(area.x, area.y + k as f32 * LINE, area.w - 8.0, LINE - 2.0);
                    if !ui.rect_visible(row) {
                        continue;
                    }
                    if ui.row(
                        &format!("bv-w{k}"),
                        Rect::new(row.x, row.y, row.w - 28.0, row.h),
                        selected == Some(k),
                    ) {
                        choose = Some(k);
                    }
                    let name = if w.string {
                        format!("${}", w.name)
                    } else {
                        w.name.clone()
                    };
                    ui.text_in(
                        &name,
                        Rect::new(row.x + 8.0, row.y, row.w * 0.55, row.h),
                        12.5,
                        Weight::Medium,
                        th().text,
                        Align::Left,
                    );
                    let held = if w.hold.is_some() { "  [held]" } else { "" };
                    let colour = if w.hold.is_some() {
                        th().accent
                    } else {
                        th().text_soft
                    };
                    ui.text_in(
                        &format!("{}{held}", value_of(pv, &w.name, w.string)),
                        Rect::new(row.x + row.w * 0.55, row.y, row.w * 0.45 - 34.0, row.h),
                        12.5,
                        Weight::Regular,
                        colour,
                        Align::Right,
                    );
                    if ui.icon_button(
                        &format!("bv-wx{k}"),
                        Vec2::new(row.right() - 12.0, row.center().y),
                        10.0,
                        "close",
                        "Stop watching",
                    ) {
                        remove = Some(k);
                    }
                }
                watch.len() as f32 * LINE
            },
        );
    }
    y += watch_h + 8.0;
    if let Some(k) = choose {
        m.selected = Some(k);
        let pv = c.world.bus.as_ref().map(|b| &*b.vehicle);
        m.edit = value_of(pv, &m.watch[k].name, m.watch[k].string)
            .trim_matches('"')
            .to_string();
    }
    if let Some(k) = remove {
        m.remove_watch(k);
    }
    // the chosen one: a value to set it to, once or held
    if let Some(k) = m.selected.filter(|k| *k < m.watch.len()) {
        let w = m.watch[k].clone();
        let field = Rect::new(r.x, y, r.w - 150.0, 30.0);
        ui.text_input(
            "bv-edit",
            field,
            &mut m.edit,
            &format!("Value of {}", w.name),
            None,
        );
        let prefix = if w.string { "$" } else { "" };
        if ui.button(
            "bv-set",
            Rect::new(field.right() + 6.0, y, 66.0, 30.0),
            "Set",
            None,
            ButtonKind::Normal,
        ) {
            c.run.push(format!(
                "bus.set {prefix}{}={}",
                w.name,
                crate::vars::quote(m.edit.trim())
            ));
        }
        let (label, kind) = if w.hold.is_some() {
            ("Let go", ButtonKind::Primary)
        } else {
            ("Hold", ButtonKind::Normal)
        };
        if ui.button(
            "bv-hold",
            Rect::new(field.right() + 78.0, y, 72.0, 30.0),
            label,
            None,
            kind,
        ) {
            c.run.push(match w.hold {
                Some(_) => format!("bus.release {prefix}{}", w.name),
                None => format!(
                    "bus.hold {prefix}{}={}",
                    w.name,
                    crate::vars::quote(m.edit.trim())
                ),
            });
        }
        y += 40.0;
    }
    heading(ui, r, &mut y, "All variables");
    ui.text_input(
        "bv-filter",
        Rect::new(r.x, y, r.w, 30.0),
        &mut m.filter,
        "Search variables ($ for string variables)",
        Some("search"),
    );
    y += 38.0;
    let Some(b) = c.world.bus.as_ref() else {
        empty(ui, Rect::new(r.x, y, r.w, LINE), "No bus of one's own");
        return;
    };
    let v = &*b.vehicle;
    let prog = &v.ty.program;
    let (q, strings) = name_of(&m.filter.trim().to_ascii_lowercase());
    let names: &[String] = if strings {
        &prog.str_var_names
    } else {
        &prog.var_names
    };
    let found: Vec<&String> = names
        .iter()
        .filter(|n| q.is_empty() || n.to_ascii_lowercase().contains(&q))
        .take(LISTED)
        .collect();
    let mut add = None;
    ui.scroll_area(
        "bv-all",
        Rect::new(r.x, y, r.w, (r.bottom() - y).max(LINE)),
        &mut |ui, area| {
            for (k, n) in found.iter().enumerate() {
                let row = Rect::new(area.x, area.y + k as f32 * LINE, area.w - 8.0, LINE - 2.0);
                if !ui.rect_visible(row) {
                    continue;
                }
                if ui.row(&format!("bv-a{k}"), row, false) {
                    add = Some(n.to_string());
                }
                ui.text_in(
                    n,
                    Rect::new(row.x + 8.0, row.y, row.w * 0.6, row.h),
                    12.5,
                    Weight::Regular,
                    th().text_soft,
                    Align::Left,
                );
                ui.text_in(
                    &value_of(Some(v), n, strings),
                    Rect::new(row.x + row.w * 0.6, row.y, row.w * 0.4 - 8.0, row.h),
                    12.5,
                    Weight::Regular,
                    th().text_dim,
                    Align::Right,
                );
            }
            found.len() as f32 * LINE
        },
    );
    if let Some(n) = add {
        m.add_watch(&n, strings);
        m.edit = value_of(Some(v), &n, strings).trim_matches('"').to_string();
    }
}

pub fn overlays(ui: &mut Ui, c: &mut Ctx, r: Rect) {
    let mut y = r.y;
    for (k, name) in bus_overlay::NAMES.iter().enumerate() {
        let var = format!("ov.bus.{}", bus_overlay::KEYS[k]);
        super::var_control(ui, c.vars, &var, name, Rect::new(r.x, y, r.w, ROW - 6.0));
        y += ROW - 4.0;
    }
    y += 8.0;
    let half = (r.w - 8.0) * 0.5;
    if ui.button(
        "bo-all",
        Rect::new(r.x, y, half, 30.0),
        "All",
        None,
        ButtonKind::Normal,
    ) {
        c.run.push("bus.overlay all".into());
    }
    if ui.button(
        "bo-none",
        Rect::new(r.x + half + 8.0, y, half, 30.0),
        "None",
        None,
        ButtonKind::Normal,
    ) {
        c.run.push("bus.overlay none".into());
    }
}

pub fn mirror_list(ui: &mut Ui, cams: &[omsi_vehicle::Camera], mirror: &mut usize, r: Rect) {
    ui.scroll_area("mi-list", r, &mut |ui, area| {
        for (k, c) in cams.iter().enumerate() {
            let row = Rect::new(area.x, area.y + k as f32 * LINE, area.w - 8.0, LINE - 2.0);
            if !ui.rect_visible(row) {
                continue;
            }
            if ui.row(&format!("mi-{k}"), row, *mirror == k) {
                *mirror = k;
            }
            ui.text_in(
                &format!(
                    "{k}   {:.2}, {:.2}, {:.2}   yaw {:.0}  pitch {:.0}  fov {:.0}",
                    c.pos[0], c.pos[1], c.pos[2], c.yaw, c.pitch, c.fov
                ),
                row.pad(8.0, 0.0),
                PX,
                Weight::Regular,
                th().text_soft,
                Align::Left,
            );
        }
        cams.len() as f32 * LINE
    });
}

pub fn mirrors(ui: &mut Ui, c: &mut Ctx, r: Rect) {
    let mut y = r.y;
    let Some(b) = c.world.bus.as_mut() else {
        return empty(ui, r, "No bus of one's own");
    };
    let n = b.vehicle.ty.def.cameras_reflexion.len();
    if n == 0 {
        return empty(ui, r, "This bus has no mirrors");
    }
    let m = &mut *c.modding;
    m.mirror = m.mirror.min(n - 1);
    let list_h = n.min(8) as f32 * LINE;
    mirror_list(
        ui,
        &b.vehicle.ty.def.cameras_reflexion,
        &mut m.mirror,
        Rect::new(r.x, y, r.w, list_h),
    );
    y += list_h + 8.0;
    let i = m.mirror;
    let mut shift = b.mirror_shifts.get(i).copied().unwrap_or([0.0; 3]);
    let mut turn = b.mirror_offsets.get(i).copied().unwrap_or([0.0; 2]);
    let mut dfov = b.mirror_fovs.get(i).copied().unwrap_or(0.0);
    let mut changed = false;
    let metres = |v: f32| format!("{v:+.2} m");
    let deg = |v: f32| format!("{v:+.1} deg");
    for (k, (label, v)) in ["Across", "Along", "Up"]
        .into_iter()
        .zip(shift.iter_mut())
        .enumerate()
    {
        changed |= ui.slider(
            &format!("mi-s{k}"),
            Rect::new(r.x, y, r.w, ROW - 4.0),
            v,
            -0.5,
            0.5,
            0.01,
            label,
            &metres,
        );
        y += ROW;
    }
    for (k, (label, v)) in ["Turn", "Tilt"]
        .into_iter()
        .zip(turn.iter_mut())
        .enumerate()
    {
        changed |= ui.slider(
            &format!("mi-t{k}"),
            Rect::new(r.x, y, r.w, ROW - 4.0),
            v,
            -30.0,
            30.0,
            0.25,
            label,
            &deg,
        );
        y += ROW;
    }
    changed |= ui.slider(
        "mi-f",
        Rect::new(r.x, y, r.w, ROW - 4.0),
        &mut dfov,
        -30.0,
        30.0,
        0.5,
        "Field of view",
        &deg,
    );
    y += ROW + 4.0;
    if changed {
        adjust_mirror(b, i, shift, turn, dfov);
    }
    let half = (r.w - 8.0) * 0.5;
    if ui.button(
        "mi-copy",
        Rect::new(r.x, y, half, 32.0),
        "Copy the block",
        Some("content_copy"),
        ButtonKind::Primary,
    ) {
        c.clipboard = mirror_block(b, i);
        m.say(format!(
            "mirror {i}: its [add_camera_reflexion_2] block copied"
        ));
    }
    if ui.button(
        "mi-reset",
        Rect::new(r.x + half + 8.0, y, half, 32.0),
        "As the bus has it",
        None,
        ButtonKind::Normal,
    ) {
        adjust_mirror(b, i, [0.0; 3], [0.0; 2], 0.0);
    }
    y += 42.0;
    if let Some(block) = mirror_block(b, i) {
        for line in block.lines() {
            ui.text_in(
                line,
                Rect::new(r.x + 4.0, y, r.w, 18.0),
                PX,
                Weight::Regular,
                th().text_soft,
                Align::Left,
            );
            y += 17.0;
        }
    }
}

pub fn files(ui: &mut Ui, c: &mut Ctx, r: Rect) {
    let m = &mut *c.modding;
    let mut y = r.y;
    ui.toggle(
        "bf-auto",
        Rect::new(r.x, y, r.w, ROW - 6.0),
        &mut m.auto_reload,
        "Read a file again when it changes",
    );
    y += ROW + 4.0;
    heading(ui, r, &mut y, "Read again now");
    for (kind, label) in Kind::BUTTONS {
        if ui.button(
            &format!("bf-r{kind:?}"),
            Rect::new(r.x, y, r.w, 28.0),
            label,
            Some("refresh"),
            ButtonKind::Normal,
        ) {
            c.run.push(format!("reload {}", kind.name()));
        }
        y += 34.0;
    }
    if ui.button(
        "bf-log",
        Rect::new(r.x, y, r.w, 28.0),
        "Open the log",
        Some("description"),
        ButtonKind::Ghost,
    ) {
        c.run.push("widget log".into());
    }
    y += 40.0;
    heading(ui, r, &mut y, "Last done");
    for msg in m.messages.iter().rev() {
        let h = ui.paragraph_height(msg, r.w, PX, Weight::Regular);
        if y + h > r.bottom() {
            break;
        }
        ui.paragraph(
            msg,
            Vec2::new(r.x, y),
            r.w,
            PX,
            Weight::Regular,
            th().text_soft,
        );
        y += h + 6.0;
    }
    if y + 26.0 < r.bottom() {
        heading(ui, r, &mut y, "Files looked at");
        for (kind, path, _) in &m.files {
            if y + 16.0 > r.bottom() {
                break;
            }
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            ui.text_in(
                &format!("{name}  ({})", kind.name()),
                Rect::new(r.x, y, r.w, 16.0),
                11.5,
                Weight::Regular,
                th().text_dim,
                Align::Left,
            );
            ui.tooltip(Rect::new(r.x, y, r.w, 16.0), &path.display().to_string());
            y += 16.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_watch_list_is_kept_as_names_a_line() {
        let list = vec![
            Watch {
                name: "engine_n".into(),
                string: false,
                hold: Some("900".into()),
            },
            Watch {
                name: "IBIS_Linie".into(),
                string: true,
                hold: None,
            },
        ];
        let back = parse_watch(&watch_text(&list));
        assert_eq!(
            back.iter()
                .map(|w| (w.name.as_str(), w.string))
                .collect::<Vec<_>>(),
            [("engine_n", false), ("IBIS_Linie", true)]
        );
        assert!(
            back.iter().all(|w| w.hold.is_none()),
            "what was held is not kept"
        );
    }

    #[test]
    fn values_are_shown_whole_or_to_four_places() {
        assert_eq!(shown(3.0), "3");
        assert_eq!(shown(-0.25), "-0.2500");
    }

    #[test]
    fn reload_kinds_go_both_ways_by_name() {
        for (k, _) in Kind::BUTTONS {
            assert_eq!(Kind::from_name(k.name()), Some(k));
        }
    }

    #[test]
    fn more_than_eight_mirrors_scroll_and_select() {
        let mut ui = Ui::new();
        let cams = vec![omsi_vehicle::Camera::default(); 10];
        let mut m = 0;
        let area = Rect::new(0.0, 0.0, 400.0, 208.0);
        for f in 0..40 {
            ui.input = omsi_ui::kit::Input {
                mouse: Vec2::new(40.0, 192.0),
                wheel: Vec2::new(0.0, if f < 6 { -4.0 } else { 0.0 }),
                pressed: f == 38,
                down: f == 38,
                released: f == 39,
                ..Default::default()
            };
            ui.begin(Vec2::new(400.0, 400.0), 1.0, 0.05);
            mirror_list(&mut ui, &cams, &mut m, area);
        }
        assert_eq!(m, 9);
    }
}
