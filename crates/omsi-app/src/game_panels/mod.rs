//! The game's own panels over the picture, made of the plugins' cards (`omsi.ui`'s elements,
//! laid out and drawn by `plugin_ui`): OMSI 2's quick menu behind a tap of Alt, the destination form, the view editor and the question whether to
//! move the bus where the map camera was clicked.
//!
//! They have a `UiState` of their own - the plugins' may not be there at all, and theirs
//! are the plugins' - with one owner, the game. Each frame the clicks and the changes of
//! the last are worked off, the open panels are set anew (a panel that stays the same is
//! not laid out again) and drawn. While one of them is open the mouse is theirs: a click
//! on a panel goes to it, a click beside the quick menu closes it.

use omsi_plugin::ui::{Align, Element, Kind, Panel, Rgba, RowAlign, UiState, Weight};
use omsi_ui::theme::Palette;

pub(crate) mod bus_tiles;
mod dest_form;
pub(crate) mod device_editor;
mod follow_vehicle;
pub(crate) mod hand_over;
mod move_here;
mod multiplayer;
pub(crate) mod online_rules;
mod overlay_offer;
pub(crate) mod radio_panel;
pub(crate) mod take_control;
pub(crate) use dest_form::open as open_dest_form;
pub(crate) use move_here::ask as ask_move;
pub(crate) mod loud;
pub(crate) mod overlay_panel;
#[cfg(test)]
mod preview;
pub(crate) mod question;
pub(crate) mod quick_menu;
pub(crate) mod remote_panel;
pub(crate) mod remove_car;
mod replay_panel;
pub(crate) mod setvar_editor;
pub(crate) mod speak;
pub(crate) mod trip_summary;
pub(crate) mod view_editor;

/// The panels' owner in their `UiState` (there is no other).
const GAME: u64 = 1;

/// The panels and what they show.
#[derive(Default)]
pub(crate) struct GamePanels {
    pub(crate) laid_out: Option<([f32; 4], f32)>,
    pub(crate) hazard_watch: omsi_sim::ai_traffic::accident::HazardWatch,
    /// The page of events near a stop (#5340).
    pub(crate) events: crate::app_impl::events::OwnEvents,
    /// (copied in the integrations stage: the stages that draw the menu do not hold the traffic)
    pub(crate) accident_open: bool,
    pub(crate) police_coming: bool,
    pub(crate) exercises: crate::app_impl::exercises::Exercises,
    pub(crate) departure_check: crate::app_impl::departure_check::DepartureCheck,
    pub(crate) lost: crate::app_impl::lost_property::LostDrawn,
    pub(crate) breakdown: crate::app_impl::breakdown::Breakdown,
    pub(crate) company: crate::app_impl::company_shifts::CompanyShifts,
    ui: UiState,
    draw: crate::plugin_ui::PluginPanels,
    /// A slider the left button holds: its panel, id and track on the window (physical
    /// pixels).
    slider: Option<(String, String, [f32; 2])>,
    /// Alt is down and nothing else has been pressed with it: let go, it opens the quick menu.
    alt_alone: bool,
    pub(crate) quick: Option<quick_menu::QuickMenu>,
    pub(crate) trip: Option<omsi_trip_ui::TripReport>,
    pub(crate) dest: Option<dest_form::DestForm>,
    pub(crate) multiplayer: Option<multiplayer::Multiplayer>,
    pub(crate) view: Option<view_editor::ViewEditor>,
    pub(crate) radio: Option<radio_panel::RadioPanel>,
    pub(crate) remote: Option<remote_panel::RemotePanel>,
    pub(crate) overlay: bool,
    pub(crate) overlay_offer: overlay_offer::OverlayOffer,
    pub(crate) online_rules: online_rules::OnlineRules,
    pub(crate) setvars: Option<setvar_editor::SetvarEditor>,
    pub(crate) device: Option<omsi_launcher_model::bus_devices::Editor>,
    /// The bus last read again without its equipment, for a session.
    pub(crate) stripped: Option<u64>,
    /// Where the map camera's click asks to move the bus to.
    pub(crate) move_to: Option<glam::DVec3>,
    pub(crate) take: Option<u64>,
    /// The bus driven is to go to the AI: what it would do with it.
    pub(crate) give: Option<hand_over::Offer>,
    /// The navigator's spoken directions (#5343).
    pub(crate) directions: crate::app_impl::directions::SpokenDirections,
    /// The barriers of closed roads (#5336).
    pub(crate) barriers: crate::app_impl::road_closures::Barriers,
    /// What to do about a loud passenger is asked.
    pub(crate) loud: bool,
    /// What the driver is about to say to the passengers.
    pub(crate) speak: Option<String>,
    /// The line of `speak` has just been opened and takes the keys at once.
    pub(crate) speak_opens: bool,
    /// A loud passenger waits for the card to open once the bus stands.
    pub(crate) loud_pending: bool,
    /// A passenger's question is on the screen.
    pub(crate) question: bool,
    /// The AI vehicle the map camera's click asks to take off the road (#1453).
    pub(crate) remove: Option<u64>,
    /// Playback buttons while a replay is shown (`Some(playing)`).
    pub(crate) replay: Option<bool>,
    /// The phone's keyboard was asked up for a field of the panels or the LAN chat line.
    keyboard: bool,
}

impl GamePanels {
    /// Whether any panel is open.
    pub(crate) fn any(&self) -> bool {
        self.overlay_offer.shown || self.online_rules.shown || self.any_asked_for()
    }

    fn any_asked_for(&self) -> bool {
        self.multiplayer.is_some()
            || self.quick.is_some()
            || self.trip.is_some()
            || self.dest.is_some()
            || self.view.is_some()
            || self.radio.is_some()
            || self.move_to.is_some()
            || self.take.is_some()
            || self.give.is_some()
            || self.loud
            || self.speak.is_some()
            || self.question
            || self.remove.is_some()
            || self.replay.is_some()
            || self.remote.is_some()
            || self.overlay
            || self.setvars.is_some()
            || self.device.is_some()
    }

    /// For the photo mode, which draws no panels and needs the mouse.
    pub(crate) fn put_offer_away(&mut self) {
        self.overlay_offer.shown = false;
        self.online_rules.shown = false;
        if !self.any() {
            self.ui.set_focus(GAME, false);
        }
    }

    /// Whether the panels have the mouse.
    pub(crate) fn focused(&self) -> bool {
        self.ui.focused()
    }
}

// --- the elements --------------------------------------------------------------------------

pub(super) fn el(id: Option<&str>, kind: Kind) -> Element {
    Element {
        id: id.map(str::to_string),
        color: None,
        grow: false,
        clickable: false,
        kind,
    }
}

pub(super) fn text(t: &str, size: f32, weight: Weight) -> Element {
    el(
        None,
        Kind::Text {
            text: t.to_string(),
            size,
            weight,
            align: Align::Left,
            wrap: true,
        },
    )
}

pub(super) fn title(t: &str) -> Element {
    text(t, 17.0, Weight::Bold)
}

pub(super) fn note(t: &str, pal: Palette) -> Element {
    Element {
        color: Some(theme_color(pal.text_dim)),
        ..text(t, 12.0, Weight::Regular)
    }
}

pub(super) fn button(id: &str, t: &str, icon: Option<&str>) -> Element {
    el(
        Some(id),
        Kind::Button {
            text: t.to_string(),
            icon: icon.map(str::to_string),
        },
    )
}

pub(super) fn row(children: Vec<Element>, align: RowAlign) -> Element {
    el(
        None,
        Kind::Row {
            children,
            gap: 8.0,
            align,
        },
    )
}

/// A row of children that share its width alike.
pub(super) fn grow_row(children: Vec<Element>) -> Element {
    row(
        children
            .into_iter()
            .map(|c| Element { grow: true, ..c })
            .collect(),
        RowAlign::Start,
    )
}

/// A labelled slider: the name and its value in words to the left, the slider to the right.
pub(super) fn slider_row(
    id: &str,
    name: &str,
    shown: &str,
    value: f32,
    range: (f32, f32),
    step: f32,
) -> Element {
    row(
        vec![
            Element {
                grow: false,
                ..text(name, 13.0, Weight::Regular)
            },
            Element {
                grow: true,
                ..el(
                    None,
                    Kind::Text {
                        text: shown.to_string(),
                        size: 13.0,
                        weight: Weight::Medium,
                        align: Align::Right,
                        wrap: false,
                    },
                )
            },
            Element {
                grow: false,
                ..el(
                    Some(id),
                    Kind::Slider {
                        value,
                        min: range.0,
                        max: range.1,
                        step,
                    },
                )
            },
        ],
        RowAlign::Start,
    )
}

pub(super) fn input(id: &str, value: &str, placeholder: &str, max: usize) -> Element {
    Element {
        grow: true,
        ..el(
            Some(id),
            Kind::Input {
                text: value.to_string(),
                placeholder: placeholder.to_string(),
                max,
            },
        )
    }
}

pub(super) fn divider() -> Element {
    el(None, Kind::Divider)
}

pub(super) fn theme_color(c: omsi_ui::Color) -> Rgba {
    Rgba(c.0.map(|v| (v * 255.0 + 0.5) as u8))
}

/// The game's card: the colour of the panels (openOMSI's own near black in its dark look), a
/// little see-through over the picture (`alpha`).
pub(super) fn card(
    anchor: omsi_plugin::ui::Anchor,
    x: f32,
    y: f32,
    width: f32,
    alpha: u8,
    pal: Palette,
    children: Vec<Element>,
) -> Panel {
    let [r, g, b, _] = if pal == Palette::OPENOMSI {
        [14, 16, 20, 255]
    } else {
        theme_color(pal.panel).0
    };
    let background = Rgba([r, g, b, alpha]);
    Panel {
        anchor,
        x,
        y,
        width,
        padding: 14.0,
        gap: 8.0,
        background: Some(background),
        radius: 12.0,
        accent: None,
        visible: true,
        clickable: false,
        draggable: false,
        grab: false,
        frame: false,
        children,
    }
}

// --- the frame -----------------------------------------------------------------------------

impl crate::App {
    /// Work off what was clicked and changed, set the open panels and draw them.
    pub(crate) fn frame_game_panels(&mut self, dt: f32, hud: [f32; 4]) {
        let changes = self.menus.game_panels.ui.take_changes(GAME);
        // Enter commits a field and clicks it in the same frame: use the new code first.
        for c in &changes {
            match c.panel.as_str() {
                "multiplayer" => multiplayer::change(self, &c.element, &c.value),
                "speak" => speak::change(self, &c.element, &c.value),
                _ => {}
            }
        }
        let clicks = self.menus.game_panels.ui.take_clicks(GAME);
        for c in clicks {
            let el = c.element.as_deref().unwrap_or("");
            match c.panel.as_str() {
                "quick" => quick_menu::click(self, el),
                "dest" => dest_form::click(self, el),
                "multiplayer" => multiplayer::click(self, el),
                "view" => view_editor::click(self, el),
                "move" => move_here::click(self, el),
                "take" => take_control::click(self, el),
                "give" => hand_over::click(self, el),
                "loud" => loud::click(self, el),
                "speak" => speak::click(self, el),
                "question" => question::click(self, el),
                "remove" => remove_car::click(self, el),
                "replay" => replay_panel::click(self, el),
                "radio" => radio_panel::click(self, el),
                "remote" => remote_panel::click(self, el),
                "overlay" => overlay_panel::click(self, el),
                "overlay_offer" => overlay_offer::click(self, el),
                "online_rules" => online_rules::click(self, el),
                "setvars" => setvar_editor::click(self, el),
                "device" => device_editor::click(self, el),
                _ => {}
            }
        }
        for c in changes {
            match c.panel.as_str() {
                "view" => view_editor::change(self, &c.element, &c.value),
                "setvars" => setvar_editor::change(self, &c.element, &c.value),
                "device" => device_editor::change(self, &c.element, &c.value),
                "dest" => dest_form::change(self, &c.element, &c.value),
                "multiplayer" | "speak" => {}
                _ => {}
            }
        }
        self.trip_report_opens(dt);
        online_rules::frame(self);
        overlay_offer::frame(self, dt);
        self.menus.game_panels.replay = self.replay_playing();
        let pal = crate::themes::palette(self.settings.is_light_theme());
        // (the quick menu's tile under the mouse is the one chosen, its name shown)
        let gp = &mut self.menus.game_panels;
        if gp.quick.is_some() && gp.ui.focused() {
            let (x, y) = self.input.cursor;
            if let Some(el) = gp
                .draw
                .press_at(&gp.ui, x, y)
                .filter(|p| p.panel == "quick")
                .and_then(|p| p.element)
            {
                if let Some(q) = gp.quick.as_mut() {
                    q.hover(&el, (x, y));
                }
            }
        }
        take_control::forget_gone(self);
        hand_over::road_ended(self);
        remove_car::forget_gone(self);
        device_editor::keep_up(self);
        if self.player.is_none() {
            self.menus.game_panels.give = None;
        }
        loud::step(self);
        question::close_if_moving(self);
        let question = question::open(self);
        self.menus.game_panels.question = question.is_some();
        let panels: Vec<(&str, Option<Panel>)> = vec![
            ("question", question.map(|q| question::panel(&q, pal))),
            (
                "loud",
                self.menus.game_panels.loud.then(|| loud::panel(pal)),
            ),
            (
                "speak",
                (self.menus.game_panels.speak.as_ref())
                    .map(|t| speak::panel(t, crate::ai::hearing(self), pal)),
            ),
            ("speak_hint", speak::hint(self, pal)),
            (
                "view",
                self.menus
                    .game_panels
                    .view
                    .as_ref()
                    .map(|v| v.panel(self, pal)),
            ),
            (
                "dest",
                self.menus.game_panels.dest.as_ref().map(|d| d.panel(pal)),
            ),
            (
                "multiplayer",
                self.menus
                    .game_panels
                    .multiplayer
                    .as_ref()
                    .map(|f| f.panel(self, pal)),
            ),
            (
                "quick",
                self.menus.game_panels.quick.as_ref().map(|q| q.panel(self)),
            ),
            (
                "move",
                self.menus
                    .game_panels
                    .move_to
                    .map(|at| move_here::panel(at, pal)),
            ),
            (
                "take",
                self.menus
                    .game_panels
                    .take
                    .and_then(|id| Some((take_control::name_of(self, id)?, id)))
                    .map(|(n, id)| take_control::panel(&n, follow_vehicle::row(self, id), pal)),
            ),
            (
                "give",
                self.menus
                    .game_panels
                    .give
                    .map(|o| hand_over::panel(o, pal)),
            ),
            (
                "remove",
                self.menus
                    .game_panels
                    .remove
                    .and_then(|id| Some((remove_car::name_of(self, id)?, id)))
                    .map(|(n, id)| remove_car::panel(&n, follow_vehicle::row(self, id), pal)),
            ),
            (
                "replay",
                self.menus
                    .game_panels
                    .replay
                    .map(|playing| replay_panel::panel(playing, pal)),
            ),
            (
                "radio",
                self.menus
                    .game_panels
                    .radio
                    .as_ref()
                    .map(|r| r.panel(self, pal)),
            ),
            (
                "remote",
                self.menus
                    .game_panels
                    .remote
                    .as_ref()
                    .map(|r| r.panel(self, pal)),
            ),
            (
                "overlay",
                self.menus
                    .game_panels
                    .overlay
                    .then(|| overlay_panel::panel(self, pal)),
            ),
            (
                "overlay_offer",
                self.menus
                    .game_panels
                    .overlay_offer
                    .shown
                    .then(|| overlay_offer::panel(overlay_offer::top(self), pal)),
            ),
            (
                "online_rules",
                self.menus
                    .game_panels
                    .online_rules
                    .shown
                    .then(|| online_rules::panel(overlay_offer::top(self), pal)),
            ),
            (
                "setvars",
                self.menus
                    .game_panels
                    .setvars
                    .as_ref()
                    .map(|e| e.panel(pal)),
            ),
            (
                "device",
                self.menus
                    .game_panels
                    .device
                    .as_ref()
                    .map(|e| device_editor::panel(e, pal)),
            ),
        ];
        let gp = &mut self.menus.game_panels;
        for (id, p) in panels {
            match p {
                Some(p) => {
                    let _ = gp.ui.set(GAME, id, p);
                }
                None => {
                    gp.ui.remove(GAME, id);
                }
            }
        }
        if std::mem::take(&mut gp.speak_opens) {
            gp.ui.click(GAME, "speak", Some("text"));
        }
        // A phone has no keys but its on-screen keyboard: it comes up while a field of the
        // panels (the multiplayer join code) or the LAN chat line takes the keys and goes
        // when they stop. Nothing asked for it, so neither could be typed into (#3769).
        // The keyboard is shared with the menus' search lines and the pause menu's search:
        // it is put away only when none of those is being typed into either.
        let typing = gp.ui.typing().is_some() || crate::lan::chat_open(&self.net.remotes);
        if typing != gp.keyboard {
            gp.keyboard = typing;
            let elsewhere =
                self.menus.menu_edit.is_some() || crate::shell::pause::search::focused(&self.shell);
            if typing || !elsewhere {
                crate::platform::phone_keyboard(self.window.as_deref(), typing);
            }
        }
        let hidden = self.menu_or_map_open()
            || self.photo.is_some()
            || self.trip_report_shown()
            || self.clean_screen_shown();
        let (Some(r), Some(scene)) = (self.renderer.as_ref(), self.scene.as_mut()) else {
            return;
        };
        let dpi = self
            .window
            .as_ref()
            .map_or(1.0, |w| w.scale_factor() as f32);
        let size = crate::ui::size_factor(
            hud[3],
            dpi,
            self.settings.ui_scale,
            self.settings.ui_scale_window,
        );
        self.menus.game_panels.laid_out = Some((hud, dpi * size));
        let frame = crate::plugin_ui::PanelsFrame {
            hud,
            room: hud,
            scale: dpi * size,
            hidden,
            cursor: self.input.cursor,
            dt,
            backdrop: crate::ui::backdrop(self.settings.ui_opacity),
            palette: pal,
            navigator: None,
            dock: None,
        };
        let gp = &mut self.menus.game_panels;
        gp.draw.frame(r, scene, &mut gp.ui, &frame);
        // (the mouse is the panels' while one is open and shown)
        let open = gp.any();
        if open != gp.ui.focused() {
            gp.ui.set_focus(GAME, open);
        }
        if !gp.ui.focused() {
            gp.slider = None;
        }
    }

    /// Whether the game's panels have the mouse.
    pub(crate) fn game_panels_mouse(&self) -> bool {
        self.menus.game_panels.focused()
    }

    pub(crate) fn game_panel_touch(&mut self, x: f32, y: f32) -> bool {
        if !self.game_panels_mouse() {
            return false;
        }
        self.input.cursor = (x, y);
        self.game_panel_click(true)
    }

    /// The left button while the panels have the mouse: a press on a button goes to it, a
    /// slider takes the place pressed and follows the cursor, a field starts taking the keys.
    /// True when the click was the panels' (the bus does not get it). A press beside the
    /// panels closes the quick menu, and goes on to the bus while only the view editor is
    /// open (its mirrors and switches are to be tried with it).
    pub(crate) fn game_panel_click(&mut self, pressed: bool) -> bool {
        if self.trip_report_shown() {
            return false;
        }
        let gp = &mut self.menus.game_panels;
        if !gp.ui.focused() {
            return false;
        }
        if !pressed {
            return gp.slider.take().is_some();
        }
        let (x, y) = self.input.cursor;
        let press = gp.draw.press_at(&gp.ui, x, y);
        if gp.ui.typing().is_some()
            && !press.as_ref().is_some_and(|p| {
                gp.ui.typing().is_some_and(|t| {
                    t.panel == p.panel && p.element.as_deref() == Some(t.element.as_str())
                })
            })
        {
            gp.ui.stop_typing(false);
        }
        let Some(pr) = press else {
            if gp.quick.take().is_some() {
                return true;
            }
            if gp.device.as_ref().is_some_and(|e| e.taking_out) {
                device_editor::take_out(self);
                return true;
            }
            return gp.multiplayer.is_some()
                || gp.dest.is_some()
                || gp.move_to.is_some()
                || gp.take.is_some()
                || gp.remove.is_some()
                || gp.remote.is_some()
                || gp.overlay
                || gp.setvars.is_some();
        };
        match (pr.kind, pr.element.as_deref()) {
            (crate::plugin_ui::HitKind::Slider, Some(el)) => {
                gp.ui.set_control(pr.owner, &pr.panel, el, pr.fraction);
                gp.slider = Some((pr.panel.clone(), el.to_string(), pr.span));
            }
            (crate::plugin_ui::HitKind::Tabs, Some(el)) => {
                gp.ui.set_control(pr.owner, &pr.panel, el, pr.fraction)
            }
            _ if pr.hit => gp.ui.click(pr.owner, &pr.panel, pr.element.as_deref()),
            _ => {}
        }
        true
    }

    /// The cursor moved: a slider held follows it. True when one did.
    pub(crate) fn game_panel_drag(&mut self, x: f32) -> bool {
        let gp = &mut self.menus.game_panels;
        let Some((panel, el, track)) = gp.slider.clone() else {
            return false;
        };
        let f = ((x - track[0]) / (track[1] - track[0]).max(1.0)).clamp(0.0, 1.0);
        gp.ui.set_control(GAME, &panel, &el, f);
        true
    }

    /// A key while the panels are open: typed into the field being typed into (Enter takes
    /// it, Esc leaves it), Esc closes the panel on top. True when the key was theirs.
    pub(crate) fn game_panel_key(
        &mut self,
        code: winit::keyboard::KeyCode,
        text: Option<&str>,
    ) -> bool {
        use winit::keyboard::KeyCode;
        if self.trip_report_shown()
            && matches!(
                code,
                KeyCode::Escape | KeyCode::Enter | KeyCode::NumpadEnter
            )
        {
            return self.close_game_panel();
        }
        let gp = &mut self.menus.game_panels;
        if gp.ui.typing().is_some() {
            match code {
                KeyCode::Enter | KeyCode::NumpadEnter => gp.ui.stop_typing(true),
                KeyCode::Escape => gp.ui.stop_typing(false),
                KeyCode::Backspace => gp.ui.type_text(None),
                _ => {
                    if let Some(t) = text.filter(|t| t.chars().any(|c| !c.is_control())) {
                        gp.ui.type_text(Some(t));
                    }
                }
            }
            return true;
        }
        if code == KeyCode::Escape {
            return self.close_game_panel();
        }
        quick_menu::key(self, code)
    }

    /// Esc: the panel on top closes (the quick menu, the question, the form, the summary,
    /// the view editor - which keeps what was set without saving it). True when one did.
    pub(crate) fn close_game_panel(&mut self) -> bool {
        if self.trip_report_shown() {
            self.menus.game_panels.trip = None;
            return true;
        }
        if self.menus.game_panels.multiplayer.take().is_some() {
            self.net.room.cancel();
            return true;
        }
        let gp = &mut self.menus.game_panels;
        // (a list in the destination form goes back to the form)
        if gp.quick.is_none() && gp.dest.as_mut().is_some_and(|d| d.list.take().is_some()) {
            return true;
        }
        if gp.quick.take().is_some()
            || gp.move_to.take().is_some()
            || gp.take.take().is_some()
            || gp.remove.take().is_some()
            || gp.dest.take().is_some()
            || gp.trip.take().is_some()
            || gp.radio.take().is_some()
            || gp.remote.take().is_some()
            || std::mem::take(&mut gp.overlay)
            || gp.setvars.take().is_some()
            || std::mem::take(&mut gp.loud)
            || gp.speak.take().is_some()
        {
            return true;
        }
        if gp.view.is_some() {
            view_editor::close(self, false);
            return true;
        }
        if device_editor::close(self) || online_rules::close(self) || overlay_offer::close(self) {
            return true;
        }
        if self.menus.game_panels.replay.take().is_some() {
            self.end_replay();
            return true;
        }
        false
    }

    /// Alt pressed and let go with nothing else between: OMSI 2's quick menu opens (or
    /// closes). Every key comes through here, pressed and released, before its own work.
    /// (The key is OMSI's `open_menue`, "Alt (both)" in its keyboard.cfg: moved to another
    /// Shift, Ctrl or Alt key, that key's tap opens it; moved to any other key or cleared, a
    /// tap opens nothing - that key is a [game] key then, #2392.)
    pub(crate) fn alt_tap(&mut self, code: winit::keyboard::KeyCode, pressed: bool, repeat: bool) {
        let alt = quick_menu_tap_key(&self.input.game_keys, code);
        let gp = &mut self.menus.game_panels;
        match (alt, pressed) {
            (true, true) if !repeat => gp.alt_alone = true,
            (true, false) if std::mem::take(&mut gp.alt_alone) => {
                if self.menus.game_menu.is_none()
                    && self.menus.chooser.is_none()
                    && self.photo.is_none()
                {
                    quick_menu::toggle(self);
                }
            }
            (false, _) if pressed => gp.alt_alone = false,
            _ => {}
        }
    }

    /// `open_menue` (the quick menu) from a key that is not a Shift, Ctrl or Alt key.
    pub(crate) fn quick_menu_key(&mut self) {
        if self.menus.game_menu.is_none() && self.menus.chooser.is_none() && self.photo.is_none() {
            quick_menu::toggle(self);
        }
    }

    /// A mouse button went down: Alt held with it is no tap.
    pub(crate) fn alt_tap_spoilt(&mut self) {
        self.menus.game_panels.alt_alone = false;
    }
}

/// Whether `code` is the key whose tap opens the quick menu: keyboard.cfg's `open_menue`
/// where it is a Shift, Ctrl or Alt key (either side's code, or one side's), Alt where the
/// file has no entry for it.
pub(crate) fn quick_menu_tap_key(
    game_keys: &[omsi_content::KeyBinding],
    code: winit::keyboard::KeyCode,
) -> bool {
    let Some(both) = omsi_input::keys::both_code(code) else {
        return false;
    };
    match game_keys
        .iter()
        .find(|b| b.action.eq_ignore_ascii_case("open_menue"))
    {
        None => both == omsi_input::keys::ALT_BOTH,
        Some(b) => b.scan_code == both || omsi_input::keys::dik_code(code) == Some(b.scan_code),
    }
}

#[cfg(test)]
mod quick_menu_key_tests {
    use super::quick_menu_tap_key;
    use omsi_content::KeyBinding;
    use winit::keyboard::KeyCode::*;

    /// The quick menu's key moved away from Alt: Alt no longer opens it (#2392).
    #[test]
    fn the_quick_menu_follows_open_menue() {
        let kb = |k: i32| {
            vec![KeyBinding {
                action: "open_menue".into(),
                scan_code: k,
                modifier: 0,
            }]
        };
        assert!(quick_menu_tap_key(&[], AltLeft));
        assert!(quick_menu_tap_key(&kb(92), AltRight));
        assert!(!quick_menu_tap_key(&kb(92), ShiftLeft));
        assert!(!quick_menu_tap_key(&kb(92), KeyA));
        // moved to the right Ctrl, to F10, cleared
        assert!(quick_menu_tap_key(&kb(157), ControlRight));
        assert!(!quick_menu_tap_key(&kb(157), ControlLeft));
        assert!(!quick_menu_tap_key(&kb(157), AltLeft));
        assert!(!quick_menu_tap_key(&kb(68), AltLeft));
        assert!(!quick_menu_tap_key(&kb(0), AltLeft));
        // Shift (both)
        assert!(quick_menu_tap_key(&kb(90), ShiftRight));
    }
}
