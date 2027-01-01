//! The pause menu as a page of the launcher: the launcher's rail on the left with the
//! menu's lines as its pages, the picture of the game beside it, and a list or settings
//! window opened from the rail shown as a launcher page right of it - a title, the tabs as
//! the launcher's segmented bar, the rows in panels of two columns with the launcher's
//! fields, switches and sliders.
//!
//! What a row is comes from `game_lists` as before (`name\u{1f}kind\u{1f}value\u{1f}
//! description\u{1f}fraction`, see `ui::MenuKind::Options`); what a click does goes back to
//! the game as an [`Action`].

mod duty_page;
mod navigation_ui;
pub(crate) mod online_ui;
pub(crate) mod quick_actions;
mod quick_actions_ui;
pub(crate) mod search;
mod vehicles;

use glam::Vec2;
use omsi_settings_ui::menu::{Pick, dropdown, dropdown_rect, tabs};
pub(crate) use omsi_settings_ui::navigation;
use omsi_settings_ui::parse_row;
use omsi_settings_ui::row::{self, Act};
use omsi_ui::paint::Align;
use omsi_ui::{Color, Rect, Weight};

use super::{Action, Shell};
use crate::ui::{DropdownView, MenuKind, Preview};
use omsi_ui::kit::{ButtonKind, Ui, id_of};
use omsi_ui::theme::*;

/// The paused game, dimmed, behind a category page; a list or a settings window has the
/// background solid behind it. In a glass theme the picture is dimmed only a little behind the
/// rail alone, and blurred under some of the background behind a page.
const PAGE_VEIL: f32 = 0.72;
const HOME_VEIL: f32 = 0.85;
const GLASS_HOME_VEIL: f32 = 0.3;
const GLASS_PAGE_VEIL: f32 = 0.5;
/// Compact margins for the existing settings and list pages.
const NARROW: f32 = 560.0;
/// A list's row.
const LIST_ROW: f32 = 40.0;

/// An open list or settings window, as the game has it.
pub(crate) struct ListView<'a> {
    pub kind: MenuKind,
    pub head: Option<(String, String)>,
    pub badge: Option<usize>,
    pub tabs: Option<(Vec<String>, usize)>,
    /// (what it does, what it shows)
    pub items: Vec<(&'a str, &'a str)>,
    pub sel: usize,
    pub preview: Option<&'a Preview>,
    /// What stands beside a line's tours.
    pub duty: Option<&'a crate::game_lists::duty_page::DutyPage>,
    pub pane_first: Option<usize>,
    pub dropdown: Option<DropdownView<'a>>,
    /// Names the list for its scroll position (its kind and page).
    pub key: String,
}

/// What the pause menu shows.
pub(crate) struct PauseView<'a> {
    pub paused: bool,
    pub quick_actions: &'a str,
    /// The game menu's lines.
    pub rail: &'a [crate::app_impl::MenuLine],
    /// The line the keyboard is on (the game menu's, while no list is open).
    pub rail_sel: Option<usize>,
    pub disabled: &'a [&'a str],
    pub list: Option<ListView<'a>>,
    /// The keyboard chose last: its line is shown lit.
    pub kbd: bool,
    /// Key hints (a keyboard is there).
    pub keys: bool,
    /// What the home page sums up of the session.
    pub summary: Summary,
    pub online: online_ui::View,
    /// The graphics confirmation popup is open; the bool is the button the keyboard chose.
    pub graphics_popup: Option<bool>,
}

/// The session as the pause menu's sidebar shows it: the bus and the driver.
#[derive(Default)]
pub(crate) struct Summary {
    pub bus: String,
    pub driver: String,
}

/// The Material icon of a line of the game menu (the launcher's icon set).
pub(crate) fn rail_icon(id: &str) -> &'static str {
    match id {
        "resume" => "play_arrow",
        "tobus" => "directions_bus",
        "options" => "settings",
        "controls" => "sports_esports",
        "camera" => "videocam",
        "photo" | "shot" => "photo_camera",
        "vehicle" => "airport_shuttle",
        "world" => "partly_cloudy_day",
        "map" => "map",
        "streets" => "search",
        "duty" | "company" => "departure_board",
        "skipstop" => "near_me",
        "endduty" | "exercises" | "events" => "sports_score",
        "check" => "check_circle",
        "breakdown" => "build",
        "ai" => "sync_alt",
        "save" => "save",
        "saveslot" => "add",
        "load" => "history",
        "replays" => "play_arrow",
        "copycode" => "content_copy",
        "admin" => "key",
        "players" | "multiplayer" => "group",
        "plugin" => "extension",
        "quit" => "logout",
        _ => "chevron_right",
    }
}

/// A label without the "..." that says it opens more.
fn plain(label: &str) -> (&str, bool) {
    let t = label.trim_end();
    match t.strip_suffix("...").or_else(|| t.strip_suffix('…')) {
        Some(x) => (x.trim_end(), true),
        None => (t, false),
    }
}

fn count_badge_rect(
    title_width: f32,
    badge_width: f32,
    title_x: f32,
    right: f32,
    y: f32,
) -> Option<Rect> {
    let x = title_x + title_width + 12.0;
    (x + badge_width <= right).then(|| Rect::new(x, y + 9.0, badge_width, 22.0))
}

/// Where the pause menu's parts go on a screen of `size` points whose system covers `left`
/// and `right` points of its sides (an iPhone's island, an Android phone's camera cut-out in
/// landscape, see `platform::safe_insets`): the rail's buttons and the page's words beside
/// them, their backgrounds out to the screen's edges. Laid out from the edge, the rail's
/// Resume button, its categories and the page's right-hand column ran under the island.
#[derive(Debug, PartialEq)]
pub(super) struct Frame {
    pub sidebar: bool,
    /// What the rail's contents are moved right by (its background reaches the edge).
    pub inset_left: f32,
    /// The page's contents.
    pub page: Rect,
    /// The page's background (and what the interface takes of the mouse).
    pub backing: Rect,
}

impl Frame {
    pub fn of(size: Vec2, left: f32, right: f32, list: bool) -> Frame {
        let (l, r) = (left.max(0.0), right.max(0.0));
        let room = (size.x - l - r).max(0.0);
        // Drawing a submenu must not change the category that opened it.
        let sidebar = room >= if list { NARROW } else { 700.0 };
        let x = if sidebar { RAIL_W + l } else { l };
        let page = Rect::new(x, 0.0, (size.x - x - r).max(0.0), size.y);
        let from = if sidebar { x } else { 0.0 };
        let backing = Rect::new(from, 0.0, (size.x - from).max(0.0), size.y);
        Frame {
            sidebar,
            inset_left: if sidebar { l } else { 0.0 },
            page,
            backing,
        }
    }

    /// A phone's: the whole screen but what the system covers of its four sides, no rail.
    fn phone(size: Vec2, [l, t, r, b]: [f32; 4]) -> Frame {
        Frame {
            sidebar: false,
            inset_left: 0.0,
            page: Rect::new(l, t, (size.x - l - r).max(0.0), (size.y - t - b).max(0.0)),
            backing: Rect::new(0.0, 0.0, size.x, size.y),
        }
    }
}

pub(super) fn phone(ui: &Ui) -> bool {
    omsi_settings_ui::phone(ui.size, ui.input.touch)
}

/// A phone held across.
fn across(ui: &Ui) -> bool {
    phone(ui) && ui.size.x > ui.size.y
}

pub(crate) fn draw(sh: &mut Shell, v: &PauseView) {
    if sh.pause_category != navigation::Category::Online {
        sh.pause_online.confirm = None;
        sh.pause_online.management = None;
    }
    let saved_click = (sh.ui.input.pressed, sh.ui.input.released);
    let management_open = sh.pause_online.management.is_some();
    let saved_wheel = sh.ui.input.wheel;
    if management_open {
        sh.ui.input.wheel = Vec2::ZERO;
    }
    let graphics_popup = v.graphics_popup;
    if sh.pause_online.confirm.is_some() || management_open || graphics_popup.is_some() {
        sh.ui.input.pressed = false;
        sh.ui.input.released = false;
    }

    if !v
        .list
        .as_ref()
        .is_some_and(|list| list.kind == MenuKind::Options)
    {
        if sh.ui.focus == Some(id_of("pause-settings-search")) {
            sh.ui.focus = None;
        }
        sh.settings_search = Default::default();
    }
    let size = sh.ui.size;
    let (il, it, ir, ib) = crate::platform::safe_insets();
    let k = 1.0 / sh.scale.max(0.25);
    let small = phone(&sh.ui);
    let frame = if small {
        Frame::phone(size, [il * k, it * k, ir * k, ib * k])
    } else {
        Frame::of(size, il * k, ir * k, v.list.is_some())
    };
    let (sidebar, page) = (frame.sidebar, frame.page);
    sh.ui.solid(frame.backing);
    let bg = th().bg;
    let solid = !(sh.pause_hidden && v.list.is_none());
    match (th().glass, sh.ui.backdrop) {
        (Some(_), Some(tex)) if solid => {
            let all = Rect::new(0.0, 0.0, size.x, size.y);
            sh.ui.image(all, tex, 0.0);
            sh.ui.p().rect(all, bg.alpha(GLASS_PAGE_VEIL));
        }
        // (the blurred picture not there yet: as good as solid)
        (Some(_), _) => sh.ui.p().rect(
            frame.backing,
            bg.alpha(if solid { HOME_VEIL } else { GLASS_HOME_VEIL }),
        ),
        (None, _) => sh.ui.p().rect(
            frame.backing,
            if v.list.is_some() {
                bg
            } else {
                bg.alpha(PAGE_VEIL)
            },
        ),
    }
    if let Some(list) = v.list.as_ref() {
        list_page(sh, v, list, page);
    } else if across(&sh.ui) {
        navigation_ui::phone_page(sh, v, page);
    } else {
        navigation_ui::page(sh, v, page, !sidebar);
    }
    if sidebar {
        navigation_ui::rail(sh, v, frame.inset_left);
    }
    (sh.ui.input.pressed, sh.ui.input.released) = saved_click;
    if management_open {
        sh.ui.input.wheel = saved_wheel;
        online_ui::management_modal(sh, &v.online);
    }
    online_ui::confirmation(sh);
    if let Some(apply) = graphics_popup {
        graphics_confirmation(sh, apply);
    }
}

/// The popup Resume raises over pending graphics edits: apply, discard, or keep editing.
fn graphics_confirmation(sh: &mut Shell, apply: bool) {
    let size = sh.ui.size;
    sh.ui.p().rect(
        Rect::new(0.0, 0.0, size.x, size.y),
        Color::BLACK.alpha(0.65),
    );
    let width = (size.x - 32.0).clamp(0.0, 480.0);
    let stacked = width < 400.0;
    let height = if stacked { 216.0 } else { 120.0 };
    let r = Rect::new(
        (size.x - width) * 0.5,
        ((size.y - height) * 0.5).max(0.0),
        width,
        height,
    );
    sh.ui.panel(r);
    let ui = &mut sh.ui;
    ui.text_in(
        &omsi_ui::tr("Apply graphics changes?"),
        Rect::new(r.x + 18.0, r.y + 18.0, r.w - 36.0, 28.0),
        17.0,
        Weight::Bold,
        th().text,
        Align::Left,
    );
    let by = r.y + 60.0;
    let bw = if stacked {
        r.w - 36.0
    } else {
        (r.w - 48.0) / 3.0
    };
    let buttons = [
        ("graphics-popup-keep", "Back", None, ButtonKind::Normal),
        (
            "graphics-popup-cancel",
            "Cancel changes",
            Some(false),
            if apply {
                ButtonKind::Normal
            } else {
                ButtonKind::Danger
            },
        ),
        (
            "graphics-popup-apply",
            "Apply now",
            Some(true),
            if apply {
                ButtonKind::Primary
            } else {
                ButtonKind::Normal
            },
        ),
    ];
    for (i, (id, label, choice, kind)) in buttons.into_iter().enumerate() {
        if ui.button(
            id,
            if stacked {
                Rect::new(r.x + 18.0, by + 48.0 * i as f32, bw, 42.0)
            } else {
                Rect::new(r.x + 18.0 + (bw + 6.0) * i as f32, by, bw, 42.0)
            },
            &omsi_ui::tr(label),
            None,
            kind,
        ) {
            sh.actions.push(Action::GraphicsPopup(choice));
        }
    }
}

/// The pages of a settings window on a phone held across: beside the rows, as the width is
/// there and the height is not.
fn phone_tabs(sh: &mut Shell, titles: &[String], chosen: usize, r: Rect) {
    let mut picked = None;
    sh.ui.scroll_area("pause-phone-tabs", r, &mut |ui, view| {
        for (i, title) in titles.iter().enumerate() {
            let row = Rect::new(view.x, view.y + i as f32 * 42.0, view.w - 8.0, 38.0);
            if ui.row(&format!("pause-tab-{i}"), row, i == chosen) && i != chosen {
                picked = Some(i);
            }
            let ink = if i == chosen { th().ink } else { th().ink_2 };
            let text = row.pad(10.0, 0.0);
            ui.text_in(title, text, 14.0, Weight::Medium, ink, Align::Left);
        }
        titles.len() as f32 * 42.0
    });
    sh.actions.extend(picked.map(Action::Side));
}

/// An open list or settings window as a launcher page right of the rail.
fn list_page(sh: &mut Shell, v: &PauseView, list: &ListView, page: Rect) {
    let small = phone(&sh.ui);
    let across = across(&sh.ui);
    let margin = if small {
        10.0
    } else if page.w < NARROW {
        14.0
    } else {
        32.0
    };
    let (over, under) = if small { (6.0, 6.0) } else { (28.0, 24.0) };
    let w = (page.w - margin * 2.0).min(1400.0);
    let area = Rect::new(
        page.x + margin + ((page.w - margin * 2.0) - w).max(0.0) * 0.5,
        page.y + over,
        w,
        page.h - over - under,
    );
    // the title, with the way back before it
    let (title, sub) = list
        .head
        .clone()
        .unwrap_or_else(|| (omsi_ui::tr("Options").into_owned(), String::new()));
    let back_k = list
        .items
        .iter()
        .position(|(id, label)| *id == "back" && plain(label).0 == omsi_ui::tr("Back").as_ref());
    let side = if small { 44.0 } else { 36.0 };
    let back = Rect::new(area.x, area.y, side, side);
    if sh.ui.icon_button(
        "pause-back",
        back.center(),
        side * 0.5,
        "arrow_back",
        "Back",
    ) {
        sh.actions.push(match (&list.tabs, back_k) {
            (Some((t, _)), _) => Action::Side(t.len()),
            (None, Some(k)) => Action::Choose(k),
            (None, None) => Action::Rail(usize::MAX),
        });
    }
    let tx = area.x + side + 10.0;
    let (title_px, title_y) = if small { (20.0, 5.0) } else { (26.0, 4.0) };
    let title_width = if across && list.kind == MenuKind::Options {
        omsi_settings_ui::phone_search(area).x - tx - 8.0
    } else if small {
        area.right() - omsi_settings_ui::PHONE_CLOSE - tx
    } else if list.kind == MenuKind::Options && area.w >= 760.0 {
        (area.w - 46.0 - (area.w * 0.34).clamp(220.0, 360.0) - 58.0).max(100.0)
    } else {
        area.w - 46.0
    };
    sh.ui.text_in(
        &title,
        Rect::new(tx, area.y + title_y, title_width, 34.0),
        title_px,
        Weight::Bold,
        th().ink,
        Align::Left,
    );
    if let Some(count) = list.badge {
        let text = count.to_string();
        let badge_width = (sh.ui.width(&text, 12.0, Weight::Medium) + 16.0).max(24.0);
        let shown = sh.ui.width(&title, title_px, Weight::Bold);
        let right = if small {
            tx + title_width
        } else {
            area.right()
        };
        if let Some(badge) = count_badge_rect(shown, badge_width, tx, right, area.y) {
            sh.ui.p().rounded(badge, 6.0, th().accent.alpha(0.16));
            sh.ui.text_in(
                &text,
                badge,
                12.0,
                Weight::Medium,
                th().accent,
                Align::Center,
            );
        }
    }
    let sub = if sub.is_empty() {
        list_hint(list.kind)
    } else {
        sub
    };
    // (a phone held across keeps its height for the list)
    let sub = if across { String::new() } else { sub };
    let head = match (small, sub.is_empty()) {
        (false, _) => 70.0,
        (true, true) => 50.0,
        (true, false) => 64.0,
    };
    if !sub.is_empty() {
        sh.ui.text_in(
            &sub,
            Rect::new(tx, area.y + 36.0, title_width, 20.0),
            13.0,
            Weight::Regular,
            th().ink_muted,
            Align::Left,
        );
    }
    let mut body = Rect::new(area.x, area.y + head, area.w, (area.h - head).max(40.0));
    if list.kind == MenuKind::Options {
        search::toolbar(sh, list, area, &mut body);
    }
    // the pages of a settings window: the launcher's tabs
    let pages = list.tabs.as_ref().filter(|(t, _)| t.len() > 1);
    let scrolled = matches!(list.kind, MenuKind::Options | MenuKind::Sections);
    if let Some((titles, at)) = pages.filter(|_| across) {
        let side = Rect::new(body.x, body.y, (body.w * 0.27).clamp(120.0, 190.0), body.h);
        // (an open drop-down can lie over them)
        let input = &mut sh.ui.input;
        let saved = (input.pressed, input.released, input.wheel);
        if list.dropdown.is_some() {
            (input.pressed, input.released, input.wheel) = (false, false, Vec2::ZERO);
        }
        phone_tabs(sh, titles, *at, side);
        let input = &mut sh.ui.input;
        (input.pressed, input.released, input.wheel) = saved;
        let x = side.right() + 10.0;
        body = Rect::new(x, body.y, body.right() - x, body.h);
    } else if let Some((titles, at)) = pages.filter(|_| !(small && scrolled)) {
        let (picked, rows) = tabs(
            &mut sh.ui,
            Vec2::new(body.x, body.y - 6.0),
            titles,
            *at,
            body.w,
        );
        if let Some(tab) = picked {
            sh.actions.push(Action::Side(tab));
        }
        let below = body.y - 6.0 + 38.0 * rows as f32 + 20.0;
        body = Rect::new(body.x, below, body.w, (body.bottom() - below).max(40.0));
    }
    // an open drop-down takes the mouse where it lies (the rows under it do not answer)
    let dd_rect = list.dropdown.as_ref().and_then(|d| {
        sh.dd_anchor
            .map(|a| dropdown_rect(a, d.items.len(), &sh.ui))
    });
    let mouse = sh.ui.input.mouse;
    let saved = (sh.ui.input.pressed, sh.ui.input.released);
    // Reserve the wheel for the popup before drawing controls underneath it.
    let wheel = sh.ui.input.wheel;
    if list.dropdown.is_some() {
        sh.ui.input.wheel = Vec2::ZERO;
    }
    if let Some(r) = dd_rect {
        if r.contains(mouse) || sh.ui.input.pressed {
            sh.ui.input.pressed = false;
            sh.ui.input.released = false;
        }
    }
    let mut anchor: Option<Rect> = None;
    match list.kind {
        MenuKind::Options | MenuKind::Sections => settings_rows(sh, v, list, body, &mut anchor),
        MenuKind::Lines | MenuKind::Tours => timetable_lists(sh, v, list, body),
        MenuKind::Vehicles => vehicles::draw(sh, v, list, body),
        _ => plain_list(sh, v, list, body),
    }
    (sh.ui.input.pressed, sh.ui.input.released) = saved;
    if list.dropdown.is_some() {
        sh.ui.input.wheel = wheel;
    }
    sh.dd_anchor = anchor;
    if let (Some(d), Some(a)) = (list.dropdown.as_ref(), anchor) {
        sh.actions
            .extend(dropdown(&mut sh.ui, d, a, v.kbd).map(|pick| match pick {
                Pick::Entry(i) => Action::Dropdown(i),
                Pick::Close => Action::CloseDropdown,
            }));
    }
}

/// What a list is for, under its title, when the game gives no line of its own.
fn list_hint(kind: MenuKind) -> String {
    let t = match kind {
        MenuKind::Options => "Every change takes effect at once.",
        MenuKind::Lines => "Choose a line of the map's timetable.",
        MenuKind::Tours => "Choose a tour and the stop to start from.",
        _ => "",
    };
    omsi_ui::tr(t).into_owned()
}

/// How high a row of a settings window is: two lines when it has a description.
fn row_h(id: &str, label: &str) -> f32 {
    if id == crate::game_lists::HEADING {
        return 34.0;
    }
    if parse_row(label).desc.is_empty() {
        ROW + 4.0
    } else {
        52.0
    }
}

/// The rows of a settings window in the launcher's panels: two columns side by side where
/// the page is wide enough, the headings of the list as the panels' section titles.
fn settings_rows(
    sh: &mut Shell,
    v: &PauseView,
    list: &ListView,
    body: Rect,
    anchor: &mut Option<Rect>,
) {
    let items = &list.items;
    let hide_back = list.tabs.is_none();
    let back = hide_back
        .then(|| {
            items.iter().position(|&(id, label)| {
                id == "back" && plain(parse_row(label).name).0 == omsi_ui::tr("Back").as_ref()
            })
        })
        .flatten();
    let groups = omsi_settings_ui::filter_groups(
        items,
        crate::game_lists::HEADING,
        back,
        &sh.settings_search.query,
    );
    sh.settings_search.visible = groups
        .iter()
        .flatten()
        .copied()
        .filter(|&k| items[k].0 != crate::game_lists::HEADING)
        .collect();
    if groups.is_empty() {
        sh.ui.text_in(
            &omsi_ui::tr("No matching settings"),
            body,
            14.0,
            Weight::Regular,
            th().ink_muted,
            Align::Center,
        );
    }
    let two = body.w >= 900.0 && groups.iter().flatten().count() > 6;
    let cols = settings_columns(groups, two, items);
    let any_hover = sh.ui.hover(body);
    let key = format!("pause-list-{}", list.key);
    let mut acts: Vec<Action> = Vec::new();
    let mut sel_y: Option<(f32, f32)> = None;
    let mut dd_anchor: Option<Rect> = None;
    let dd_row = list.dropdown.as_ref().map(|d| d.row);
    let small = phone(&sh.ui);
    // (upright, a phone's pages scroll away with their rows)
    let pages = list
        .tabs
        .as_ref()
        .filter(|(t, _)| small && t.len() > 1 && !across(&sh.ui));
    let edge = if small { 12.0 } else { 18.0 };
    sh.ui.scroll_area(&key, body, &mut |ui, view| {
        let view = match pages {
            Some((titles, at)) => {
                let (picked, rows) = tabs(ui, Vec2::new(view.x, view.y), titles, *at, view.w - 8.0);
                acts.extend(picked.map(Action::Side));
                let h = 38.0 * rows as f32 + 10.0;
                Rect::new(view.x, view.y + h, view.w, view.h)
            }
            None => view,
        };
        let head = view.y - body.y + ui.scroll.get(&id_of(&key)).copied().unwrap_or(0.0);
        let gap = GAP * 2.0;
        let cw = if cols.len() == 2 {
            (view.w - 8.0 - gap) / 2.0
        } else {
            (view.w - 8.0).min(760.0)
        };
        let mut tallest = 0.0f32;
        for (c, groups) in cols.iter().enumerate() {
            let x = view.x + c as f32 * (cw + gap);
            let mut y = view.y;
            for rows in groups {
                let inner_w = cw - edge * 2.0;
                let high = |ui: &Ui, k: usize| match items[k] {
                    (id, label) if small && id != crate::game_lists::HEADING => {
                        row::phone_height(ui, label, inner_w + 16.0) + 4.0
                    }
                    (id, label) => row_h(id, label),
                };
                let h = rows.iter().map(|&k| high(ui, k)).sum::<f32>() + 28.0;
                ui.panel(Rect::new(x, y, cw, h.max(60.0)));
                let inner = Rect::new(x + edge, y + 14.0, inner_w, h - 28.0);
                let mut row_y = inner.y;
                for (n, &k) in rows.iter().enumerate() {
                    let (id, label) = items[k];
                    let rh = high(ui, k);
                    if id == crate::game_lists::HEADING {
                        let t = omsi_ui::tr(parse_row(label).name);
                        ui.p().rounded(
                            Rect::new(inner.x, row_y + 7.0, 3.0, 20.0),
                            1.5,
                            th().accent,
                        );
                        ui.text_in(
                            &t,
                            Rect::new(inner.x + 12.0, row_y + 4.0, inner.w - 12.0, 28.0),
                            15.0,
                            Weight::Bold,
                            th().ink,
                            Align::Left,
                        );
                        row_y += rh;
                        continue;
                    }
                    if n > 0
                        && items
                            .get(rows[n - 1])
                            .is_some_and(|(pid, _)| *pid != crate::game_lists::HEADING)
                    {
                        ui.p().rect(
                            Rect::new(inner.x, row_y - 2.0, inner.w, 1.0),
                            Color::rgba(255, 255, 255, 0.045),
                        );
                    }
                    let r = Rect::new(inner.x - 8.0, row_y, inner.w + 16.0, rh - 4.0);
                    let kbd = v.kbd && !any_hover && k == list.sel;
                    if kbd {
                        sel_y = Some((row_y - view.y + head, rh));
                    }
                    if let Some(a) =
                        settings_row(ui, k, label, r, kbd, dd_row == Some(k), &mut dd_anchor)
                    {
                        acts.push(a);
                    }
                    row_y += rh;
                }
                y += h + 12.0;
            }
            tallest = tallest.max(y - view.y);
        }
        head + tallest + 8.0
    });
    if let Some((y, h)) = sel_y {
        if sh.last_sel != Some((id_of(&key), list.sel)) {
            sh.ui.scroll_to(&key, y, h, body.h);
        }
    }
    sh.last_sel = Some((id_of(&key), list.sel));
    *anchor = dd_anchor;
    sh.actions.extend(acts);
}

fn settings_columns(
    groups: Vec<Vec<usize>>,
    two: bool,
    items: &[(&str, &str)],
) -> Vec<Vec<Vec<usize>>> {
    omsi_settings_ui::settings_columns(groups, two, |k| row_h(items[k].0, items[k].1))
}

#[cfg(test)]
fn settings_groups(items: &[(&str, &str)], hide_back: bool) -> Vec<Vec<usize>> {
    let back = hide_back
        .then(|| {
            items.iter().position(|&(id, label)| {
                id == "back" && plain(parse_row(label).name).0 == omsi_ui::tr("Back").as_ref()
            })
        })
        .flatten();
    omsi_settings_ui::settings_groups(items, crate::game_lists::HEADING, back)
}

/// One row of a settings window (`row::draw`), what it asks as the game's action.
fn settings_row(
    ui: &mut Ui,
    k: usize,
    label: &str,
    r: Rect,
    kbd: bool,
    dd_open: bool,
    dd_anchor: &mut Option<Rect>,
) -> Option<Action> {
    row::draw(ui, k, label, r, kbd, dd_open, dd_anchor).map(|act| match act {
        Act::Choose => Action::Choose(k),
        Act::Control(f) => Action::Control(k, f),
        Act::Date(date) => Action::Date(date),
    })
}

/// The lines of a list (drivers, fleet numbers, destinations, buttons, events ...): the
/// launcher's list rows in one panel.
fn plain_list(sh: &mut Shell, v: &PauseView, list: &ListView, body: Rect) {
    let w = body.w.min(720.0);
    let panel = Rect::new(body.x, body.y, w, body.h);
    sh.ui.panel(panel);
    let inner = Rect::new(
        panel.x + 10.0,
        panel.y + 10.0,
        panel.w - 20.0,
        panel.h - 20.0,
    );
    list_rows(sh, v, list, inner, false);
}

/// The rows of a list in `r`, scrolled; `tours`: the chosen one stays marked.
fn list_rows(sh: &mut Shell, v: &PauseView, list: &ListView, r: Rect, keep_marked: bool) {
    let items = &list.items;
    let back_txt = omsi_ui::tr("Back").into_owned();
    let shown: Vec<usize> = (0..items.len())
        .filter(|&k| !(items[k].0 == "back" && plain(items[k].1).0 == back_txt))
        .collect();
    // (a list of codes and names - the destinations - in two columns)
    let code_w = shown
        .iter()
        .filter_map(|&k| code_and_name(items[k].1))
        .map(|(c, _)| sh.ui.width(c, 13.0, Weight::Medium))
        .fold(0.0f32, f32::max);
    let any_hover = sh.ui.hover(r);
    let key = format!("pause-list-{}", list.key);
    let mut acts = Vec::new();
    let mut sel_y = None;
    let line_pre = format!("{} ", omsi_ui::tr("Line"));
    sh.ui.scroll_area(&key, r, &mut |ui, view| {
        let mut y = view.y;
        for &k in &shown {
            let (id, label) = items[k];
            if id == crate::game_lists::HEADING {
                ui.heading(
                    Rect::new(view.x + 10.0, y + 6.0, view.w - 20.0, 28.0),
                    label,
                    None,
                );
                y += 34.0;
                continue;
            }
            let row = Rect::new(view.x, y, view.w - 8.0, LIST_ROW - 4.0);
            let kbd = v.kbd && !any_hover && k == list.sel;
            if kbd {
                sel_y = Some(y - view.y);
            }
            let marked = (keep_marked && k == list.sel) || kbd;
            if ui.row(&format!("pause-lr-{}-{k}", list.key), row, marked) {
                acts.push(
                    if list.kind == MenuKind::Vehicles
                        && crate::game_lists::bus_preview::selectable(id)
                    {
                        Action::BusSelect(k)
                    } else {
                        Action::Choose(k)
                    },
                );
            }
            let h = ui.hover(row);
            let ink = if marked || h {
                th().text
            } else {
                th().text_soft
            };
            let cy = row.center().y;
            if id == "search" {
                search_field(ui, row.inset(2.0), label);
            } else if let Some((name, info)) = label
                .strip_prefix(line_pre.as_str())
                .and_then(|rest| rest.rsplit_once("  ("))
                .map(|(n, t)| (n, t.trim_end_matches(')')))
            {
                line_row(ui, row, name, info, marked || h);
            } else if let Some((code, name)) = code_and_name(label).filter(|_| code_w > 0.0) {
                ui.text_in(
                    code,
                    Rect::new(row.x + 12.0, row.y, code_w, row.h),
                    13.0,
                    Weight::Medium,
                    th().accent,
                    Align::Right,
                );
                ui.text_in(
                    name,
                    Rect::new(row.x + 24.0 + code_w, row.y, row.w - code_w - 36.0, row.h),
                    13.0,
                    Weight::Regular,
                    ink,
                    Align::Left,
                );
            } else {
                let (text, more) = plain(label);
                // (a row of a settings list kind without its own window: its value at the right)
                let row_parts = parse_row(text);
                ui.text_in(
                    row_parts.name,
                    Rect::new(row.x + 12.0, row.y, row.w - 60.0, row.h),
                    13.0,
                    Weight::Regular,
                    ink,
                    Align::Left,
                );
                if !row_parts.value.is_empty() && row_parts.kind != "a" {
                    ui.text_in(
                        row_parts.value,
                        Rect::new(row.x + row.w * 0.5, row.y, row.w * 0.5 - 36.0, row.h),
                        12.5,
                        Weight::Medium,
                        th().text_dim,
                        Align::Right,
                    );
                }
                if more {
                    ui.icon(
                        "chevron_right",
                        Vec2::new(row.right() - 16.0, cy),
                        16.0,
                        th().text_dim,
                    );
                }
            }
            y += LIST_ROW;
        }
        y - view.y + 4.0
    });
    if let Some(y) = sel_y {
        if sh.last_sel != Some((id_of(&key), list.sel)) {
            sh.ui.scroll_to(&key, y, LIST_ROW, r.h);
        }
    }
    sh.last_sel = Some((id_of(&key), list.sel));
    sh.actions.extend(acts);
}

/// A line of the timetable in `row`: its number on a sign, as a line sign on a bus, and facts.
fn line_row(ui: &mut Ui, row: Rect, name: &str, facts: &str, lit: bool) {
    let sw = (ui.width(name, 14.0, Weight::Bold) + 22.0).max(48.0);
    let sign = Rect::new(row.x + 10.0, row.center().y - 13.0, sw, 26.0);
    let dimmed = if lit { 0.0 } else { 0.3 };
    ui.p().rounded(
        sign,
        6.0,
        th().accent.mix(Color::rgba(150, 104, 30, 1.0), dimmed),
    );
    ui.text_in(
        name,
        sign,
        14.0,
        Weight::Bold,
        Color::rgba(18, 14, 8, 1.0),
        Align::Center,
    );
    ui.text_in(
        facts,
        Rect::new(
            sign.right() + 12.0,
            row.y,
            row.right() - sign.right() - 40.0,
            row.h,
        ),
        13.0,
        Weight::Regular,
        if lit { th().text } else { th().text_soft },
        Align::Left,
    );
    ui.icon(
        "chevron_right",
        Vec2::new(row.right() - 16.0, row.center().y),
        16.0,
        th().text_dim,
    );
}

fn search_field(ui: &mut Ui, field: Rect, label: &str) {
    ui.p().rounded(field, 6.0, th().surface_2);
    let at = Vec2::new(field.x + 16.0, field.center().y);
    ui.icon("search", at, 16.0, th().text_dim);
    ui.text_in(
        label,
        Rect::new(field.x + 34.0, field.y, field.w - 44.0, field.h),
        13.0,
        Weight::Regular,
        th().text_soft,
        Align::Left,
    );
}

/// "{code:>3}  {name}": a destination's code and name.
fn code_and_name(label: &str) -> Option<(&str, &str)> {
    let (c, n) = label.trim_start().split_once("  ")?;
    (!c.is_empty() && c.len() <= 5 && c.chars().all(|ch| ch.is_ascii_digit()))
        .then_some((c, n.trim_start()))
}

/// The lines or a line's tours, with the timetable of the chosen one beside them.
fn timetable_lists(sh: &mut Shell, v: &PauseView, list: &ListView, body: Rect) {
    if duty_page::draw(sh, v, list, body) {
        return;
    }
    // (narrow - a phone: the timetable with its Start under the list instead of beside it;
    // without it a tour could be marked but not started)
    if let (Some(p), true) = (list.preview, body.w < 760.0 && !across(&sh.ui)) {
        let lh = (body.h * 0.38).max(120.0);
        let top = Rect::new(body.x, body.y, body.w, lh);
        sh.ui.panel(top);
        list_rows(
            sh,
            v,
            list,
            Rect::new(top.x + 10.0, top.y + 10.0, top.w - 20.0, top.h - 20.0),
            list.kind == MenuKind::Tours,
        );
        preview(
            sh,
            p,
            list,
            Rect::new(body.x, top.bottom() + GAP, body.w, body.h - lh - GAP),
        );
        return;
    }
    let pane_w = if list.preview.is_some() {
        (body.w * 0.46).min(440.0)
    } else {
        0.0
    };
    let lw = (body.w - pane_w - if pane_w > 0.0 { GAP * 2.0 } else { 0.0 }).min(620.0);
    let left = Rect::new(body.x, body.y, lw, body.h);
    sh.ui.panel(left);
    list_rows(
        sh,
        v,
        list,
        Rect::new(left.x + 10.0, left.y + 10.0, left.w - 20.0, left.h - 20.0),
        list.kind == MenuKind::Tours,
    );
    if let Some(p) = list.preview {
        preview(
            sh,
            p,
            list,
            Rect::new(left.right() + GAP * 2.0, body.y, pane_w, body.h),
        );
    }
}

/// The timetable beside the lines or tours: its title, the facts, the time with arrows,
/// the stops (one chosen to start from) and the button that starts the trip.
fn preview(sh: &mut Shell, p: &Preview, list: &ListView, r: Rect) {
    let mut acts = Vec::new();
    let ui = &mut sh.ui;
    ui.panel(r);
    let low = r.h < 280.0;
    let (px, py) = if low { (12.0, 8.0) } else { (18.0, 16.0) };
    let inner = Rect::new(r.x + px, r.y + py, r.w - px * 2.0, r.h - py * 2.0);
    ui.text_in(
        &p.title,
        Rect::new(inner.x, inner.y, inner.w, 24.0),
        16.0,
        Weight::Bold,
        th().text,
        Align::Left,
    );
    if !low {
        ui.text_in(
            &p.meta,
            Rect::new(inner.x, inner.y + 26.0, inner.w, 18.0),
            12.0,
            Weight::Regular,
            th().text_dim,
            Align::Left,
        );
    }
    let mut top = inner.y + if low { 30.0 } else { 60.0 };
    if let Some(time) = p.time.as_ref() {
        let bh = 34.0;
        let prev = Rect::new(inner.x, top, 44.0, bh);
        let next = Rect::new(inner.right() - 44.0, top, 44.0, bh);
        // (the trip before: usize::MAX - 1, the next: usize::MAX - 2)
        for (b, icon, code) in [
            (prev, "arrow_back", usize::MAX - 1),
            (next, "arrow_forward", usize::MAX - 2),
        ] {
            if ui.button(
                &format!("pause-trip-{icon}"),
                b,
                "",
                Some(icon),
                ButtonKind::Normal,
            ) {
                acts.push(Action::Pane(code));
            }
        }
        ui.text_in(
            time,
            Rect::new(prev.right() + 8.0, top, next.x - prev.right() - 16.0, bh),
            18.0,
            Weight::Bold,
            th().accent,
            Align::Center,
        );
        top += bh + 10.0;
    }
    let lh = 28.0;
    match (p.chosen, p.button.as_ref()) {
        (Some(chosen), Some(button)) => {
            let go = Rect::new(inner.x, inner.bottom() - 44.0, inner.w, 44.0);
            let rows_r = Rect::new(
                inner.x - 8.0,
                top,
                inner.w + 16.0,
                (go.y - 10.0 - top).max(lh),
            );
            let key = format!("pause-pane-{}", list.key);
            let mut first_view: Option<f32> = None;
            ui.scroll_area(&key, rows_r, &mut |ui, view| {
                for (i, (what, when)) in p.rows.iter().enumerate() {
                    let row = Rect::new(view.x, view.y + i as f32 * lh, view.w - 8.0, lh - 2.0);
                    if ui.row(&format!("pause-stop-{i}"), row, i == chosen) {
                        acts.push(Action::Pane(i));
                    }
                    if i == chosen {
                        first_view = Some(i as f32 * lh);
                    }
                    ui.text_in(
                        when,
                        Rect::new(row.right() - 70.0, row.y, 60.0, row.h),
                        12.5,
                        Weight::Medium,
                        th().accent,
                        Align::Right,
                    );
                    ui.text_in(
                        what,
                        Rect::new(row.x + 10.0, row.y, row.w - 90.0, row.h),
                        12.5,
                        Weight::Regular,
                        if i == chosen {
                            th().text
                        } else {
                            th().text_soft
                        },
                        Align::Left,
                    );
                }
                p.rows.len() as f32 * lh
            });
            if let (Some(y), None) = (first_view, list.pane_first) {
                if sh.last_sel.map(|s| s.1) != Some(chosen) {
                    sh.ui.scroll_to(&key, y, lh, rows_r.h);
                }
            }
            if sh.ui.button(
                "pause-go",
                go,
                button,
                Some("play_arrow"),
                ButtonKind::Primary,
            ) {
                acts.push(Action::Pane(usize::MAX));
            }
        }
        _ => {
            let rows_r = Rect::new(inner.x, top, inner.w, inner.bottom() - top);
            let tp = format!("{} ", omsi_ui::tr("Tour"));
            let key = format!("pause-pane-{}", list.key);
            ui.scroll_area(&key, rows_r, &mut |ui, view| {
                for (i, (what, when)) in p.rows.iter().enumerate() {
                    let y = view.y + i as f32 * lh;
                    ui.text_in(
                        when,
                        Rect::new(view.right() - 78.0, y, 70.0, lh),
                        12.5,
                        Weight::Medium,
                        th().accent,
                        Align::Right,
                    );
                    match what.strip_prefix(tp.as_str()) {
                        Some(rest) => {
                            let (num, dest) = rest.split_once("  ›  ").unwrap_or((rest, ""));
                            let tw = (ui.width(num.trim(), 12.5, Weight::Bold) + 16.0).max(34.0);
                            let tile = Rect::new(view.x, y + 3.0, tw, lh - 6.0);
                            ui.p().rounded(tile, 5.0, th().accent.alpha(0.16));
                            ui.text_in(
                                num.trim(),
                                tile,
                                12.5,
                                Weight::Bold,
                                th().accent,
                                Align::Center,
                            );
                            ui.text_in(
                                dest,
                                Rect::new(tile.right() + 10.0, y, view.w - tw - 100.0, lh),
                                12.5,
                                Weight::Regular,
                                th().text_soft,
                                Align::Left,
                            );
                        }
                        None => {
                            ui.text_in(
                                what,
                                Rect::new(view.x, y, view.w - 90.0, lh),
                                12.5,
                                Weight::Regular,
                                th().text_soft,
                                Align::Left,
                            );
                        }
                    }
                }
                p.rows.len() as f32 * lh
            });
        }
    }
    sh.actions.extend(acts);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn player_count_badge_follows_the_title_without_overflowing() {
        let badge = count_badge_rect(120.0, 28.0, 100.0, 400.0, 10.0).unwrap();
        assert_eq!(badge, Rect::new(232.0, 19.0, 28.0, 22.0));
        assert!(count_badge_rect(250.0, 28.0, 100.0, 370.0, 10.0).is_none());
    }

    #[test]
    fn the_rail_and_the_page_keep_out_of_the_island() {
        // an iPhone 16 Pro on its side: 874 x 402 points, the island's 62 on the left
        let f = Frame::of(Vec2::new(874.0, 402.0), 62.0, 62.0, false);
        assert!(f.sidebar);
        assert_eq!(f.inset_left, 62.0);
        assert_eq!(
            f.page,
            Rect::new(RAIL_W + 62.0, 0.0, 874.0 - RAIL_W - 124.0, 402.0)
        );
        // (the page's background still reaches the right-hand edge)
        assert_eq!(f.backing.right(), 874.0);
        // nothing covered: as before
        let f = Frame::of(Vec2::new(1280.0, 720.0), 0.0, 0.0, true);
        assert_eq!((f.sidebar, f.inset_left), (true, 0.0));
        assert_eq!(f.page, Rect::new(RAIL_W, 0.0, 1280.0 - RAIL_W, 720.0));
        assert_eq!(f.backing, f.page);
        // too narrow beside the cut-outs for the rail: the page alone, its words beside them
        let f = Frame::of(Vec2::new(760.0, 360.0), 40.0, 40.0, false);
        assert!(!f.sidebar);
        assert_eq!(f.page, Rect::new(40.0, 0.0, 680.0, 360.0));
        assert_eq!(f.backing, Rect::new(0.0, 0.0, 760.0, 360.0));
    }

    #[test]
    fn a_label_that_opens_more_loses_its_dots() {
        assert_eq!(plain("Options..."), ("Options", true));
        assert_eq!(plain("Resume"), ("Resume", false));
        assert_eq!(plain("Fleet number..."), ("Fleet number", true));
    }

    #[test]
    fn a_settings_row_is_taken_apart() {
        let r = parse_row("Clouds\u{1f}s\u{1f}on\u{1f}Draws the clouds\u{1f}0.5");
        assert_eq!(
            (r.name, r.kind, r.value, r.desc, r.frac),
            ("Clouds", "s", "on", "Draws the clouds", Some(0.5))
        );
        let r = parse_row("Plain");
        assert_eq!((r.name, r.kind, r.value), ("Plain", "a", ""));
    }

    #[test]
    fn destinations_are_codes_and_names() {
        assert_eq!(
            code_and_name(" 12  Hauptbahnhof"),
            Some(("12", "Hauptbahnhof"))
        );
        assert_eq!(code_and_name("Line 5  (3 tours)"), None);
    }
}

#[cfg(test)]
#[path = "pause/phone_tests.rs"]
mod phone_tests;

#[cfg(test)]
#[path = "pause/settings_ui_tests.rs"]
mod settings_ui_tests;
