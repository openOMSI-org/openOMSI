//! The pause menu's parts that know nothing of the game: tabs, categories, cards, drop-downs.

use crate::{navigation::Category, phone};
use glam::Vec2;
use omsi_ui::kit::{Ui, id_of};
use omsi_ui::paint::Align;
use omsi_ui::theme::*;
use omsi_ui::{Color, Rect, Weight};

/// The launcher's tabs: the titles in a row, the chosen one in the text colour over an amber
/// line, the others muted. Returns the one clicked, and how many rows they took (a narrow
/// screen has them on a second row: the last ones were cut off and could not be reached).
pub fn tabs(
    ui: &mut Ui,
    at: Vec2,
    titles: &[String],
    chosen: usize,
    max_w: f32,
) -> (Option<usize>, usize) {
    let mut x = at.x;
    let mut row = 0;
    let mut out = None;
    for (i, t) in titles.iter().enumerate() {
        let w = ui.width(&omsi_ui::tr(t), 14.0, Weight::Medium) + 4.0;
        if x + w > at.x + max_w && x > at.x {
            x = at.x;
            row += 1;
        }
        let r = Rect::new(x, at.y + row as f32 * 38.0, w, 38.0);
        let (h, _, clicked) = ui.interact(id_of(&format!("pause-tab-{i}")), r);
        let on = i == chosen;
        ui.text_in(
            t,
            r,
            14.0,
            Weight::Medium,
            if on || h { th().ink } else { th().ink_muted },
            Align::Center,
        );
        if on {
            ui.p()
                .rect(Rect::new(r.x, r.bottom() - 2.0, r.w, 2.0), th().accent);
        }
        if clicked && !on {
            out = Some(i);
        }
        x += w + 22.0;
    }
    (out, row + 1)
}

/// A category of the pause menu in its list.
pub fn category_button(ui: &mut Ui, category: Category, selected: bool, rect: Rect) -> bool {
    let name = format!("pause-category-{category:?}");
    let (icon, title) = (category.icon(), category.title());
    rail_button(ui, &name, icon, title, selected, rect)
}

/// A line of the rail beside a page.
pub fn rail_button(
    ui: &mut Ui,
    name: &str,
    icon: &str,
    title: &str,
    selected: bool,
    rect: Rect,
) -> bool {
    let (hovered, _, clicked) = ui.interact(id_of(name), rect);
    let t = ui.anim(
        id_of(&format!("{name}-hover")),
        if hovered { 1.0 } else { 0.0 },
        0.08,
    );
    ui.p().rounded(
        rect,
        corner(10.0),
        if selected {
            th().accent.alpha(0.10)
        } else {
            th().surface_2.alpha(t)
        },
    );
    let color = if selected {
        th().accent
    } else {
        th().ink_2.mix(th().ink, t)
    };
    ui.icon(icon, Vec2::new(rect.x + 23.0, rect.center().y), 22.0, color);
    let title = omsi_ui::tr(title);
    if rect.h < 45.0 {
        // (a phone's: the whole name, smaller where it is long)
        let room = Rect::new(rect.x + 44.0, rect.y, (rect.w - 50.0).max(0.0), rect.h);
        let px = 15.0 * (room.w / ui.width(&title, 15.0, Weight::Medium)).clamp(0.75, 1.0);
        ui.text_in(&title, room, px, Weight::Medium, color, Align::Left);
        return clicked;
    }
    ui.text_in(
        &title,
        Rect::new(rect.x + 48.0, rect.y, (rect.w - 71.0).max(0.0), rect.h),
        17.0,
        Weight::Medium,
        color,
        Align::Left,
    );
    ui.icon(
        "chevron_right",
        Vec2::new(rect.right() - 15.0, rect.center().y),
        15.0,
        color.alpha(0.6),
    );
    clicked
}

/// The large button of a rail: Resume, Quit.
pub fn session_button(
    ui: &mut Ui,
    name: &str,
    icon: &str,
    label: &str,
    primary: bool,
    rect: Rect,
) -> bool {
    let (hovered, _, clicked) = ui.interact(id_of(name), rect);
    let t = ui.anim(
        id_of(&format!("{name}-hover")),
        if hovered { 1.0 } else { 0.0 },
        0.08,
    );
    let fill = if primary {
        th().accent.mix(th().accent_hover, t)
    } else {
        th().surface_2.mix(th().danger_2.alpha(0.15), t)
    };
    let ink = if primary {
        th().accent_ink
    } else {
        th().danger_2
    };
    // (a button is solid in every look, glass or not: the glass is the panels')
    ui.p().rounded(rect, corner(12.0), fill);
    if !primary && th().glass.is_some() {
        // (on glass a hairline of the red sets it off, as the add-ons' own danger buttons)
        ui.p().rounded_border(
            rect,
            corner(12.0),
            1.0,
            th().danger_2.alpha(0.35 + 0.25 * t),
        );
    }
    let width = ui.width(label, 18.0, Weight::Bold);
    let x = rect.center().x - (width + 32.0) * 0.5;
    ui.icon(icon, Vec2::new(x + 12.0, rect.center().y), 24.0, ink);
    ui.text_in(
        label,
        Rect::new(x + 32.0, rect.y, width + 2.0, rect.h),
        18.0,
        Weight::Bold,
        ink,
        Align::Left,
    );
    clicked
}

/// An action of the pause menu.
pub struct Card<'a> {
    pub icon: &'a str,
    pub text: &'a str,
    pub hint: &'a str,
    pub danger: bool,
    pub disabled: bool,
    pub keyboard: bool,
    /// One of the quick actions: its icon in the accent colour.
    pub shortcut: bool,
}

/// The card of an action; `name` tells it apart. Returns clicked.
pub fn card(ui: &mut Ui, name: &str, rect: Rect, c: &Card) -> bool {
    let Card {
        keyboard,
        shortcut,
        disabled,
        danger,
        text,
        ..
    } = *c;
    let (hovered, _, clicked) = ui.interact(id_of(&format!("pause-card-{name}")), rect);
    let t = ui.anim(
        id_of(&format!("pause-card-hover-{name}")),
        if hovered && !disabled { 1.0 } else { 0.0 },
        0.08,
    );
    let fill = if keyboard {
        th().surface.mix(th().accent, 0.12)
    } else {
        th().surface.mix(th().surface_2, t)
    };
    // (a card is a button: solid in every look - the glass is the panels' and the rail's)
    ui.p().rounded(rect, corner(18.0), fill);
    if th().glass.is_some() && !keyboard {
        ui.p()
            .rounded_border(rect, corner(18.0), 1.0, Color::WHITE.alpha(0.08 + 0.06 * t));
    }
    if keyboard {
        ui.p().rounded_border(rect, corner(18.0), 2.0, th().accent);
    }
    let ink = if disabled {
        th().ink_muted
    } else if danger {
        th().danger_2
    } else {
        th().ink
    };
    let icon_c = if shortcut { th().accent } else { th().ink_2 };
    // (a phone's card: its icon and its name)
    let low = rect.h < 100.0;
    let tile = if low {
        Rect::new(rect.x + 10.0, rect.y + 11.0, 38.0, 38.0)
    } else {
        Rect::new(rect.x + 18.0, rect.y + 37.0, 46.0, 46.0)
    };
    ui.p().rounded(
        tile,
        corner(14.0),
        if shortcut {
            th().accent.alpha(0.10)
        } else {
            th().surface_2
        },
    );
    ui.icon(c.icon, tile.center(), 27.0, icon_c);
    if low {
        let (x, w) = (tile.right() + 10.0, (rect.w - 66.0).max(0.0));
        let h = ui.paragraph_height(text, w, 14.0, Weight::Medium);
        let at = Vec2::new(x, rect.center().y - h * 0.5);
        ui.paragraph_as_is(text, at, w, 14.0, Weight::Medium, ink);
        return clicked && !disabled;
    }
    let content = Rect::new(
        rect.x + 80.0,
        rect.y + 26.0,
        (rect.w - 112.0).max(0.0),
        29.0,
    );
    ui.text_in(text, content, 18.0, Weight::Bold, ink, Align::Left);
    let hint = c.hint;
    // (a narrow card - a phone's - breaks its hint over two lines rather than cutting it)
    let two_lines = ui.fonts.width(hint, 14.5, Weight::Regular) > content.w
        && ui.paragraph_height(hint, content.w, 13.5, Weight::Regular) <= 13.5 * 1.38 * 2.0;
    if two_lines {
        ui.paragraph_as_is(
            hint,
            Vec2::new(content.x, rect.y + 58.0),
            content.w,
            13.5,
            Weight::Regular,
            th().ink_muted,
        );
    } else {
        ui.text_in(
            hint,
            Rect::new(content.x, rect.y + 65.0, content.w, 25.0),
            14.5,
            Weight::Regular,
            th().ink_muted,
            Align::Left,
        );
    }
    ui.icon(
        "chevron_right",
        Vec2::new(rect.right() - 19.0, rect.center().y),
        17.0,
        th().ink_muted,
    );
    clicked && !disabled
}

/// A drop-down open over a row of a settings window: the entries, the one the keyboard is
/// on, the first one shown and the one in force now.
pub struct Dropdown<'a> {
    pub row: usize,
    pub items: Vec<&'a str>,
    pub sel: usize,
    pub top: usize,
    pub current: Option<usize>,
}

/// What a click with an open drop-down does.
pub enum Pick {
    Entry(usize),
    Close,
}

/// Where the open drop-down's list lies under (or over) its field `a`.
/// A phone has it over the middle of the screen, as high as it needs: beside a field in the
/// middle of a screen held across it showed two of its lines.
pub fn dropdown_rect(a: Rect, n: usize, ui: &Ui) -> Rect {
    let size = ui.size;
    if phone(ui.size, ui.input.touch) {
        let w = (size.x - 32.0).min(360.0);
        let h = (n as f32 * 34.0 + 8.0).min(size.y - 24.0);
        return Rect::new((size.x - w) * 0.5, (size.y - h) * 0.5, w, h);
    }
    let h = (n as f32 * 34.0 + 8.0).min(300.0);
    let below = size.y - a.bottom() - 12.0;
    let y = if below >= h || below >= a.y - 12.0 {
        a.bottom() + 4.0
    } else {
        a.y - 4.0 - h
    };
    Rect::new(a.x, y, a.w, h.min(below.max(a.y - 12.0)))
}

/// The open drop-down as the launcher's: a list over everything, the value in force ticked.
pub fn dropdown(ui: &mut Ui, d: &Dropdown, a: Rect, kbd: bool) -> Option<Pick> {
    let rr = dropdown_rect(a, d.items.len(), ui);
    // (over the scroll area's clip: a layer of its own over the whole window)
    ui.push_clip(Rect::new(0.0, 0.0, ui.size.x, ui.size.y), 0.0);
    if phone(ui.size, ui.input.touch) {
        let all = Rect::new(0.0, 0.0, ui.size.x, ui.size.y);
        ui.p().rect(all, Color::BLACK.alpha(0.5));
    }
    ui.p()
        .rounded(rr.inset(-2.0), 10.0, Color::rgba(0, 0, 0, 0.35));
    ui.p().rounded(rr, 8.0, th().surface_2);
    let row = 34.0;
    let id = id_of("pause-dropdown");
    let content = d.items.len() as f32 * row + 8.0;
    let max = (content - rr.h).max(0.0);
    let mut scroll = ui
        .scroll
        .get(&id)
        .copied()
        .unwrap_or(d.top as f32 * row)
        .clamp(0.0, max);
    if ui.hover(rr) && ui.input.wheel.y.abs() > 0.0 {
        scroll = (scroll - ui.input.wheel.y * 40.0).clamp(0.0, max);
        ui.input.wheel = Vec2::ZERO;
    }
    if kbd {
        let y = d.sel as f32 * row;
        if y < scroll {
            scroll = y;
        } else if y + row > scroll + rr.h - 8.0 {
            scroll = y + row - rr.h + 8.0;
        }
    }
    ui.scroll.insert(id, scroll);
    ui.push_clip(rr.inset(4.0), 8.0);
    let mut picked = None;
    for (i, item) in d.items.iter().enumerate() {
        let y = rr.y + 4.0 + i as f32 * row - scroll;
        if y + row < rr.y || y > rr.bottom() {
            continue;
        }
        let cell = Rect::new(rr.x + 4.0, y, rr.w - 8.0, row);
        let (h, _, clicked) = ui.interact(id_of(&format!("pause-dd-{i}")), cell);
        if d.current == Some(i) {
            ui.p().rounded(cell, 5.0, th().surface_3);
            ui.icon(
                "check",
                Vec2::new(cell.right() - 16.0, cell.center().y),
                15.0,
                th().accent,
            );
        } else if h || (kbd && d.sel == i) {
            ui.p().rounded(cell, 5.0, th().surface_3.alpha(0.6));
        }
        ui.text_in(
            item,
            Rect::new(cell.x + 10.0, cell.y, cell.w - 36.0, cell.h),
            13.0,
            Weight::Regular,
            th().text,
            Align::Left,
        );
        if clicked {
            picked = Some(i);
        }
    }
    ui.pop_clip();
    if max > 0.0 {
        let bar_h = (rr.h * rr.h / content).max(24.0);
        let y = rr.y + (rr.h - bar_h) * (scroll / max);
        ui.p().rounded(
            Rect::new(rr.right() - 5.0, y, 3.0, bar_h),
            1.5,
            Color::WHITE.alpha(0.3),
        );
    }
    ui.pop_clip();
    if rr.contains(ui.input.mouse) {
        ui.over_ui = true;
    }
    let outside = !rr.contains(ui.input.mouse) && !a.contains(ui.input.mouse);
    // (a click anywhere else closes it, and does nothing else)
    picked
        .map(Pick::Entry)
        .or((ui.input.pressed && outside).then_some(Pick::Close))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ui(w: f32, h: f32, touch: bool) -> Ui {
        let mut ui = Ui::new();
        ui.input.touch = touch;
        ui.begin(Vec2::new(w, h), 1.0, 0.016);
        ui
    }

    #[test]
    fn a_dropdown_opens_upwards_where_there_is_no_room_below() {
        let ui = ui(1440.0, 880.0, false);
        let low = dropdown_rect(Rect::new(500.0, 800.0, 300.0, 34.0), 6, &ui);
        assert!(low.bottom() <= 800.0, "{low:?}");
        let high = dropdown_rect(Rect::new(500.0, 100.0, 300.0, 34.0), 6, &ui);
        assert!(high.y >= 134.0, "{high:?}");
    }

    #[test]
    fn a_phones_dropdown_shows_every_entry_that_fits_the_screen() {
        let field = Rect::new(400.0, 140.0, 200.0, 38.0);
        let six = dropdown_rect(field, 6, &ui(667.0, 300.0, true));
        assert_eq!(six.h, 6.0 * 34.0 + 8.0);
        let many = dropdown_rect(field, 40, &ui(667.0, 300.0, true));
        assert!(many.y >= 0.0 && many.bottom() <= 300.0, "{many:?}");
    }
}
