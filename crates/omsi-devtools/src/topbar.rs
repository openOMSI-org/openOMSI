//! The menu bar along the top: hidden until the mouse goes to the top edge with Shift held
//! (or `dev.topbar_pin`), as a full-screen program's menu bar on a Mac comes down. Its
//! menus open the widgets, switch the variables and run commands; on its right are the
//! frame rate, the log's errors and warnings, and the console.

use glam::Vec2;
use omsi_ui::kit::{Ui, id_of};
use omsi_ui::paint::Align;
use omsi_ui::theme::th;
use omsi_ui::{Color, Rect, Weight};

use crate::vars::{Kind, Vars};
use crate::wm::Wm;

pub const HEIGHT: f32 = 26.0;
const ROW: f32 = 24.0;
const MENU_W: f32 = 250.0;
/// Seconds the bar stays after the mouse left it.
const LINGER: f32 = 0.4;

pub enum Item {
    /// Open a widget (by id).
    Open(&'static str),
    /// A variable: a switch turned over, an option stepped on.
    Var(&'static str, &'static str),
    /// A console line, and its label.
    Run(&'static str, &'static str),
    Sep,
}

pub struct Menu {
    pub title: &'static str,
    pub items: &'static [Item],
}

use Item::*;

pub const MENUS: &[Menu] = &[
    Menu {
        title: "Game",
        items: &[
            Open("console"),
            Open("log"),
            Open("world"),
            Open("settings"),
            Sep,
            Run("toggle pause", "Pause or resume"),
            Run("close all", "Close all widgets"),
            Run("layout reset", "Reset the window layout"),
            Var("dev.topbar_pin", "Keep this bar shown"),
        ],
    },
    Menu {
        title: "Performance",
        items: &[
            Open("perf"),
            Open("perf_cpu"),
            Open("perf_gpu"),
            Open("perf_mem"),
            Sep,
            Var("perf.hud", "Corner readout"),
            Run("perf record", "Record every frame (CSV)"),
            Run("perf stop", "Stop recording"),
            Run("perf reset", "Start the figures over"),
            Run("perf print; open console", "Figures into the console"),
            Var("perf.gpu_timers", "Time the GPU passes (next start)"),
        ],
    },
    Menu {
        title: "Graphics",
        items: &[
            Open("graphics"),
            Open("render"),
            Open("device"),
            Sep,
            Var("r.view", "Term view"),
            Var("r.no_shadows", "No shadow maps"),
            Var("r.no_cull", "No back-face culling"),
        ],
    },
    Menu {
        title: "Vehicle",
        items: &[
            Open("vehicle"),
            Open("bus_vars"),
            Open("bus_overlays"),
            Open("mirrors"),
            Open("files"),
        ],
    },
    Menu {
        title: "World",
        items: &[
            Open("traffic"),
            Open("people"),
            Open("world"),
            Sep,
            Var("ov.ai.paths", "AI vehicles' paths"),
            Var("ov.ai.labels", "AI vehicles' labels"),
            Var("ov.lanes", "Lanes near the camera"),
            Var("ov.people.paths", "People's paths"),
            Var("ov.people.labels", "People's labels"),
        ],
    },
    Menu {
        title: "System",
        items: &[
            Open("system"),
            Open("vars"),
            Open("flags"),
            Sep,
            Run("sys copy", "Copy the system information"),
            Run("log save", "Save the log to a file"),
            Run("help; open console", "Commands into the console"),
        ],
    },
];

/// What the bar shows on its right.
pub struct Status {
    pub fps: f32,
    pub frame_ms: f32,
    pub problems: (usize, usize),
    pub recording: bool,
}

#[derive(Default)]
pub struct TopBar {
    visible: bool,
    /// How far down it is (0 hidden .. 1 shown).
    slide: f32,
    linger: f32,
    open: Option<usize>,
    /// Where each menu's title was drawn.
    titles: Vec<Rect>,
}

fn menu_rect(at: f32, n: usize, seps: usize) -> Rect {
    Rect::new(
        at,
        HEIGHT,
        MENU_W,
        8.0 + ROW * n as f32 - (ROW - 9.0) * seps as f32,
    )
}

impl TopBar {
    /// Shown or hidden for this frame.
    pub fn update(&mut self, mouse: Vec2, shift: bool, pin: bool, reveal: f32, dt: f32) {
        let menu_over = self.open.is_some_and(|k| {
            let m = &MENUS[k];
            let seps = m.items.iter().filter(|i| matches!(i, Sep)).count();
            let at = self.titles.get(k).map_or(0.0, |r| r.x);
            menu_rect(at, m.items.len(), seps).contains(mouse)
        });
        let keep = self.visible && (mouse.y <= HEIGHT + 2.0 || self.open.is_some() || menu_over);
        if pin || (shift && mouse.y <= reveal && mouse.y >= 0.0) || keep {
            self.visible = true;
            self.linger = LINGER;
        } else if self.visible {
            self.linger -= dt;
            if self.linger <= 0.0 {
                self.visible = false;
                self.open = None;
            }
        }
        let to = if self.visible { 1.0 } else { 0.0 };
        let k = 1.0 - (-dt / 0.06).exp();
        self.slide += (to - self.slide) * k;
        if (self.slide - to).abs() < 0.01 {
            self.slide = to;
        }
    }

    pub fn shown(&self) -> bool {
        self.slide > 0.0
    }

    pub fn close_menu(&mut self) {
        self.open = None;
    }

    /// The mouse is over the bar or its open menu.
    pub fn takes_mouse(&self, mouse: Vec2) -> bool {
        if !self.shown() {
            return false;
        }
        let y0 = (self.slide - 1.0) * HEIGHT;
        if mouse.y >= y0 && mouse.y <= y0 + HEIGHT {
            return true;
        }
        self.open.is_some_and(|k| {
            let m = &MENUS[k];
            let seps = m.items.iter().filter(|i| matches!(i, Sep)).count();
            let at = self.titles.get(k).map_or(0.0, |r| r.x);
            menu_rect(at, m.items.len(), seps).contains(mouse)
        })
    }

    /// Draw the bar and its open menu; the lines its clicks ask to run.
    pub fn draw(&mut self, ui: &mut Ui, vars: &Vars, wm: &Wm, s: &Status) -> Vec<String> {
        let mut run = Vec::new();
        if !self.shown() {
            return run;
        }
        let w = ui.size.x;
        let y0 = ((self.slide - 1.0) * HEIGHT).round();
        let bar = Rect::new(0.0, y0, w, HEIGHT);
        ui.push_clip(Rect::new(0.0, 0.0, ui.size.x, ui.size.y), 0.0);
        ui.solid(bar);
        ui.p().rect(bar, th().surface.alpha(0.97));
        ui.p().rect(
            Rect::new(0.0, bar.bottom() - 1.0, w, 1.0),
            th().edge.alpha(0.5),
        );
        let mut x = 10.0;
        ui.text_in(
            "openOMSI",
            Rect::new(x, y0, 80.0, HEIGHT),
            12.5,
            Weight::Bold,
            th().accent,
            Align::Left,
        );
        x += ui.width("openOMSI", 12.5, Weight::Bold) + 14.0;
        self.titles.clear();
        let clicked_now = ui.input.pressed;
        for (k, m) in MENUS.iter().enumerate() {
            let tw = ui.width(m.title, 12.5, Weight::Medium) + 18.0;
            let r = Rect::new(x, y0 + 2.0, tw, HEIGHT - 4.0);
            self.titles.push(r);
            let (h, _, clicked) = ui.interact(id_of(&format!("bar-{k}")), r);
            let open = self.open == Some(k);
            if open || h {
                ui.p()
                    .rounded(r, 4.0, if open { th().selected } else { th().hover });
            }
            ui.text_in(m.title, r, 12.5, Weight::Medium, th().text, Align::Center);
            if clicked {
                self.open = if open { None } else { Some(k) };
            } else if h && self.open.is_some() && !open {
                // (with a menu open, the others open under the mouse)
                self.open = Some(k);
            }
            x += tw + 2.0;
        }
        // the right side: console, problems, recording, frame rate
        let mut rx = w - 8.0;
        let con = Rect::new(rx - 26.0, y0 + 2.0, 26.0, HEIGHT - 4.0);
        let (ch, _, cc) = ui.interact(id_of("bar-console"), con);
        if ch {
            ui.p().rounded(con, 4.0, th().hover);
            ui.tooltip(con, "Console");
        }
        ui.icon(
            "terminal",
            con.center(),
            16.0,
            if wm.is_open("console") {
                th().accent
            } else {
                th().text
            },
        );
        if cc {
            run.push("widget console".to_string());
        }
        rx = con.x - 8.0;
        let (e, wn) = s.problems;
        if e + wn > 0 {
            let text = format!("{e} errors  {wn} warnings");
            let tw = ui.width(&text, 11.5, Weight::Medium) + 14.0;
            let r = Rect::new(rx - tw, y0 + 4.0, tw, HEIGHT - 8.0);
            let (h, _, c) = ui.interact(id_of("bar-problems"), r);
            let col = if e > 0 { th().danger } else { th().warn };
            ui.p()
                .rounded(r, 4.0, col.alpha(if h { 0.28 } else { 0.16 }));
            ui.text_in(&text, r, 11.5, Weight::Medium, col, Align::Center);
            if c {
                run.push("open log".to_string());
            }
            rx = r.x - 8.0;
        }
        if s.recording {
            let r = Rect::new(rx - 44.0, y0 + 4.0, 44.0, HEIGHT - 8.0);
            ui.p().rounded(r, 4.0, th().danger.alpha(0.2));
            ui.text_in("REC", r, 11.0, Weight::Bold, th().danger, Align::Center);
            rx = r.x - 8.0;
        }
        let fps = format!("{:.0} fps  {:.1} ms", s.fps, s.frame_ms);
        let fw = ui.width(&fps, 12.0, Weight::Medium);
        let r = Rect::new(rx - fw - 6.0, y0, fw + 6.0, HEIGHT);
        let (fh, _, fc) = ui.interact(id_of("bar-fps"), r);
        ui.text_in(
            &fps,
            r,
            12.0,
            Weight::Medium,
            if fh { th().text } else { th().text_dim },
            Align::Right,
        );
        if fc {
            run.push("widget perf".to_string());
        }
        // the open menu
        if let Some(k) = self.open {
            let m = &MENUS[k];
            let seps = m.items.iter().filter(|i| matches!(i, Sep)).count();
            let at = self.titles[k].x;
            let mr = menu_rect(at, m.items.len(), seps).move_y(y0);
            ui.solid(mr);
            ui.p().shadow(mr, 6.0, 14.0, Color::rgba(0, 0, 0, 0.4));
            ui.p().rounded(mr, 6.0, th().surface_2);
            let mut y = mr.y + 4.0;
            for (i, item) in m.items.iter().enumerate() {
                if let Sep = item {
                    ui.p().rect(
                        Rect::new(mr.x + 8.0, y + 4.0, mr.w - 16.0, 1.0),
                        th().edge.alpha(0.6),
                    );
                    y += 9.0;
                    continue;
                }
                let row = Rect::new(mr.x + 4.0, y, mr.w - 8.0, ROW);
                y += ROW;
                let (h, _, c) = ui.interact(id_of(&format!("bar-{k}-{i}")), row);
                if h {
                    ui.p().rounded(row, 4.0, th().hover);
                }
                let (label, check, value): (String, bool, String) = match item {
                    Open(id) => (
                        wm.get(id).map_or(id.to_string(), |w| w.title.clone()),
                        wm.is_open(id),
                        String::new(),
                    ),
                    Var(name, label) => match vars.var(name) {
                        Some(v) if v.kind == Kind::Bool => {
                            (label.to_string(), v.on(), String::new())
                        }
                        Some(v) => (label.to_string(), false, v.value.clone()),
                        None => (label.to_string(), false, "-".into()),
                    },
                    Run(_, label) => (label.to_string(), false, String::new()),
                    Sep => unreachable!(),
                };
                if check {
                    ui.icon(
                        "check",
                        Vec2::new(row.x + 10.0, row.center().y),
                        13.0,
                        th().accent,
                    );
                }
                ui.text_in(
                    &label,
                    row.pad(24.0, 0.0),
                    12.5,
                    Weight::Regular,
                    th().text,
                    Align::Left,
                );
                if !value.is_empty() {
                    ui.text_in(
                        &value,
                        row.pad(10.0, 0.0),
                        12.0,
                        Weight::Regular,
                        th().text_dim,
                        Align::Right,
                    );
                }
                if c {
                    match item {
                        Open(id) => run.push(format!("widget {id}")),
                        Var(name, _) => match vars.var(name).map(|v| &v.kind) {
                            Some(Kind::Enum(o)) => {
                                let cur = vars.get(name).unwrap_or("");
                                let k = o
                                    .iter()
                                    .position(|x| x == cur)
                                    .map_or(0, |k| (k + 1) % o.len());
                                run.push(format!("set {name} {}", o[k]));
                            }
                            _ => run.push(format!("toggle {name}")),
                        },
                        Run(line, _) => run.push(line.to_string()),
                        Sep => {}
                    }
                    if !matches!(item, Var(..)) {
                        self.open = None;
                    }
                }
            }
        }
        // (a click elsewhere closes the menu)
        if clicked_now && self.open.is_some() && !self.takes_mouse(ui.input.mouse) {
            self.open = None;
        }
        ui.pop_clip();
        run
    }
}

trait MoveY {
    fn move_y(self, dy: f32) -> Self;
}

impl MoveY for Rect {
    fn move_y(mut self, dy: f32) -> Rect {
        self.y += dy;
        self
    }
}
