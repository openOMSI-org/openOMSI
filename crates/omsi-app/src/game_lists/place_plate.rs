//! The last step of "Place a vehicle": its number plate, as OMSI 2 asks for it before the bus
//! is put down (#3003). The automatic plate, one typed, or one of the map's plates.

use super::{App, ListKind, ORIGINAL_PAINT, bus_def, fresh_seed, liveries, pick_random};

/// The plate step's lines: the automatic plate, the typed one, then the map's plates
/// (`registrations.txt`; a blank one is left out, as none typed is the automatic one).
pub(super) fn rows(app: &App) -> Vec<(String, String)> {
    let tr = |t: &str| omsi_ui::tr(t).into_owned();
    let mut out = vec![(tr("Automatic plate"), "placeplate ".to_string())];
    out.push(match app.menus.menu_edit.as_ref() {
        Some(t) => (
            format!(
                "{}: {t}_  ({})",
                tr("Number plate"),
                tr("Enter sets it, Esc cancels")
            ),
            "plate_type".into(),
        ),
        None => (
            format!("{}...", tr("Type a number plate")),
            "plate_type".into(),
        ),
    });
    if let Some(w) = app.world.as_deref() {
        let mut regs: Vec<&String> = w
            .registrations()
            .iter()
            .filter(|r| !r.trim().is_empty())
            .collect();
        regs.dedup();
        for r in regs {
            out.push((r.clone(), format!("placeplate {r}")));
        }
    }
    out
}

/// A line of the plate step picked: the typing started (the first press of "Type a number
/// plate"; Enter then places the bus, see `menu_lists`), or the vehicle placed with the plate.
pub(super) fn run(
    app: &mut App,
    (bus, paint, hof): (&str, &str, &str),
    verb: &str,
    arg: &str,
) -> Option<ListKind> {
    if verb == "plate_type" {
        match app.menus.menu_edit.take() {
            Some(typed) => place(app, bus, paint, hof, &typed),
            None => {
                app.menus.menu_edit = Some(String::new());
                crate::platform::text_input(app.window.as_deref(), true);
                return Some(ListKind::PlacePlate(bus.into(), paint.into(), hof.into()));
            }
        }
    } else {
        place(app, bus, paint, hof, arg);
    }
    None
}

/// Place `bus` with the livery and the depot file of the steps before (an empty livery:
/// "Random livery", drawn now) and `plate` (empty: the automatic one, as before #3003).
pub(crate) fn place(app: &mut App, bus: &str, paint: &str, hof: &str, plate: &str) {
    let mut paint = paint.to_string();
    // "Random livery": one of the bus's liveries, drawn now (#2410: no livery asked for gave
    // the model's own textures every time)
    if paint == ORIGINAL_PAINT {
        paint.clear();
    } else if paint.trim().is_empty() {
        let names = bus_def(app, bus).map(|d| liveries(&d)).unwrap_or_default();
        paint = pick_random(&names, fresh_seed())
            .cloned()
            .unwrap_or_default();
    }
    // (and its list: left open, it stood over the game as the headset's card)
    app.close_list();
    app.close_game_menu();
    let idle = app.menus.pending_placement.is_none();
    let hof = hof.trim();
    app.place_vehicle(
        bus,
        Some(paint).filter(|p| !p.is_empty()),
        Some(hof.to_string()).filter(|h| !h.is_empty()),
    );
    // (the vehicle is read on a worker thread: the plate goes with what it is read with)
    if let Some(pending) = app.menus.pending_placement.as_mut().filter(|_| idle) {
        pending.args.plate = plate_of(plate);
    }
}

/// The plate a bus is placed with: what was typed or picked, trimmed; None (the automatic
/// one: the map's, or the bus's own rules) when nothing was.
pub(super) fn plate_of(typed: &str) -> Option<String> {
    Some(typed.trim().to_string()).filter(|p| !p.is_empty())
}

#[cfg(test)]
mod tests {
    #[test]
    fn nothing_typed_is_the_automatic_plate() {
        assert_eq!(super::plate_of(""), None);
        assert_eq!(super::plate_of("   "), None);
        assert_eq!(super::plate_of(" B-OP 1234 ").as_deref(), Some("B-OP 1234"));
    }
}
