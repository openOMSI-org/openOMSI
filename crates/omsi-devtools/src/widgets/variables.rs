//! The variable browsers: every variable (`vars`), the environment flags (`flags`, read
//! only: they are read at start) and the game's settings (`settings`, the `s.*` variables).
//! Each row is the variable's control; the search looks in names and help.

use omsi_ui::Rect;
use omsi_ui::kit::Ui;

use super::{Ctx, LINE, empty, var_control};
use crate::vars::READONLY;

const ROW: f32 = 32.0;

pub struct Browser {
    prefix: String,
    pub query: String,
    pub changed_only: bool,
}

impl Browser {
    pub fn new(prefix: &str) -> Browser {
        Browser {
            prefix: prefix.to_string(),
            query: String::new(),
            changed_only: false,
        }
    }
}

/// `mode`: 0 every variable but the flags, 1 the flags, 2 the settings.
pub fn draw(ui: &mut Ui, c: &mut Ctx, r: Rect, mode: u8) {
    let b: &mut Browser = match mode {
        1 => c.flags,
        2 => c.settings,
        _ => c.browser,
    };
    let key = format!("vb{mode}");
    let mut y = r.y;
    let q = Rect::new(r.x, y, (r.w - 150.0).max(120.0), 26.0);
    ui.text_input(
        &format!("{key}-q"),
        q,
        &mut b.query,
        "Search names and help",
        Some("search"),
    );
    let t = Rect::new(q.right() + 10.0, y, r.right() - q.right() - 10.0, 26.0);
    let label = if mode == 1 {
        "Set only"
    } else {
        "Changed only"
    };
    ui.toggle(&format!("{key}-ch"), t, &mut b.changed_only, label);
    y += 34.0;
    let q = b.query.to_ascii_lowercase();
    let names: Vec<String> = c
        .vars
        .vars()
        .filter(|v| match mode {
            1 => v.name.starts_with("env."),
            2 => v.name.starts_with("s."),
            _ => !v.name.starts_with("env.") && !v.name.starts_with("s."),
        })
        .filter(|v| v.name.starts_with(&b.prefix))
        .filter(|v| {
            q.is_empty()
                || v.name.to_ascii_lowercase().contains(&q)
                || v.help.to_ascii_lowercase().contains(&q)
        })
        .filter(|v| {
            !b.changed_only
                || if mode == 1 {
                    !v.value.is_empty()
                } else {
                    v.value != v.default
                }
        })
        .map(|v| v.name.clone())
        .collect();
    if names.is_empty() {
        empty(ui, Rect::new(r.x, y, r.w, LINE), "Nothing matches");
        return;
    }
    let area = Rect::new(r.x, y, r.w, (r.bottom() - y).max(ROW));
    let vars = &mut *c.vars;
    ui.scroll_area(&format!("{key}-list"), area, &mut |ui, a| {
        for (k, name) in names.iter().enumerate() {
            let row = Rect::new(a.x, a.y + k as f32 * ROW, a.w - 12.0, ROW);
            if row.bottom() < area.y || row.y > area.bottom() {
                continue;
            }
            let Some(v) = vars.var(name).cloned() else {
                continue;
            };
            let changed = v.value != v.default && !v.is(READONLY);
            let ctl = Rect::new(row.x, row.y + 3.0, row.w - 30.0, ROW - 6.0);
            let shown = if mode == 2 {
                name.strip_prefix("s.").unwrap_or(name)
            } else {
                name.as_str()
            };
            var_control(ui, vars, name, shown, ctl);
            if changed {
                let at = glam::Vec2::new(row.right() - 12.0, row.y + ROW / 2.0);
                if ui.icon_button(
                    &format!("{key}-r-{name}"),
                    at,
                    10.0,
                    "restart_alt",
                    &format!("Back to {}", v.default),
                ) {
                    let _ = vars.reset(name);
                }
            }
        }
        names.len() as f32 * ROW
    });
}
