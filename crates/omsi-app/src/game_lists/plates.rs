//! The number plates chooser: the map's `registrations.txt`, its blank plates included (#1751).

use crate::App;

/// The map's registrations as chooser lines, with a blank one labelled so it can be picked.
pub(super) fn rows(app: &App) -> Vec<(String, String)> {
    let tr = |t: &str| omsi_ui::tr(t).into_owned();
    let mut out = Vec::new();
    if let Some(w) = app.world.as_deref() {
        let mut seen_blank = false;
        for reg in w.registrations() {
            if reg.is_empty() {
                if seen_blank {
                    continue;
                }
                seen_blank = true;
            }
            out.push((
                if reg.is_empty() {
                    tr("Blank plate")
                } else {
                    reg.clone()
                },
                format!("plate\u{1}{reg}"),
            ));
        }
    }
    if out.is_empty() {
        out.push((tr("This map has no number plates"), "back".into()));
    }
    out
}

/// A fleet number picked from the bus's list: one listed without a plate sets the number only
/// and keeps the plate the bus has (#1751).
pub(super) fn run_number(app: &mut App, arg: &str) {
    let Some((n, reg)) = arg.split_once('\u{1}') else {
        return;
    };
    let Some(p) = app.player.as_mut() else {
        return;
    };
    if reg.is_empty() {
        if !n.is_empty() {
            if let Some(i) = p.vehicle.ty.program.str_var("number") {
                p.vehicle.state.str_vars[i as usize] = n.to_string();
            }
        }
    } else {
        super::set_identity_to_player_vehicle(p, n, Some(reg));
    }
    app.service_msg = Some((
        omsi_ui::i18n::tr_fill("Fleet number {n}", &[("{n}", &n)]),
        3.0,
    ));
}

/// A plate picked in the plates chooser, a blank one included; the fleet number stays.
pub(super) fn run_plate(app: &mut App, action: &str) {
    if let (Some(reg), Some(p)) = (action.strip_prefix("plate\u{1}"), app.player.as_mut()) {
        super::set_identity_to_player_vehicle(p, "", Some(reg));
    }
}
