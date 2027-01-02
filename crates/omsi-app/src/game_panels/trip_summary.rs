//! The trip's report in the game (`omsi_trip_ui` draws it): when it shows, what it takes
//! of the mouse and the fingers, and what its buttons do.

use crate::App;
use omsi_trip_ui::{Added, Ask, TripReport};
use omsi_ui::tr;

/// The bus driving on (km/h) closes a report that opened by itself.
const DRIVES_ON: f32 = 5.0;

/// The rows of the plugins that run now: a plugin that stops takes its rows out of an open
/// report.
fn added(plugins: Option<&omsi_plugin::Plugins>) -> Vec<Added> {
    let Some(p) = plugins else { return Vec::new() };
    let rows = |t: &omsi_plugin::ui::TripRows| Added {
        title: t.title.clone(),
        rows: t.rows.clone(),
    };
    p.ui.borrow().trip_rows().iter().map(rows).collect()
}

impl App {
    /// Whether the report has the screen: the bus's touch controls are off it then, and the
    /// mouse, the wheel and the fingers are the report's.
    pub(crate) fn trip_report_shown(&self) -> bool {
        self.menus.game_panels.trip.is_some() && self.photo.is_none() && !self.menu_or_map_open()
    }

    /// The report of a trip that has ended opens once the bus stands, and goes when it drives on.
    pub(super) fn trip_report_opens(&mut self, dt: f32) {
        let speed = self
            .player
            .as_ref()
            .map_or(f32::INFINITY, |p| p.vehicle.physics.velocity_kmh());
        let trip = &mut self.menus.game_panels.trip;
        if speed.abs() > DRIVES_ON && trip.as_ref().is_some_and(|t| t.by_itself) {
            *trip = None;
        }
        let Some(j) = self.session.journey.as_mut() else {
            return;
        };
        if self.settings.trip_summary {
            let still = if self.paused { 0.0 } else { dt };
            if let Some(s) = j.take_summary_when_stopped(speed, still) {
                *trip = Some(TripReport::new(s, true));
            }
        } else {
            // Disabled summaries are consumed, so enabling the setting later cannot
            // open a report from an earlier trip. The quick menu still has it.
            j.take_summary();
        }
    }

    /// Draw the report over the window; false when it does not show.
    pub(crate) fn frame_trip_report(&mut self, dt: f32) -> bool {
        if !self.trip_report_shown() {
            return false;
        }
        let Some((w, h)) = self
            .gfx
            .surface
            .as_ref()
            .map(|s| (s.config.width, s.config.height))
        else {
            return false;
        };
        let area = self.shell_area((w, h));
        let scale = self.shell_scale(area[2], area[3]);
        crate::themes::sync(&self.settings.ui_theme_pack, self.settings.is_light_theme());
        let vr_active = self.vr_active();
        let Some(report) = self.menus.game_panels.trip.as_mut() else {
            return false;
        };
        report.added = added(self.integrations.plugins.as_ref());
        let found = self.session.career.lost_found;
        if found > 0 {
            report.added.push(Added {
                title: tr("Lost property").into_owned(),
                rows: vec![(
                    tr("Lost property handed in").into_owned(),
                    found.to_string(),
                )],
            });
        }
        let just_opened = report.just_opened();
        if just_opened {
            // (a click meant for the bus answers nothing here)
            self.shell.ui.discard_input();
            self.shell.ui.dismiss_popups();
            self.shell.ui.input.down = false;
            self.shell.ui.active = None;
            // (the report takes the release of a switch held in the cab)
            if !self.release_placed_bus(false, vr_active) {
                if let Some(player) = self.player.as_mut() {
                    player.release_for_menu(vr_active);
                }
            }
            self.input.dragging = false;
            if let Some(window) = &self.window {
                window.set_cursor_visible(true);
            }
        }
        let Some(report) = self.menus.game_panels.trip.as_mut() else {
            return false;
        };
        self.shell.begin_on(area, w as f32, scale, dt);
        self.shell.opaque = false;
        let k = 1.0 / self.shell.scale;
        let (l, t, r, b) = crate::platform::safe_insets();
        let ask = omsi_trip_ui::draw(&mut self.shell.ui, report, [l * k, t * k, r * k, b * k]);
        self.shell.finish();
        let translated = |s: &str| tr(s).into_owned();
        match ask {
            Some(Ask::Close) => self.menus.game_panels.trip = None,
            Some(Ask::Copy) => {
                let done = to_clipboard(&report.summary.text_in(translated));
                report.said = Some(translated(if done {
                    "Copied to the clipboard"
                } else {
                    "The clipboard cannot be reached"
                }));
            }
            Some(Ask::Save) => {
                report.said = Some(match report.summary.save_in(translated) {
                    Ok(p) => format!("{} {}", tr("Saved:"), p.display()),
                    Err(e) => format!("{} {e}", tr("Not saved:")),
                });
            }
            None => {}
        }
        true
    }
}

/// The text on the system's clipboard; false when there is none to be had.
pub(crate) fn to_clipboard(text: &str) -> bool {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        thread_local! {
            // (kept alive: on X11 the text is gone when the clipboard is dropped)
            static CLIPBOARD: std::cell::RefCell<Option<arboard::Clipboard>> = const { std::cell::RefCell::new(None) };
        }
        CLIPBOARD.with(|c| {
            let mut c = c.borrow_mut();
            if c.is_none() {
                *c = arboard::Clipboard::new().ok();
            }
            c.as_mut()
                .is_some_and(|cb| cb.set_text(text.to_string()).is_ok())
        })
    }
    #[cfg(target_os = "ios")]
    {
        crate::apple::set_clipboard(text)
    }
    #[cfg(target_os = "android")]
    {
        crate::android::set_clipboard(text)
    }
}

#[cfg(test)]
#[path = "trip_summary_tests.rs"]
mod tests;
