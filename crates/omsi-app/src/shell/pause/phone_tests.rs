use super::*;
use crate::app_impl::MenuLine;

/// Phones in the menus' points (a fifth larger than the screen's): across, then upright.
const ACROSS: [(f32, f32); 3] = [(556.0, 312.0), (667.0, 300.0), (797.0, 367.0)];
const UPRIGHT: [(f32, f32); 2] = [(312.0, 556.0), (367.0, 797.0)];

fn menu() -> Vec<MenuLine> {
    [
        ("resume", "Resume"),
        ("multiplayer", "Multiplayer..."),
        ("options", "Options..."),
        ("controls", "Controls..."),
        ("camera", "Camera..."),
        ("map", "City map"),
        ("duty", "Line and tour..."),
        ("tobus", "Back to my bus"),
        ("vehicle", "Vehicle..."),
        ("world", "World..."),
        ("save", "Save the situation"),
        ("load", "Load a situation..."),
        ("shot", "Screenshot"),
        ("quit", "End the session"),
    ]
    .into_iter()
    .map(|(id, label)| (id, label.into(), None))
    .collect()
}

fn rows() -> Vec<(&'static str, String)> {
    let row = |id, name: &str, kind: &str, value: &str, desc: &str| {
        (
            id,
            format!("{name}\u{1f}{kind}\u{1f}{value}\u{1f}{desc}\u{1f}0.5"),
        )
    };
    let mut rows = vec![("#", "Touch controls".to_string())];
    for n in 0..4 {
        rows.push(row(
            "touch_steer_calm",
            &format!("Calm wheel {n}"),
            "s",
            "on",
            "The wheel on the screen turns the bus's more gently the faster it drives",
        ));
        rows.push(row(
            "dist",
            "View distance",
            "v",
            "800 m",
            "How far you see",
        ));
        rows.push(row("aa", "Antialiasing", "o", "4x", ""));
        rows.push(row("step", "Field of view", "c", "60", ""));
        rows.push(row(
            "touch_edit",
            "Arrange the controls",
            "a",
            "",
            "Move them",
        ));
    }
    rows
}

fn view<'a>(
    rail: &'a [MenuLine],
    rows: Option<&'a [(&'static str, String)]>,
    dropdown: bool,
) -> PauseView<'a> {
    let titles = ["Graphics", "Sound", "Interface", "Driving", "Passengers"];
    PauseView {
        paused: true,
        quick_actions: "default",
        rail,
        rail_sel: None,
        disabled: &[],
        kbd: false,
        keys: false,
        summary: Summary::default(),
        online: Default::default(),
        graphics_popup: None,
        list: rows.map(|rows| ListView {
            kind: MenuKind::Options,
            head: Some(("Options".into(), String::new())),
            badge: None,
            tabs: Some((titles.map(String::from).to_vec(), 3)),
            items: rows.iter().map(|(id, l)| (*id, l.as_str())).collect(),
            sel: 0,
            preview: None,
            duty: None,
            pane_first: None,
            dropdown: dropdown.then(|| DropdownView {
                row: 3,
                items: vec!["Off", "2x", "4x", "8x", "FXAA", "TAA"],
                sel: 2,
                top: 0,
                current: Some(2),
            }),
            key: "Driving".into(),
        }),
    }
}

fn tap(sh: &mut Shell, v: &PauseView, (w, h): (f32, f32), at: Option<Vec2>) {
    sh.begin(w, h, 1.0, 1.0 / 60.0);
    sh.ui.input.touch = true;
    if let Some(at) = at {
        sh.ui.input.mouse = at;
        (sh.ui.input.pressed, sh.ui.input.released) = (true, true);
    }
    draw(sh, v);
    sh.finish();
}

fn shell(category: navigation::Category) -> Shell {
    let mut sh = Shell::new();
    sh.pause_hidden = false;
    sh.pause_category = category;
    sh
}

/// Everything a tap on a grid over the screen asks for.
fn found(v: &PauseView, size: (f32, f32)) -> Vec<Action> {
    let mut out = Vec::new();
    for y in (4..size.1 as i32).step_by(12) {
        for x in (4..size.0 as i32).step_by(24) {
            let mut sh = shell(navigation::Category::Home);
            tap(&mut sh, v, size, Some(Vec2::new(x as f32, y as f32)));
            for a in sh.actions {
                if !out.contains(&a) {
                    out.push(a);
                }
            }
        }
    }
    out
}

#[test]
fn a_phones_pause_menu_shows_its_quick_actions_without_scrolling() {
    let rail = menu();
    let v = view(&rail, None, false);
    for size in ACROSS.into_iter().chain(UPRIGHT) {
        let found = found(&v, size);
        assert!(found.contains(&Action::Choose(0)), "Resume at {size:?}");
        let cards = quick_actions::indices(navigation::Category::Home, &rail, "default");
        let seen = cards
            .iter()
            .filter(|k| found.contains(&Action::Choose(**k)))
            .count();
        let least = if size.0 > size.1 { cards.len() } else { 3 };
        assert!(seen >= least, "{seen} of {} at {size:?}", cards.len());
    }
}

#[test]
fn a_phones_settings_reach_every_page_and_leave_the_height_to_the_rows() {
    let (rail, rows) = (menu(), rows());
    let v = view(&rail, Some(&rows), false);
    for size in ACROSS.into_iter().chain(UPRIGHT) {
        let found = found(&v, size);
        for page in [0, 1, 2, 4] {
            assert!(found.contains(&Action::Side(page)), "{page} at {size:?}");
        }
        let row = |a: &Action| matches!(a, Action::Choose(_) | Action::Control(..));
        assert!(found.iter().filter(|a| row(a)).count() >= 3, "{size:?}");
    }
}

#[test]
fn an_open_drop_down_keeps_taps_from_the_pages_under_it() {
    let (rail, rows) = (menu(), rows());
    let v = view(&rail, Some(&rows), true);
    for size in ACROSS {
        let mut answered = 0;
        for y in (54..size.1 as i32).step_by(12) {
            let mut sh = shell(navigation::Category::Home);
            // (a drop-down lies over a field drawn the frame before)
            tap(&mut sh, &v, size, None);
            tap(&mut sh, &v, size, Some(Vec2::new(size.0 * 0.2, y as f32)));
            let its = |a: &Action| matches!(a, Action::Dropdown(_) | Action::CloseDropdown);
            assert!(sh.actions.iter().all(its), "y {y} at {size:?}");
            answered += sh.actions.len();
        }
        assert!(answered > 0, "{size:?}");
    }
}

#[test]
#[ignore = "Requires a graphics adapter and OPENOMSI_PAUSE_PREVIEW output directory"]
fn phone_write_preview() {
    let out = std::path::PathBuf::from(
        std::env::var_os("OPENOMSI_PAUSE_PREVIEW").expect("set preview directory"),
    );
    std::fs::create_dir_all(&out).unwrap();
    let renderer = pollster::block_on(omsi_render::Renderer::new(
        &wgpu::Instance::default(),
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
    ))
    .unwrap();
    let (rail, rows) = (menu(), rows());
    for (name, size) in [("across", ACROSS[1]), ("upright", UPRIGHT[1])] {
        for (page, list, dropdown) in [
            ("home", false, false),
            ("settings", true, false),
            ("dropdown", true, true),
        ] {
            let v = view(&rail, list.then_some(&rows), dropdown);
            let mut sh = shell(navigation::Category::Home);
            let (w, h) = ((size.0 * 2.0) as u32, (size.1 * 2.0) as u32);
            // (twice: a drop-down lies over a field drawn the frame before)
            for _ in 0..2 {
                sh.begin(w as f32, h as f32, 2.0, 0.1);
                sh.ui.input.touch = true;
                draw(&mut sh, &v);
                sh.finish();
            }
            let pixels = sh.picture_for_shot(&renderer, w, h).expect("drawn");
            let file = out.join(format!("phone-{name}-{page}.png"));
            image::save_buffer(&file, &pixels, w, h, image::ColorType::Rgba8).unwrap();
        }
    }
}
