//! The system widget: the build, the machine, the system, the graphics card and the screen,
//! by section, with a button to copy all of it.

use omsi_ui::Rect;
use omsi_ui::kit::Ui;

use super::{Ctx, LINE, buttons, empty, heading, kv};

pub fn draw(ui: &mut Ui, c: &mut Ctx, r: Rect) {
    let mut y = r.y;
    if buttons(ui, "sys-b", r, &mut y, &["Copy all"]) == Some(0) {
        c.clipboard = Some(c.sys.text());
    }
    let facts = c.sys.facts();
    if facts.is_empty() {
        empty(ui, Rect::new(r.x, y, r.w, LINE), "Asking the system ...");
        return;
    }
    let area = Rect::new(r.x, y, r.w, (r.bottom() - y).max(LINE));
    ui.scroll_area("sys-list", area, &mut |ui, a| {
        let mut yy = a.y;
        let mut last = "";
        for (s, k, v) in &facts {
            if s != last {
                if !last.is_empty() {
                    yy += 6.0;
                }
                heading(ui, a, &mut yy, s);
                last = s;
            }
            kv(ui, Rect::new(a.x, a.y, a.w - 10.0, a.h), &mut yy, k, v);
            ui.tooltip(Rect::new(a.x, yy - LINE + 2.0, a.w, LINE - 2.0), v);
        }
        yy - a.y
    });
}
