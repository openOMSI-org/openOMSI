use super::*;

const SETTLED: f32 = REVEAL + 1.0;
use omsi_career::score::Tally;
use omsi_ui::theme::Palette;

const SIZES: [(f32, f32, bool); 8] = [
    (1280.0, 720.0, false),
    (1920.0, 1080.0, false),
    (800.0, 600.0, false),
    (556.0, 312.0, true),
    (667.0, 300.0, true),
    (797.0, 367.0, true),
    (312.0, 556.0, true),
    (367.0, 797.0, true),
];

fn summary(grade: Grade) -> TripSummary {
    let row = |s: &str, p: &str, a: &str, d: &str, st: &str, o: &str| {
        [s, p, a, d, st, o].map(String::from)
    };
    let late = |s: &str, p: &str, a: &str| row(s, p, a, "+00:05:10", "Delayed", "75558.4 km");
    let good = |s: &str, p: &str, a: &str| row(s, p, a, "+00:00:41", "On time", "75556.6 km");
    let miss = |s: &str, p: &str| row(s, p, "", "", "Not served", "");
    let mut rows = vec![
        good("Hahneberg", "08:20:00", "08:20:41"),
        good("Heerstr./Wilhelmstr.", "08:23:00", "08:23:41"),
        good("Melanchthonplatz", "08:25:00", "08:25:41"),
        good("Pichelsdorfer Str.", "08:26:00", "08:26:41"),
        good("Am Juliusturm", "08:28:00", "08:28:41"),
        good("Altstadt Spandau", "08:30:00", "08:30:41"),
        good("S+U Rathaus Spandau", "08:32:00", "08:32:41"),
    ];
    let smooth = Tally {
        ridden_metres: 6400.0,
        stepped_in: 23,
        content: 22,
        tickets_asked: 9,
        ticket_points: 17,
        metres: 6400.0,
        fuel_litres: 1.4,
        energy_kwh: 7.3,
        ..Default::default()
    };
    let (served, on_time, punctuality, tally) = match grade {
        Grade::FirstClass => (7, 7, 100.0, smooth),
        Grade::OnTrack => {
            rows[2] = late("Melanchthonplatz", "08:25:00", "08:30:10");
            let t = Tally {
                hard_braking: 3,
                hard_cornering: 1,
                roughness: 4.9,
                ..smooth
            };
            (7, 6, 94.0, t)
        }
        Grade::Bumpy => {
            rows[2] = late("Melanchthonplatz", "08:25:00", "08:30:10");
            rows[4] = miss("Am Juliusturm", "08:28:00");
            let t = Tally {
                hard_braking: 6,
                hard_acceleration: 2,
                hard_cornering: 4,
                roughness: 14.0,
                collisions: 1,
                collision_weight: 0.4,
                upset: 5,
                content: 15,
                ticket_points: 11,
                ..smooth
            };
            (6, 5, 77.0, t)
        }
        Grade::OffCourse => {
            for k in [1, 3, 4, 5] {
                let (name, plan) = (rows[k][0].clone(), rows[k][1].clone());
                rows[k] = miss(&name, &plan);
            }
            let t = Tally {
                hard_braking: 11,
                hard_cornering: 9,
                roughness: 27.0,
                collisions: 3,
                collision_weight: 2.1,
                hurt: 1,
                door_seconds: 14.0,
                upset: 17,
                content: 8,
                ticket_points: 3,
                ..smooth
            };
            (3, 3, 42.0, t)
        }
    };
    TripSummary {
        title: "Trip 3  |  137 to S+U Rathaus Spandau  |  08:20:00".into(),
        head: "Driver Test  |  Berlin-Spandau  |  MAN NL202  |  1989-05-30\nLine 137, tour 2"
            .into(),
        line: "137".into(),
        terminus: "S+U Rathaus Spandau".into(),
        number: 3,
        rows,
        km: Some(6.4),
        served: (served, 7),
        on_time,
        punctuality,
        delay: Some(if grade > Grade::Bumpy { 41.0 } else { 312.0 }),
        breakdown: 0.0,
        driven: Some(761.0),
        tally: Some(tally),
        stem: "preview".into(),
        dir: std::env::temp_dir(),
    }
}

fn frame(ui: &mut Ui, rep: &mut TripReport, size: (f32, f32, bool), dt: f32) -> Option<Ask> {
    let (w, h, touch) = size;
    ui.input.touch = touch;
    ui.flat = true;
    ui.begin(Vec2::new(w, h), 1.0, dt);
    let insets = if touch && w > h {
        [24.0, 0.0, 24.0, 10.0]
    } else {
        [0.0; 4]
    };
    let ask = draw(ui, rep, insets);
    ui.finish();
    ask
}

/// A press and the release after it in the middle of the widget `name`.
fn click(ui: &mut Ui, rep: &mut TripReport, size: (f32, f32, bool), name: &str) -> Option<Ask> {
    ui.input.mouse = ui.drawn[&id_of(name)].center();
    (ui.input.pressed, ui.input.down) = (true, true);
    let asked = frame(ui, rep, size, 0.016);
    (ui.input.released, ui.input.down) = (true, false);
    asked.or(frame(ui, rep, size, 0.016))
}

#[test]
fn the_examples_have_the_grades_they_stand_for() {
    for grade in [
        Grade::FirstClass,
        Grade::OnTrack,
        Grade::Bumpy,
        Grade::OffCourse,
    ] {
        assert_eq!(summary(grade).score().grade, grade);
    }
}

#[test]
fn every_button_is_on_the_screen_and_does_its_work_on_every_size() {
    let names = [
        "trip-report-close",
        "trip-report-table",
        "trip-report-copy",
        "trip-report-save",
    ];
    for size in SIZES {
        let mut ui = Ui::new();
        let mut rep = TripReport::new(summary(Grade::OnTrack), true);
        rep.t = SETTLED;
        frame(&mut ui, &mut rep, size, 0.1);
        for (k, name) in names.iter().enumerate() {
            let r = ui.drawn[&id_of(name)];
            assert!(
                r.x >= 0.0 && r.y >= 0.0 && r.right() <= size.0 && r.bottom() <= size.1,
                "{name} at {r:?} on {size:?}"
            );
            for other in &names[..k] {
                let o = ui.drawn[&id_of(other)];
                let apart =
                    r.x >= o.right() || o.x >= r.right() || r.y >= o.bottom() || o.y >= r.bottom();
                assert!(apart, "{name} over {other} on {size:?}");
            }
        }
        assert_eq!(click(&mut ui, &mut rep, size, names[2]), Some(Ask::Copy));
        assert_eq!(click(&mut ui, &mut rep, size, names[3]), Some(Ask::Save));
        assert_eq!(click(&mut ui, &mut rep, size, names[1]), None);
        assert!(rep.table, "{size:?}");
        assert_eq!(click(&mut ui, &mut rep, size, names[0]), Some(Ask::Close));
    }
}

#[test]
fn a_tap_takes_the_animation_to_its_end_and_closes_nothing() {
    let size = SIZES[3];
    let mut ui = Ui::new();
    let mut rep = TripReport::new(summary(Grade::FirstClass), true);
    frame(&mut ui, &mut rep, size, 0.016);
    assert!(rep.along(RUN.0, RUN.1) < 1.0);
    ui.input.mouse = Vec2::new(400.0, 200.0);
    (ui.input.pressed, ui.input.down) = (true, true);
    assert_eq!(frame(&mut ui, &mut rep, size, 0.016), None);
    assert_eq!(rep.along(RUN.0, RUN.1), 1.0);
}

#[test]
fn a_trip_with_nothing_on_record_still_draws() {
    let mut s = summary(Grade::OnTrack);
    s.rows.truncate(1);
    (s.km, s.driven, s.delay, s.tally) = (None, None, None, None);
    (s.line, s.head) = (String::new(), String::new());
    let added = || Added {
        title: "Traffic offences".into(),
        rows: vec![("Red light × 2".into(), "270 €".into())],
    };
    for size in SIZES {
        for table in [false, true] {
            let mut rep = TripReport::new(s.clone(), false);
            rep.table = table;
            rep.added.push(added());
            assert_eq!(frame(&mut Ui::new(), &mut rep, size, 0.1), None);
        }
    }
}

#[test]
fn the_eco_mark_has_its_panel_and_leaves_the_grade_alone() {
    let mut s = summary(Grade::OnTrack);
    let before = s.score();
    let tally = s.tally.as_mut().unwrap();
    (tally.metres, tally.fuel_litres) = (6400.0, 2.5);
    (tally.eager_starts, tally.idle_seconds) = (20, 200.0);
    assert_eq!(s.score(), before);
    assert!(s.text().contains("Eco driving: "));
    for size in SIZES {
        let mut rep = TripReport::new(s.clone(), false);
        assert_eq!(frame(&mut Ui::new(), &mut rep, size, 0.1), None);
    }
}

#[test]
fn the_longest_rows_of_two_plugins_stay_in_a_narrow_panel() {
    let long = "W".repeat(40);
    let texts = [long.as_str(), "Red light", "135 €"];
    let fonts = Fonts::new();
    for w in [150.0, 268.0, 339.0] {
        let row = Rect::new(20.0, 5.0, w, 32.0);
        for (label, value) in texts
            .iter()
            .flat_map(|a| texts.iter().map(move |b| (*a, *b)))
        {
            let (name, much) = halves(&fonts, label, value, 14.0, row);
            assert!(name.x >= row.x && much.right() <= row.right() + 0.01);
            assert!(name.w > 0.0 && name.right() < much.x, "{name:?} {much:?}");
            for (text, weight, at) in [
                (label, Weight::Regular, name),
                (value, Weight::Medium, much),
            ] {
                let shown = shortened(&fonts, text, 14.0, weight, at.w);
                let shown = shown.as_deref().unwrap_or(text);
                assert!(shown.chars().count() > 1, "{text} on {w}");
                assert!(fonts.width_as_is(shown, 14.0, weight) <= at.w + 0.5);
            }
        }
    }
    let row = Rect::new(0.0, 0.0, 268.0, 32.0);
    let (name, much) = halves(&fonts, "Red light", &long, 14.0, row);
    let need = fonts.width_as_is("Red light", 14.0, Weight::Regular);
    assert!((name.w - need).abs() < 0.01 && much.w > 134.0);

    // how far to the sides the page reaches must not depend on the plugins' texts
    let sides = |text: &str, size: (f32, f32, bool), t: f32| {
        let mut ui = Ui::new();
        let mut rep = TripReport::new(summary(Grade::Bumpy), false);
        rep.t = t;
        for _ in 0..2 {
            rep.added.push(Added {
                title: text.into(),
                rows: vec![(text.into(), text.into()); 8],
            });
        }
        (ui.input.touch, ui.flat) = (size.2, true);
        ui.begin(Vec2::new(size.0, size.1), 1.0, 0.016);
        let phone = size.2;
        let tall = figures(
            &mut ui,
            &rep,
            Rect::new(8.0, 0.0, size.0 - 16.0, 0.0),
            phone,
        );
        let (_, verts, _) = ui.finish();
        let x = verts.iter().map(|v| v.pos[0]);
        (
            x.clone().fold(f32::MAX, f32::min),
            x.fold(f32::MIN, f32::max),
            tall,
        )
    };
    for size in SIZES {
        assert_eq!(sides("a", size, SETTLED), sides(&long, size, SETTLED));
        let mut rep = TripReport::new(summary(Grade::Bumpy), false);
        for _ in 0..2 {
            rep.added.push(Added {
                title: long.clone(),
                rows: vec![(long.clone(), long.clone()); 8],
            });
        }
        assert_eq!(frame(&mut Ui::new(), &mut rep, size, 0.1), None);
    }
}

/// The game's own tables, read as they are written: one `"English": "text"` a line.
fn translated(lang: &str, text: &str) -> Option<String> {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../omsi-app/locales");
    let table = std::fs::read_to_string(format!("{dir}/app.{lang}.yml")).ok()?;
    let start = format!("\"{text}\": \"");
    let line = table.lines().find_map(|l| l.strip_prefix(&start))?;
    Some(line.trim_end_matches('"').to_string())
}

/// Pictures for a look by eye, into `TRIP_PREVIEW` or `target/`.
#[test]
#[ignore = "needs a graphics adapter"]
fn preview() {
    use Grade::{Bumpy, FirstClass, OffCourse, OnTrack};
    let _language = omsi_ui::i18n::LanguageGuard::capture();
    omsi_ui::i18n::set_lookup(translated);
    let instance = wgpu::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
    let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
    let dir = std::env::var("TRIP_PREVIEW")
        .unwrap_or_else(|_| concat!(env!("CARGO_MANIFEST_DIR"), "/../../target").into());
    let shot = |name: &str, lang: &str, grade, size: (f32, f32, bool), at: f32, table: bool| {
        omsi_ui::i18n::set_language(lang);
        let mut ui = Ui::new();
        let mut rep = TripReport::new(summary(grade), true);
        (rep.table, rep.t) = (table, at);
        let k = if size.2 { 2.0 } else { 1.0 };
        ui.input.touch = size.2;
        ui.flat = true;
        ui.begin(Vec2::new(size.0, size.1), k, 0.016);
        draw(&mut ui, &mut rep, [0.0; 4]);
        ui.finish();
        for _ in 0..40 {
            ui.begin(Vec2::new(size.0, size.1), k, 0.016);
            rep.t = at;
            draw(&mut ui, &mut rep, [0.0; 4]);
            ui.finish();
        }
        ui.begin(Vec2::new(size.0, size.1), k, 0.016);
        rep.t = at;
        draw(&mut ui, &mut rep, [0.0; 4]);
        let drawn = ui.finish();
        let size = ((size.0 * k) as u32, (size.1 * k) as u32);
        let path = format!("{dir}/trip-{name}.png");
        picture(&device, &queue, &mut ui, drawn, size)
            .save(path)
            .unwrap();
    };
    let (desk, across, upright) = (SIZES[0], SIZES[4], SIZES[7]);
    omsi_ui::theme::with_palette(omsi_ui::theme::palette(false), || {
        shot("01-start", "en", FirstClass, desk, 0.7, false);
        shot("00-start", "en", FirstClass, desk, 0.4, false);
        shot("14-across-start", "fr", OnTrack, across, 0.8, false);
        shot("02-count", "en", FirstClass, desk, 1.1, false);
        shot("03-first", "en", FirstClass, desk, 3.2, false);
        shot("04-track", "en", OnTrack, desk, SETTLED, false);
        shot("05-bumpy", "en", Bumpy, desk, SETTLED, false);
        shot("06-off", "en", OffCourse, desk, SETTLED, false);
        shot("07-stops", "en", Bumpy, desk, SETTLED, true);
        shot("08-across", "fr", OnTrack, across, SETTLED, false);
        shot("09-small", "de", Bumpy, SIZES[3], SETTLED, false);
        shot("10-upright", "fr", Bumpy, upright, SETTLED, false);
        shot("11-upright-stops", "ru", Bumpy, upright, SETTLED, true);
        shot("12-across-stops", "fr", Bumpy, across, SETTLED, true);
    });
    omsi_ui::theme::with_palette(Palette::LIGHT, || {
        shot("13-light", "fr", FirstClass, desk, 3.2, false);
    });
}

type Drawn = (
    Vec<omsi_ui::Layer>,
    Vec<omsi_ui::Vertex>,
    Vec<(std::ops::Range<u32>, usize)>,
);

fn picture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    ui: &mut Ui,
    (layers, verts, ranges): Drawn,
    (w, h): (u32, u32),
) -> image::RgbaImage {
    let size = wgpu::Extent3d {
        width: w,
        height: h,
        depth_or_array_layers: 1,
    };
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let mut gpu = omsi_ui::Gpu::new(device, format, 1, ui.atlas.size);
    ui.atlas.mark_all_dirty();
    gpu.upload(device, queue, 0, &verts);
    gpu.upload_atlas(queue, &mut ui.atlas);
    let draws: Vec<omsi_ui::Draw> = ranges
        .into_iter()
        .enumerate()
        .map(|(layer, (range, texture))| omsi_ui::Draw {
            buffer: 0,
            range,
            layer,
            texture,
        })
        .collect();
    let sky = wgpu::Color {
        r: 0.8,
        g: 0.85,
        b: 0.9,
        a: 1.0,
    };
    let view = target.create_view(&Default::default());
    let mut enc = device.create_command_encoder(&Default::default());
    gpu.render(
        device,
        queue,
        &mut enc,
        &view,
        (w, h),
        Some(sky),
        &layers,
        &draws,
    );
    let stride = (w * 4).div_ceil(256) * 256;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: (stride * h) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let layout = wgpu::TexelCopyBufferLayout {
        offset: 0,
        bytes_per_row: Some(stride),
        rows_per_image: None,
    };
    let into = wgpu::TexelCopyBufferInfo {
        buffer: &buffer,
        layout,
    };
    enc.copy_texture_to_buffer(target.as_image_copy(), into, size);
    queue.submit([enc.finish()]);
    buffer.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    let data = buffer.slice(..).get_mapped_range();
    image::RgbaImage::from_fn(w, h, |x, y| {
        let at = (y * stride + x * 4) as usize;
        image::Rgba([data[at], data[at + 1], data[at + 2], 255])
    })
}

#[test]
fn a_box_as_wide_as_its_text_does_not_cut_it() {
    let fonts = Fonts::new();
    for line in ["5", "76", "92E", "Schienenersatz"] {
        let wide = fonts.width_as_is(line, 13.5, Weight::Bold);
        let at = 269.4 + 14.0;
        let w = (at + wide) - at - 0.001;
        assert_eq!(shortened(&fonts, line, 13.5, Weight::Bold, w), None);
    }
    assert!(shortened(&fonts, "Schienenersatz", 13.5, Weight::Bold, 40.0).is_some());
}
