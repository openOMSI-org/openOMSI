//! A line's tours as the launcher's Drive page has them: the lines, the tours of the one
//! chosen, and beside them the route of the trip on a map over its stops.

use super::*;
use crate::game_lists::duty_page::DutyPage;

/// Narrower pages keep the tours and the stops alone.
const WIDE: f32 = 900.0;
/// Lower ones have no room for the map over the stops.
const HIGH: f32 = 480.0;

/// Where the columns are: the lines, the tours, the map (when it has room) and the stops.
fn columns(body: Rect, map: bool) -> (Rect, Rect, Option<Rect>, Rect) {
    let col = |x: f32, w: f32| Rect::new(x, body.y, w, body.h);
    let lines = col(body.x, (body.w * 0.23).min(280.0));
    let tours = col(lines.right() + GAP, (body.w * 0.23).min(280.0));
    let x = tours.right() + GAP;
    let side = col(x, body.right() - x);
    if !map || body.h < HIGH {
        return (lines, tours, None, side);
    }
    let h = (body.h * 0.42).min(420.0);
    let top = Rect::new(side.x, side.y, side.w, h);
    let y = top.bottom() + GAP;
    let stops = Rect::new(side.x, y, side.w, body.bottom() - y);
    (lines, tours, Some(top), stops)
}

/// The page in columns; false when `body` is too narrow for them.
pub(super) fn draw(sh: &mut Shell, v: &PauseView, list: &ListView, body: Rect) -> bool {
    let (Some(page), true) = (list.duty, body.w >= WIDE && !phone(&sh.ui)) else {
        return false;
    };
    let (lines, tours, map, stops) = columns(body, page.sketch().is_some());
    line_column(sh, page, lines);
    sh.ui.panel(tours);
    list_rows(sh, v, list, tours.inset(10.0), true);
    if let (Some(r), Some(sketch)) = (map, page.sketch()) {
        sh.ui.panel(r);
        sh.ui.push_clip(r, th().radius);
        let chosen = list.preview.and_then(|p| p.chosen);
        sketch.draw(sh.ui.p(), r, chosen);
        sh.ui.pop_clip();
    }
    if let Some(p) = list.preview {
        preview(sh, p, list, stops);
    }
    true
}

/// The timetable's lines, the one shown marked: a click shows another's tours.
fn line_column(sh: &mut Shell, page: &DutyPage, r: Rect) {
    const KEY: &str = "pause-duty-lines";
    sh.ui.panel(r);
    let inner = r.inset(10.0);
    let mut acts = Vec::new();
    sh.ui.scroll_area(KEY, inner, &mut |ui, view| {
        for (i, (name, facts)) in page.lines.iter().enumerate() {
            let y = view.y + i as f32 * LIST_ROW;
            let row = Rect::new(view.x, y, view.w - 8.0, LIST_ROW - 4.0);
            let on = *name == page.line;
            if ui.row(&format!("pause-duty-line-{i}"), row, on) && !on {
                acts.push(Action::DutyLine(name.clone()));
            }
            let lit = on || ui.hover(row);
            line_row(ui, row, name, facts, lit);
        }
        page.lines.len() as f32 * LIST_ROW
    });
    // (another line came up: it is scrolled into view, once)
    let shown = id_of(&page.line);
    if sh.duty_line != Some(shown) {
        sh.duty_line = Some(shown);
        if let Some(i) = page.lines.iter().position(|l| l.0 == page.line) {
            sh.ui.scroll_to(KEY, i as f32 * LIST_ROW, LIST_ROW, inner.h);
        }
    }
    sh.actions.extend(acts);
}

#[cfg(test)]
#[path = "duty_page_tests.rs"]
mod duty_page_tests;
