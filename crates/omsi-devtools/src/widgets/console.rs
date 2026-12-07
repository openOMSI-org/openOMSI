//! The console: the log as it comes (every record of the game, at the level `log.capture`
//! keeps) and a line to type commands into, with completion (Tab) and history (Up, Down).

use std::path::{Path, PathBuf};

use omsi_ui::kit::{Key, Ui, id_of};
use omsi_ui::paint::Align;
use omsi_ui::theme::th;
use omsi_ui::{Color, Rect, Weight};

use super::{Ctx, LINE, PX};
use crate::logbus::{self, Level};

const HISTORY: usize = 500;
const FIELD: &str = "console-in";

pub struct Console {
    pub input: String,
    history: Vec<String>,
    /// The line of the history shown (counted from the newest), while stepping through it.
    hist_pos: Option<usize>,
    /// What was typed before stepping into the history.
    typed: String,
    pub view: logbus::View,
    pub follow: bool,
    /// What Tab found when there was more than one.
    candidates: Vec<String>,
    path: PathBuf,
    history_dirty: bool,
    /// The field takes the keyboard as soon as the console opens.
    focused_once: bool,
    shown: usize,
}

impl Console {
    pub fn new(dir: &Path) -> Console {
        let path = dir.join("history.txt");
        let history = std::fs::read_to_string(&path)
            .map(|t| t.lines().map(str::to_string).collect())
            .unwrap_or_default();
        Console {
            input: String::new(),
            history,
            hist_pos: None,
            typed: String::new(),
            view: logbus::View::new(),
            follow: true,
            candidates: Vec::new(),
            path,
            history_dirty: false,
            focused_once: false,
            shown: 0,
        }
    }

    pub fn save_history(&mut self) {
        if !self.history_dirty {
            return;
        }
        self.history_dirty = false;
        let n = self.history.len().saturating_sub(HISTORY);
        if let Some(d) = self.path.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = std::fs::write(&self.path, self.history[n..].join("\n") + "\n");
    }

    fn remember(&mut self, line: &str) {
        if self.history.last().map(String::as_str) != Some(line) {
            self.history.push(line.to_string());
            self.history_dirty = true;
        }
        self.hist_pos = None;
    }

    fn step_history(&mut self, back: bool) {
        if self.history.is_empty() {
            return;
        }
        let pos = match (self.hist_pos, back) {
            (None, true) => {
                self.typed = self.input.clone();
                Some(0)
            }
            (None, false) => None,
            (Some(p), true) => Some((p + 1).min(self.history.len() - 1)),
            (Some(0), false) => None,
            (Some(p), false) => Some(p - 1),
        };
        self.hist_pos = pos;
        self.input = match pos {
            Some(p) => self.history[self.history.len() - 1 - p].clone(),
            None => self.typed.clone(),
        };
    }
}

/// The colour of a line of the log.
pub fn level_colour(l: Level) -> Color {
    match l {
        Level::Error => th().danger,
        Level::Warn => th().warn,
        Level::Info => th().text_soft,
        Level::Debug | Level::Trace => th().text_dim,
        Level::Input => th().accent,
        Level::Output => th().text,
    }
}

/// The level switches and the search over a log view; its height.
pub fn filters(ui: &mut Ui, key: &str, view: &mut logbus::View, r: Rect) -> f32 {
    let labels = ["Errors", "Warnings", "Info", "Debug", "Trace", "Console"];
    let mut x = r.x;
    for (k, l) in labels.iter().enumerate() {
        let w = ui.width(l, 11.5, Weight::Medium) + 14.0;
        let b = Rect::new(x, r.y, w, 22.0);
        let (h, _, c) = ui.interact(id_of(&format!("{key}-lv{k}")), b);
        let on = view.levels[k];
        let fill = if on {
            th().selected
        } else if h {
            th().hover
        } else {
            th().surface_2
        };
        ui.p().rounded(b, 4.0, fill);
        ui.text_in(
            l,
            b,
            11.5,
            Weight::Medium,
            if on { th().text } else { th().text_dim },
            Align::Center,
        );
        if c {
            view.levels[k] = !on;
        }
        x += w + 4.0;
    }
    let q = Rect::new(x + 6.0, r.y, (r.right() - x - 6.0).max(80.0), 22.0);
    ui.text_input(
        &format!("{key}-q"),
        q,
        &mut view.query,
        "Search",
        Some("search"),
    );
    26.0
}

/// The lines of a log view in `r`, the newest kept in view while `follow`.
pub fn lines(
    ui: &mut Ui,
    key: &str,
    view: &mut logbus::View,
    r: Rect,
    follow: &mut bool,
    shown: &mut usize,
) {
    let n = view.update();
    let name = format!("{key}-lines");
    if *follow && n != *shown {
        ui.scroll_to(&name, n as f32 * LINE, LINE, r.h);
    }
    *shown = n;
    // (the wheel up over the lines stops following; down to the end follows again)
    if ui.hover(r) && ui.input.wheel.y > 0.0 {
        *follow = false;
    }
    let off = ui.scroll.get(&id_of(&name)).copied().unwrap_or(0.0);
    if !*follow && off + r.h >= n as f32 * LINE - 2.0 && ui.input.wheel.y < 0.0 {
        *follow = true;
    }
    let first = (off / LINE).floor().max(0.0) as usize;
    let count = (r.h / LINE).ceil() as usize + 2;
    let rows = view.rows(first, first + count);
    ui.p().rounded(r, 4.0, th().surface_2.alpha(0.6));
    ui.scroll_area(&name, r, &mut |ui, area| {
        for (k, e) in rows.iter().enumerate() {
            let y = area.y + (first + k) as f32 * LINE;
            let row = Rect::new(area.x + 6.0, y, area.w - 18.0, LINE);
            let c = level_colour(e.level);
            let mut x = row.x;
            let t = format!("{:8.2}", e.t);
            ui.text_in(
                &t,
                Rect::new(x, row.y, 54.0, row.h),
                11.0,
                Weight::Regular,
                th().text_faint,
                Align::Left,
            );
            x += 58.0;
            if !matches!(e.level, Level::Input | Level::Output) && !e.target.is_empty() {
                let tw = ui.width(&e.target, 11.0, Weight::Medium).min(160.0);
                ui.text_in(
                    &e.target,
                    Rect::new(x, row.y, tw, row.h),
                    11.0,
                    Weight::Medium,
                    th().text_dim,
                    Align::Left,
                );
                x += tw + 8.0;
            }
            let text = if e.level == Level::Input {
                format!("> {}", e.text)
            } else {
                e.text.clone()
            };
            ui.text_in(
                &text,
                Rect::new(x, row.y, row.right() - x, row.h),
                PX,
                Weight::Regular,
                c,
                Align::Left,
            );
            ui.tooltip(row, &e.text);
        }
        n as f32 * LINE
    });
}

pub fn draw(ui: &mut Ui, c: &mut Ctx, r: Rect) {
    let con = &mut *c.console;
    let mut y = r.y;
    y += filters(ui, "con", &mut con.view, Rect::new(r.x, y, r.w, 22.0));
    let field_h = 28.0;
    let cand_h = if con.candidates.is_empty() { 0.0 } else { LINE };
    let list = Rect::new(
        r.x,
        y,
        r.w,
        (r.bottom() - y - field_h - cand_h - 6.0).max(LINE),
    );
    lines(
        ui,
        "con",
        &mut con.view,
        list,
        &mut con.follow,
        &mut con.shown,
    );
    let mut fy = list.bottom() + 4.0;
    if !con.candidates.is_empty() {
        let t = con
            .candidates
            .iter()
            .take(40)
            .cloned()
            .collect::<Vec<_>>()
            .join("   ");
        ui.text_in(
            &t,
            Rect::new(r.x + 4.0, fy, r.w - 8.0, LINE),
            11.5,
            Weight::Regular,
            th().text_dim,
            Align::Left,
        );
        fy += cand_h;
    }
    let field = Rect::new(r.x, fy, r.w - 64.0, field_h);
    let id = id_of(FIELD);
    if !con.focused_once {
        con.focused_once = true;
        ui.focus = Some(id);
    }
    let focused = ui.focus == Some(id);
    let mut submit = false;
    if focused {
        // (Enter runs the line and the field keeps the keyboard; the arrows step through
        // the history; Tab completes)
        let keys = std::mem::take(&mut ui.input.keys);
        for k in keys {
            match k {
                Key::Enter => submit = true,
                Key::Up => {
                    con.step_history(true);
                    ui.caret_to_end(FIELD);
                }
                Key::Down => {
                    con.step_history(false);
                    ui.caret_to_end(FIELD);
                }
                Key::Tab => {
                    let (line, list) =
                        crate::exec::complete(c.vars, &crate::widget_ids(), &con.input);
                    con.input = line;
                    con.candidates = list;
                    ui.caret_to_end(FIELD);
                }
                k => ui.input.keys.push(k),
            }
        }
    }
    if ui.text_input(
        FIELD,
        field,
        &mut con.input,
        "Command, or help",
        Some("terminal"),
    ) {
        con.candidates.clear();
    }
    if ui.button(
        "console-run",
        Rect::new(field.right() + 6.0, fy, 58.0, field_h),
        "Run",
        None,
        omsi_ui::kit::ButtonKind::Primary,
    ) {
        submit = true;
        ui.focus = Some(id);
    }
    if submit {
        let line = con.input.trim().to_string();
        if !line.is_empty() {
            con.remember(&line);
            c.run.push(line);
            con.follow = true;
        }
        con.input.clear();
        con.candidates.clear();
        ui.caret_to_end(FIELD);
    }
}
