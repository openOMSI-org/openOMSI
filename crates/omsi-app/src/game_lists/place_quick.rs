//! The short ways through "Place a vehicle": the launcher's starred buses on top, a vehicle put
//! down without going through the steps left, and Back to the step before.

use super::{App, ListKind, place_list, place_plate};
use omsi_launcher_model::bus_list::file_key;

impl ListKind {
    /// The list's name for the shell: its scroll position, and whether its lines can be placed.
    pub(crate) fn key(&self) -> String {
        let name = format!("{self:?}");
        name.chars().filter(|c| c.is_alphanumeric()).collect()
    }
}

/// The buses starred in the launcher, as `file_key`s.
pub(super) fn stars() -> Vec<String> {
    let file = omsi_launcher_lib::data_dir().join("favourite-buses.txt");
    starred(&std::fs::read_to_string(file).unwrap_or_default())
}

fn starred(file: &str) -> Vec<String> {
    file.lines()
        .map(file_key)
        .filter(|l| !l.is_empty())
        .collect()
}

/// The bus, the livery and the depot file a line stands for, the steps left at their defaults.
fn picked<'a>(kind: &'a ListKind, action: &'a str) -> Option<(&'a str, &'a str, &'a str)> {
    match kind {
        ListKind::PlaceMaker => Some((action.strip_prefix("bus ")?, "", "")),
        ListKind::PlaceLivery(bus) => Some((bus, action.strip_prefix("livery ")?, "")),
        ListKind::PlaceHof(bus, paint) => Some((bus, paint, action.strip_prefix("placehof ")?)),
        _ => None,
    }
}

/// Put down what line `k` of the open list stands for.
pub(crate) fn place_now(app: &mut App, k: usize) {
    let Some(kind) = app.menus.list_kind.clone() else {
        return;
    };
    let Some(action) = app
        .menus
        .admin_list
        .as_ref()
        .and_then(|l| l.get(k))
        .map(|r| r.1.clone())
    else {
        return;
    };
    if let Some((bus, paint, hof)) = picked(&kind, &action) {
        place_list::remember(app, &kind, k, &action);
        place_plate::place(app, bus, paint, hof, "");
    }
}

/// The step before `kind`.
pub(super) fn back(kind: &ListKind) -> ListKind {
    match kind {
        ListKind::PlacePlate(bus, paint, _) => ListKind::PlaceHof(bus.clone(), paint.clone()),
        ListKind::PlaceHof(bus, _) => ListKind::PlaceLivery(bus.clone()),
        _ => ListKind::PlaceMaker,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starred_buses_match_whatever_the_case_and_the_slashes() {
        assert_eq!(
            starred("vehicles\\man_sd200\\b.bus\n\n"),
            [file_key("Vehicles/MAN_SD200/B.bus")]
        );
        assert!(starred("").is_empty());
    }

    #[test]
    fn each_step_places_what_was_chosen_so_far() {
        let livery = ListKind::PlaceLivery("b".into());
        let hof = ListKind::PlaceHof("b".into(), "red".into());
        assert_eq!(picked(&ListKind::PlaceMaker, "bus b"), Some(("b", "", "")));
        assert_eq!(picked(&livery, "livery red"), Some(("b", "red", "")));
        assert_eq!(picked(&hof, "placehof x.hof"), Some(("b", "red", "x.hof")));
        for action in [
            "maker man",
            "model man|vehicles/x",
            "depot 1",
            "search",
            "back",
        ] {
            assert_eq!(picked(&ListKind::PlaceMaker, action), None);
        }
        assert_eq!(picked(&ListKind::Liveries, "livery 1"), None);
    }

    /// A vehicle put down at once closes its list with the menu: left open, it stood over
    /// the game as a second "Place a vehicle", in the headset menu's look.
    #[test]
    fn a_vehicle_put_down_at_once_leaves_no_list_behind() {
        let args = <crate::cli::Args as clap::Parser>::parse_from(["openomsi"]);
        let mut app = crate::assemble_app(args, Default::default());
        app.menus.vehicle_list = vec![("B".into(), "Vehicles/none/b.bus".into())];
        app.open_game_menu();
        app.open_list(ListKind::PlaceMaker);
        let rows = app.menus.admin_list.get_or_insert_with(Vec::new);
        rows.push(("B".into(), "bus Vehicles/none/b.bus".into()));
        let k = rows.len() - 1;
        place_now(&mut app, k);
        assert!(app.menus.game_menu.is_none());
        assert!(app.menus.chooser.is_none(), "the list is still shown");
        assert!(app.menus.list_kind.is_none() && app.menus.admin_list.is_none());
    }

    #[test]
    fn a_line_typed_in_closes_its_list_with_the_menu() {
        let args = <crate::cli::Args as clap::Parser>::parse_from(["openomsi"]);
        let mut app = crate::assemble_app(args, Default::default());
        app.open_game_menu();
        app.open_list(ListKind::RouteNumbers);
        app.menus.menu_edit = Some("12".into());
        app.chooser_key(winit::keyboard::KeyCode::Enter);
        assert!(app.menus.game_menu.is_none());
        assert!(app.menus.chooser.is_none() && app.menus.list_kind.is_none());
    }
}
