use super::*;

fn fixture<'a>(page: &'a DutyPage, stops: &'a Preview) -> PauseView<'a> {
    PauseView {
        paused: true,
        quick_actions: "default",
        rail: &[],
        rail_sel: Some(0),
        disabled: &[],
        kbd: false,
        keys: true,
        summary: Default::default(),
        online: Default::default(),
        graphics_popup: None,
        list: Some(ListView {
            kind: MenuKind::Tours,
            head: Some(("Line and tour".into(), "Line 5".into())),
            badge: None,
            tabs: None,
            items: vec![("tour 5\u{1}1", "Tour 1"), ("tour 5\u{1}2", "Tour 2")],
            sel: 0,
            preview: Some(stops),
            duty: Some(page),
            pane_first: None,
            dropdown: None,
            key: "Tours".into(),
        }),
    }
}

fn stops() -> Preview {
    Preview {
        title: "Tour 1".into(),
        meta: String::new(),
        rows: vec![("Bauernhof".into(), "08:00".into())],
        chosen: Some(0),
        button: Some("Start trip".into()),
        time: Some("08:00".into()),
    }
}

#[test]
fn the_columns_fill_the_page_without_covering_each_other() {
    for (w, h) in [(900.0, 480.0), (1100.0, 700.0), (2200.0, 1300.0)] {
        let body = Rect::new(20.0, 30.0, w, h);
        let (lines, tours, map, stops) = columns(body, true);
        let map = map.expect("room for the map");
        assert!(lines.right() < tours.x && tours.right() < map.x);
        assert!(map.bottom() < stops.y && map.h > 150.0 && stops.h > 200.0);
        assert!((stops.right() - body.right()).abs() < 0.1);
        assert!((stops.bottom() - body.bottom()).abs() < 0.1);
    }
    // (no map known, or a low page: the stops take its place)
    for (h, map) in [(700.0, false), (400.0, true)] {
        let (_, _, map, stops) = columns(Rect::new(0.0, 0.0, 1100.0, h), map);
        assert!(map.is_none());
        assert_eq!(stops.h, h);
    }
}

#[test]
fn another_line_is_chosen_beside_the_tours_and_the_one_shown_stays() {
    let page = DutyPage::of_lines("5", &[("5", "2 tours"), ("13", "4 tours")]);
    let stops = stops();
    let v = fixture(&page, &stops);
    for (row, asked) in [(0, None), (1, Some(Action::DutyLine("13".into())))] {
        let mut sh = Shell::new();
        sh.begin(1440.0, 900.0, 1.0, 0.016);
        super::super::draw(&mut sh, &v);
        let line = sh.ui.drawn[&id_of(&format!("pause-duty-line-{row}"))];
        assert!(sh.ui.drawn.contains_key(&id_of("pause-go")));
        sh.finish();
        sh.begin(1440.0, 900.0, 1.0, 0.016);
        sh.ui.input.mouse = line.center();
        sh.ui.input.pressed = true;
        sh.ui.input.released = true;
        super::super::draw(&mut sh, &v);
        assert_eq!(sh.actions, Vec::from_iter(asked));
    }
}

#[test]
fn a_narrow_page_keeps_the_tours_and_the_stops_alone() {
    let page = DutyPage::of_lines("5", &[("5", "2 tours")]);
    let stops = stops();
    let mut sh = Shell::new();
    sh.begin(900.0, 700.0, 1.0, 0.016);
    super::super::draw(&mut sh, &fixture(&page, &stops));
    assert!(!sh.ui.drawn.contains_key(&id_of("pause-duty-line-0")));
    assert!(sh.ui.drawn.contains_key(&id_of("pause-go")));
}
