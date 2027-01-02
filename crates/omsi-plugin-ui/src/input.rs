//! The mouse and the keyboard on the plugins' panels while they have the mouse: clicks,
//! sliders and tabs set where they are pressed, sliders and draggable panels followed while
//! the button is held, and the text typed into a field.

use super::{HitKind, Key, PluginPanels, hit_at};
use glam::Vec2;
use omsi_plugin::ui::UiState;
use omsi_ui::Rect;

/// The most of the screen a card that takes clicks without the mouse may cover (`grab`).
const GRAB_MOST: f32 = 0.25;

/// What the left button holds.
#[derive(Debug, Clone, PartialEq)]
pub enum Drag {
    /// A slider: its plugin, panel and id, and its track on the window (physical pixels).
    Slider {
        owner: u64,
        panel: String,
        element: String,
        track: [f32; 2],
    },
    /// A panel moved by its free parts: where the cursor was (physical pixels).
    Panel {
        owner: u64,
        panel: String,
        last: Vec2,
    },
}

/// A press on the panels.
#[derive(Debug, Clone, PartialEq)]
pub struct Press {
    pub owner: u64,
    pub panel: String,
    pub element: Option<String>,
    pub kind: HitKind,
    /// Where across the hit it is, 0..1 (a slider's value, the tab).
    pub fraction: f32,
    /// The hit's left and right edges on the window (physical pixels).
    pub span: [f32; 2],
    /// It is on no clickable part of a panel that can be dragged.
    pub drag: bool,
    /// It is on something that takes clicks (the panel itself when it is clickable).
    pub hit: bool,
}

/// A panel's place moved by where the player dragged it, kept on the screen; one larger than
/// the screen goes up and left until its far edge is there.
pub fn moved(at: Vec2, by: (f32, f32), w: f32, h: f32, screen: Vec2) -> Vec2 {
    Vec2::new(
        (at.x + by.0).clamp((screen.x - w).min(0.0), (screen.x - w).max(0.0)),
        (at.y + by.1).clamp((screen.y - h).min(0.0), (screen.y - h).max(0.0)),
    )
}

impl PluginPanels {
    /// Whether a press at `(x, y)` (physical pixels on the window) while the panels do not
    /// have the mouse is theirs all the same: the topmost panel there takes its clicks
    /// (`grab = true`).
    ///
    /// A card that covers more than a quarter of the screen, or that one sees through (its
    /// background less than half opaque), takes none: a large or invisible panel would take
    /// the clicks the driver means for the cab. (A card in the navigator's board lies on the
    /// navigator's own card.) A panel that fills the navigator's frame takes them on its
    /// clickable parts alone: the rest, its map too, is the navigator's (dragged, clicked
    /// for the city map), however large the navigator is.
    pub fn grabs_at(&self, ui: &UiState, x: f32, y: f32) -> bool {
        let [sw, sh, s] = ui.screen();
        let screen = sw * sh * s * s;
        for e in ui.panels().iter().rev().filter(|e| e.panel.visible) {
            let Some(card) = self.cards.get(&Key::Panel(e.owner, e.id.clone())) else {
                continue;
            };
            if card.seen != self.frame {
                continue;
            }
            // (each card at its own scale: the navigator's for the panel in its board)
            let k = card.scale.max(0.25);
            let local = (Vec2::new(x, y) - card.origin) / k;
            if Rect::new(0.0, 0.0, card.laid.w, card.laid.h).contains(local) {
                if e.panel.frame && card.laid.flat {
                    return e.panel.grab
                        && hit_at(&card.laid, local)
                            .is_some_and(|i| card.laid.hits[i].element.is_some());
                }
                let small = card.laid.w * card.laid.h * k * k <= GRAB_MOST * screen;
                let seen = card.laid.flat || card.laid.background.0[3] >= 0.5;
                return e.panel.grab && small && seen;
            }
        }
        false
    }

    /// Whether a finger at `(x, y)` (physical pixels on the window) is the panels': on a part
    /// that takes clicks, or on a panel that can be dragged. A finger cannot ask for the mouse,
    /// so neither `grab` nor the panel's size matters there.
    pub fn finger_at(&self, ui: &UiState, x: f32, y: f32) -> bool {
        self.grabs_at(ui, x, y)
            || self
                .press_at(ui, x, y)
                .is_some_and(|p| p.element.is_some() || p.drag || ui.focused())
    }

    /// What a press at `(x, y)` (physical pixels on the window) is on: the topmost panel's
    /// part there.
    pub fn press_at(&self, ui: &UiState, x: f32, y: f32) -> Option<Press> {
        for e in ui.panels().iter().rev().filter(|e| e.panel.visible) {
            let Some(card) = self.cards.get(&Key::Panel(e.owner, e.id.clone())) else {
                continue;
            };
            if card.seen != self.frame {
                continue;
            }
            // (each card at its own scale: the navigator's for the panel in its board, which
            // stays where the navigator puts it)
            let k = card.scale.max(0.25);
            // (one that does not fit is dragged to see the rest of it, whatever its plugin says)
            let draggable = (e.panel.draggable || card.cropped)
                && e.panel.anchor != omsi_plugin::ui::Anchor::Navigator;
            let local = (Vec2::new(x, y) - card.origin) / k;
            if !Rect::new(0.0, 0.0, card.laid.w, card.laid.h).contains(local) {
                continue;
            }
            let hit = hit_at(&card.laid, local).map(|i| &card.laid.hits[i]);
            // (a clickable panel's own hit, the whole card, does not keep it from being dragged)
            let on_part = hit.is_some_and(|h| h.element.is_some());
            return Some(match hit {
                Some(h) => Press {
                    owner: e.owner,
                    panel: e.id.clone(),
                    element: h.element.clone(),
                    kind: h.kind,
                    fraction: ((local.x - h.r.x) / h.r.w.max(1.0)).clamp(0.0, 1.0),
                    span: [card.origin.x + h.r.x * k, card.origin.x + h.r.right() * k],
                    drag: draggable && !on_part,
                    hit: true,
                },
                None => Press {
                    owner: e.owner,
                    panel: e.id.clone(),
                    element: None,
                    kind: HitKind::Click,
                    fraction: 0.0,
                    span: [0.0, 0.0],
                    drag: draggable,
                    hit: false,
                },
            });
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Card, Laid};
    use super::*;
    use omsi_plugin::ui::panel_from_source;

    /// A card of `src` laid out `w` x `h` on an opaque background at `origin`, as the last
    /// frame showed it.
    #[allow(clippy::too_many_arguments)]
    fn sized(
        panels: &mut PluginPanels,
        ui: &mut UiState,
        owner: u64,
        id: &str,
        src: &str,
        origin: Vec2,
        (w, h): (f32, f32),
        alpha: f32,
    ) {
        ui.set(owner, id, panel_from_source(src).unwrap()).unwrap();
        let laid = Laid {
            w,
            h,
            background: omsi_ui::Color::rgba(20, 20, 20, alpha),
            ..Laid::default()
        };
        let card = Card {
            revision: 0,
            scale: 1.0,
            backdrop: 1.0,
            pal: omsi_ui::theme::Palette::OPENOMSI,
            laid,
            tex: None,
            drawn: None,
            origin,
            y: None,
            seen: panels.frame,
            cropped: false,
            full_h: h,
            room: f32::INFINITY,
        };
        panels.cards.insert(Key::Panel(owner, id.to_string()), card);
    }

    fn shown(
        panels: &mut PluginPanels,
        ui: &mut UiState,
        owner: u64,
        id: &str,
        src: &str,
        origin: Vec2,
    ) {
        sized(panels, ui, owner, id, src, origin, (200.0, 100.0), 1.0);
    }

    #[test]
    fn a_card_is_drawn_anew_on_the_next_map() {
        let (mut panels, mut ui) = (PluginPanels::default(), UiState::default());
        panels.enter_scene(1);
        shown(&mut panels, &mut ui, 1, "card", "{}", Vec2::ZERO);
        for card in panels.cards.values_mut() {
            card.tex = Some((1312, 200, 100));
        }
        let drawn = |p: &PluginPanels| p.cards.values().filter(|c| c.tex.is_some()).count();
        panels.enter_scene(1);
        assert_eq!(drawn(&panels), 1);
        panels.enter_scene(2);
        assert_eq!(drawn(&panels), 0);
    }

    #[test]
    fn a_grabbing_panel_takes_a_click_without_the_mouse() {
        let (mut panels, mut ui) = (
            PluginPanels {
                scale: 1.0,
                ..Default::default()
            },
            UiState::default(),
        );
        shown(
            &mut panels,
            &mut ui,
            1,
            "card",
            "{ grab = true }",
            Vec2::new(100.0, 100.0),
        );
        shown(
            &mut panels,
            &mut ui,
            1,
            "plain",
            "{}",
            Vec2::new(400.0, 100.0),
        );
        assert!(panels.grabs_at(&ui, 150.0, 150.0));
        // beside it, and on a panel that does not grab: the cab's
        assert!(!panels.grabs_at(&ui, 50.0, 150.0));
        assert!(!panels.grabs_at(&ui, 450.0, 150.0));
        // a plain panel over it hides it where they overlap
        shown(
            &mut panels,
            &mut ui,
            2,
            "over",
            "{}",
            Vec2::new(250.0, 100.0),
        );
        assert!(!panels.grabs_at(&ui, 260.0, 150.0) && panels.grabs_at(&ui, 150.0, 150.0));
        // a card over a quarter of the screen (1920 x 1080 until the game says), or one seen
        // through, takes no click without the mouse (review of #2883)
        sized(
            &mut panels,
            &mut ui,
            3,
            "big",
            "{ grab = true }",
            Vec2::new(600.0, 300.0),
            (1100.0, 600.0),
            1.0,
        );
        assert!(!panels.grabs_at(&ui, 700.0, 400.0));
        sized(
            &mut panels,
            &mut ui,
            3,
            "glass",
            "{ grab = true }",
            Vec2::new(100.0, 700.0),
            (200.0, 100.0),
            0.2,
        );
        assert!(!panels.grabs_at(&ui, 150.0, 750.0));
        // a card not shown in the last frame takes nothing
        panels.frame += 1;
        assert!(!panels.grabs_at(&ui, 150.0, 150.0));
    }

    #[test]
    fn a_finger_reaches_the_parts_of_a_panel_that_does_not_grab() {
        let mut panels = PluginPanels::default();
        let mut ui = UiState::default();
        let mut show = |id, src, x, h| {
            let at = Vec2::new(x, 0.0);
            sized(&mut panels, &mut ui, 1, id, src, at, (300.0, h), 1.0);
        };
        // (higher than a quarter of the screen: `grab` gives it no click)
        show("list", "{ grab = true, draggable = true }", 0.0, 1080.0);
        show("plain", "{}", 400.0, 100.0);
        let part = crate::Hit {
            r: Rect::new(10.0, 10.0, 80.0, 30.0),
            element: Some("close".into()),
            kind: HitKind::Click,
        };
        let plain = panels.cards.get_mut(&Key::Panel(1, "plain".into()));
        plain.unwrap().laid.hits.push(part);
        assert!(
            panels.finger_at(&ui, 100.0, 900.0),
            "dragged by its free parts"
        );
        assert!(panels.finger_at(&ui, 420.0, 20.0), "its button");
        assert!(!panels.finger_at(&ui, 600.0, 80.0), "beside it: the cab's");
        assert!(!panels.finger_at(&ui, 900.0, 20.0));
        let plain = panels.cards.get_mut(&Key::Panel(1, "plain".into()));
        plain.unwrap().cropped = true;
        assert!(
            panels.finger_at(&ui, 600.0, 80.0),
            "one that does not fit is dragged"
        );
    }

    /// A panel that fills the navigator's frame takes a click without the mouse on its
    /// buttons alone, however large the navigator is: on its map and its free parts the press
    /// is the navigator's (to drag it, or open the city map).
    #[test]
    fn a_panel_in_the_navigators_frame_grabs_on_its_parts_alone() {
        let (mut panels, mut ui) = (
            PluginPanels {
                scale: 1.0,
                ..Default::default()
            },
            UiState::default(),
        );
        let src = r#"{ anchor = "navigator", frame = true, grab = true, padding = 0, gap = 0, children = {
            { type = "button", id = "tab", text = "Ride" },
            { type = "map", height = 600 },
        } }"#;
        ui.set(1, "phone", panel_from_source(src).unwrap()).unwrap();
        let fonts = super::super::Fonts::new();
        // (laid out as in the navigator: flat, see-through, 1100 wide - over a quarter of the
        // screen)
        let p = omsi_plugin::ui::Panel {
            width: 1100.0,
            background: Some(omsi_plugin::ui::Rgba([0, 0, 0, 0])),
            ..panel_from_source(src).unwrap()
        };
        let laid = Laid {
            flat: true,
            ..super::super::layout(&p, &fonts, 1.0)
        };
        let card = Card {
            revision: 0,
            scale: 1.0,
            backdrop: 1.0,
            pal: omsi_ui::theme::Palette::OPENOMSI,
            laid,
            tex: None,
            drawn: None,
            origin: Vec2::new(0.0, 0.0),
            y: None,
            seen: panels.frame,
            cropped: false,
            full_h: 0.0,
            room: f32::INFINITY,
        };
        panels.cards.insert(Key::Panel(1, "phone".into()), card);
        assert!(panels.grabs_at(&ui, 20.0, 10.0), "its tab");
        assert!(
            !panels.grabs_at(&ui, 300.0, 300.0),
            "its map: the navigator's"
        );
    }
}
