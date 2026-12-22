//! The short ways through "Place a vehicle": the launcher's starred buses on top, a vehicle put
//! down without going through the steps left, and Back to the step before.

use super::{App, ListKind, place_plate, place_vehicles};

impl ListKind {
    /// The list's name for the shell: its scroll position, and whether its lines can be placed.
    pub(crate) fn key(&self) -> String {
        let name = format!("{self:?}");
        name.chars().filter(|c| c.is_alphanumeric()).collect()
    }
}

/// The starred buses among `vehicles` (manufacturer's key, its name, type, bus file).
pub(super) fn favourites(vehicles: &[(String, String, String, String)]) -> Vec<(String, String)> {
    let file = omsi_launcher_lib::data_dir().join("favourite-buses.txt");
    starred(vehicles, &std::fs::read_to_string(file).unwrap_or_default())
}

fn starred(vehicles: &[(String, String, String, String)], file: &str) -> Vec<(String, String)> {
    let key = |path: &str| path.trim().replace('\\', "/").to_lowercase();
    let stars: Vec<String> = file.lines().map(key).filter(|l| !l.is_empty()).collect();
    vehicles
        .iter()
        .filter(|v| stars.contains(&key(&v.3)))
        .map(|v| (format!("★ {}  |  {}", v.1, v.2), format!("bus {}", v.3)))
        .collect()
}

/// The bus, the livery and the depot file a line stands for, the steps left at their defaults.
fn picked<'a>(kind: &'a ListKind, action: &'a str) -> Option<(&'a str, &'a str, &'a str)> {
    match kind {
        ListKind::PlaceMaker | ListKind::PlaceType(_) => {
            Some((action.strip_prefix("bus ")?, "", ""))
        }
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
        place_plate::place(app, bus, paint, hof, "");
    }
}

/// The step before `kind`.
pub(super) fn back(app: &App, kind: &ListKind) -> ListKind {
    match kind {
        ListKind::PlacePlate(bus, paint, _) => ListKind::PlaceHof(bus.clone(), paint.clone()),
        ListKind::PlaceHof(bus, _) => ListKind::PlaceLivery(bus.clone()),
        ListKind::PlaceLivery(bus) => {
            let all = place_vehicles(app, "");
            let maker = all.iter().find(|v| v.3 == *bus).map(|v| &v.0);
            match maker.filter(|m| all.iter().filter(|v| v.0 == **m).count() > 1) {
                Some(m) => ListKind::PlaceType(m.clone()),
                None => ListKind::PlaceMaker,
            }
        }
        _ => ListKind::PlaceMaker,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starred_buses_match_whatever_the_case_and_the_slashes() {
        let v = |file: &str| ("man".into(), "MAN".into(), "SD200".into(), file.into());
        let all = [v("Vehicles/MAN_SD200/A.bus"), v("Vehicles/MAN_SD200/B.bus")];
        let rows = starred(&all, "vehicles\\man_sd200\\b.bus\n\n");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].1, "bus Vehicles/MAN_SD200/B.bus");
        assert!(starred(&all, "").is_empty());
    }

    #[test]
    fn each_step_places_what_was_chosen_so_far() {
        let livery = ListKind::PlaceLivery("b".into());
        let hof = ListKind::PlaceHof("b".into(), "red".into());
        assert_eq!(picked(&ListKind::PlaceMaker, "bus b"), Some(("b", "", "")));
        assert_eq!(picked(&livery, "livery red"), Some(("b", "red", "")));
        assert_eq!(picked(&hof, "placehof x.hof"), Some(("b", "red", "x.hof")));
        for action in ["maker man", "depot 1", "search", "back"] {
            assert_eq!(picked(&ListKind::PlaceMaker, action), None);
        }
        assert_eq!(picked(&ListKind::Liveries, "livery 1"), None);
    }
}
