use super::*;

fn fixture(sel: usize) -> PauseView<'static> {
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
            kind: MenuKind::Vehicles,
            head: Some(("Place a vehicle".into(), String::new())),
            badge: None,
            tabs: None,
            items: vec![
                ("search", "Search..."),
                ("maker Test", "Test"),
                ("bus Vehicles/Test/Bus.bus", "Double decker"),
                ("back", "Back"),
            ],
            sel,
            preview: None,
            duty: None,
            pane_first: None,
            dropdown: None,
            key: crate::game_lists::ListKind::PlaceMaker.key(),
        }),
    }
}

#[test]
fn in_game_bus_preview_layout_keeps_both_panes_and_continue_inside_the_page() {
    for (width, height) in [
        (1100.0, 760.0),
        (760.0, 600.0),
        (540.0, 700.0),
        (320.0, 580.0),
        (760.0, 260.0),
    ] {
        let body = Rect::new(0.0, 0.0, width, height);
        let (left, right) = panes(body);
        for rect in [left, right] {
            assert!(rect.x >= body.x && rect.y >= body.y);
            assert!(
                rect.right() <= body.right() + 0.1 && rect.bottom() <= body.bottom() + 0.1,
                "{rect:?}"
            );
        }
        assert!(left.right() <= right.x || left.bottom() <= right.y);
    }
}

#[test]
fn in_game_bus_preview_click_selects_without_spawning_and_continue_keeps_the_index() {
    for action in ["bus Vehicles/Test/Bus.bus", "livery 1", "livery -1"] {
        let mut sh = Shell::new();
        let mut v = fixture(2);
        v.list.as_mut().unwrap().items[2].0 = action;
        sh.begin(1440.0, 900.0, 1.0, 0.016);
        super::super::draw(&mut sh, &v);
        let row = sh.ui.drawn[&id_of("pause-lr-PlaceMaker-2")];
        let button = sh.ui.drawn[&id_of("pause-bus-continue")];
        sh.finish();
        sh.begin(1440.0, 900.0, 1.0, 0.016);
        sh.ui.input.mouse = row.center();
        sh.ui.input.pressed = true;
        sh.ui.input.released = true;
        super::super::draw(&mut sh, &v);
        assert_eq!(sh.actions, [Action::BusSelect(2)]);
        sh.finish();
        sh.actions.clear();
        sh.begin(1440.0, 900.0, 1.0, 0.016);
        sh.ui.input.mouse = button.center();
        sh.ui.input.pressed = true;
        sh.ui.input.released = true;
        super::super::draw(&mut sh, &v);
        assert_eq!(sh.actions, [Action::Choose(2)]);
    }
}

#[test]
fn the_place_button_places_the_marked_line() {
    let mut sh = Shell::new();
    let v = fixture(2);
    sh.begin(1440.0, 900.0, 1.0, 0.016);
    super::super::draw(&mut sh, &v);
    let button = sh.ui.drawn[&id_of("pause-bus-place")];
    sh.finish();
    sh.begin(1440.0, 900.0, 1.0, 0.016);
    sh.ui.input.mouse = button.center();
    sh.ui.input.pressed = true;
    sh.ui.input.released = true;
    super::super::draw(&mut sh, &v);
    assert_eq!(sh.actions, [Action::PlaceNow(2)]);
}

#[test]
fn in_game_bus_preview_keeps_search_and_manufacturer_navigation() {
    for k in [0, 1] {
        let mut sh = Shell::new();
        let v = fixture(k);
        sh.begin(1440.0, 900.0, 1.0, 0.016);
        super::super::draw(&mut sh, &v);
        assert!(!sh.ui.drawn.contains_key(&id_of("pause-bus-continue")));
        let row = sh.ui.drawn[&id_of(&format!("pause-lr-PlaceMaker-{k}"))];
        sh.finish();
        sh.begin(1440.0, 900.0, 1.0, 0.016);
        sh.ui.input.mouse = row.center();
        sh.ui.input.pressed = true;
        sh.ui.input.released = true;
        super::super::draw(&mut sh, &v);
        assert_eq!(sh.actions, [Action::Choose(k)]);
    }
}

#[test]
fn a_long_bus_list_opens_on_the_chosen_line_and_draws_only_what_shows() {
    let mut v = fixture(150);
    let list = v.list.as_mut().unwrap();
    list.items = vec![("search", "Search...")];
    list.items.resize(300, ("bus Vehicles/Test/Bus.bus", "Bus"));
    let mut sh = Shell::new();
    for _ in 0..40 {
        sh.begin(1440.0, 900.0, 1.0, 0.05);
        super::super::draw(&mut sh, &v);
        sh.finish();
    }
    let row = |k: usize| sh.ui.drawn.get(&id_of(&format!("pause-lr-PlaceMaker-{k}")));
    let chosen = row(150).expect("the chosen line is in view");
    assert!(chosen.y > 98.0 && chosen.bottom() < 880.0, "{chosen:?}");
    assert!((1..300).filter(|k| row(*k).is_some()).count() < 25);
    assert!(row(0).is_some(), "the search stays above the list");
}

#[test]
#[ignore = "Requires OMSI_ROOT, OPENOMSI_PREVIEW_BUS and OPENOMSI_PAUSE_PREVIEW"]
fn in_game_bus_preview_render_real_vehicle() {
    use crate::launcher::showroom::Look;
    use std::time::{Duration, Instant};
    omsi_ui::i18n::set_lookup(|lang, text| {
        crate::_rust_i18n_try_translate(lang, text).map(|value| value.into_owned())
    });
    omsi_ui::i18n::set_language("zh-tw");
    let root: std::path::PathBuf = std::env::var_os("OMSI_ROOT").expect("OMSI_ROOT").into();
    let owns_root = !omsi_cfg::content_roots().contains(&root);
    if owns_root {
        omsi_cfg::add_content_root(root.clone());
    }
    let bus = std::env::var("OPENOMSI_PREVIEW_BUS").expect("OPENOMSI_PREVIEW_BUS");
    let map = std::env::var("OPENOMSI_PREVIEW_MAP").unwrap_or_default();
    let def = omsi_vehicle::Vehicle::load(&omsi_cfg::resolve_path(&root, &bus)).unwrap();
    let title = format!("{} {}", def.manufacturer, def.type_name);
    let out = std::path::PathBuf::from(
        std::env::var_os("OPENOMSI_PAUSE_PREVIEW").expect("preview directory"),
    );
    std::fs::create_dir_all(&out).unwrap();
    let settings = crate::settings::Settings::load();
    let options = crate::launcher::showroom_options(&settings);
    let instance = crate::graphics_instance();
    let renderer = pollster::block_on(omsi_render::Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        options,
    ))
    .unwrap();
    let mut sh = Shell::new();
    let ambient = omsi_sim::host::ambient_weather();
    sh.bus_preview.select(
        Some(Look {
            root: root.clone(),
            bus: bus.clone(),
            map: map.clone(),
            ..Default::default()
        }),
        title.clone(),
        "Original paint".into(),
    );
    let started = Instant::now();
    while !sh.bus_preview.ready {
        sh.bus_preview.update(options, renderer.adapter());
        assert!(sh.bus_preview.error.is_none(), "{:?}", sh.bus_preview.error);
        assert!(
            started.elapsed() < Duration::from_secs(180),
            "preview timeout"
        );
        std::thread::sleep(Duration::from_millis(16));
    }
    assert_eq!(
        omsi_sim::host::ambient_weather(),
        ambient,
        "preview must not change the session weather"
    );
    sh.upload_bus_preview(&renderer);
    assert!(
        sh.bus_preview.ready && sh.bus_preview.texture.is_some(),
        "uploaded preview must be visible"
    );
    for (name, w, h, light) in [
        ("bus-preview-desktop", 1440, 900, false),
        ("bus-preview-light", 1440, 900, true),
        ("bus-preview-narrow", 540, 860, false),
        ("bus-preview-short", 960, 540, false),
        ("bus-preview-repaint-menu", 1440, 900, false),
    ] {
        crate::themes::sync("", light);
        sh.begin(w as f32, h as f32, 1.0, 0.016);
        let mut v = fixture(2);
        v.list.as_mut().unwrap().head = Some((
            omsi_ui::tr("Place a vehicle...").into_owned(),
            String::new(),
        ));
        if name == "bus-preview-repaint-menu" {
            let ty =
                omsi_sim::VehicleType::load(&root, &omsi_cfg::resolve_path(&root, &bus)).unwrap();
            let paint = ty.paint_schemes.first().expect("paint scheme").name.clone();
            sh.bus_preview.select(
                Some(Look {
                    root: root.clone(),
                    bus: bus.clone(),
                    map: map.clone(),
                    paint_index: Some(0),
                    ..Default::default()
                }),
                title.clone(),
                paint.clone(),
            );
            let started = Instant::now();
            while !sh.bus_preview.ready {
                sh.bus_preview.update(options, renderer.adapter());
                assert!(sh.bus_preview.error.is_none(), "{:?}", sh.bus_preview.error);
                assert!(started.elapsed() < Duration::from_secs(180));
                std::thread::sleep(Duration::from_millis(16));
            }
            sh.upload_bus_preview(&renderer);
            let list = v.list.as_mut().unwrap();
            list.head = Some((omsi_ui::tr("Livery...").into_owned(), String::new()));
            list.items = vec![
                ("livery -1", "Default paint"),
                ("livery 0", &paint),
                ("back", "Back"),
            ];
            list.sel = 1;
            super::super::draw(&mut sh, &v);
        } else {
            super::super::draw(&mut sh, &v);
        }
        sh.finish();
        let target = renderer.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("bus chooser test"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: renderer.format(),
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        sh.render(&renderer, &target.create_view(&Default::default()), w, h);
        let encoder = renderer.device.create_command_encoder(&Default::default());
        let pixels = crate::shell::read_back(&renderer, encoder, &target, w, h).unwrap();
        image::save_buffer(
            out.join(format!("{name}.png")),
            &pixels,
            w,
            h,
            image::ColorType::Rgba8,
        )
        .unwrap();
    }
    sh.clear_bus_preview();
    assert!(sh.bus_preview.texture.is_none());
    crate::themes::sync("", false);
    if owns_root {
        omsi_cfg::remove_content_root(&root);
    }
}

/// (make, type, file) of invented buses.
fn invented_buses() -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    let mut add = |make: &str, folder: &str, types: &[&str]| {
        for (i, ty) in types.iter().enumerate() {
            let file = format!("Vehicles/{folder}/{folder}_{i}.bus");
            out.push((make.to_string(), ty.to_string(), file));
        }
    };
    add(
        "Arvelo",
        "AR_City",
        &["City 9", "City 12", "City 12 Hybrid", "City 18"],
    );
    add("Arvelo", "AR_Coach", &["Coach 400"]);
    add(
        "Brenholt",
        "BR_SL",
        &["SL 200", "SL 202", "SL 202 Automatic"],
    );
    add("Brenholt", "BR_DD", &["Double decker 88"]);
    add("Cortava", "Cortava_M6", &["M6"]);
    add("Dunmere", "Dunmere_L", &["Liner 10", "Liner 11"]);
    add("Halden-Werke", "HW_E", &["E-Bus 10", "E-Bus 12"]);
    add(
        "Halden-Werke",
        "HW_G",
        &["Gelenkbus G2 with the long name of a 2004 rebuild"],
    );
    add("Korvex", "Korvex_300", &["300", "300 K", "300 L"]);
    add("Lumira", "Lumira_T", &["Trolley 1", "Trolley 2"]);
    add("Nordhavn", "NH_7", &["7000", "7100", "7500"]);
    add("Ostrand", "Ostrand_X", &["X1"]);
    add("Tavari", "Tavari_U", &["Urban", "Urban G"]);
    add("Velmont", "Velmont_R", &["R 312", "R 314"]);
    add("", "Old_bus", &["Workshop bus"]);
    out
}

#[test]
#[ignore = "Requires a graphics adapter, OPENOMSI_PAUSE_PREVIEW and a throw-away OMSI_USER_DIR"]
fn place_list_write_pictures() {
    use crate::game_lists::ListKind;
    use clap::Parser;
    let user = std::path::PathBuf::from(std::env::var_os("OMSI_USER_DIR").expect("OMSI_USER_DIR"));
    let out = std::path::PathBuf::from(
        std::env::var_os("OPENOMSI_PAUSE_PREVIEW").expect("preview directory"),
    );
    std::fs::create_dir_all(&out).unwrap();
    std::fs::create_dir_all(&user).unwrap();
    omsi_ui::i18n::set_lookup(|lang, text| {
        crate::_rust_i18n_try_translate(lang, text).map(|value| value.into_owned())
    });
    omsi_ui::i18n::set_language("en");
    std::fs::write(
        user.join("favourite-buses.txt"),
        "vehicles/korvex_300/korvex_300_1.bus\nvehicles/tavari_u/tavari_u_1.bus\n",
    )
    .unwrap();
    let mut depot = omsi_launcher_lib::depot::Depot::default();
    for (name, plate) in [("Old faithful", "AB 12"), ("Night bus", "")] {
        depot.add(omsi_launcher_lib::depot::DepotBus {
            name: name.into(),
            plate: plate.into(),
            bus: "Vehicles/BR_SL/BR_SL_1.bus".into(),
            ..Default::default()
        });
    }
    omsi_launcher_lib::depot::save(&depot).unwrap();
    let mut app = crate::assemble_app(crate::Args::parse_from(["openomsi"]), Default::default());
    for (make, ty, file) in invented_buses() {
        let name = format!("{make} {ty}").trim().to_string();
        app.menus.vehicle_list.push((name, file.clone()));
        app.menus.vehicle_meta.insert(file, (make, ty));
    }
    let renderer = pollster::block_on(omsi_render::Renderer::new(
        &wgpu::Instance::default(),
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
    ))
    .unwrap();
    let shots = [
        ("desktop", 1440, 900, 1.0, false),
        ("light", 1440, 900, 1.0, true),
        ("narrow", 540, 860, 1.0, false),
        ("touch-landscape", 1688, 780, 2.0, false),
        ("touch-portrait", 780, 1688, 2.0, false),
    ];
    app.open_list(ListKind::PlaceMaker);
    let write = |app: &crate::app::App, step: &str| {
        for (size, w, h, scale, light) in &shots {
            crate::themes::sync("", *light);
            let mut sh = Shell::new();
            let mut v = fixture(app.menus.chooser.unwrap());
            let list = v.list.as_mut().unwrap();
            list.key = app.menus.list_kind.as_ref().unwrap().key();
            let rows = app.menus.admin_list.as_ref().unwrap();
            let items = rows.iter().map(|r| (r.1.as_str(), r.0.as_str()));
            list.items = items.collect();
            let (_, title, meta) = crate::game_lists::bus_preview::selection(app);
            sh.bus_preview.select(None, title, meta);
            for _ in 0..30 {
                sh.begin(*w as f32, *h as f32, *scale, 0.05);
                super::super::draw(&mut sh, &v);
                sh.finish();
            }
            let pixels = sh.picture_for_shot(&renderer, *w, *h).unwrap();
            let file = out.join(format!("after-{step}-{size}.png"));
            image::save_buffer(file, &pixels, *w, *h, image::ColorType::Rgba8).unwrap();
        }
        crate::themes::sync("", false);
    };
    write(&app, "1-opened");
    let line = |app: &crate::app::App, start: &str| {
        let rows = app.menus.admin_list.as_ref().unwrap();
        rows.iter().position(|r| r.1.starts_with(start)).unwrap()
    };
    for start in ["maker Arvelo", "model arvelo"] {
        let k = line(&app, start);
        app.chooser_pick(k);
    }
    app.menus.chooser = Some(line(&app, "bus Vehicles/AR_City/AR_City_1"));
    write(&app, "2-make-chosen");
    app.close_list();
    app.menus.menu_search = "10".into();
    app.open_list(ListKind::PlaceMaker);
    write(&app, "3-search");
}
