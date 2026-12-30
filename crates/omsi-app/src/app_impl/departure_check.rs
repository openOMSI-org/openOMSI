//! The check of the bus before a duty (the `departure_check` setting): begun with the duty,
//! its list in the pause menu. What is ticked when is `omsi_sim::departure_check`'s.

use super::*;
use omsi_sim::departure_check::{self, Check, Now};
use omsi_ui::i18n::tr_fill;
use omsi_ui::tr;

#[derive(Default)]
pub(crate) struct DepartureCheck {
    /// The duty (line, tour) the check was made for.
    duty: Option<(String, String)>,
    pub(crate) now: Option<Check>,
}

/// The list: what is done and what is not, then what can be done about it.
pub(crate) fn rows(app: &App) -> Vec<(String, String)> {
    let state = &app.menus.game_panels.departure_check;
    let (Some(check), Some(p)) = (state.now.as_ref(), app.player.as_ref()) else {
        return Vec::new();
    };
    let mut out: Vec<(String, String)> = (check.items().iter())
        .map(|(item, done)| {
            let mark = if *done { "[x]" } else { "[ ]" };
            (format!("{mark} {}", tr(item.name())), "show".into())
        })
        .collect();
    if departure_check::dirty(&p.vehicle) {
        out.push((tr("Wash the bus").into_owned(), "wash".into()));
    }
    if p.vehicle.has_damage() {
        out.push((tr("Repair the bus").into_owned(), "repair".into()));
    }
    out.push((tr("Skip the check").into_owned(), "skip".into()));
    out
}

/// A line of the list chosen; whether the list stays open.
pub(crate) fn run(app: &mut App, verb: &str) -> bool {
    let done = match (verb, app.player.as_mut()) {
        ("skip", _) => {
            app.menus.game_panels.departure_check.now = None;
            app.close_game_menu();
            return false;
        }
        ("wash", Some(p)) => {
            p.vehicle.wash();
            "wash"
        }
        ("repair", Some(p)) => {
            p.vehicle.repair();
            "repair"
        }
        _ => return true,
    };
    app.service_event(done, "player", None);
    true
}

impl App {
    /// One frame of it: a new duty begins a check, and what was looked at is ticked.
    pub(crate) fn step_departure_check(&mut self, dt: f32) {
        let state = &mut self.menus.game_panels.departure_check;
        if !self.settings.departure_check {
            state.now = None;
            return;
        }
        let (Some(p), Some(cam)) = (self.player.as_ref(), self.camera.as_ref()) else {
            return;
        };
        let duty = self.session.duty.as_ref();
        let duty = duty.map(|d| (d.line.clone(), d.tour.clone()));
        if state.duty != duty {
            // (a duty taken over on the road is under way: nothing to check there)
            let standing = p.vehicle.physics.speed.abs() < 0.5;
            state.now = (duty.is_some() && standing).then(|| Check::new(&p.vehicle));
            state.duty = duty;
            if let Some(check) = &state.now {
                let n = check.left();
                let said = tr_fill(
                    "Check the bus before you leave: {n} things to look at (see the pause menu)",
                    &[("{n}", &n)],
                );
                self.service_msg = Some((said, 8.0));
            }
            return;
        }
        let Some(check) = state.now.as_mut() else {
            return;
        };
        let now = Now {
            bus: &p.vehicle,
            eye: cam.position,
            towards: cam.forward(),
            in_cab: self.cam.in_cab,
            indicator: omsi_lan::game::indicator(&p.vehicle),
            dt,
        };
        let Some(ticked) = check.step(&now) else {
            state.now = None;
            return;
        };
        if ticked.is_empty() {
            return;
        }
        let said = if check.left() > 0 {
            let names: Vec<_> = ticked.iter().map(|i| tr(i.name())).collect();
            format!("{}: {}", names.join(", "), tr("done"))
        } else if departure_check::dirty(&p.vehicle) || p.vehicle.has_damage() {
            tr("Checked. Wash or repair the bus in the pause menu, or leave as it is").into_owned()
        } else {
            state.now = None;
            tr("The bus is checked. Have a good trip!").into_owned()
        };
        self.service_msg = Some((said, 4.0));
    }
}
