//! The bus chooser, with the same showroom and cameras as the launcher.

use super::*;
use crate::game_lists::{bus_preview::selectable, place_list};
use crate::launcher::showroom::PreviewView;

fn panes(body: Rect) -> (Rect, Rect) {
    if body.w >= 760.0 || (body.w >= 500.0 && body.h < 480.0) {
        let width = (body.w * 0.36).clamp(240.0, 400.0);
        (
            Rect::new(body.x, body.y, width, body.h),
            Rect::new(body.x + width + GAP, body.y, body.w - width - GAP, body.h),
        )
    } else {
        let height = (body.h * 0.5).clamp(80.0, 480.0);
        (
            Rect::new(body.x, body.y, body.w, height),
            Rect::new(
                body.x,
                body.y + height + GAP,
                body.w,
                (body.h - height - GAP).max(0.0),
            ),
        )
    }
}

pub(super) fn draw(sh: &mut Shell, v: &PauseView, list: &ListView, body: Rect) {
    let (left, right) = panes(body);
    sh.ui.panel(left);
    if list.key == "PlaceMaker" {
        bus_tree(sh, v, list, left.inset(10.0));
    } else {
        super::list_rows(sh, v, list, left.inset(10.0), true);
    }
    sh.ui.panel(right);
    let inner = right.inset(12.0);
    let footer = Rect::new(inner.x, (inner.bottom() - 40.0).max(inner.y), inner.w, 40.0);
    let picture = Rect::new(
        inner.x,
        inner.y,
        inner.w,
        (inner.h - 140.0).max(0.0).min(inner.w * 0.64),
    );
    if picture.h >= 40.0 {
        sh.ui.p().rounded(picture, 8.0, th().surface_2);
        if let Some(texture) = sh.bus_preview.texture.filter(|_| sh.bus_preview.ready) {
            // The showroom always sends 16:9; fit it without stretching the bus.
            let height = (picture.w * 9.0 / 16.0).min(picture.h);
            let width = height * 16.0 / 9.0;
            let fitted = Rect::new(
                picture.center().x - width * 0.5,
                picture.center().y - height * 0.5,
                width,
                height,
            );
            sh.ui.image(fitted, texture, 8.0);
        } else {
            let text = if sh.bus_preview.busy {
                "Loading vehicle..."
            } else if sh.bus_preview.error.is_some() {
                "No preview of this bus"
            } else {
                "No preview"
            };
            sh.ui.text_in(
                &omsi_ui::tr(text),
                picture,
                14.0,
                Weight::Regular,
                th().text_dim,
                Align::Center,
            );
        }
        camera_controls(sh, picture);
    }
    let text_y = if picture.h >= 40.0 {
        picture.bottom() + 8.0
    } else {
        inner.y
    };
    if text_y + 44.0 < footer.y {
        sh.ui.text_in(
            &sh.bus_preview.title,
            Rect::new(inner.x, text_y, inner.w, 24.0),
            16.0,
            Weight::Bold,
            th().text,
            Align::Left,
        );
        sh.ui.text_in(
            &sh.bus_preview.meta,
            Rect::new(inner.x, text_y + 27.0, inner.w, 20.0),
            12.0,
            Weight::Regular,
            th().text_dim,
            Align::Left,
        );
    }
    if picture.bottom() + 72.0 < footer.y {
        sh.ui.text_in(
            &omsi_ui::tr("Drag to turn, scroll to zoom"),
            Rect::new(inner.x, picture.bottom() + 62.0, inner.w, 20.0),
            11.0,
            Weight::Regular,
            th().text_dim,
            Align::Left,
        );
    }
    let selected = list
        .items
        .get(list.sel)
        .is_some_and(|row| selectable(row.0));
    let mut next = footer;
    // (the driven bus's own livery list places nothing)
    let places = list.key.starts_with("Place")
        && list
            .items
            .get(list.sel)
            .is_some_and(|row| !row.0.starts_with("depot "));
    if selected && places {
        let half = (footer.w - GAP) * 0.5;
        next = Rect::new(footer.x, footer.y, half, footer.h);
        let now = Rect::new(next.right() + GAP, footer.y, half, footer.h);
        if sh.ui.button(
            "pause-bus-place",
            now,
            &omsi_ui::tr("Place a vehicle"),
            Some("directions_bus"),
            ButtonKind::Primary,
        ) {
            sh.actions.push(Action::PlaceNow(list.sel));
        }
    }
    if selected
        && sh.ui.button(
            "pause-bus-continue",
            next,
            &omsi_ui::tr("Continue"),
            Some("arrow_forward"),
            if places {
                ButtonKind::Normal
            } else {
                ButtonKind::Primary
            },
        )
    {
        sh.actions.push(Action::Choose(list.sel));
    }
}

/// The buses under their makes, which open in place; the search stays above them.
fn bus_tree(sh: &mut Shell, v: &PauseView, list: &ListView, r: Rect) {
    const SEARCH: f32 = 44.0;
    let items = &list.items;
    let mut acts = Vec::new();
    let row_id = |k: usize| format!("pause-lr-{}-{k}", list.key);
    if let Some(k) = items.iter().position(|row| row.0 == "search") {
        let field = Rect::new(r.x, r.y, r.w, SEARCH - 4.0);
        if sh.ui.row(&row_id(k), field, k == list.sel) {
            acts.push(Action::Choose(k));
        }
        super::search_field(&mut sh.ui, field.inset(2.0), items[k].1);
    }
    let r = Rect::new(r.x, r.y + SEARCH, r.w, (r.h - SEARCH).max(0.0));
    let key = format!("pause-list-{}", list.key);
    let mut chosen = None;
    sh.ui.scroll_area(&key, r, &mut |ui, view| {
        let mut y = view.y;
        let mut makes = false;
        for (k, &(id, label)) in items.iter().enumerate() {
            if matches!(id, "search" | "back") {
                continue;
            }
            if id == crate::game_lists::HEADING {
                let line = Rect::new(view.x + 10.0, y + 8.0, view.w - 20.0, 28.0);
                ui.heading(line, label, None);
                y += 34.0;
                continue;
            }
            let (depth, name, detail) = place_list::parts(label);
            let h = if detail.is_empty() { 44.0 } else { 50.0 };
            let row = Rect::new(view.x, y, view.w - 8.0, h - 2.0);
            y += h;
            makes |= depth == 0;
            if k == list.sel {
                chosen = Some((row.y - view.y, h));
            }
            if !ui.rect_visible(row) {
                continue;
            }
            let marked = k == list.sel;
            if ui.row(&row_id(k), row, marked) {
                acts.push(if selectable(id) {
                    Action::BusSelect(k)
                } else {
                    Action::Choose(k)
                });
            }
            let ink = if marked || ui.hover(row) {
                th().text
            } else {
                th().text_soft
            };
            let cy = row.center().y;
            let x = row.x + 40.0 + 16.0 * depth.saturating_sub(1) as f32;
            let icon = match depth {
                0 => "directions_bus",
                _ if id.starts_with("depot ") => "garage",
                _ if !makes => "star",
                _ => "",
            };
            if !icon.is_empty() {
                let at = Vec2::new(row.x + 21.0, cy);
                ui.icon(icon, at, 18.0, th().text_dim);
            }
            let mut right = row.right() - 10.0;
            if place_list::opens(id) {
                let open = place_list::is_open(|k| items.get(k).map(|row| row.1), k);
                let icon = if open { "expand_more" } else { "chevron_right" };
                ui.icon(icon, Vec2::new(right - 8.0, cy), 18.0, th().text_dim);
                right -= 24.0;
            }
            let weight = if depth == 0 {
                Weight::Bold
            } else {
                Weight::Regular
            };
            let mut line = Rect::new(x, row.y, right - x, row.h);
            if !detail.is_empty() {
                line = Rect::new(x, row.y + 5.0, right - x, 20.0);
                let under = Rect::new(x, row.y + 25.0, right - x, 17.0);
                let dim = th().text_dim;
                ui.text_in(detail, under, 11.5, Weight::Regular, dim, Align::Left);
            }
            ui.text_in(name, line, 13.5, weight, ink, Align::Left);
        }
        y - view.y + 4.0
    });
    // (a list just opened shows the line chosen, wherever it was scrolled to)
    let now = (id_of(&key), list.sel);
    let opened = sh.last_sel.is_none_or(|last| last.0 != now.0);
    if let Some((y, h)) = chosen.filter(|_| opened || (v.kbd && sh.last_sel != Some(now))) {
        // (with the heading above a section's first line)
        let above = if list.sel <= 2 { y } else { 0.0 };
        sh.ui.scroll_to(&key, y - above, h + above, r.h);
    }
    sh.last_sel = Some(now);
    sh.actions.extend(acts);
}

fn camera_controls(sh: &mut Shell, picture: Rect) {
    let bar_h = if picture.w < 420.0 { 28.0 } else { 32.0 };
    let labels = [
        (PreviewView::Outside, "Outside view", "directions_bus"),
        (PreviewView::Passenger, "Passenger view", "groups"),
        (PreviewView::Driver, "Driver's view", "person"),
    ];
    let width = ((picture.w - 16.0) / 3.0).min(150.0);
    let bar = Rect::new(
        picture.right() - width * 3.0 - 8.0,
        picture.y + 8.0,
        width * 3.0,
        bar_h,
    );
    for (i, (view, label, icon)) in labels.into_iter().enumerate() {
        if view != PreviewView::Outside && !sh.bus_preview.views.contains(&view.name()) {
            continue;
        }
        let rect = Rect::new(bar.x + i as f32 * width, bar.y, width - 3.0, bar.h);
        let text = if width < 112.0 {
            "".into()
        } else {
            omsi_ui::tr(label)
        };
        if sh.ui.button(
            &format!("pause-bus-view-{}", view.name()),
            rect,
            &text,
            Some(icon),
            if sh.bus_preview.view == view {
                ButtonKind::Primary
            } else {
                ButtonKind::Normal
            },
        ) {
            sh.bus_preview.view = view;
        }
        sh.ui.tooltip(rect, &omsi_ui::tr(label));
    }
    let drag_area = Rect::new(
        picture.x,
        bar.bottom() + 4.0,
        picture.w,
        (picture.bottom() - bar.bottom() - 4.0).max(0.0),
    );
    let (_, down, _) = sh.ui.interact(id_of("pause-bus-orbit"), drag_area);
    let mouse = sh.ui.input.mouse;
    if down {
        if let Some(last) = sh.bus_preview.drag {
            let delta = mouse - last;
            sh.bus_preview.orbit.0 += delta.x;
            sh.bus_preview.orbit.1 += delta.y;
        }
        sh.bus_preview.drag = Some(mouse);
    } else {
        sh.bus_preview.drag = None;
    }
    if sh.ui.hover(picture) && sh.ui.input.wheel.y != 0.0 {
        sh.bus_preview.zoom =
            (sh.bus_preview.zoom * (-sh.ui.input.wheel.y * 0.12).exp()).clamp(0.3, 4.0);
        sh.ui.input.wheel.y = 0.0;
    }
}

#[cfg(test)]
#[path = "vehicles_tests.rs"]
mod tests;
