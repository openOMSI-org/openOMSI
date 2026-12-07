//! The log window: the same records as the console, with its own filters, and buttons to
//! save, copy, clear and record the log to a file as it comes.

use omsi_ui::Rect;
use omsi_ui::kit::Ui;

use super::{Ctx, buttons, console};
use crate::logbus;

pub struct LogWidget {
    pub view: logbus::View,
    pub follow: bool,
    shown: usize,
}

impl Default for LogWidget {
    fn default() -> Self {
        LogWidget {
            view: logbus::View::new(),
            follow: true,
            shown: 0,
        }
    }
}

pub fn draw(ui: &mut Ui, c: &mut Ctx, r: Rect) {
    let lw = &mut *c.log;
    let mut y = r.y;
    let rec = if logbus::recording() {
        "Stop recording"
    } else {
        "Record to file"
    };
    let follow = if lw.follow { "Following" } else { "Follow" };
    match buttons(
        ui,
        "log-b",
        r,
        &mut y,
        &["Save", "Copy shown", "Clear", rec, follow],
    ) {
        Some(0) => c.run.push("log save".into()),
        Some(1) => {
            let n = lw.view.len();
            let text = lw
                .view
                .rows(n.saturating_sub(5000), n)
                .iter()
                .map(|e| format!("{:9.3} {:5} {}: {}", e.t, e.level.tag(), e.target, e.text))
                .collect::<Vec<_>>()
                .join("\n");
            c.clipboard = Some(text);
        }
        Some(2) => c.run.push("clear".into()),
        Some(3) => c.run.push(if logbus::recording() {
            "log stop".into()
        } else {
            "log record".into()
        }),
        Some(4) => lw.follow = !lw.follow,
        _ => {}
    }
    y += console::filters(ui, "log", &mut lw.view, Rect::new(r.x, y, r.w, 22.0));
    let list = Rect::new(r.x, y, r.w, (r.bottom() - y).max(super::LINE));
    console::lines(ui, "log", &mut lw.view, list, &mut lw.follow, &mut lw.shown);
}
