use super::*;
use omsi_plugin::ui::Anchor;
use omsi_ui::tr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

const LOOK_EVERY: f32 = 60.0;
const SETTLED: f32 = 3.0;
const READ: f32 = 8.0;
const LONGEST: f32 = 30.0;
const TOP: f32 = 24.0;

/// Tells whoever has a streaming program open that there is an overlay for them, once.
#[derive(Default)]
pub(crate) struct OverlayOffer {
    found: Arc<AtomicBool>,
    look_in: f32,
    still: f32,
    seen: f32,
    pub(crate) shown: bool,
}

impl OverlayOffer {
    fn look(&mut self, dt: f32) {
        self.look_in -= dt;
        if self.look_in > 0.0 {
            return;
        }
        self.look_in = LOOK_EVERY;
        let found = self.found.clone();
        std::thread::spawn(move || {
            if omsi_platform::streaming::program_running() {
                found.store(true, Ordering::Relaxed);
            }
        });
    }

    /// True once it has been on the screen long enough to be read.
    fn step(&mut self, dt: f32, free: bool) -> bool {
        self.still = if free { self.still + dt } else { 0.0 };
        self.shown = self.still >= SETTLED;
        if self.shown {
            self.seen += dt;
        }
        self.seen >= LONGEST || (!self.shown && self.seen >= READ)
    }
}

pub(super) fn frame(app: &mut crate::App, dt: f32) {
    if cfg!(any(target_os = "android", target_os = "ios"))
        || app.settings.stream_overlay_offered
        || scripted()
    {
        return;
    }
    if app.settings.stream_overlay {
        return done(app);
    }
    let free = app.settings.notes && room_for_it(app) && !app.menus.game_panels.online_rules.shown;
    let offer = &mut app.menus.game_panels.overlay_offer;
    if !offer.found.load(Ordering::Relaxed) {
        offer.look(dt);
    } else if offer.step(dt, free) {
        done(app);
    }
}

pub(super) fn scripted() -> bool {
    use omsi_cfg::flags::{OMSI_BACKGROUND, OMSI_HIDDEN_WINDOW, OMSI_INPUT};
    OMSI_INPUT.is_set() || OMSI_HIDDEN_WINDOW.is_set() || OMSI_BACKGROUND.is_set()
}

pub(super) fn standing(app: &crate::App) -> bool {
    app.player
        .as_ref()
        .is_some_and(|p| p.vehicle.physics.velocity_kmh().abs() < 1.0)
}

/// The card takes the mouse unasked: never from a driver who steers with it, nor from the
/// cab in a headset.
pub(super) fn room_for_it(app: &crate::App) -> bool {
    standing(app)
        && app.mouse_steers_in_view()
        && !app.input.mouse_drive
        && !app.vr_active()
        && !app.menu_or_map_open()
        && !app.menus.game_panels.any_asked_for()
        && !app.menus.clean_screen
        && !app.menus.hud_arrange
        && !app.has_process_permission_prompt()
        && !app.integrations.plugin_focus()
        && app.cam.replay.showing.is_none()
        && !app.gfx.mirror_hud.editing()
        && app.menus.placing.is_none()
        && app.menus.tutorial.is_none()
        && app.menus.editor.is_none()
        && app.photo.is_none()
        && !crate::lan::chat_open(&app.net.remotes)
}

fn done(app: &mut crate::App) {
    app.menus.game_panels.overlay_offer.shown = false;
    app.settings.stream_overlay_offered = true;
    crate::game_lists::remember_setting("stream_overlay_offered", "1");
}

/// How far down the card starts: under the information bar where that is at the top.
pub(super) fn top(app: &crate::App) -> f32 {
    let bar = app.ui.as_ref().and_then(|ui| ui.hud_panels()[0]);
    match (bar, app.menus.game_panels.laid_out) {
        (Some(bar), Some((hud, scale))) => under(bar, hud[1], scale),
        _ => TOP,
    }
}

fn under(bar: [f32; 4], screen_top: f32, scale: f32) -> f32 {
    let [from, to] = [bar[1], bar[3]].map(|y| (y - screen_top) / scale);
    if from < 200.0 { TOP.max(to + 8.0) } else { TOP }
}

pub(super) fn panel(top: f32, pal: Palette) -> Panel {
    let place = ["Options", "Interface", "Stream overlay"].map(|t| tr(t).into_owned());
    card(
        Anchor::Top,
        0.0,
        top,
        460.0,
        240,
        pal,
        vec![
            title(&tr("Are you streaming? An overlay is ready for you")),
            text(&tr(overlay_panel::DESCRIPTION), 13.0, Weight::Regular),
            note(&place.join(" → "), pal),
            grow_row(vec![
                button("set_up", &tr("Set up my overlay"), Some("tune")),
                button("no", &tr("No thanks"), Some("close")),
            ]),
        ],
    )
}

pub(super) fn click(app: &mut crate::App, id: &str) {
    if id == "set_up" {
        overlay_panel::open(app);
        overlay_panel::click(app, "on");
        app.frame_stream_overlay(0.0);
        overlay_panel::click(app, "set_up");
    }
    if matches!(id, "set_up" | "no") {
        done(app);
    }
}

/// Escape: as "No thanks".
pub(super) fn close(app: &mut crate::App) -> bool {
    let shown = app.menus.game_panels.overlay_offer.shown;
    if shown {
        done(app);
    }
    shown
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_waits_for_the_bus_to_stand_and_goes_once_read() {
        let mut o = OverlayOffer::default();
        assert!(!o.step(2.0, true) && !o.shown);
        assert!(!o.step(2.0, false) && !o.shown, "driving off starts over");
        assert!(!o.step(3.0, true) && o.shown);
        assert!(!o.step(0.1, false) && !o.shown, "too short to be read");
        assert!(!o.step(3.0, true) && !o.step(3.0, true) && o.shown);
        assert!(o.step(0.1, false), "read, and the bus drives off");
    }

    #[test]
    fn it_goes_by_itself() {
        let mut o = OverlayOffer::default();
        assert!((0..29).all(|_| !o.step(1.0, true)));
        assert!((0..4).any(|_| o.step(1.0, true)));
    }

    #[test]
    fn it_is_made_once_and_not_to_who_steers_with_the_mouse() {
        let shown = |change: fn(&mut crate::App)| {
            use clap::Parser;
            let args = crate::Args::parse_from(["openomsi"]);
            let mut app = crate::assemble_app(args, Default::default());
            let bus = crate::schedule::tests::script_test_vehicle("", "", "");
            app.player = Some(crate::spawn::test_player(bus, vec![]));
            app.view = "driver".into();
            app.menus.game_panels.overlay_offer.found = Arc::new(AtomicBool::new(true));
            change(&mut app);
            frame(&mut app, 5.0);
            app.menus.game_panels.any()
        };
        assert!(shown(|_| {}));
        assert!(!shown(|app| app.settings.stream_overlay_offered = true));
        assert!(!shown(|app| app.settings.notes = false));
        assert!(!shown(|app| app.input.mouse_drive = true));
        assert!(!shown(|app| app.menus.game_menu = Some(0)));
    }

    #[test]
    fn it_leaves_the_information_bar_readable() {
        assert_eq!(under([500.0, 16.0, 1500.0, 140.0], 0.0, 2.0), 78.0);
        assert_eq!(under([500.0, 1900.0, 1500.0, 2000.0], 0.0, 2.0), TOP);
    }

    #[test]
    fn the_photo_mode_gets_the_mouse_back() {
        let mut panels = GamePanels::default();
        panels.overlay_offer.shown = true;
        let _ = panels
            .ui
            .set(GAME, "overlay_offer", panel(TOP, Palette::OPENOMSI));
        panels.ui.set_focus(GAME, true);
        panels.put_offer_away();
        assert!(!panels.any() && !panels.focused());
    }
}
