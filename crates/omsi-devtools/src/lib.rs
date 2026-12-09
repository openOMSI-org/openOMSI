//! The game's developer tools.
//!
//! Hidden until asked for: Ctrl+Shift+D (`bar toggle`, the variable `dev.bar`) shows a menu
//! bar and the open windows, and hides them again. Its menus open widgets - windows
//! that move, resize, collapse, close, can be seen through and joined into tabs, and whose
//! layout is kept between runs - and switch things on and off.
//!
//! Everything goes through one registry of variables and commands ([`vars`]): a widget
//! reads and writes variables and runs command lines, as the console does and as the input
//! scripts' `devtools <line>` does. The game's own state (the time, the weather, every
//! setting) is in variables marked [`vars::APP`]: the game publishes them and carries out
//! the writes ([`DevTools::take_changes`], [`DevTools::take_calls`]).
//!
//! See `docs/devtools/README.md`.

pub mod exec;
pub mod layer;
pub mod logbus;
pub mod perf;
pub mod scene;
pub mod sysinfo;
pub mod topbar;
pub mod vars;
pub mod widgets;
pub mod wm;

mod commands;
mod render_flags;

use std::path::PathBuf;
use std::time::Instant;

use glam::Vec2;
use omsi_ui::kit::Key;
use winit::keyboard::KeyCode;

use vars::{ARCHIVE, Kind, Vars};
pub use widgets::modding::Kind as ReloadKind;

/// The player's bus as the tools may see and change it.
pub struct Bus<'a> {
    pub vehicle: &'a mut omsi_sim::VehicleInstance,
    pub mirror_shifts: &'a mut Vec<[f32; 3]>,
    pub mirror_offsets: &'a mut Vec<[f32; 2]>,
    pub mirror_fovs: &'a mut Vec<f32>,
    pub mirrors_dirty: &'a mut bool,
}

/// What of the game the tools look at this frame.
#[derive(Default)]
pub struct World<'a> {
    /// The camera the picture was drawn with.
    pub camera: Option<&'a omsi_render::Camera>,
    pub bus: Option<Bus<'a>>,
    pub traffic: Option<&'a omsi_sim::ai_traffic::TrafficSim>,
    pub people: Option<&'a omsi_sim::people::PeopleSim>,
    /// Facts of the game for the status widgets: (group, name, value).
    pub status: Vec<(&'static str, &'static str, String)>,
}

/// A widget kind: its id (`open <id>`), title and first size.
pub struct WidgetKind {
    pub id: &'static str,
    pub title: &'static str,
    pub size: (f32, f32),
}

pub const WIDGETS: &[WidgetKind] = &[
    WidgetKind {
        id: "console",
        title: "Console",
        size: (720.0, 380.0),
    },
    WidgetKind {
        id: "log",
        title: "Log",
        size: (780.0, 440.0),
    },
    WidgetKind {
        id: "perf",
        title: "Performance",
        size: (540.0, 430.0),
    },
    WidgetKind {
        id: "perf_cpu",
        title: "CPU stages",
        size: (440.0, 480.0),
    },
    WidgetKind {
        id: "perf_gpu",
        title: "GPU passes",
        size: (440.0, 420.0),
    },
    WidgetKind {
        id: "perf_mem",
        title: "Memory and counters",
        size: (440.0, 440.0),
    },
    WidgetKind {
        id: "system",
        title: "System",
        size: (520.0, 540.0),
    },
    WidgetKind {
        id: "vars",
        title: "Variables",
        size: (640.0, 540.0),
    },
    WidgetKind {
        id: "flags",
        title: "Environment flags",
        size: (640.0, 540.0),
    },
    WidgetKind {
        id: "vehicle",
        title: "Vehicle",
        size: (380.0, 520.0),
    },
    WidgetKind {
        id: "bus_vars",
        title: "Script variables",
        size: (440.0, 580.0),
    },
    WidgetKind {
        id: "bus_overlays",
        title: "Bus overlays",
        size: (320.0, 400.0),
    },
    WidgetKind {
        id: "mirrors",
        title: "Mirrors",
        size: (420.0, 560.0),
    },
    WidgetKind {
        id: "files",
        title: "Bus files",
        size: (420.0, 500.0),
    },
    WidgetKind {
        id: "traffic",
        title: "Traffic",
        size: (500.0, 560.0),
    },
    WidgetKind {
        id: "people",
        title: "People",
        size: (500.0, 500.0),
    },
    WidgetKind {
        id: "world",
        title: "Time and weather",
        size: (400.0, 460.0),
    },
    WidgetKind {
        id: "graphics",
        title: "Graphics settings",
        size: (460.0, 600.0),
    },
    WidgetKind {
        id: "render",
        title: "Render debug",
        size: (400.0, 480.0),
    },
    WidgetKind {
        id: "device",
        title: "Device simulation",
        size: (400.0, 420.0),
    },
    WidgetKind {
        id: "settings",
        title: "All settings",
        size: (560.0, 600.0),
    },
];

pub fn widget_ids() -> Vec<&'static str> {
    WIDGETS.iter().map(|w| w.id).collect()
}

/// `~/.openomsi/devtools`.
pub fn data_dir() -> PathBuf {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join(".openomsi").join("devtools")
}

pub struct DevTools {
    pub vars: Vars,
    pub perf: perf::Perf,
    pub sys: sysinfo::SysInfo,
    pub wm: wm::Wm,
    pub bar: topbar::TopBar,
    layer: layer::Layer,
    pub console: widgets::console::Console,
    pub log: widgets::log::LogWidget,
    pub modding: widgets::modding::Modding,
    pub traffic: widgets::traffic::TrafficView,
    pub people: widgets::people::PeopleView,
    pub browser: widgets::variables::Browser,
    pub flags: widgets::variables::Browser,
    pub settings: widgets::variables::Browser,
    /// Lines to run at the start of the next frame (they may need the world).
    pending: Vec<String>,
    dir: PathBuf,
    save_t: f32,
    /// The mouse was over the bar or a window in the last frame; a text field has the
    /// keyboard.
    over: bool,
    typing: bool,
    shift: bool,
    ctrl: bool,
    alt: bool,
    /// The mouse in physical pixels.
    mouse: Vec2,
    last_click: Option<(Instant, Vec2)>,
    /// The screen in points last frame.
    size: Vec2,
    /// Text for the system's clipboard (the game puts it there).
    pub clipboard: Option<String>,
    slow_t: f32,
}

impl DevTools {
    /// The tools as they were left: variables, layout and console history read back.
    pub fn new() -> DevTools {
        let dir = data_dir();
        let mut d = DevTools {
            vars: Vars::default(),
            perf: Default::default(),
            sys: sysinfo::SysInfo::new(),
            wm: Default::default(),
            bar: Default::default(),
            layer: Default::default(),
            console: widgets::console::Console::new(&dir),
            log: Default::default(),
            modding: Default::default(),
            traffic: Default::default(),
            people: Default::default(),
            browser: widgets::variables::Browser::new(""),
            flags: widgets::variables::Browser::new("env."),
            settings: widgets::variables::Browser::new("s."),
            pending: Vec::new(),
            dir,
            save_t: 0.0,
            over: false,
            typing: false,
            shift: false,
            ctrl: false,
            alt: false,
            mouse: Vec2::ZERO,
            last_click: None,
            size: Vec2::new(1280.0, 720.0),
            clipboard: None,
            slow_t: 0.0,
        };
        d.vars.load(&d.dir.join("vars.cfg"));
        d.define_own();
        // (before the renderer opens its device: the GPU timers are asked for then)
        render_flags::apply(&d.vars);
        for w in WIDGETS {
            d.wm.register(w.id, w.title, Vec2::new(w.size.0, w.size.1));
        }
        if let Ok(t) = std::fs::read_to_string(d.dir.join("layout.cfg")) {
            d.wm.read_layout(&t);
        }
        // (the vars' file may name variables not defined yet: the game's come later)
        d.vars.archive_dirty = false;
        d
    }

    fn define_own(&mut self) {
        let v = &mut self.vars;
        v.bool_var(
            "dev.bar",
            false,
            0,
            "The developer tools shown: the menu bar and the open windows (Ctrl+Shift+D).",
        );
        v.define(
            "dev.ui_scale",
            Kind::Float {
                min: 0.6,
                max: 2.5,
                step: 0.05,
            },
            "1",
            ARCHIVE,
            "Size of the developer tools on top of the screen's own scale.",
        );
        v.define(
            "log.capture",
            Kind::Enum(
                ["error", "warn", "info", "debug", "trace"]
                    .map(String::from)
                    .to_vec(),
            ),
            "info",
            ARCHIVE,
            "The most detailed log level the console keeps (game.log keeps its own level).",
        );
        v.define(
            "perf.hud",
            Kind::Enum(["off", "compact", "detailed"].map(String::from).to_vec()),
            "off",
            ARCHIVE,
            "A small performance readout in the corner, without opening the widget.",
        );
        v.bool_var(
            "perf.gpu_timers",
            false,
            ARCHIVE,
            "Time the GPU passes (the device asks for timestamp queries at the next start).",
        );
        widgets::overlays::define(v);
        render_flags::define(v);
        commands::define(v);
        // the environment flags, read-only
        for f in omsi_cfg::flags::ALL {
            let value = f
                .var()
                .unwrap_or(if f.is_set() { "1" } else { "" })
                .to_string();
            v.define(
                &format!("env.{}", f.name),
                Kind::Text,
                "",
                vars::READONLY,
                &format!(
                    "[{:?}, {:?}, default {}] {}",
                    f.kind, f.read, f.default, f.doc
                ),
            );
            v.publish(&format!("env.{}", f.name), &value);
        }
    }

    // --- input ------------------------------------------------------------------------

    /// The mouse moved (physical pixels of the window).
    pub fn pointer(&mut self, x: f32, y: f32) {
        self.mouse = Vec2::new(x, y);
        self.layer.ui.input.mouse = self.mouse / self.layer.scale;
    }

    pub fn modifiers(&mut self, shift: bool, ctrl: bool, alt: bool) {
        (self.shift, self.ctrl, self.alt) = (shift, ctrl, alt);
        let i = &mut self.layer.ui.input;
        (i.shift, i.ctrl, i.alt) = (shift, ctrl, alt);
    }

    /// Whether the mouse is the tools' (over the bar or a window, or dragging there).
    pub fn wants_mouse(&self) -> bool {
        self.over || self.layer.ui.active.is_some() && self.layer.ui.input.down
    }

    /// Whether a text field of the tools has the keyboard.
    pub fn wants_keyboard(&self) -> bool {
        // (hidden tools let the keyboard go at once, not a frame later)
        self.typing && self.vars.on("dev.bar")
    }

    /// A mouse button (`left`: else the right one); true when it was the tools'.
    pub fn button(&mut self, left: bool, pressed: bool) -> bool {
        let i = &mut self.layer.ui.input;
        let was_down = i.down;
        if !self.over && pressed && !(left && was_down) {
            if pressed {
                // (a click into the picture: the text field lets the keyboard go)
                self.layer.ui.focus = None;
                self.typing = false;
                self.bar.close_menu();
            }
            return false;
        }
        if left {
            if pressed {
                let now = Instant::now();
                i.double_click = self.last_click.is_some_and(|(t, p)| {
                    now.duration_since(t).as_secs_f32() < 0.35 && p.distance(self.mouse) < 6.0
                });
                self.last_click = Some((now, self.mouse));
                i.pressed = true;
                i.down = true;
            } else {
                i.released = true;
                i.down = false;
                return was_down;
            }
        } else if pressed {
            i.right_pressed = true;
            i.right_down = true;
        } else {
            i.right_down = false;
        }
        true
    }

    /// The wheel (lines, up positive); true when it scrolled the tools.
    pub fn wheel(&mut self, lines: f32) -> bool {
        if !self.over {
            return false;
        }
        self.layer.ui.input.wheel.y += lines;
        true
    }

    /// A key; `text` what the keyboard layout made of it. True when it was the tools'.
    pub fn key(&mut self, code: KeyCode, pressed: bool, text: Option<&str>) -> bool {
        if !self.wants_keyboard() {
            return false;
        }
        if !pressed {
            return true;
        }
        let i = &mut self.layer.ui.input;
        let cmd = self.ctrl;
        let key = match code {
            KeyCode::ArrowLeft => Some(Key::Left),
            KeyCode::ArrowRight => Some(Key::Right),
            KeyCode::ArrowUp => Some(Key::Up),
            KeyCode::ArrowDown => Some(Key::Down),
            KeyCode::Home => Some(Key::Home),
            KeyCode::End => Some(Key::End),
            KeyCode::Backspace => Some(Key::Backspace),
            KeyCode::Delete => Some(Key::Delete),
            KeyCode::Enter | KeyCode::NumpadEnter => Some(Key::Enter),
            KeyCode::Tab => Some(Key::Tab),
            KeyCode::Escape => Some(Key::Escape),
            KeyCode::KeyA if cmd => Some(Key::SelectAll),
            KeyCode::KeyC if cmd => Some(Key::Copy),
            KeyCode::KeyX if cmd => Some(Key::Cut),
            KeyCode::KeyV if cmd => Some(Key::Paste),
            _ => None,
        };
        if key == Some(Key::Escape) {
            // (Escape: the field lets the keyboard go)
            self.layer.ui.focus = None;
            self.typing = false;
            return true;
        }
        match key {
            Some(k) => i.keys.push(k),
            None if cmd => {}
            None => match text.filter(|t| t.chars().any(|c| !c.is_control())) {
                Some(t) => i.text.push_str(t),
                None => {
                    if let Some(c) = key_char(code, self.shift) {
                        i.text.push(c);
                    }
                }
            },
        }
        true
    }

    /// Text pasted from the system's clipboard (the game reads it on Ctrl+V).
    pub fn paste(&mut self, text: String) {
        self.layer.ui.clipboard_in = Some(text);
    }

    // --- running lines ----------------------------------------------------------------

    /// Run a console line at the next frame (from the input scripts, a key, the game).
    pub fn run(&mut self, line: &str) {
        self.pending.push(line.to_string());
    }

    /// The writes of the game's variables since the last call: (name, value).
    pub fn take_changes(&mut self) -> Vec<(String, String)> {
        std::mem::take(&mut self.vars.changes)
    }

    /// The command lines for the game since the last call.
    pub fn take_calls(&mut self) -> Vec<String> {
        std::mem::take(&mut self.vars.calls)
    }

    /// Say something in the console (an answer of the game to a command).
    pub fn say(&mut self, text: &str) {
        for l in text.lines() {
            logbus::push(logbus::Level::Output, "", l);
        }
    }

    /// A window opened (`open <id>`).
    pub fn open(&mut self, id: &str) -> bool {
        self.wm.open(id)
    }

    /// True twice a second (`dt` added up): when the game hands over what is slow to ask.
    pub fn slow_tick(&mut self, dt: f32) -> bool {
        self.slow_t += dt;
        if self.slow_t < 0.5 {
            return false;
        }
        self.slow_t = 0.0;
        true
    }

    /// A widget that shows the game's facts ([`World::status`]) is open.
    pub fn shows_status(&self) -> bool {
        self.vars.on("dev.bar")
            && ["vehicle", "world", "render", "device"]
                .iter()
                .any(|id| self.wm.is_open(id))
    }

    // --- the frame --------------------------------------------------------------------

    /// The tools' frame: what was asked run, the bar and the windows drawn. `width` and
    /// `height` in physical pixels, `scale` the screen's pixels per point.
    pub fn frame(&mut self, world: &mut World, width: f32, height: f32, scale: f32, dt: f32) {
        for line in std::mem::take(&mut self.pending) {
            commands::exec(self, world, &line);
        }
        self.bus_tools(world);
        render_flags::apply(&self.vars);
        logbus::set_capture(self.vars.get("log.capture").unwrap_or("info"));
        let scale = scale * self.vars.float("dev.ui_scale").max(0.5) as f32;
        self.layer.begin(width, height, scale, dt);
        let ui_size = self.layer.ui.size;
        self.size = ui_size;
        let mouse = self.layer.ui.input.mouse;
        // the bar: shown, kept or hidden
        let shown = self.vars.on("dev.bar");
        self.bar.update(shown, dt);
        if !shown {
            // (hidden, a text field of theirs lets the keyboard go)
            self.layer.ui.focus = None;
        }
        self.wm.top = if self.bar.shown() {
            topbar::HEIGHT
        } else {
            0.0
        };
        let any_window = shown && self.wm.wins.iter().any(|w| w.open);
        let overlays =
            widgets::overlays::any(&self.vars) || self.vars.get("perf.hud") != Some("off");
        if !self.bar.shown() && !any_window && !overlays {
            self.layer.clear();
            self.over = false;
            self.typing = false;
            self.autosave(dt);
            return;
        }
        let ui = &mut self.layer.ui;
        // the overlays over the picture, under the windows
        widgets::overlays::draw(ui, &self.vars, world, &self.modding, &mut self.traffic);
        widgets::perf::hud(ui, &self.vars, &self.perf);
        // the windows (the mouse is theirs unless over the bar or its menu)
        let bar_mouse = self.bar.takes_mouse(mouse);
        let mut ctx = widgets::Ctx {
            vars: &mut self.vars,
            perf: &mut self.perf,
            sys: &self.sys,
            console: &mut self.console,
            log: &mut self.log,
            modding: &mut self.modding,
            traffic: &mut self.traffic,
            people: &mut self.people,
            browser: &mut self.browser,
            flags: &mut self.flags,
            settings: &mut self.settings,
            world,
            run: Vec::new(),
            clipboard: None,
        };
        if shown {
            self.wm.draw(ui, !bar_mouse, &mut |ui, id, r| {
                widgets::draw(ui, &mut ctx, id, r)
            });
        }
        let (mut run, clip) = (std::mem::take(&mut ctx.run), ctx.clipboard.take());
        drop(ctx);
        if clip.is_some() {
            self.clipboard = clip;
        }
        // the bar over everything
        let status = topbar::Status {
            fps: self.perf.summary().fps,
            frame_ms: self.perf.frames.back().map_or(0.0, |f| f.dt * 1000.0),
            problems: logbus::problems(),
            recording: self.perf.recording().is_some(),
        };
        run.extend(self.bar.draw(ui, &self.vars, &self.wm, &status));
        self.over = bar_mouse || (shown && self.wm.takes_mouse(mouse)) || ui.over_ui;
        self.typing = ui.focus.is_some();
        if let Some(c) = ui.clipboard_out.take() {
            self.clipboard = Some(c);
        }
        self.layer.finish();
        for line in run {
            self.pending.push(line);
        }
        self.autosave(dt);
    }

    /// The bus tools follow the player's bus, and while one of them is open (or a bus
    /// overlay is on) the bus's files that changed are asked to be read again.
    fn bus_tools(&mut self, world: &World) {
        self.modding.sync(world.bus.as_ref().map(|b| &*b.vehicle));
        let open = ["bus_vars", "bus_overlays", "mirrors", "files"]
            .iter()
            .any(|id| self.wm.is_open(id))
            || widgets::bus_overlay::KEYS
                .iter()
                .any(|k| self.vars.on(&format!("ov.bus.{k}")));
        if open {
            for k in self.modding.changed_files() {
                self.vars.calls.push(format!("reload {}", k.name()));
            }
        }
    }

    fn autosave(&mut self, dt: f32) {
        self.save_t += dt;
        if self.save_t < 2.0 {
            return;
        }
        self.save_t = 0.0;
        logbus::flush();
        if self.wm.dirty && self.layer.ui.active.is_none() {
            self.save_layout();
        }
        if self.vars.archive_dirty {
            self.vars.save(&self.dir.join("vars.cfg"));
        }
        self.console.save_history();
    }

    pub fn save_layout(&mut self) {
        self.wm.dirty = false;
        let _ = std::fs::create_dir_all(&self.dir);
        if let Err(e) = std::fs::write(self.dir.join("layout.cfg"), self.wm.layout_text()) {
            log::warn!("devtools: layout not saved: {e}");
        }
    }

    /// Everything kept now (the game is closing).
    pub fn save(&mut self) {
        self.save_layout();
        self.vars.save(&self.dir.join("vars.cfg"));
        self.console.save_history();
        logbus::flush();
        if let Some((p, n)) = self.perf.stop_recording() {
            log::info!(
                "devtools: performance recording {}: {n} frames",
                p.display()
            );
        }
    }

    /// Draw the frame's tools over `view` (`w` x `h` pixels).
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        view: &wgpu::TextureView,
        w: u32,
        h: u32,
    ) {
        self.layer.render(device, queue, format, view, w, h);
    }

    pub fn showing(&self) -> bool {
        self.layer.showing()
    }
}

/// What a key types into a text field when the system gives no text with it (an input
/// script's keys): the letters, digits and the signs of numbers and names.
fn key_char(code: KeyCode, shift: bool) -> Option<char> {
    let s = format!("{code:?}");
    let c = if let Some(l) = s.strip_prefix("Key") {
        l.chars()
            .next()
            .map(|c| if shift { c } else { c.to_ascii_lowercase() })
    } else if let Some(d) = s.strip_prefix("Digit").or_else(|| s.strip_prefix("Numpad")) {
        d.chars().next().filter(|c| c.is_ascii_digit())
    } else {
        match code {
            KeyCode::Minus | KeyCode::NumpadSubtract => Some(if shift { '_' } else { '-' }),
            KeyCode::Period | KeyCode::NumpadDecimal => Some('.'),
            KeyCode::Comma => Some(','),
            KeyCode::Equal => Some(if shift { '+' } else { '=' }),
            KeyCode::Semicolon => Some(';'),
            KeyCode::Slash => Some('/'),
            KeyCode::Space => Some(' '),
            _ => None,
        }
    };
    c.filter(|c| !c.is_control())
}

impl Default for DevTools {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shortcut_shows_and_hides_the_tools_and_an_opened_widget_shows_them() {
        let mut d = DevTools::new();
        let mut w = World {
            camera: None,
            bus: None,
            traffic: None,
            people: None,
            status: Vec::new(),
        };
        assert!(!d.vars.on("dev.bar"), "hidden at the start");
        commands::exec(&mut d, &mut w, "bar toggle");
        assert!(d.vars.on("dev.bar"));
        commands::exec(&mut d, &mut w, "bar toggle");
        assert!(!d.vars.on("dev.bar"));
        commands::exec(&mut d, &mut w, "open log");
        assert!(d.vars.on("dev.bar") && d.wm.is_open("log"));
        d.typing = true;
        assert!(d.wants_keyboard() && d.key(KeyCode::KeyD, true, Some("d")));
        commands::exec(&mut d, &mut w, "bar hide");
        assert!(
            !d.vars.on("dev.bar") && d.wm.is_open("log"),
            "the window comes back later"
        );
        assert!(
            !d.wants_keyboard() && !d.key(KeyCode::KeyD, true, Some("d")),
            "a hidden text field takes no keys"
        );
    }

    #[test]
    fn keys_without_text_type_names_and_numbers() {
        assert_eq!(key_char(KeyCode::KeyA, false), Some('a'));
        assert_eq!(key_char(KeyCode::KeyA, true), Some('A'));
        assert_eq!(key_char(KeyCode::Digit7, false), Some('7'));
        assert_eq!(key_char(KeyCode::Numpad3, false), Some('3'));
        assert_eq!(key_char(KeyCode::Minus, true), Some('_'));
        assert_eq!(key_char(KeyCode::Period, false), Some('.'));
        assert_eq!(key_char(KeyCode::F5, false), None);
    }
}
