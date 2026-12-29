use super::*;
use winit::keyboard::KeyCode;

fn app() -> App {
    use clap::Parser;
    let mut app = crate::assemble_app(crate::Args::parse_from(["openomsi"]), Default::default());
    for (maker, ty, file) in [
        ("Arvelo", "City 12", "Vehicles/AR_City/12.bus"),
        ("Arvelo", "City 9", "Vehicles/AR_City/9.bus"),
        ("Arvelo", "Coach", "Vehicles/AR_Coach/c.bus"),
        ("Brenholt", "SL 200", "Vehicles/BR/sl.bus"),
        ("", "Workshop bus", "Vehicles/W/w.bus"),
        ("", "Yard bus", "Vehicles/Y/y.bus"),
    ] {
        let name = format!("{maker} {ty}").trim().to_string();
        app.menus.vehicle_list.push((name, file.into()));
        let meta = (maker.to_string(), ty.to_string());
        app.menus.vehicle_meta.insert(file.into(), meta);
    }
    app.menus.game_menu = Some(0);
    app
}

/// The makes' part of the list as (depth, name, detail), without what is above and Back.
fn tree_of(app: &App) -> Vec<(usize, String, String)> {
    let rows = app.menus.admin_list.as_ref().unwrap();
    let from = rows.iter().rposition(|r| r.1 == HEADING || r.1 == "search");
    rows[from.unwrap() + 1..rows.len() - 1]
        .iter()
        .map(|r| {
            let (depth, name, detail) = parts(&r.0);
            (depth, name.to_string(), detail.to_string())
        })
        .collect()
}

fn names(app: &App) -> Vec<String> {
    tree_of(app).into_iter().map(|r| r.1).collect()
}

fn select(app: &mut App, action: &str) -> usize {
    let rows = app.menus.admin_list.as_ref().unwrap();
    let k = rows.iter().rposition(|r| r.1 == action).unwrap();
    app.menus.chooser = Some(k);
    k
}

fn chosen(app: &App) -> &str {
    &app.menus.admin_list.as_ref().unwrap()[app.menus.chooser.unwrap()].1
}

#[test]
fn makes_are_closed_lines_with_their_number_of_buses() {
    let mut app = app();
    app.open_list(ListKind::PlaceMaker);
    let row = |name: &str, detail: &str| (0, name.to_string(), detail.to_string());
    assert_eq!(
        tree_of(&app),
        [
            row("Other", "2 buses"),
            row("Arvelo", "3 buses"),
            // (one bus: the make's line is that bus)
            row("Brenholt", "SL 200"),
        ]
    );
    let k = select(&mut app, "bus Vehicles/BR/sl.bus");
    app.chooser_pick(k);
    let livery = ListKind::PlaceLivery("Vehicles/BR/sl.bus".into());
    assert_eq!(app.menus.list_kind, Some(livery));
}

#[test]
fn the_keyboard_opens_and_closes_in_place() {
    let mut app = app();
    app.open_list(ListKind::PlaceMaker);
    let k = select(&mut app, "maker Arvelo");
    app.chooser_key(KeyCode::Enter);
    assert_eq!(
        names(&app),
        ["Other", "Arvelo", "Coach", "City", "Brenholt"]
    );
    assert_eq!(app.menus.chooser, Some(k));
    app.chooser_key(KeyCode::ArrowRight);
    assert_eq!(chosen(&app), "bus Vehicles/AR_Coach/c.bus");
    app.chooser_key(KeyCode::ArrowDown);
    assert!(chosen(&app).starts_with("model arvelo|"));
    app.chooser_key(KeyCode::ArrowRight);
    assert_eq!(names(&app)[2..6], ["Coach", "City", "9", "12"]);
    app.chooser_key(KeyCode::ArrowRight);
    assert_eq!(chosen(&app), "bus Vehicles/AR_City/9.bus");
    app.chooser_key(KeyCode::ArrowRight);
    assert_eq!(chosen(&app), "bus Vehicles/AR_City/9.bus");
    app.chooser_key(KeyCode::ArrowLeft);
    app.chooser_key(KeyCode::ArrowLeft);
    assert_eq!(names(&app)[2..], ["Coach", "City", "Brenholt"]);
    app.chooser_key(KeyCode::ArrowLeft);
    assert_eq!(chosen(&app), "maker Arvelo");
    app.chooser_key(KeyCode::ArrowLeft);
    assert_eq!(names(&app), ["Other", "Arvelo", "Brenholt"]);
    app.chooser_key(KeyCode::Escape);
    assert!(app.menus.list_kind.is_none() && app.menus.chooser.is_none());
}

#[test]
fn coming_back_from_the_livery_finds_the_list_as_it_was() {
    let mut app = app();
    app.open_list(ListKind::PlaceMaker);
    let make = select(&mut app, "maker Arvelo");
    app.chooser_pick(make);
    let k = select(&mut app, "bus Vehicles/AR_Coach/c.bus");
    let before = app.menus.admin_list.clone();
    app.chooser_pick(k);
    let back = app.menus.admin_list.as_ref().unwrap().len() - 1;
    app.chooser_pick(back);
    assert_eq!(app.menus.list_kind, Some(ListKind::PlaceMaker));
    assert_eq!(app.menus.admin_list, before);
    assert_eq!(app.menus.chooser, Some(k));
}

#[test]
fn a_search_shows_what_it_finds_open_under_its_make() {
    let mut app = app();
    app.menus.menu_search = "arvelo city".into();
    app.open_list(ListKind::PlaceMaker);
    assert_eq!(names(&app), ["Arvelo", "City", "9", "12"]);
    // (opening and closing waits for the search to end)
    let k = select(&mut app, "maker Arvelo");
    app.chooser_pick(k);
    app.chooser_key(KeyCode::ArrowLeft);
    assert_eq!(names(&app).len(), 4);
    // a bus found is shown among its make's once the search is gone
    let k = select(&mut app, "bus Vehicles/AR_City/12.bus");
    app.chooser_pick(k);
    app.open_list(ListKind::PlaceMaker);
    assert!(app.menus.menu_search.is_empty());
    assert_eq!(chosen(&app), "bus Vehicles/AR_City/12.bus");
    app.menus.menu_search = "nothing like it".into();
    app.open_list(ListKind::PlaceMaker);
    assert!(names(&app).is_empty());
    app.chooser_key(KeyCode::Escape);
    assert!(app.menus.menu_search.is_empty());
}

#[test]
fn a_make_without_a_name_opens_too() {
    let mut app = app();
    app.open_list(ListKind::PlaceMaker);
    let k = select(&mut app, "maker ");
    app.chooser_pick(k);
    assert_eq!(names(&app)[..3], ["Other", "Workshop bus", "Yard bus"]);
    let first = first_bus(&app, "maker ");
    assert_eq!(first.as_deref(), Some("Vehicles/W/w.bus"));
}

#[test]
fn starred_and_depot_buses_stand_under_headings_of_their_own() {
    let app = app();
    let all = buses(&app, "");
    let starred = starred_rows(&all, &["vehicles/ar_coach/c.bus".into()]);
    let mut out = Rows::new();
    section(&mut out, "My depot", Vec::new());
    section(&mut out, "Starred", starred);
    assert_eq!(out.len(), 2);
    assert_eq!(out[0], ("Starred".into(), HEADING.into()));
    assert_eq!(parts(&out[1].0), (1, "Arvelo Coach", ""));
    assert_eq!(out[1].1, "bus Vehicles/AR_Coach/c.bus");
}

#[test]
fn a_line_is_taken_apart() {
    let (label, _) = line(2, "305", "3 versions", String::new());
    assert_eq!(parts(&label), (2, "305", "3 versions"));
    assert_eq!(parts("Back"), (0, "Back", ""));
}

#[test]
#[ignore = "Measures the list of a thousand buses"]
fn a_thousand_buses_are_listed_quickly() {
    let mut app = app();
    for i in 0..1000 {
        let (maker, ty) = (format!("Make {}", i % 40), format!("Type {i}"));
        let file = format!("Vehicles/Pack_{}/{i}.bus", i % 300);
        app.menus
            .vehicle_list
            .push((format!("{maker} {ty}"), file.clone()));
        app.menus.vehicle_meta.insert(file, (maker, ty));
    }
    let t = std::time::Instant::now();
    for _ in 0..20 {
        app.open_list(ListKind::PlaceMaker);
    }
    println!("{:?} a list", t.elapsed() / 20);
}
