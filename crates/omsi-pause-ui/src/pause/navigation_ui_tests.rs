use super::*;
use crate::pause::draw;
use crate::{Action, BusPreview, Context, MenuLine, State, Summary};
use glam::Vec2;
use omsi_ui::kit::Ui;

fn menu() -> Vec<MenuLine> {
    [
        ("resume", "Resume"),
        ("options", "Options..."),
        ("camera", "Camera..."),
        ("vehicle", "Vehicle options..."),
        ("world", "World options..."),
        ("map", "City map"),
        ("save", "Save the situation"),
        ("quit", "End the session"),
    ]
    .into_iter()
    .map(|(id, label)| (id, label.into(), None))
    .collect()
}

fn view<'a>(rail: &'a [MenuLine], quick_actions: &'a str) -> PauseView<'a> {
    PauseView {
        paused: true,
        quick_actions,
        rail,
        rail_sel: Some(0),
        disabled: &[],
        list: None,
        kbd: false,
        keys: false,
        summary: Summary {
            bus: "Test vehicle".into(),
            driver: "Driver".into(),
        },
        online: Default::default(),
        graphics_popup: None,
        version: "test",
        catalog: &[],
        selectable: &[],
    }
}

fn click_drawn(sh: &mut Shell, v: &PauseView, id: &str) {
    sh.ui.begin(Vec2::new(1440.0, 900.0), 1.0, 1.0 / 60.0);
    draw(sh, v);
    let at = sh
        .ui
        .drawn
        .get(&id_of(id))
        .unwrap_or_else(|| panic!("missing pause control {id}"))
        .center();
    let _ = sh.ui.finish();
    sh.ui.begin(Vec2::new(1440.0, 900.0), 1.0, 1.0 / 60.0);
    sh.ui.input.mouse = at;
    sh.ui.input.pressed = true;
    sh.ui.input.released = true;
    draw(sh, v);
}

#[test]
fn navigation_categories_are_grouped_in_the_shared_renderer() {
    let ids = ["resume", "camera", "world", "map", "save", "quit"];
    assert_eq!(
        rail_entries(&Category::available(&ids)),
        [
            RailEntry::Category(Category::Home),
            RailEntry::Group("Simulation"),
            RailEntry::Category(Category::Driving),
            RailEntry::Category(Category::World),
            RailEntry::Category(Category::Saves),
            RailEntry::Group("Preferences"),
            RailEntry::Category(Category::Settings),
        ]
    );
}

#[test]
fn clicking_a_quick_action_dispatches_its_original_menu_index() {
    let rail = menu();
    let v = view(&rail, "default");
    let mut ui = Ui::new();
    let mut state = State::default();
    state.pause_hidden = false;
    let mut preview = BusPreview::default();
    let mut sh = Context::new(&mut ui, &mut state, &mut preview, None, None, None);

    click_drawn(&mut sh, &v, "pause-card-2-camera");

    assert_eq!(sh.actions, [Action::Choose(2)]);
}

#[test]
fn clicking_a_category_dispatches_category_navigation_only() {
    let rail = menu();
    let v = view(&rail, "default");
    let mut ui = Ui::new();
    let mut state = State::default();
    state.pause_hidden = false;
    let mut preview = BusPreview::default();
    let mut sh = Context::new(&mut ui, &mut state, &mut preview, None, None, None);

    click_drawn(&mut sh, &v, "pause-category-Saves");

    assert_eq!(sh.actions, [Action::PauseCategory(Category::Saves)]);
}
