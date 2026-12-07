//! The widgets: what each window shows. A widget reads and writes variables and runs
//! console lines ([`Ctx::run`]); what it does is what the console can do.

pub mod bus_overlay;
pub mod console;
pub mod graphics;
pub mod log;
pub mod modding;
pub mod overlays;
pub mod people;
pub mod perf;
pub mod system;
pub mod traffic;
pub mod variables;
pub mod vehicle;
pub mod world;

use std::collections::BTreeMap;

use glam::Vec2;
use omsi_ui::kit::{Ui, id_of};
use omsi_ui::paint::Align;
use omsi_ui::theme::th;
use omsi_ui::{Color, Rect, Weight};

use crate::vars::{APP, Kind, READONLY, Vars};

pub const LINE: f32 = 22.0;
pub const PX: f32 = 12.0;

/// What a widget may use.
pub struct Ctx<'c, 'w> {
    pub vars: &'c mut Vars,
    pub perf: &'c mut crate::perf::Perf,
    pub sys: &'c crate::sysinfo::SysInfo,
    pub console: &'c mut console::Console,
    pub log: &'c mut log::LogWidget,
    pub modding: &'c mut modding::Modding,
    pub traffic: &'c mut traffic::TrafficView,
    pub people: &'c mut people::PeopleView,
    pub browser: &'c mut variables::Browser,
    pub flags: &'c mut variables::Browser,
    pub settings: &'c mut variables::Browser,
    pub world: &'c mut crate::World<'w>,
    /// Console lines to run.
    pub run: Vec<String>,
    pub clipboard: Option<String>,
}

pub fn draw(ui: &mut Ui, c: &mut Ctx, id: &str, r: Rect) {
    match id {
        "console" => console::draw(ui, c, r),
        "log" => log::draw(ui, c, r),
        "perf" => perf::overview(ui, c, r),
        "perf_cpu" => perf::cpu(ui, c, r),
        "perf_gpu" => perf::gpu(ui, c, r),
        "perf_mem" => perf::memory(ui, c, r),
        "system" => system::draw(ui, c, r),
        "vars" => variables::draw(ui, c, r, 0),
        "flags" => variables::draw(ui, c, r, 1),
        "settings" => variables::draw(ui, c, r, 2),
        "vehicle" => vehicle::draw(ui, c, r),
        "bus_vars" => modding::variables(ui, c, r),
        "bus_overlays" => modding::overlays(ui, c, r),
        "mirrors" => modding::mirrors(ui, c, r),
        "files" => modding::files(ui, c, r),
        "traffic" => traffic::draw(ui, c, r),
        "people" => people::draw(ui, c, r),
        "world" => world::draw(ui, c, r),
        "graphics" => graphics::settings(ui, c, r),
        "render" => graphics::render(ui, c, r),
        "device" => graphics::device(ui, c, r),
        _ => empty(ui, r, "Nothing to show"),
    }
}

/// A line of grey text where there is nothing to show.
pub fn empty(ui: &mut Ui, r: Rect, text: &str) {
    ui.text_in(
        text,
        Rect::new(r.x, r.y, r.w, LINE),
        PX,
        Weight::Regular,
        th().text_faint,
        Align::Left,
    );
}

/// A small heading; moves `y` past it.
pub fn heading(ui: &mut Ui, r: Rect, y: &mut f32, title: &str) {
    ui.text(
        &title.to_uppercase(),
        Vec2::new(r.x, *y + 14.0),
        10.5,
        Weight::Bold,
        th().text_dim,
        Align::Left,
    );
    *y += 20.0;
}

/// A name and its value on one line.
pub fn kv(ui: &mut Ui, r: Rect, y: &mut f32, k: &str, v: &str) {
    let row = Rect::new(r.x, *y, r.w, LINE - 2.0);
    if ui.rect_visible(row) {
        let kw = (r.w * 0.42).min(200.0);
        ui.text_in(
            k,
            Rect::new(row.x, row.y, kw, row.h),
            PX,
            Weight::Regular,
            th().text_dim,
            Align::Left,
        );
        ui.text_in(
            v,
            Rect::new(row.x + kw, row.y, row.w - kw, row.h),
            PX,
            Weight::Medium,
            th().text,
            Align::Left,
        );
    }
    *y += LINE - 2.0;
}

/// A button of a widget; true when clicked.
pub fn button(ui: &mut Ui, name: &str, r: Rect, label: &str) -> bool {
    ui.button(name, r, label, None, omsi_ui::kit::ButtonKind::Normal)
}

/// Buttons in a row from `x` at `y`, each as wide as its label; the one clicked.
pub fn buttons(ui: &mut Ui, key: &str, r: Rect, y: &mut f32, labels: &[&str]) -> Option<usize> {
    let mut x = r.x;
    let mut out = None;
    for (k, l) in labels.iter().enumerate() {
        let w = ui.width(l, 13.0, Weight::Medium) + 22.0;
        if x + w > r.right() && x > r.x {
            x = r.x;
            *y += 30.0;
        }
        if button(ui, &format!("{key}-{k}"), Rect::new(x, *y, w, 26.0), l) {
            out = Some(k);
        }
        x += w + 6.0;
    }
    *y += 32.0;
    out
}

/// Edits of text and numbers being typed (committed when the field lets the keyboard go),
/// and of the game's numbers being dragged (committed when the mouse lets go).
#[derive(Default)]
pub struct Edits {
    text: BTreeMap<String, String>,
    num: BTreeMap<String, f32>,
}

thread_local! {
    static EDITS: std::cell::RefCell<Edits> = std::cell::RefCell::new(Edits::default());
}

/// The control of variable `name` in row `r`: a switch, a list, a slider or a field, as its
/// kind is. The value is set through the registry (a game's variable as a request).
pub fn var_control(ui: &mut Ui, vars: &mut Vars, name: &str, label: &str, r: Rect) {
    let Some(v) = vars.var(name).cloned() else {
        empty(ui, r, &format!("{name}: not there"));
        return;
    };
    let key = format!("vc-{name}");
    if v.is(READONLY) {
        let kw = r.w * 0.5;
        ui.text_in(
            label,
            Rect::new(r.x, r.y, kw, r.h),
            PX,
            Weight::Regular,
            th().text_soft,
            Align::Left,
        );
        ui.text_in(
            &v.value,
            Rect::new(r.x + kw, r.y, r.w - kw, r.h),
            PX,
            Weight::Medium,
            th().text,
            Align::Right,
        );
        return;
    }
    match &v.kind {
        Kind::Bool => {
            let mut on = v.on();
            if ui.toggle(&key, r, &mut on, label) {
                let _ = vars.set(name, if on { "1" } else { "0" });
            }
        }
        Kind::Enum(options) => {
            let kw = (r.w * 0.5).min(r.w - 120.0).max(60.0);
            ui.text_in(
                label,
                Rect::new(r.x, r.y, kw, r.h),
                13.0,
                Weight::Regular,
                th().text_soft,
                Align::Left,
            );
            let mut sel = options.iter().position(|o| *o == v.value).unwrap_or(0);
            if ui.select(
                &key,
                Rect::new(r.x + kw, r.y, r.w - kw, r.h),
                &mut sel,
                options,
            ) {
                let _ = vars.set(name, &options[sel]);
            }
        }
        Kind::Float { min, max, step } if max - min < 1.0e6 => {
            let app = v.is(APP);
            let now: f32 = v.value.parse().unwrap_or(0.0);
            let mut x = EDITS
                .with(|e| e.borrow().num.get(name).copied())
                .unwrap_or(now);
            let step = if *step > 0.0 {
                *step as f32
            } else {
                ((max - min) / 200.0) as f32
            };
            let fmt = |x: f32| crate::vars::fmt_float(x as f64);
            if ui.slider(&key, r, &mut x, *min as f32, *max as f32, step, label, &fmt) {
                if app {
                    EDITS.with(|e| e.borrow_mut().num.insert(name.to_string(), x));
                } else {
                    let _ = vars.set(name, &x.to_string());
                }
            }
            // (the game's number is asked for once the mouse lets go)
            if app && !ui.input.down {
                if let Some(x) = EDITS.with(|e| e.borrow_mut().num.remove(name)) {
                    let _ = vars.set(name, &x.to_string());
                }
            }
        }
        Kind::Int { min, max } if max - min <= 100_000 => {
            let now: f32 = v.value.parse().unwrap_or(0.0);
            let app = v.is(APP);
            let mut x = EDITS
                .with(|e| e.borrow().num.get(name).copied())
                .unwrap_or(now);
            let fmt = |x: f32| format!("{x:.0}");
            if ui.slider(&key, r, &mut x, *min as f32, *max as f32, 1.0, label, &fmt) {
                if app {
                    EDITS.with(|e| e.borrow_mut().num.insert(name.to_string(), x));
                } else {
                    let _ = vars.set(name, &x.round().to_string());
                }
            }
            if app && !ui.input.down {
                if let Some(x) = EDITS.with(|e| e.borrow_mut().num.remove(name)) {
                    let _ = vars.set(name, &x.round().to_string());
                }
            }
        }
        _ => {
            let kw = (r.w * 0.45).min(r.w - 120.0).max(60.0);
            ui.text_in(
                label,
                Rect::new(r.x, r.y, kw, r.h),
                13.0,
                Weight::Regular,
                th().text_soft,
                Align::Left,
            );
            let mut text = EDITS
                .with(|e| e.borrow().text.get(name).cloned())
                .unwrap_or_else(|| v.value.clone());
            let field = Rect::new(r.x + kw, r.y, r.w - kw, r.h);
            let enter =
                ui.focus == Some(id_of(&key)) && ui.input.keys.contains(&omsi_ui::kit::Key::Enter);
            if ui.text_input(&key, field, &mut text, "", None) {
                EDITS.with(|e| e.borrow_mut().text.insert(name.to_string(), text.clone()));
            }
            let focused = ui.focus == Some(id_of(&key));
            if (!focused || enter) && text != v.value {
                if let Some(t) = EDITS.with(|e| e.borrow_mut().text.remove(name)) {
                    if let Err(err) = vars.set(name, &t) {
                        crate::logbus::push(crate::logbus::Level::Error, "devtools", &err);
                    }
                }
            } else if !focused {
                EDITS.with(|e| e.borrow_mut().text.remove(name));
            }
        }
    }
    if !v.help.is_empty() {
        ui.tooltip(r, &v.help);
    }
}

/// A line graph of `values` over `r`, scaled to `top`.
pub fn graph(ui: &mut Ui, r: Rect, values: &[f32], top: f32, c: Color) {
    ui.p().rounded(r, 4.0, th().surface_2);
    if values.len() < 2 || top <= 0.0 {
        return;
    }
    let n = values.len();
    let dx = r.w / (n - 1) as f32;
    let at = |k: usize, v: f32| {
        Vec2::new(
            r.x + k as f32 * dx,
            r.bottom() - (v / top).clamp(0.0, 1.0) * (r.h - 2.0),
        )
    };
    for k in 1..n {
        ui.p()
            .line(at(k - 1, values[k - 1]), at(k, values[k]), 1.5, c);
    }
}

/// A row of a table: cells at the given fractions of the width.
pub fn cells(ui: &mut Ui, r: Rect, cols: &[(f32, &str, Align)], strong: bool) {
    let mut x = r.x;
    for (frac, text, align) in cols {
        let w = r.w * frac;
        ui.text_in(
            text,
            Rect::new(x + 2.0, r.y, w - 4.0, r.h),
            PX,
            if strong {
                Weight::Bold
            } else {
                Weight::Regular
            },
            if strong { th().text_dim } else { th().text },
            *align,
        );
        x += w;
    }
}

/// A list that scrolls, of `n` rows of `LINE`, drawing only the rows in view.
pub fn rows(ui: &mut Ui, name: &str, r: Rect, n: usize, row: &mut dyn FnMut(&mut Ui, usize, Rect)) {
    ui.scroll_area(name, r, &mut |ui, area| {
        for k in 0..n {
            let rr = Rect::new(area.x, area.y + k as f32 * LINE, area.w - 8.0, LINE);
            if rr.bottom() < r.y || rr.y > r.bottom() {
                continue;
            }
            row(ui, k, rr);
        }
        n as f32 * LINE
    });
}

/// The controls of the variables named (those the game has), one a row from `y`.
pub fn var_rows(ui: &mut Ui, vars: &mut Vars, list: &[(&str, &str)], r: Rect, y: &mut f32) {
    for (name, label) in list {
        if vars.var(name).is_none() {
            continue;
        }
        var_control(ui, vars, name, label, Rect::new(r.x, *y, r.w, 26.0));
        *y += 32.0;
    }
}

/// The game's facts of group `group` (`World::status`).
pub fn status(ui: &mut Ui, world: &crate::World, group: &str, r: Rect, y: &mut f32) {
    for (_, k, v) in world.status.iter().filter(|s| s.0 == group) {
        kv(ui, r, y, k, v);
    }
}
