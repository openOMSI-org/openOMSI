//! The game's own interface, drawn over the picture in Inter with a dark outline (the
//! HUD's `.oft` fonts are OMSI's and stay for the time and speed): the chat of a LAN
//! session, the name of what the cursor points at next to the cursor, and the other
//! players' name tags above their buses.
//!
//! Every text is rendered once into a small texture and kept while it is shown; the
//! overlays are rectangles in physical pixels (`Scene::overlays`).

use omsi_render::{Renderer, Scene, TextureId};

mod arrange;
mod chat;
mod glass;
mod hud;
pub(crate) use hud::{SIZE_KEYS, window_size};
mod information_bar;
mod menu;
mod perf_panel;
mod timetable;
mod tutorial;

pub use omsi_hud::look::HudLook;
pub(crate) use omsi_hud::look::{PLACE_KEYS, place_at, place_text};
pub use omsi_hud::text::TextCache;
mod mz;
pub use information_bar::{InfoBar, InfoItem, InfoItemStyle};
#[cfg(test)]
use menu::*;
pub use mz::{MzState, MzView};
use omsi_hud::look::*;
use omsi_hud::text::*;
pub(crate) use tutorial::LessonTap;
use tutorial::tutorial_width;

// ---------------------------------------------------------------------------------------
// the chat

/// How many rows the chat shows (a long line takes several; the lines it keeps to scroll
/// back: `omsi_lan::game::CHAT_KEEP`).
const CHAT_SHOWN: usize = 8;

/// A notification: a card over the navigator that goes by itself - from the server
/// (`notify`), the plugins, the update check, and what the game tells the driver to do
/// (`NoteWatch`).
#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    pub kind: NoticeKind,
    pub text: String,
    /// Seconds it still shows, of `total`.
    pub left: f32,
    pub total: f32,
}

pub use omsi_hud::notes::NoticeKind;

/// How many notifications show at once (the newest; an older one fades to make room).
pub const NOTICES_SHOWN: usize = 4;

/// How long a card takes to come in and to go (seconds).
const NOTICE_IN: f32 = 0.3;
const NOTICE_OUT: f32 = 0.4;

impl Notice {
    /// `notify`'s argument: `<id> <seconds> <info|warn|alert> <text>` → the id and the notice
    /// (seconds held to 2 .. 30; an unknown kind is information).
    pub fn parse(arg: &str) -> Option<(String, Notice)> {
        let mut it = arg.trim().splitn(4, ' ');
        let id = it.next().filter(|s| !s.is_empty())?.to_string();
        let secs: f32 = it.next()?.parse().ok().filter(|s: &f32| s.is_finite())?;
        let kind = match it.next()? {
            "warn" => NoticeKind::Warn,
            "alert" => NoticeKind::Alert,
            "action" => NoticeKind::Action,
            "success" | "ok" => NoticeKind::Success,
            _ => NoticeKind::Info,
        };
        let text = it
            .next()
            .map(str::trim)
            .filter(|t| !t.is_empty())?
            .to_string();
        let total = secs.clamp(2.0, 30.0);
        Some((
            id,
            Notice {
                kind,
                text,
                left: total,
                total,
            },
        ))
    }

    /// A notice of the game's own: `kind`'s time.
    pub fn new(kind: NoticeKind, text: impl Into<String>) -> Notice {
        let total = kind.secs();
        Notice {
            kind,
            text: text.into(),
            left: total,
            total,
        }
    }

    /// How far it is there (0 to 1, eased): coming in over `NOTICE_IN`, going over its last
    /// `NOTICE_OUT` - its opacity, and how much room it takes in the stack, so that the
    /// cards round it slide instead of jumping.
    pub fn alpha(&self) -> f32 {
        let k = (self.left / NOTICE_OUT)
            .min((self.total - self.left) / NOTICE_IN)
            .clamp(0.0, 1.0);
        k * k * (3.0 - 2.0 * k)
    }
}

/// A new notice in the list. The same text still on the screen stays its time again instead
/// of standing twice; with more than `NOTICES_SHOWN` the oldest fades out to make room.
pub fn push_notice(list: &mut Vec<Notice>, n: Notice) {
    if let Some(o) = list
        .iter_mut()
        .find(|o| o.kind == n.kind && o.text == n.text && o.left > NOTICE_OUT)
    {
        // (its age kept: it does not fade in once more)
        o.total = o.total - o.left + n.total;
        o.left = n.total;
        return;
    }
    list.push(n);
    let mut live = list.iter().filter(|o| o.left > NOTICE_OUT).count();
    for o in list.iter_mut() {
        if live <= NOTICES_SHOWN {
            break;
        }
        if o.left > NOTICE_OUT {
            o.left = NOTICE_OUT;
            live -= 1;
        }
    }
    while list.len() > NOTICES_SHOWN + 3 {
        list.remove(0);
    }
}

/// Turns what the game tells the driver every frame (why the bus does not move, the change
/// due, a message) into notifications: a line becomes a card when it starts to be true, once,
/// and again only after it was gone for `NoteWatch::REARM` seconds - the throttle let go and
/// pressed again a moment later is the same reason, not a new one.
#[derive(Default)]
pub struct NoteWatch {
    /// When each line (by its key) was last there.
    seen: hashbrown::HashMap<String, f32>,
    now: f32,
}

impl NoteWatch {
    pub const REARM: f32 = 3.0;

    /// This frame's lines: (key, text, kind). The key names the condition (its text may
    /// change with a value in it, a pressure or a sum, without being a new one).
    pub fn frame(
        &mut self,
        dt: f32,
        lines: &[(String, String, NoticeKind)],
        list: &mut Vec<Notice>,
    ) {
        self.now += dt.max(0.0);
        for (key, text, kind) in lines {
            let fresh = self
                .seen
                .get(key)
                .is_none_or(|&t| self.now - t > Self::REARM);
            self.seen.insert(key.clone(), self.now);
            if fresh && !text.trim().is_empty() {
                push_notice(list, Notice::new(*kind, text.clone()));
            }
        }
        let now = self.now;
        self.seen.retain(|_, t| now - *t <= Self::REARM);
    }
}

/// The part of a line of the game that names its condition: up to its first bracket or
/// colon ("Parking brake is on  (. releases it)", "Air pressure is low (4.1 bar ...)").
pub fn note_key(text: &str) -> String {
    text.split(['(', ':'])
        .next()
        .unwrap_or(text)
        .trim()
        .to_string()
}

/// What the chat widget needs from the session each frame.
pub struct ChatView<'a> {
    /// Every line, oldest first ("Name: text" or "* notice").
    pub lines: &'a [String],
    /// The line being typed (the input box is open).
    pub typing: Option<&'a str>,
    /// Why the last line was not sent.
    pub error: Option<&'a str>,
    /// The key that opens the line (`chat_open`, which the player can move), as it reads.
    pub open_key: Option<String>,
}

/// The chat's own state: shown or hidden (V), the scroll position and whether the cursor is
/// over it.
#[derive(Default)]
pub struct ChatWidget {
    pub hidden: bool,
    /// Lines scrolled back from the newest.
    pub scroll: usize,
    /// The chat's box on the screen (physical pixels) as drawn last: hovering over it shows
    /// the input box, a click there opens it.
    pub rect: [f32; 4],
    pub hovered: bool,
    pub caret_t: f32,
    translations: chat::TranslationCache,
}

impl ChatWidget {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.rect[0] && x <= self.rect[2] && y >= self.rect[1] && y <= self.rect[3]
    }

    /// The mouse wheel over the chat (or while typing) scrolls the history.
    pub fn wheel(&mut self, lines: usize, amount: f32) {
        let max = lines.saturating_sub(CHAT_SHOWN);
        let s = self.scroll as i32 + amount.round() as i32;
        self.scroll = s.clamp(0, max as i32) as usize;
    }
}

/// How much larger than designed the interface is drawn, on top of the screen's scale
/// `dpi`: on a window taller than 1080 logical pixels as much as it is taller (up to twice),
/// times the player's `size` (`Settings::ui_scale`). Laid out for 1080p, the texts were half
/// their size on a 4K screen at 100 % display scaling; a window of 1080 lines or fewer is
/// drawn as it always was. With `window` off (`Settings::ui_scale_window`) it does not grow
/// with the window at all.
pub fn size_factor(height_px: f32, dpi: f32, size: f32, window: bool) -> f32 {
    let grown = if window {
        (height_px / dpi.max(0.5) / 1080.0).clamp(1.0, 2.0)
    } else {
        1.0
    };
    grown * size
}

pub use omsi_ui::theme::backdrop;

/// Which menu is open: its layout follows from it.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum MenuKind {
    /// The game menu itself.
    #[default]
    Game,
    /// A settings window (options, vehicle, world): a sidebar of pages and rows with switches,
    /// sliders and buttons. A row's label is `name\u{1f}kind\u{1f}value\u{1f}description\u{1f}fraction`
    /// (kind: `s` switch, `v` slider, `c` stepper, `o` opens a list, `a` button, `i` information).
    Options,
    /// A list grouped under headings, using the settings page's section layout without its search.
    Sections,
    /// The lines of the map's timetable.
    Lines,
    /// One line's tours.
    Tours,
    /// Vehicle placement and swapping with the launcher showroom.
    Vehicles,
    /// Any other list (drivers, fleet numbers, destinations, liveries ...).
    List,
}

/// The timetable beside a list of lines or tours: a title, a line of facts and rows of
/// (what, time).
pub struct Preview {
    pub title: String,
    pub meta: String,
    pub rows: Vec<(String, String)>,
    /// The row chosen, when the rows can be chosen (the stops to start a tour from).
    pub chosen: Option<usize>,
    /// The button under the rows, when there is one.
    pub button: Option<String>,
    /// The time of the timetable the rows are of, with buttons to put it ahead (the trip of
    /// a tour to take on later), when it can be set.
    pub time: Option<String>,
}

/// The timetable window of the trip driven: its line and terminus, the tour and trip, how
/// late, the stops, and the trip after it.
pub struct TimetableView {
    pub line: String,
    pub terminus: String,
    /// "Tour 1 · Trip 17/72".
    pub meta: String,
    /// Seconds late (early: negative).
    pub delay: f64,
    pub rows: Vec<TimetableRow>,
    /// The next trip: its line and terminus, and when it leaves.
    pub next: Option<(String, String)>,
}

/// A stop of the timetable window: its name, arrival and departure ("" where there is none),
/// and 0 served, 1 next, 2 ahead.
pub struct TimetableRow {
    pub name: String,
    pub arr: String,
    pub dep: String,
    pub expected: String,
    pub state: u8,
}

pub use omsi_settings_ui::menu::Dropdown as DropdownView;

/// Another player's name over their bus: screen position, name, second line, opacity, and which
/// of the `TAG_MARKS` stand beside it.
pub type NameTag = ((f32, f32), String, String, f32, [bool; 2]);

/// The marks of a name tag: a verified player, a friend.
const TAG_MARKS: [(&str, [u8; 4]); 2] = [
    ("check_circle", [65, 156, 255, 220]),
    ("group", [84, 214, 132, 235]),
];

/// Everything the interface draws in a frame.
pub struct Frame<'a> {
    /// Physical pixels per logical one.
    pub scale: f32,
    /// How much larger than designed (`size_factor`): everything below is drawn this much
    /// larger on top of `scale`.
    pub ui_scale: f32,
    /// How strongly the backgrounds are drawn (`backdrop`): the menu's and the timetable's
    /// panels, the chat's box, the plates under the notes, the tooltip and the frame rate.
    pub opacity: f32,
    pub light: bool,
    /// The thin glass look (`hud_style`); the classic one otherwise.
    pub glass: bool,
    /// The delay on the information bar is white on a solid plate (`hud_delay_box`).
    pub delay_box: bool,
    /// Developer mode: the version, small in the bottom right corner.
    pub dev_tag: Option<String>,
    /// How fast the bus goes (km/h) and how far its next stop is (m): the glass panels step back on the road.
    pub speed: f32,
    pub stop_distance: Option<f64>,
    pub sizes: [f32; 3],
    pub places: [Place; 3],
    pub arrange: bool,
    pub width: f32,
    pub height: f32,
    pub cursor: (f32, f32),
    /// The mouse steering's cross, while the system cursor is hidden and held (where the
    /// crosshair cursor stood before): drawn here instead.
    pub steer_cross: Option<(f32, f32)>,
    /// The tooltip goes above the cursor rather than right of it: the cursor is a finger,
    /// whose hand covers what is below and beside it.
    pub tooltip_above: bool,
    /// An OpenXR headset is drawing this frame.
    pub vr: bool,
    /// The name of what the cursor points at (a switch, a part), shown next to it.
    pub tooltip: Option<String>,
    /// The chat, when a LAN session runs and the chat is not switched off.
    pub chat: Option<ChatView<'a>>,
    /// The chat's own size on top of `ui_scale` (`Settings::chat_size`).
    pub chat_size: f32,
    /// What the driver has to act on (why the bus does not move, a passenger's wish, the
    /// change due, a service done), top left.
    pub notes: &'a [String],
    /// The ticket and change note, on the right for a head-tracked driver (`notes_tickets_right`).
    /// Each line carries the kind it already had on the left, so the colour is kept.
    pub ticket_notes: &'a [(String, NoticeKind)],
    /// The frame rate, top right (the `show_fps` setting): its text (`fps_label`).
    pub fps: Option<String>,
    pub perf: Option<&'a crate::perf_overlay::PerfOverlay>,
    pub perf_detailed: bool,
    pub perf_touch: Option<Option<f32>>,
    /// The room the touch controls take along the right edge.
    pub touch_right: f32,
    /// The game stands paused.
    pub paused: bool,
    /// The game menu is open, with this line chosen (labels from `GAME_MENU`).
    pub menu: Option<(usize, &'a [(&'a str, &'a str)])>,
    /// The first line shown when a finger scrolled the menu (`App::menu_top`).
    pub menu_top: Option<f32>,
    /// A seat or view slider of the settings window held by the mouse (its line): only that
    /// line is drawn, over the undimmed picture, so the view can be seen changing (#2359).
    pub menu_peek: Option<usize>,
    /// Ids of the game menu's lines that are greyed out and cannot be chosen (the timetable
    /// without an active route).
    pub menu_disabled: &'a [&'a str],
    /// The timetable window (Insert).
    pub timetable: Option<TimetableView>,
    /// The information bar along the top, split between driving details and vehicle data.
    pub info: Option<InfoBar>,
    /// The room the information bar has along the top: from x to x, from y down (on a
    /// touch screen the gap between its buttons); none: the window's width.
    pub info_room: Option<[f32; 3]>,
    /// The same for the notifications, which need less.
    pub notice_room: Option<[f32; 3]>,
    /// A tutorial page: title, text, picture, page number and count.
    pub tutorial: Option<(&'a str, &'a str, Option<&'a std::path::Path>, usize, usize)>,
    /// Only the page's buttons are shown (touch screens).
    pub tutorial_folded: bool,
    pub tags: Vec<NameTag>,
    /// The server's notifications, oldest first.
    pub notices: &'a [Notice],
    /// Where the navigator is on the screen (the notifications stand over it, or under it
    /// in a top corner); none: they go to the top middle.
    pub notice_anchor: Option<[f32; 4]>,
    /// The MileZero card over the navigator (setting `milezero`).
    pub milezero: Option<&'a MzView>,
    /// The navigator's own rectangle, for the MileZero card to stand by.
    pub nav_rect: Option<[f32; 4]>,
    /// What kind of menu the lines belong to.
    pub menu_kind: MenuKind,
    /// The open list's title and the small line above it (the line a tour list is of).
    pub menu_head: Option<(String, String)>,
    /// The timetable of the chosen line or tour, beside the list.
    pub menu_preview: Option<Preview>,
    /// The first stop shown of the timetable beside the tours, when the wheel has scrolled it
    /// (`None`: the stop chosen is kept in view).
    pub pane_first: Option<usize>,
    /// The pages of an open settings window (their titles) and the one shown.
    pub menu_tabs: Option<(Vec<String>, usize)>,
    /// The keyboard chose the menu's line last: that line is shown lit (else only the one
    /// under the mouse is).
    pub menu_kbd: bool,
    /// The drop-down open over a row of the settings window.
    pub dropdown: Option<DropdownView<'a>>,
    pub graphics_popup: Option<bool>,
}

/// The popup button under `cursor`: `Some(choice)`, or `None` outside.
pub fn popup_choice_at(
    rects: &[([f32; 4], Option<bool>)],
    cursor: (f32, f32),
) -> Option<Option<bool>> {
    rects
        .iter()
        .find(|(r, _)| cursor.0 >= r[0] && cursor.0 <= r[2] && cursor.1 >= r[1] && cursor.1 <= r[3])
        .map(|(_, choice)| *choice)
}

pub struct Ui {
    origin_x: f32,
    pub text: TextCache,
    pub chat: ChatWidget,
    /// Where the game menu's lines were drawn this frame (physical pixels), for the mouse.
    pub menu_rects: Vec<[f32; 4]>,
    /// Per line of `menu_rects`, where the arrows round its value are (a list's setting,
    /// `game_lists::ADJUST`): `[from, to, plus]` - a click from `from` to `to` steps it
    /// down, one right of `plus` up.
    pub menu_arrows: Vec<Option<[f32; 3]>>,
    pub menu_scroll_thumb: Option<[f32; 4]>,
    pub menu_scroll_track: Option<[f32; 4]>,
    /// Where the controls of the settings rows were drawn (a slider's track, a stepper), one
    /// entry per line in `menu_rects`: a click there sets the value.
    pub menu_ctl: Vec<Option<[f32; 4]>>,
    /// The sidebar of a settings window: one box per page, the way back last.
    pub menu_side: Vec<[f32; 4]>,
    /// The graphics confirmation popup's buttons this frame (rect, its choice), for the mouse.
    pub popup_rects: Vec<([f32; 4], Option<bool>)>,
    /// The rows of the timetable beside a line's tours (the stops to start from), the stop the
    /// first of them is, and the button that starts the trip.
    pub menu_pane: Vec<[f32; 4]>,
    pub menu_pane_start: usize,
    pub menu_pane_go: Option<[f32; 4]>,
    /// The whole timetable pane beside the tours: the wheel over it scrolls its stops.
    pub menu_pane_box: Option<[f32; 4]>,
    /// Its scroll bar when it has more stops than it shows: the track, the thumb (widened
    /// to be hit), how many stops there are and how many it shows - for the mouse to drag.
    pub menu_pane_scroll: Option<([f32; 4], [f32; 4], usize, usize)>,
    /// The two arrows beside the time of a tour: the trip before, the next one.
    pub menu_time: Vec<[f32; 4]>,
    /// The colours and positions of the menu's parts that ease to their new state (a line's
    /// light, a switch's knob ...), by what they belong to.
    anim: std::collections::HashMap<u64, f32>,
    /// Seconds since the last frame, for `ease`.
    anim_dt: f32,
    /// Overlay entries belonging to the game menu.
    pub menu_overlay_range: std::ops::Range<usize>,
    /// The pointer texture, positioned separately for each headset eye.
    pub vr_cursor_overlay: Option<usize>,
    pub vr_tooltip_overlay: Option<usize>,
    /// The first line of the menu shown (a long menu scrolls: `menu_rects[k]` is line
    /// `menu_start + k`).
    pub menu_start: usize,
    /// How many lines the menu shows at once, and how high one is (physical pixels): a
    /// finger's drag is turned into lines with it.
    pub menu_rows: usize,
    pub menu_row_h: f32,
    /// The entries of the drop-down shown (their rects), the first of them, and how many fit.
    pub dd_rects: Vec<[f32; 4]>,
    pub dd_top: usize,
    pub dd_rows: usize,
    /// The drop-down's scroll bar when it has more entries than it shows: its track and
    /// its thumb (widened to be hit), for the mouse to drag.
    pub dd_scroll: Option<([f32; 4], [f32; 4])>,
    /// Pictures shown in the interface (a tutorial page's), by file.
    images: hashbrown::HashMap<std::path::PathBuf, Option<(TextureId, u32, u32)>>,
    /// The scene the interface's textures are in (`Scene::serial`).
    scene: u64,
    /// Where the information bar was drawn (within the panel, before `origin_x`), for the
    /// navigator to keep out of its way.
    pub info_rect: Option<[f32; 4]>,
    info_moved: bool,
    perf: perf_panel::PerfPanel,
    /// Where the performance panel ended this frame, for the notes on the right to stack below.
    pub(super) perf_bottom: Option<f32>,
    /// The MileZero card (see `mz.rs`).
    pub mz: MzState,
    /// The tutorial page's card and the button that folds it, for a finger.
    tutorial_rects: [Option<[f32; 4]>; 2],
    hud: hud::Hud,
    grips: [Option<([f32; 4], f32, f32)>; 3],
    caps: [f32; 3],
    motion: Motion,
    spark: glass::Spark,
}

impl Ui {
    /// Lay out at panel resolution, then move both pixels and mouse targets to
    /// that panel's position in the spanning window.
    pub fn draw_at(&mut self, r: &Renderer, scene: &mut Scene, f: &Frame, dt: f32, origin_x: f32) {
        self.shift_hitboxes(-self.origin_x);
        let start = scene.overlays.len();
        self.draw(r, scene, f, dt);
        scene.shift_overlays(start, origin_x);
        self.shift_hitboxes(origin_x);
        self.origin_x = origin_x;
    }

    /// Another map has a scene of its own: the textures made in the one before went with it.
    fn enter_scene(&mut self, serial: u64) {
        if self.scene != serial {
            self.scene = serial;
            self.text.labels.clear();
            self.images.clear();
            self.perf = Default::default();
            self.mz.cover = None;
            self.spark = Default::default();
        }
    }

    fn shift_hitboxes(&mut self, x: f32) {
        for rect in self
            .menu_rects
            .iter_mut()
            .chain(self.menu_side.iter_mut())
            .chain(self.menu_pane.iter_mut())
            .chain(self.menu_time.iter_mut())
            .chain(self.dd_rects.iter_mut())
            .chain(self.menu_ctl.iter_mut().flatten())
            .chain(self.menu_scroll_thumb.iter_mut())
            .chain(self.menu_scroll_track.iter_mut())
            .chain(self.popup_rects.iter_mut().map(|(r, _)| r))
            .chain(self.menu_pane_go.iter_mut())
            .chain(self.menu_pane_box.iter_mut())
            .chain(self.tutorial_rects.iter_mut().flatten())
            .chain(self.grips.iter_mut().flatten().map(|g| &mut g.0))
        {
            rect[0] += x;
            rect[2] += x;
        }
        for arrows in self.menu_arrows.iter_mut().flatten() {
            for at in arrows {
                *at += x;
            }
        }
        if let Some((track, thumb)) = &mut self.dd_scroll {
            for rect in [track, thumb] {
                rect[0] += x;
                rect[2] += x;
            }
        }
        if let Some((track, thumb, _, _)) = &mut self.menu_pane_scroll {
            for rect in [track, thumb] {
                rect[0] += x;
                rect[2] += x;
            }
        }
        self.chat.rect[0] += x;
        self.chat.rect[2] += x;
        for rect in self
            .mz
            .rect
            .iter_mut()
            .chain(self.mz.play.iter_mut())
            .chain(self.mz.request.iter_mut())
            .chain(self.mz.volume.iter_mut())
        {
            rect[0] += x;
            rect[2] += x;
        }
    }
    pub fn new() -> Option<Ui> {
        Some(Ui {
            origin_x: 0.0,
            text: TextCache::new()?,
            chat: ChatWidget::default(),
            menu_rects: Vec::new(),
            menu_arrows: Vec::new(),
            menu_scroll_thumb: None,
            menu_scroll_track: None,
            menu_ctl: Vec::new(),
            dd_rects: Vec::new(),
            dd_top: 0,
            dd_rows: 8,
            dd_scroll: None,
            menu_side: Vec::new(),
            popup_rects: Vec::new(),
            menu_pane: Vec::new(),
            menu_pane_start: 0,
            menu_pane_go: None,
            menu_pane_box: None,
            menu_pane_scroll: None,
            menu_time: Vec::new(),
            anim: Default::default(),
            anim_dt: 0.0,
            menu_overlay_range: 0..0,
            vr_cursor_overlay: None,
            vr_tooltip_overlay: None,
            menu_start: 0,
            menu_rows: 0,
            menu_row_h: 1.0,
            images: Default::default(),
            scene: 0,
            info_rect: None,
            info_moved: false,
            perf: Default::default(),
            perf_bottom: None,
            mz: Default::default(),
            tutorial_rects: [None; 2],
            hud: hud::Hud::new(false, false),
            grips: [None; 3],
            caps: [f32::MAX; 3],
            motion: Default::default(),
            spark: Default::default(),
        })
    }

    /// A mark beside a name tag, `px` square with its top left at `at`: a separate coloured
    /// texture, never part of a nickname.
    fn tag_mark(
        &mut self,
        r: &Renderer,
        scene: &mut Scene,
        (icon, color): (&str, [u8; 4]),
        (bx, by): (f32, f32),
        px: u32,
    ) {
        if let Some(t) = self.text.icon(r, scene, icon, px, color) {
            scene
                .overlays
                .push((t, [bx, by, bx + px as f32, by + px as f32]));
        }
    }

    /// Draw the frame's interface: its overlays go after the HUD's in `scene.overlays`.
    pub fn draw(&mut self, r: &Renderer, scene: &mut Scene, f: &Frame, dt: f32) {
        self.enter_scene(scene.serial);
        let s = f.scale.max(0.5) * f.ui_scale;
        self.text.backdrop = f.opacity;
        self.hud = hud::Hud::new(f.light, f.glass);
        self.hud.delay_box = f.delay_box;
        self.info_moved = f.places[0].is_some();
        self.motion
            .step(if f.arrange { 0.0 } else { f.speed }, f.stop_distance, dt);
        self.grips = [None; 3];
        self.draw_name_tags(r, scene, f, s);
        // the top of the windows in the corners: the notes on the left start on the line of
        // the timetable and a tutorial page on the right (14 px down, they stood higher)
        let corner_top = 60.0 * s;
        self.draw_info_bar(r, scene, f, s);
        self.draw_milezero(r, scene, f, s, dt);
        let notes_bottom = self.draw_notes(r, scene, f, s, corner_top);
        self.draw_chat(r, scene, f, s, dt, notes_bottom);
        // --- the notifications: cards over the navigator (under it when it is in a top
        // corner; at the top middle without it)
        self.draw_notices(r, scene, f, s);
        if let Some(tag) = f.dev_tag.as_deref() {
            self.draw_dev_tag(r, scene, f, s, tag);
        }
        let glass_perf = f.glass && !(f.perf.is_some() && f.perf_detailed);
        if glass_perf {
            self.draw_glass_perf(r, scene, f, s, dt);
        } else {
            if let Some(fps) = f.fps.as_deref().filter(|_| !f.glass) {
                self.draw_fps(r, scene, f, s, fps);
            }
            self.draw_perf(r, scene, f, s, dt);
        }
        // (the ticket note for head tracking sits under the performance panel only when it is
        // drawn; the timetable and the tutorial keep their old corner otherwise)
        let right_corner = match (f.glass, self.perf_bottom) {
            (true, Some(bottom)) => bottom + 8.0 * s,
            (true, None) => 14.0 * s,
            _ => corner_top,
        };
        let right_top = self.draw_right_notes(r, scene, f, s, right_corner, self.perf_bottom);
        // --- the timetable window, on the right (left of a tutorial page, which has the
        // same corner)
        if let Some(t) = f.timetable.as_ref() {
            let beside = if f.tutorial.is_some() && !crate::platform::touch_controls() {
                tutorial_width(f, s) + 12.0 * s
            } else {
                f.touch_right
            };
            if f.glass {
                self.draw_glass_stops(r, scene, f, t, right_top, beside, s);
            } else {
                self.draw_timetable(r, scene, f, t, right_top, beside, s);
            }
        }
        self.draw_tutorial(r, scene, f, s, right_top);
        // --- the game menu and its lists, in the middle over a dimmed picture
        self.anim_dt = dt.clamp(0.0, 0.1);
        self.text.flat = true;
        self.draw_menu(r, scene, f);
        if f.graphics_popup.is_some() {
            self.draw_graphics_popup(r, scene, f);
        }
        self.text.flat = false;
        self.draw_arrange(r, scene, f, s);
        self.draw_tooltip(r, scene, f, s);
        self.draw_cursors(r, scene, f, s);
        self.text.end_frame(r, scene);
    }

    /// Name tags above the other players' buses.
    fn draw_name_tags(&mut self, r: &Renderer, scene: &mut Scene, f: &Frame, s: f32) {
        for ((x, y), name, sub, alpha, marks) in &f.tags {
            let a = (alpha.clamp(0.0, 1.0) * 255.0) as u8;
            let l = self
                .text
                .label(r, scene, name, (19.0 * s) as u32, [255, 255, 255, 220]);
            let badge_px = (16.0 * s).round().max(8.0) as u32;
            let step = badge_px as f32 + 2.0 * s;
            let shown = TAG_MARKS.iter().zip(marks).filter(|(_, on)| **on);
            let extra = shown.clone().count() as f32 * step;
            let x0 = x - (l.w as f32 + extra) * 0.5;
            let y0 = y - l.h as f32;
            if a > 0 {
                scene
                    .overlays
                    .push((l.tex, [x0, y0, x0 + l.w as f32, y0 + l.h as f32]));
                // (drawn only while the name is: a > 0)
                for (i, (mark, _)) in shown.enumerate() {
                    let at = (
                        x0 + l.w as f32 + 2.0 * s + i as f32 * step,
                        y0 + (l.h as f32 - badge_px as f32) * 0.5,
                    );
                    self.tag_mark(r, scene, *mark, at, badge_px);
                }
                if !sub.is_empty() {
                    let m = self
                        .text
                        .label(r, scene, sub, (12.0 * s) as u32, [210, 225, 255, 200]);
                    let mx = x - m.w as f32 * 0.5;
                    scene.overlays.push((
                        m.tex,
                        [
                            mx,
                            y0 + l.h as f32 - 3.0 * s,
                            mx + m.w as f32,
                            y0 + l.h as f32 - 3.0 * s + m.h as f32,
                        ],
                    ));
                }
            }
        }
    }

    /// The notes, top left: only the editors' keys while one is on (what the driver has to do
    /// comes as a notification): one flat card, the lines in it. Returns its bottom.
    fn draw_notes(
        &mut self,
        r: &Renderer,
        scene: &mut Scene,
        f: &Frame,
        s: f32,
        corner_top: f32,
    ) -> f32 {
        let px = (13.0 * s).round() as u32;
        let x0 = 16.0 * s;
        // (below the on-screen buttons of a phone, which keep their size when the
        // interface is made smaller)
        let y0 = if crate::platform::touch_controls() {
            (80.0 * f.scale.max(0.5) * f.ui_scale.max(1.0)).max(corner_top)
        } else {
            corner_top
        };
        let lines: Vec<String> = f
            .notes
            .iter()
            .filter(|n| !n.trim().is_empty())
            .take(8)
            .map(|n| clip_to(&self.text, &omsi_ui::tr(n), px as f32, f.width * 0.6))
            .collect();
        if lines.is_empty() {
            y0
        } else {
            let lh = (px as f32 * 1.5).round();
            let (pad_x, pad_y) = (12.0 * s, 8.0 * s);
            let w = lines
                .iter()
                .map(|t| self.text.width_raw(t, px as f32))
                .fold(0.0f32, f32::max)
                + pad_x * 2.0;
            let y0 = self.below_info(x0, x0 + w, y0, s);
            let h = pad_y * 2.0 + lh * lines.len() as f32;
            self.hud_card(
                r,
                scene,
                [x0, y0, x0 + w, y0 + h],
                hud::RADIUS * s,
                self.text.backdrop,
                s,
            );
            for (i, t) in lines.iter().enumerate() {
                let l = self
                    .text
                    .label_op(r, scene, t, px, hud::text(self.hud.dim), 1.0);
                let ly = (y0 + pad_y + lh * (i as f32 + 0.5) - l.h as f32 * 0.5).round();
                scene.overlays.push((
                    l.tex,
                    [x0 + pad_x, ly, x0 + pad_x + l.w as f32, ly + l.h as f32],
                ));
            }
            y0 + h
        }
    }

    /// The frame rate on a small flat card, as the other plates: over a bright sky bare text
    /// was hard to read.
    fn draw_fps(&mut self, r: &Renderer, scene: &mut Scene, f: &Frame, s: f32, fps: &str) {
        let l = self.text.label_op(
            r,
            scene,
            fps,
            (12.0 * s).round() as u32,
            hud::text(self.hud.dim),
            1.0,
        );
        let x = (f.width - l.w as f32 - 14.0 * s).round();
        let mut at = (x - 8.0 * s, (10.0 * s).round());
        let size = (l.w as f32 + 16.0 * s, l.h as f32);
        // (beside the performance panel it keeps its corner: that panel is the one moved)
        if f.perf.is_none() {
            at = Self::placed(f, 2, at, size);
            self.grips[2] = Some(([at.0, at.1, at.0 + size.0, at.1 + size.1], 0.0, 1.0));
        }
        let (x, y) = ((at.0 + 8.0 * s).round(), at.1);
        self.hud_card(
            r,
            scene,
            [x - 8.0 * s, y, x + l.w as f32 + 8.0 * s, y + l.h as f32],
            hud::RADIUS * s,
            self.text.backdrop,
            s,
        );
        scene
            .overlays
            .push((l.tex, [x, y, x + l.w as f32, y + l.h as f32]));
    }

    fn draw_dev_tag(&mut self, r: &Renderer, scene: &mut Scene, f: &Frame, s: f32, tag: &str) {
        let px = (10.0 * s).round() as u32;
        let l = self.text.label_op(r, scene, tag, px, [255; 4], 0.55);
        let (x1, y1) = ((f.width - 6.0 * s).round(), (f.height - 3.0 * s).round());
        scene
            .overlays
            .push((l.tex, [x1 - l.w as f32, y1 - l.h as f32, x1, y1]));
    }

    /// The mouse-over name, right of the cursor.
    fn draw_tooltip(&mut self, r: &Renderer, scene: &mut Scene, f: &Frame, s: f32) {
        self.vr_tooltip_overlay = None;
        let Some(t) = f.tooltip.as_ref().filter(|t| !t.is_empty()) else {
            return;
        };
        let ink = if f.vr {
            [237, 237, 237, 0]
        } else {
            hud::text(self.hud.ink)
        };
        let l = self.text.label_op(
            r,
            scene,
            &tooltip_label(t),
            (13.0 * s).round() as u32,
            ink,
            1.0,
        );
        let mut x = f.cursor.0.clamp(0.0, f.width) + 16.0 * s;
        let mut y = f.cursor.1 + 2.0 * s;
        if f.tooltip_above {
            x = (f.cursor.0 - l.w as f32 * 0.5)
                .clamp(5.0 * s, (f.width - l.w as f32 - 5.0 * s).max(5.0 * s));
            y = (f.cursor.1 - 56.0 * s - l.h as f32).max(0.0);
        } else if x + l.w as f32 > f.width {
            x = (f.cursor.0.clamp(0.0, f.width) - 8.0 * s - l.w as f32).max(5.0 * s);
        }
        if y + l.h as f32 > f.height {
            y = f.height - l.h as f32;
        }
        if f.vr {
            self.vr_tooltip_overlay = Some(scene.overlays.len());
        } else {
            // (in a headset the text alone is placed in front of the eye)
            self.hud_card(
                r,
                scene,
                [x - 9.0 * s, y, x + l.w as f32 + 9.0 * s, y + l.h as f32],
                hud::RADIUS * s,
                1.0,
                s,
            );
        }
        scene
            .overlays
            .push((l.tex, [x, y, x + l.w as f32, y + l.h as f32]));
    }

    /// The photo mode's frame, which has none of the interface: a headset keeps its pointer.
    pub fn only_headset_pointer(&mut self, r: &Renderer, scene: &mut Scene, vr: bool) {
        self.enter_scene(scene.serial);
        self.menu_overlay_range = 0..0;
        self.vr_tooltip_overlay = None;
        self.vr_cursor_overlay = vr.then_some(scene.overlays.len());
        if vr {
            let pointer = self.text.vr_pointer(r, scene);
            scene.overlays.push((pointer, [0.0, 0.0, 7.0, 7.0]));
        }
    }

    /// The mouse steering's cross, and the pointer of a headset.
    fn draw_cursors(&mut self, r: &Renderer, scene: &mut Scene, f: &Frame, s: f32) {
        if let (Some((x, y)), false) = (f.steer_cross, f.vr) {
            // (the size of the system's crosshair cursor: 17 logical pixels)
            let tex = self.text.steer_cross(r, scene);
            let half = 8.5 * f.scale;
            scene
                .overlays
                .push((tex, [x - half, y - half, x + half, y + half]));
        }
        if f.vr {
            let pointer = self.text.vr_pointer(r, scene);
            self.vr_cursor_overlay = Some(scene.overlays.len());
            scene.overlays.push((pointer, [0.0, 0.0, 7.0 * s, 7.0 * s]));
        } else {
            self.vr_cursor_overlay = None;
        }
    }
}

impl Ui {
    /// The notifications as the navigator's cards: no edge, a soft shadow, the kind's icon in
    /// its colour, the text wrapped to as many rows as it needs. A card comes in rising a
    /// little and fading, and goes fading while the room it took closes; the newest stands
    /// on top of the stack.
    #[rustfmt::skip]
    fn draw_notices(&mut self, r: &Renderer, scene: &mut Scene, f: &Frame, s: f32) {
        if f.notices.is_empty() {
            return;
        }
        // (over a phone's small picture: fainter, smaller, and between the buttons at the top)
        let room = f.notice_room;
        let (faint, size, pad_y) = match room {
            Some(_) => (0.5, 12.0, 6.0 * s),
            None => (1.0, 14.0, 11.0 * s),
        };
        let gap = 8.0 * s;
        let px = (size * s).round() as u32;
        let lh = (px as f32 * 1.45).round();
        let pad_l = 14.0 * s;
        let icon_px = (18.0 * s).round() as u32;
        let text_x = pad_l + icon_px as f32 + 10.0 * s;
        let pad_r = 16.0 * s;
        let max_text = (340.0 * s)
            .min(room.map_or(f.width - 32.0 * s, |[l, r, _]| r - l) - text_x - pad_r)
            .max(80.0 * s);
        // where the stack stands: over a navigator in the lower half (growing up), under one
        // in the upper half, or at the top middle; on the navigator's side of the window
        let (up, mut y, place) = match f.notice_anchor {
            Some(a) => {
                let left = (a[0] + a[2]) * 0.5 < f.width * 0.5;
                let place = if left {
                    (a[0].max(8.0 * s), 0)
                } else {
                    (a[2].min(f.width - 8.0 * s), 2)
                };
                if a[1] > f.height * 0.5 {
                    (true, a[1] - gap, place)
                } else {
                    (false, a[3] + gap, place)
                }
            }
            None => {
                let (l, r, top) = match room {
                    Some([l, r, top]) => (l, r, top),
                    None => (f.width * 0.5 - 200.0 * s, f.width * 0.5 + 200.0 * s, 70.0 * s),
                };
                (false, self.below_info(l, r, top, s), ((l + r) * 0.5, 1))
            }
        };
        // (growing up, the oldest stands by the navigator and the newest on top; growing
        // down, the newest first)
        let order: Vec<Notice> = if up {
            f.notices.to_vec()
        } else {
            f.notices.iter().rev().cloned().collect()
        };
        for n in &order {
            let p = n.alpha();
            if p <= 0.0 {
                continue;
            }
            let text = omsi_ui::tr(&n.text).into_owned();
            let mut rows = {
                let tc = &self.text;
                wrap_rows(&text, max_text, 0.0, &|t: &str| tc.width_raw(t, px as f32))
            };
            // (six rows at the most; a longer text says it goes on)
            if rows.len() > 6 {
                rows.truncate(6);
                rows[5].push('…');
            }
            let tw = rows
                .iter()
                .map(|t| self.text.width_raw(t, px as f32))
                .fold(0.0f32, f32::max);
            let w = (text_x + tw + pad_r)
                .max(if room.is_some() { 0.0 } else { 220.0 * s })
                .min(f.width - 16.0 * s)
                .round();
            let h = (pad_y * 2.0 + lh * rows.len() as f32).round();
            let top = if up { y - h } else { y };
            if top < 0.0 || top + h > f.height {
                break;
            }
            let x0 = match place.1 {
                0 => place.0,
                2 => place.0 - w,
                _ => place.0 - w * 0.5,
            }
            .clamp(8.0 * s, (f.width - w - 8.0 * s).max(8.0 * s))
            .round();
            // (it rises into its place as it comes, sinks as it goes)
            let ty = top + (1.0 - p) * 10.0 * s;
            let k = (p * 16.0).round() / 16.0;
            let (rgb, icon) = n.kind.look();
            self.hud_card(r, scene, [x0, ty, x0 + w, ty + h], hud::RADIUS * s, k * faint, s);
            if let Some(t) = self.text.icon(
                r,
                scene,
                icon,
                icon_px,
                omsi_ui::vision::shown8([rgb[0], rgb[1], rgb[2], (255.0 * k) as u8]),
            ) {
                let iy = (ty + pad_y + lh * 0.5 - icon_px as f32 * 0.5).round();
                let ix = (x0 + pad_l).round();
                scene
                    .overlays
                    .push((t, [ix, iy, ix + icon_px as f32, iy + icon_px as f32]));
            }
            for (i, row) in rows.iter().enumerate() {
                let l = self
                    .text
                    .label_op(r, scene, row, px, hud::text(self.hud.ink), k);
                let cy = ty + pad_y + lh * (i as f32 + 0.5);
                let ly = (cy - l.h as f32 * 0.5).round();
                let lx = (x0 + text_x).round();
                scene
                    .overlays
                    .push((l.tex, [lx, ly, lx + l.w as f32, ly + l.h as f32]));
            }
            let slot = (h + gap) * p;
            y = if up { y - slot } else { y + slot };
        }
    }
}

/// `text` in rows that fit `width` (as `measure` measures): broken between words, and inside a
/// word too long for a row. The rows after the first fit `width - indent` (they are drawn
/// indented, under the first).
fn wrap_rows(text: &str, width: f32, indent: f32, measure: &impl Fn(&str) -> f32) -> Vec<String> {
    let mut rows: Vec<String> = Vec::new();
    let mut cur = String::new();
    let room = |rows: &Vec<String>| {
        if rows.is_empty() {
            width
        } else {
            width - indent
        }
    };
    for word in text.split(' ') {
        let joined = if cur.is_empty() {
            word.to_string()
        } else {
            format!("{cur} {word}")
        };
        if measure(&joined) <= room(&rows) {
            cur = joined;
            continue;
        }
        if !cur.is_empty() {
            rows.push(std::mem::take(&mut cur));
        }
        // the word alone, cut where a row is full (a long link, a run of letters)
        let mut w: Vec<char> = word.chars().collect();
        while w.len() > 1 && measure(&w.iter().collect::<String>()) > room(&rows) {
            let mut k = w.len() - 1;
            while k > 1 && measure(&w[..k].iter().collect::<String>()) > room(&rows) {
                k -= 1;
            }
            rows.push(w[..k].iter().collect());
            w.drain(..k);
        }
        cur = w.into_iter().collect();
    }
    if !cur.is_empty() || rows.is_empty() {
        rows.push(cur);
    }
    rows
}

/// `text` cut at the start to fit (the end of what is being typed stays visible).
fn clip_left(tc: &TextCache, text: &str, px: f32, width: f32) -> String {
    let mut t: Vec<char> = text.chars().collect();
    while t.len() > 1 && tc.width(&t.iter().collect::<String>(), px) > width {
        t.remove(0);
    }
    t.into_iter().collect()
}

/// A chat line with its bad words starred out (see `omsi_lan::game::filter_chat`).
pub fn filter_chat(text: &str) -> String {
    omsi_lan::game::filter_chat(text)
}

/// The overlays a headset shows as flat panels, of the frame's `total`: an open menu and what is
/// drawn after it, else all but `own`, those with places of their own (the pointer, the navigator).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn headset_panels(
    total: usize,
    menu: std::ops::Range<usize>,
    own: [Option<usize>; 3],
) -> Vec<usize> {
    let from = if menu.is_empty() { 0 } else { menu.start };
    (from..total).filter(|i| !own.contains(&Some(*i))).collect()
}

/// Fit all VR page buttons above the separately reserved Back button.
fn vr_settings_sidebar_step(available: f32, pages: usize, scale: f32) -> f32 {
    (available.max(0.0) / pages.max(1) as f32).min(42.0 * scale)
}

/// Mouse variants append suffixes to an official control label. Those cannot be
/// catalogue templates (they have no leading text), so translate the base separately.
fn tooltip_label(label: &str) -> std::borrow::Cow<'_, str> {
    let translated = omsi_ui::tr(label);
    if translated != label {
        return translated;
    }
    for suffix in [" (outside)", " 2"] {
        if let Some(base) = label.strip_suffix(suffix) {
            return format!("{}{}", omsi_ui::tr(base), omsi_ui::tr(suffix)).into();
        }
    }
    translated
}

#[cfg(test)]
mod tests;
