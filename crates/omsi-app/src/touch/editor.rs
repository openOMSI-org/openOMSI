//! The player's own arrangement of the driving controls (`TouchHud`) and its editor: a control
//! is dragged to its place, made larger or smaller, taken off the screen or put on it.

use super::*;
use omsi_input::touch_hud::{Place, TouchHud, inside};

/// What a button of the editor does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Do {
    Add,
    /// This control onto the screen.
    Pick(&'static str),
    More,
    Reset,
    Done,
    Smaller,
    Larger,
    Classic,
    Remove,
}

#[derive(Clone, Default, PartialEq)]
pub(super) struct Edit {
    pub(super) selected: Option<&'static str>,
    /// What stands over the editor's buttons.
    pub(super) title: String,
    /// The page of the controls to add.
    sheet: Option<usize>,
    /// The selected control was just added: it needs a place if the game has none for it.
    added: bool,
    /// *Reset all* was tapped once.
    sure: bool,
    was_paused: bool,
}

/// A control's name in the settings, its icon and its label.
type Listed = (&'static str, &'static str, &'static str);

/// The controls the game puts on the screen by itself (the cab panel's are `cab_items`).
pub(super) const STANDARD: [Listed; 23] = [
    ("wheel", "trip_origin", "Steering wheel"),
    ("throttle", "speed", "Throttle"),
    ("brake", "stop_circle", "Brake"),
    ("clutch", "sync_alt", "Clutch"),
    ("gears", "unfold_more", "Gearbox"),
    ("doors", "door_sliding", "Doors"),
    ("parking_brake", "local_parking", "Parking brake"),
    ("stop_brake", "back_hand", "Stop brake"),
    ("blink_left", "turn_left", "Left indicator"),
    ("hazard", "warning", "Hazard lights"),
    ("blink_right", "turn_right", "Right indicator"),
    ("horn", "campaign", "Horn"),
    ("flash", "omsi_flash", "Flash high beams"),
    ("bus_kneel", "omsi_kneel", "Kneeling"),
    ("menu", "menu", "Menu"),
    ("camera", "videocam", "Camera"),
    ("look_reset", "360", "Look ahead"),
    ("look_left", "chevron_left", "Look left"),
    ("look_right", "chevron_right", "Look right"),
    ("map", "map", "City map"),
    ("timetable", "departure_board", "Timetable"),
    ("panel", "tune", "Cab panel"),
    ("hide", "visibility", "Hide the controls"),
];

/// What sits round the wheel and goes with it until it has a place of its own.
const ON_THE_WHEEL: [&str; 7] = [
    "blink_left",
    "hazard",
    "blink_right",
    "horn",
    "flash",
    "headlights",
    "wipers",
];

/// The controls that go with `id`.
fn company(id: &str) -> &'static [&'static str] {
    match id {
        "wheel" => &ON_THE_WHEEL,
        "doors" => &["bus_kneel"],
        _ => &[],
    }
}

const PEDALS: [&str; 3] = ["throttle", "brake", "clutch"];

impl Btn {
    /// The name the settings keep the control's place under.
    pub(super) fn id(self) -> Option<&'static str> {
        Some(match self {
            Btn::Gear(..) => "gears",
            Btn::Door(_) | Btn::DirectDoor(_) => "doors",
            Btn::ParkingBrake => "parking_brake",
            Btn::StopBrake => "stop_brake",
            Btn::BlinkLeft => "blink_left",
            Btn::BlinkRight => "blink_right",
            Btn::Hazard => "hazard",
            Btn::Horn => "horn",
            Btn::Flash => "flash",
            Btn::BusKneel => "bus_kneel",
            Btn::Menu => "menu",
            Btn::Camera => "camera",
            Btn::LookReset => "look_reset",
            Btn::LookLeft => "look_left",
            Btn::LookRight => "look_right",
            Btn::Map => "map",
            Btn::Timetable => "timetable",
            Btn::Hide => "hide",
            Btn::Panel => "panel",
            Btn::Pause => "pause",
            Btn::Battery => "battery",
            Btn::Engine => "engine",
            Btn::AutoStart => "auto_start",
            Btn::Headlights => "headlights",
            Btn::HighBeam => "high_beam",
            Btn::Wipers => "wipers",
            Btn::SaloonLights => "saloon_lights",
            Btn::Ticket => "ticket",
            Btn::Announce => "announce",
            Btn::Stop(by) if by < 0 => "stop_back",
            Btn::Stop(_) => "stop_on",
            Btn::VoiceNearby => "voice_nearby",
            Btn::VoiceRadio => "voice_radio",
            Btn::InteriorCam => "seat_view",
            Btn::CabCamLeft => "cab_left",
            Btn::CabCamRight => "cab_right",
            Btn::FreeCam => "free_camera",
            Btn::Navigator => "navigator",
            Btn::Info => "info",
            Btn::Screenshot => "screenshot",
            Btn::Tilt => "tilt",
            _ => return None,
        })
    }
}

impl Touch {
    /// The editor's buttons are on the screen (not while the game menu lies over it).
    pub(super) fn editing(&self) -> bool {
        self.edit.is_some() && self.buttons.iter().any(|b| matches!(b.btn, Btn::Edit(_)))
    }

    /// The box round a control on the screen.
    pub(super) fn box_of(&self, id: &str) -> Option<Rect> {
        let shown = |r: Rect| (r.w > 0.0).then_some(r);
        match id {
            "wheel" => shown(layout::rb(self.wheel_c.x, self.wheel_c.y, self.wheel_r)),
            "throttle" => shown(self.throttle_r),
            "brake" => shown(self.brake_r),
            "clutch" => shown(self.clutch_r),
            _ => self
                .buttons
                .iter()
                .filter(|b| b.btn.id() == Some(id))
                .map(|b| b.rect)
                .reduce(union),
        }
    }

    /// Every control on the screen that can be moved.
    pub(super) fn boxes(&self) -> Vec<(&'static str, Rect)> {
        let mut ids = vec!["wheel", "throttle", "brake", "clutch"];
        for b in &self.buttons {
            if let Some(id) = b.btn.id()
                && !ids.contains(&id)
            {
                ids.push(id);
            }
        }
        ids.into_iter()
            .filter_map(|id| Some((id, self.box_of(id)?)))
            .collect()
    }

    /// The control under a finger (the smallest one there), and its centre from the finger.
    pub(super) fn control_at(&self, p: Vec2) -> Option<(&'static str, Vec2)> {
        if self.edit.as_ref().is_some_and(|e| e.sheet.is_some()) {
            return None;
        }
        self.boxes()
            .into_iter()
            .filter(|(_, r)| r.inset(-6.0 * self.u).contains(p))
            .min_by(|a, b| (a.1.w * a.1.h).total_cmp(&(b.1.w * b.1.h)))
            .map(|(id, r)| (id, r.center() - p))
    }

    /// A control made `k` times as large about `from`, which goes to `to`.
    fn shift(&mut self, id: &str, from: Vec2, to: Vec2, k: f32) {
        let moved = |r: Rect| {
            let at = to + (Vec2::new(r.x, r.y) - from) * k;
            Rect::new(at.x, at.y, r.w * k, r.h * k)
        };
        match id {
            "wheel" => {
                self.wheel_c = to + (self.wheel_c - from) * k;
                self.wheel_r *= k;
            }
            "throttle" => self.throttle_r = moved(self.throttle_r),
            "brake" => self.brake_r = moved(self.brake_r),
            "clutch" => self.clutch_r = moved(self.clutch_r),
            _ => {
                for b in self.buttons.iter_mut().filter(|b| b.btn.id() == Some(id)) {
                    b.rect = moved(b.rect);
                }
            }
        }
    }

    pub(super) fn take_off(&mut self, id: &str) {
        match id {
            "wheel" => self.wheel_r = 0.0,
            "throttle" => self.throttle_r = Rect::default(),
            "brake" => self.brake_r = Rect::default(),
            "clutch" => self.clutch_r = Rect::default(),
            _ => self.buttons.retain(|b| b.btn.id() != Some(id)),
        }
    }

    /// The controls from where the game puts them to where the player wants them.
    pub(super) fn arrange(&mut self, hud: &TouchHud, screen: Vec2) {
        for (id, place) in &hud.controls {
            let Some(own) = self.box_of(id) else {
                continue;
            };
            let Some(place) = place else {
                // (the way into the menu, and back from hidden controls, always stays)
                if id != "menu" && !(id == "hide" && self.hidden) {
                    self.take_off(id);
                }
                continue;
            };
            let k = place.size;
            let to = place.centre(Vec2::new(own.w, own.h) * k, screen);
            self.shift(id, own.center(), to, k);
            for with in company(id) {
                let with = *with;
                if hud.controls.contains_key(with) {
                    continue;
                }
                self.shift(with, own.center(), to, k);
                if let Some(r) = self.box_of(with) {
                    let mut c = r.center();
                    if !with.starts_with("blink") {
                        c.x = quick::beside(c.x, r.w, to.x, screen.x);
                        self.shift(with, r.center(), c, 1.0);
                    }
                    self.shift(with, c, inside(c, Vec2::new(r.w, r.h), screen), 1.0);
                }
            }
        }
        self.give_way(hud);
    }

    /// The game's own controls that are not on the screen and can be put back.
    pub(super) fn standard_missing(&self, hud: &TouchHud, kneels: bool) -> Vec<Listed> {
        let gave_way = |id: &str| {
            quick::GIVE_WAY.contains(&id)
                && self.box_of(id).is_none()
                && (kneels || id != "bus_kneel")
        };
        STANDARD
            .into_iter()
            .filter(|(id, ..)| hud.removed(id) || gave_way(id))
            .collect()
    }

    /// Room for one more button near the middle of the screen, as a share of it.
    fn free_spot(&self, screen: Vec2) -> Vec2 {
        let taken = self.boxes();
        let r = 27.0 * self.u;
        [0.3, 0.42, 0.55, 0.68]
            .into_iter()
            .flat_map(|y| [0.5, 0.42, 0.58, 0.34, 0.66].map(|x| Vec2::new(x, y)))
            .find(|at| {
                let c = *at * screen;
                !taken
                    .iter()
                    .any(|(_, b)| overlap(*b, layout::rb(c.x, c.y, r)) > 0.0)
            })
            .unwrap_or(Vec2::splat(0.5))
    }
}

pub(super) fn union(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    Rect::new(
        x,
        y,
        a.right().max(b.right()) - x,
        a.bottom().max(b.bottom()) - y,
    )
}

/// How much of `a` lies on `b`.
pub(super) fn overlap(a: Rect, b: Rect) -> f32 {
    let w = a.right().min(b.right()) - a.x.max(b.x);
    let h = a.bottom().min(b.bottom()) - a.y.max(b.y);
    w.max(0.0) * h.max(0.0)
}

impl App {
    /// The player's arrangement of the driving controls, and the editor's buttons over them.
    /// On foot, in the free camera, in a menu and under the cab panel the controls stay the
    /// game's own.
    pub(super) fn touch_customise(&mut self, screen: Vec2) {
        let driving_view =
            self.player.is_some() && matches!(self.view.as_str(), "driver" | "outside" | "pax");
        if !driving_view && self.input.touch.edit.is_some() {
            self.touch_edit_end();
        }
        if !driving_view || self.input.touch.panel || self.photo.is_some() || self.touch_menu_mode()
        {
            return;
        }
        let editing = self.input.touch.edit.is_some();
        let extras = self.touch_extras();
        let t = &mut self.input.touch;
        let hud = &mut self.settings.touch_hud;
        if !t.hidden {
            for (btn, icon, _, on) in &extras {
                let id = btn.id().unwrap_or_default();
                if hud.place(id).is_some() && t.box_of(id).is_none() {
                    let r = layout::rb(0.0, 0.0, 23.0 * t.u);
                    layout::push(&mut t.buttons, *btn, r, icon, "", *on, true);
                }
            }
        }
        t.arrange(hud, screen);
        if editing {
            self.touch_edit_layout(screen, &extras);
        }
    }

    /// What can be put on the screen beside the controls that are there: the cab panel's
    /// switches and the camera arrows.
    fn touch_extras(&self) -> Vec<layout::Item> {
        if self.input.touch.edit.is_none() && self.settings.touch_hud.controls.is_empty() {
            return Vec::new();
        }
        let mut items = self.cab_items();
        items.retain(|i| i.0 != Btn::Arrange);
        items.push((Btn::LookLeft, "chevron_left", "Look left", false));
        items.push((Btn::LookRight, "chevron_right", "Look right", false));
        items
    }

    fn touch_edit_layout(&mut self, screen: Vec2, extras: &[layout::Item]) {
        let t = &mut self.input.touch;
        let hud = &mut self.settings.touch_hud;
        let Some(mut edit) = t.edit.take() else {
            return;
        };
        let (u, gap) = (t.u, 8.0 * t.u);
        let boxes = t.boxes();
        let there = |id: &str| boxes.iter().any(|(b, _)| *b == id);
        if std::mem::take(&mut edit.added)
            && let Some(id) = edit.selected.filter(|id| !there(id))
        {
            let place = Place::new(t.free_spot(screen), 1.0);
            hud.controls.insert(id.to_string(), Some(place));
            crate::game_lists::remember_setting("touch_layout", &hud.value("touch_layout"));
        }
        let button = |what, rect, icon, label: &str, on| Button {
            btn: Btn::Edit(what),
            rect,
            icon,
            label: label.to_string(),
            on,
            round: false,
        };
        if let Some(page) = edit.sheet {
            const PAGE: usize = 18;
            let kneels = self.player.as_ref().is_some_and(|p| p.kneels);
            let mut items = t.standard_missing(hud, kneels);
            for (btn, icon, label, _) in extras {
                if let Some(id) = btn.id().filter(|id| !there(id))
                    && !items.iter().any(|i| i.0 == id)
                {
                    items.push((id, *icon, *label));
                }
            }
            let pages = items.len().div_ceil(PAGE).max(1);
            let mut sheet: Vec<_> = items
                .into_iter()
                .skip(page % pages * PAGE)
                .take(PAGE)
                .map(|(id, icon, label)| (Do::Pick(id), icon, label))
                .collect();
            if pages > 1 {
                sheet.push((Do::More, "chevron_right", "More"));
            }
            sheet.push((Do::Add, "close", "Close"));
            t.put_driving_away();
            let (pad, r) = (14.0 * u, 0.0);
            t.buttons = panel_rects(sheet.len(), screen.x, screen.y, pad, r, u)
                .into_iter()
                .zip(sheet)
                .map(|(rect, (what, icon, label))| button(what, rect, icon, label, false))
                .collect();
            edit.title.clear();
            t.edit = Some(edit);
            return;
        }
        let mut rows = vec![vec![
            (Do::Add, "add", "Add a button", false),
            (
                Do::Reset,
                "restart_alt",
                if edit.selected.is_some() {
                    "Reset"
                } else {
                    "Reset all"
                },
                edit.sure,
            ),
            (Do::Done, "check", "Done", false),
        ]];
        if let Some(id) = edit.selected {
            let mut row = vec![
                (Do::Smaller, "zoom_out", "Smaller", false),
                (Do::Larger, "zoom_in", "Larger", false),
            ];
            if id == "wheel" || PEDALS.contains(&id) {
                row.push((
                    Do::Classic,
                    "palette",
                    "Older look",
                    t.classic[(id != "wheel") as usize],
                ));
            }
            if id != "menu" {
                row.push((Do::Remove, "delete", "Remove", false));
            }
            rows.push(row);
        }
        edit.title = edit
            .selected
            .and_then(|id| {
                let standard = STANDARD.iter().find(|s| s.0 == id).map(|s| s.2);
                standard.or_else(|| extras.iter().find(|i| i.0.id() == Some(id)).map(|i| i.2))
            })
            .unwrap_or(if edit.sure {
                "Tap again to reset all"
            } else {
                "Drag a control to move it, tap it to change it"
            })
            .to_string();
        let bh = 42.0 * u;
        let bar = Vec2::new(
            (480.0 * u).min(screen.x),
            rows.len() as f32 * (bh + gap) + 34.0 * u,
        );
        // (out of the way of the controls)
        let room = (screen - bar).max(Vec2::ZERO);
        let over = |at: Vec2| -> f32 {
            let r = Rect::new(at.x, at.y, bar.x, bar.y);
            boxes.iter().map(|(_, b)| overlap(*b, r)).sum()
        };
        let at = [0.5, 0.4, 0.6, 0.3, 0.7, 0.2, 0.8]
            .into_iter()
            .flat_map(|y| [0.5, 0.4, 0.6].map(|x| room * Vec2::new(x, y)))
            .min_by(|a, b| over(*a).total_cmp(&over(*b)))
            .unwrap_or_default();
        for (k, row) in rows.into_iter().enumerate() {
            let bw = (bar.x - gap) / row.len() as f32 - gap;
            let left = at.x + gap;
            let y = at.y + 34.0 * u + k as f32 * (bh + gap);
            for (i, (what, icon, label, on)) in row.into_iter().enumerate() {
                let rect = Rect::new(left + i as f32 * (bw + gap), y, bw, bh);
                t.buttons.push(button(what, rect, icon, label, on));
            }
        }
        t.edit = Some(edit);
    }

    /// Open the editor, over the driver's view and with the game paused.
    pub(crate) fn touch_edit_start(&mut self) {
        if self.player.is_none() || self.input.touch.edit.is_some() {
            return;
        }
        if !matches!(self.view.as_str(), "driver" | "outside" | "pax") {
            self.view = "driver".into();
        }
        let t = &mut self.input.touch;
        t.panel = false;
        t.hidden = false;
        t.put_driving_away();
        t.edit = Some(Edit {
            was_paused: self.paused,
            ..Default::default()
        });
        // (a LAN session goes on for the others: it cannot be paused)
        self.paused |= self.net.lan.is_none();
    }

    fn touch_edit_end(&mut self) {
        if let Some(edit) = self.input.touch.edit.take() {
            self.paused = edit.was_paused;
        }
    }

    pub(super) fn touch_edit_select(&mut self, id: Option<&'static str>) {
        if let Some(edit) = self.input.touch.edit.as_mut() {
            edit.selected = id;
            edit.sure = false;
        }
    }

    /// A control's centre put at `at` (physical pixels), `grow` larger than it was.
    pub(super) fn touch_edit_put(&mut self, id: &'static str, at: Vec2, grow: f32) {
        let (w, h) = self.input.touch.size;
        let hud = &mut self.settings.touch_hud;
        let size = hud
            .place(id)
            .or_else(|| {
                let leader = ["wheel", "doors"].into_iter();
                leader
                    .filter(|l| company(l).contains(&id))
                    .find_map(|l| hud.place(l))
            })
            .map_or(1.0, |p| p.size);
        let place = Place::new(at / Vec2::new(w, h), size + grow);
        hud.controls.insert(id.to_string(), Some(place));
    }

    pub(super) fn touch_edit_keep(&self, key: &str) {
        crate::game_lists::remember_setting(key, &self.settings.touch_hud.value(key));
    }

    pub(super) fn touch_edit_do(&mut self, what: Do) {
        let hud = &mut self.settings.touch_hud;
        let Some(edit) = self.input.touch.edit.as_mut() else {
            return;
        };
        let sure = std::mem::take(&mut edit.sure);
        match (what, edit.selected) {
            (Do::Done, _) => return self.touch_edit_end(),
            (Do::Add, _) => {
                edit.sheet = edit.sheet.is_none().then_some(0);
                edit.selected = None;
                return;
            }
            (Do::More, _) => {
                edit.sheet = edit.sheet.map(|p| p + 1);
                return;
            }
            (Do::Pick(id), _) => {
                hud.controls.remove(id);
                (edit.selected, edit.sheet, edit.added) = (Some(id), None, true);
            }
            (Do::Reset, Some(id)) => {
                hud.controls.remove(id);
                edit.selected = None;
            }
            (Do::Reset, None) if sure => {
                *hud = TouchHud::default();
                self.touch_edit_keep("touch_classic_wheel");
                self.touch_edit_keep("touch_classic_pedals");
            }
            (Do::Reset, None) => {
                edit.sure = true;
                return;
            }
            (Do::Classic, Some(id)) => {
                let key = if id == "wheel" {
                    hud.classic_wheel = !hud.classic_wheel;
                    "touch_classic_wheel"
                } else {
                    hud.classic_pedals = !hud.classic_pedals;
                    "touch_classic_pedals"
                };
                return self.touch_edit_keep(key);
            }
            (Do::Remove, Some(id)) => {
                hud.controls.insert(id.to_string(), None);
                edit.selected = None;
            }
            (Do::Smaller | Do::Larger, Some(id)) => {
                let grow = if what == Do::Larger { 0.1 } else { -0.1 };
                if let Some(r) = self.input.touch.box_of(id) {
                    self.touch_edit_put(id, r.center(), grow);
                }
            }
            (_, None) => return,
        }
        self.touch_edit_keep("touch_layout");
    }
}
