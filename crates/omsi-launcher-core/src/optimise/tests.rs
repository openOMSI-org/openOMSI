use super::*;
use std::path::PathBuf;

struct Bench {
    gpu_ms: f64,
    cpu_ms: f64,
    restarts: u32,
}

impl Bench {
    fn frame(&self, s: &Value, live: &Value) -> (f32, f32) {
        let mut gpu = self.gpu_ms;
        gpu *= match num(live, "msaa", 4.0) as i64 {
            8 => 1.6,
            4 => 1.3,
            2 => 1.1,
            _ => 1.0,
        };
        if text(live, "mirror_refresh", "full") != "eco" {
            gpu *= 1.08;
        }
        gpu *= 1.0 + num(live, "mirror_size", 256.0) / 4096.0;
        if on(live, "ssao", true) {
            gpu *= 1.12;
        }
        gpu *= num(live, "shadow_size", 2048.0) / 2048.0 * 0.1 + 0.9;
        let render = scale(live);
        gpu *= render * render;
        let mut cpu = self.cpu_ms;
        if on(live, "sim_thread", false) {
            cpu *= 0.7;
        }
        cpu *= 0.8 + 0.2 * distance(live, "max_obj_dist", 900.0) / 900.0;
        let _ = s;
        let frame = gpu.max(cpu);
        (
            (frame / 1000.0) as f32,
            ((gpu - cpu).max(0.0) / 1000.0) as f32,
        )
    }
}

fn run(machine: &mut Bench, settings: Value, target: u32) -> (Outcome, Value) {
    run_on(
        machine,
        settings,
        target,
        Machine {
            cores: 8,
            ..Default::default()
        },
    )
}

fn run_on(machine: &mut Bench, settings: Value, target: u32, hw: Machine) -> (Outcome, Value) {
    let mut tuner = Tuner::new(settings.clone(), target, hw);
    let mut live = settings;
    let mut next_start = live.clone();
    for _ in 0..200_000 {
        let (dt, wait) = machine.frame(tuner.settings(), &live);
        let apply = |live: &mut Value, next: &mut Value, steps: &[Step]| {
            for st in steps {
                next[st.key] = st.to.clone();
                if st.apply != Apply::NextStart {
                    live[st.key] = st.to.clone();
                }
            }
        };
        match tuner.frame(dt, wait) {
            Action::Wait => {}
            Action::Apply(steps) => apply(&mut live, &mut next_start, &steps),
            Action::Finish(steps, outcome) => {
                apply(&mut live, &mut next_start, &steps);
                if outcome.restart {
                    machine.restarts += 1;
                }
                return (outcome, next_start);
            }
        }
    }
    panic!("the tuner never finished");
}

fn pc_1440p() -> Value {
    json!({ "graphics": "enhanced", "msaa": 4, "mirror_size": 1024, "mirror_refresh": "full", "ssao": true, "shadows": true, "shadow_size": 2048, "render_scale": "auto", "max_obj_dist": "auto", "min_obj_size": 0.013, "max_fps": 1000, "sim_thread": true, "clouds": true, "cloud_quality": "high", "rain_quality": "high" })
}

fn changed(o: &Outcome, key: &str) -> Option<Value> {
    o.changes
        .iter()
        .rev()
        .find(|c| c.key == key)
        .map(|c| c.to.clone())
}

#[test]
fn a_card_that_cannot_keep_up_gets_a_lighter_picture_until_the_target() {
    let mut m = Bench {
        gpu_ms: 11.0,
        cpu_ms: 6.0,
        restarts: 0,
    };
    let (o, after) = run(&mut m, pc_1440p(), 90);
    assert_eq!(o.limit, Some(Limit::Gpu));
    assert!(o.before_fps < 60.0, "{o:?}");
    assert!(o.reached, "{o:?}");
    assert!(o.after_fps.round() >= 90.0, "{o:?}");
    assert_eq!(changed(&o, "mirror_refresh"), Some(json!("eco")));
    assert!(
        changed(&o, "msaa")
            .and_then(|v| v.as_i64())
            .is_some_and(|m| m <= 2),
        "{o:?}"
    );
    assert_eq!(
        changed(&o, "mirror_size"),
        None,
        "the aim was reached without what only the next start would bring"
    );
    assert!(!o.restart);
    assert_eq!(
        changed(&o, "cloud_quality"),
        None,
        "the clouds cost nothing here: {o:?}"
    );
    assert_eq!(
        changed(&o, "max_obj_dist"),
        None,
        "the processor was not the limit"
    );
    assert_eq!(
        after["max_fps"],
        json!(0),
        "no more frames than the screen shows"
    );
}

#[test]
fn a_60_hz_screen_kept_with_vsync_is_on_target() {
    let mut tuner = Tuner::new(pc_1440p(), 60, Machine::default());
    let outcome = loop {
        match tuner.frame(1.0 / 59.94, 0.012) {
            Action::Wait => {}
            Action::Apply(steps) => panic!("{steps:?}"),
            Action::Finish(_, o) => break o,
        }
    };
    assert!(outcome.reached && !outcome.restart, "{outcome:?}");
}

#[test]
fn a_card_far_too_slow_gets_the_settings_of_the_next_start_too() {
    let mut m = Bench {
        gpu_ms: 40.0,
        cpu_ms: 6.0,
        restarts: 0,
    };
    let (o, after) = run(&mut m, pc_1440p(), 90);
    assert!(!o.reached, "{o:?}");
    assert!(o.restart);
    assert_eq!(after["mirror_size"], json!(512));
    assert_eq!(after["sim_thread"], json!(true));
    assert_eq!(
        after["view_distance"],
        Value::Null,
        "the processor was not the limit: {after}"
    );
}

#[test]
fn texture_compression_comes_back_only_where_the_card_compresses() {
    let m = Machine {
        cores: 8,
        msaa_counts: 1 | 2 | 4,
        ssao: true,
    };
    let mut s = pc_1440p();
    s["texture_compression"] = json!(false);
    let offered = |s: &Value| {
        lighter_steps(s, Limit::Gpu, &m)
            .iter()
            .any(|st| st.key == "texture_compression" && st.to == json!(true))
    };
    assert!(offered(&s));
    s["gpu_texture_compression"] = json!(false);
    assert!(
        !offered(&s),
        "with the card's compression off the textures stay RGBA either way"
    );
}

#[test]
fn a_device_without_2x_is_not_tried_at_2x() {
    let apple = Machine {
        cores: 8,
        msaa_counts: 1 | 4,
        ssao: true,
    };
    assert!(
        !lighter_steps(&pc_1440p(), Limit::Gpu, &apple)
            .iter()
            .any(|s| s.key == "msaa" && s.to == json!(2))
    );
    let low = json!({ "graphics": "enhanced", "msaa": 1, "ssao": false });
    let up: Vec<Value> = heavier_steps(&low, &low, &apple)
        .into_iter()
        .filter(|s| s.key == "msaa")
        .map(|s| s.to)
        .collect();
    assert_eq!(up, vec![json!(4)]);
    let no_ssao = Machine {
        ssao: false,
        ..apple
    };
    assert!(
        !heavier_steps(&low, &low, &no_ssao)
            .iter()
            .any(|s| s.key == "ssao")
    );
}

#[test]
fn a_busy_processor_gets_the_simulation_thread_and_a_restart() {
    let mut m = Bench {
        gpu_ms: 4.0,
        cpu_ms: 20.0,
        restarts: 0,
    };
    let mut s = pc_1440p();
    s["sim_thread"] = json!(false);
    s["max_fps"] = json!(0);
    let (o, after) = run(&mut m, s, 60);
    assert_eq!(o.limit, Some(Limit::Cpu));
    assert!(o.restart);
    assert_eq!(after["sim_thread"], json!(true));
    assert_eq!(changed(&o, "msaa"), None, "the card was not the limit");
    assert_eq!(m.restarts, 1);
}

#[test]
fn a_step_that_brings_nothing_is_taken_back() {
    let mut m = Bench {
        gpu_ms: 4.0,
        cpu_ms: 28.0,
        restarts: 0,
    };
    let mut s = pc_1440p();
    s["max_fps"] = json!(0);
    let (o, after) = run(&mut m, s, 60);
    assert_eq!(
        after["mirror_refresh"],
        json!("full"),
        "the mirrors cost the card only, which waited anyway: {o:?}"
    );
    assert_eq!(changed(&o, "mirror_refresh"), None);
    assert_ne!(
        after["max_obj_dist"],
        json!("auto"),
        "the processor was the limit: {o:?}"
    );
}

#[test]
fn a_fast_machine_gets_a_finer_picture_and_keeps_its_margin() {
    let mut m = Bench {
        gpu_ms: 2.0,
        cpu_ms: 2.0,
        restarts: 0,
    };
    let low = json!({ "graphics": "enhanced", "msaa": 1, "mirror_size": 256, "mirror_refresh": "eco", "ssao": false, "shadows": true, "shadow_size": 1024, "render_scale": "0.75", "max_obj_dist": "500", "min_obj_size": 0.03, "max_fps": 0 });
    let (o, after) = run(&mut m, low.clone(), 60);
    assert!(o.after_fps >= 72.0, "{o:?}");
    assert_eq!(after["render_scale"], json!("auto"));
    assert!(num(&after, "msaa", 1.0) >= 2.0, "{after}");
    assert_eq!(
        after["max_obj_dist"],
        json!("500"),
        "nothing beyond what the player chose: {after}"
    );
}

#[test]
fn a_machine_on_target_is_left_alone() {
    let mut m = Bench {
        gpu_ms: 8.0,
        cpu_ms: 6.0,
        restarts: 0,
    };
    let mut s = pc_1440p();
    s["max_fps"] = json!(0);
    s["mirror_size"] = json!(256);
    let (o, after) = run(&mut m, s.clone(), 60);
    assert!(o.changes.is_empty(), "{o:?}");
    assert_eq!(after, s);
    assert!(o.reached);
}

#[test]
fn the_steps_fit_the_graphics_mode() {
    let vanilla = json!({ "graphics": "vanilla", "msaa": 4, "ssao": true, "shadows": true, "shadow_size": 4096, "mirror_size": 0 });
    let hw = Machine {
        cores: 8,
        ..Default::default()
    };
    let keys: Vec<&str> = lighter_steps(&vanilla, Limit::Gpu, &hw)
        .iter()
        .map(|s| s.key)
        .collect();
    assert!(
        !keys.contains(&"ssao") && !keys.contains(&"shadows") && !keys.contains(&"shadow_size"),
        "{keys:?}"
    );
    assert!(
        !keys.contains(&"mirror_refresh"),
        "no mirrors, nothing to save there"
    );
    let traced = json!({ "graphics": "enhanced_plus", "msaa": 2, "ssao": true });
    assert!(
        !lighter_steps(&traced, Limit::Gpu, &hw)
            .iter()
            .any(|s| s.key == "ssao")
    );
    let two_cores = json!({ "sim_thread": false });
    assert!(
        !lighter_steps(&two_cores, Limit::Cpu, &Machine { cores: 2, ..hw })
            .iter()
            .any(|s| s.key == "sim_thread")
    );
}

/// "Optimise for my PC" knows Enhanced's light: ray tracing goes first, then every light's shadows,
/// the clouds' shadow, the volumetric fog and the glow, the street lamps' shadows last; and none of it
/// for the plain modes.
#[test]
fn the_steps_know_enhanceds_light() {
    let hw = Machine {
        cores: 8,
        ..Default::default()
    };
    let full = json!({ "graphics": "enhanced", "ray_tracing": true, "light_shadows": "all", "cloud_shadows": true, "volumetric_fog": true, "light_glow": true, "msaa": 2, "ssao": true, "shadows": true, "shadow_size": 2048 });
    let keys: Vec<&str> = lighter_steps(&full, Limit::Gpu, &hw)
        .iter()
        .map(|s| s.key)
        .collect();
    let at = |k: &str| {
        keys.iter()
            .position(|x| *x == k)
            .unwrap_or_else(|| panic!("{k} in {keys:?}"))
    };
    assert!(
        at("ray_tracing") < at("light_shadows")
            && at("light_shadows") < at("cloud_shadows")
            && at("cloud_shadows") < at("volumetric_fog")
            && at("volumetric_fog") < at("light_glow")
    );
    // the street lamps' shadows are a step of their own, after Every light's
    let street =
        json!({ "graphics": "enhanced", "light_shadows": "street", "msaa": 1, "shadows": true });
    let steps = lighter_steps(&street, Limit::Gpu, &hw);
    assert_eq!(
        steps
            .iter()
            .find(|s| s.key == "light_shadows")
            .map(|s| s.to.clone()),
        Some(json!("off"))
    );
    // ray tracing needs a restart, the rest takes effect at once
    let rt = lighter_steps(&full, Limit::Gpu, &hw)
        .into_iter()
        .find(|s| s.key == "ray_tracing")
        .unwrap();
    assert_eq!((rt.to, rt.apply), (json!(false), Apply::NextStart));
    // Vanilla+ has none of it
    let plain = json!({ "graphics": "vanilla_plus", "light_shadows": "all", "cloud_shadows": true, "volumetric_fog": true, "light_glow": true, "msaa": 1 });
    let keys: Vec<&str> = lighter_steps(&plain, Limit::Gpu, &hw)
        .iter()
        .map(|s| s.key)
        .collect();
    assert!(
        !keys.contains(&"light_shadows")
            && !keys.contains(&"cloud_shadows")
            && !keys.contains(&"light_glow")
            && !keys.contains(&"volumetric_fog"),
        "{keys:?}"
    );
}

#[test]
fn a_reading_of_frames() {
    let frames: Vec<f32> = (0..100)
        .map(|i| if i < 90 { 0.010 } else { 0.020 })
        .collect();
    let r = Reading::of(&frames, 0.5).unwrap();
    assert!((r.fps - 100.0).abs() < 0.5);
    assert!((r.low_fps - 50.0).abs() < 0.5);
    assert_eq!(r.limit(), Limit::Gpu);
    assert_eq!(Reading::of(&frames, 0.01).unwrap().limit(), Limit::Cpu);
    assert!(Reading::of(&frames[..5], 0.0).is_none());
}

#[test]
fn the_target_of_the_screen() {
    assert_eq!(target_for(0, Some(170)), 100);
    assert_eq!(target_for(0, Some(75)), 75);
    assert_eq!(target_for(0, None), 60);
    assert_eq!(target_for(0, Some(20)), 60);
    assert_eq!(target_for(90, Some(60)), 90);
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("openomsi-optimise-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn outcome_of(settings: Value) -> Outcome {
    Outcome {
        target: 90,
        before_fps: 48.0,
        after_fps: 112.0,
        limit: Some(Limit::Gpu),
        changes: vec![Change {
            key: "msaa".into(),
            from: json!(4),
            to: json!(2),
            why: Why::FrameCap,
        }],
        reached: true,
        restart: false,
        settings,
    }
}

#[test]
fn the_settings_from_before_come_back() {
    let dir = scratch("back");
    let mine = pc_1440p();
    back_up_in(&dir, &mine).unwrap();
    let mut tuned = mine.clone();
    tuned["msaa"] = json!(2);
    tuned["volume"] = json!(0.3);
    save_result_in(&dir, &outcome_of(tuned.clone())).unwrap();
    assert!(restore_into_from(&dir, &mut tuned));
    assert_eq!(tuned["msaa"], json!(4));
    assert_eq!(tuned["volume"], json!(0.3), "only the graphics go back");
    forget_in(&dir);
    assert!(backup_in(&dir).is_none());
    assert!(!restore_into_from(&dir, &mut tuned));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn optimising_again_keeps_the_settings_of_before_the_first_time() {
    let dir = scratch("again");
    let mine = pc_1440p();
    back_up_in(&dir, &mine).unwrap();
    let mut tuned = mine.clone();
    tuned["msaa"] = json!(2);
    save_result_in(&dir, &outcome_of(tuned.clone())).unwrap();
    back_up_in(&dir, &tuned).unwrap();
    assert_eq!(
        backup_in(&dir).unwrap()["msaa"],
        json!(4),
        "the tuned settings did not replace the player's"
    );
    let mut changed_by_hand = tuned.clone();
    changed_by_hand["msaa"] = json!(8);
    back_up_in(&dir, &changed_by_hand).unwrap();
    assert_eq!(
        backup_in(&dir).unwrap()["msaa"],
        json!(8),
        "settings the player changed since are theirs"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_next_drive_is_armed_with_its_target() {
    let dir = scratch("armed");
    assert_eq!(chosen_target_in(&dir), 0);
    arm_in(&dir, 120).unwrap();
    assert_eq!(armed_in(&dir), Some(120));
    assert_eq!(chosen_target_in(&dir), 120);
    forget_in(&dir);
    assert_eq!(armed_in(&dir), None);
    save_result_in(&dir, &outcome_of(pc_1440p())).unwrap();
    assert_eq!(
        chosen_target_in(&dir),
        90,
        "the last aim, once nothing waits"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_run_cut_short_leaves_the_settings_and_the_backup_as_they_were() {
    let dir = scratch("cut");
    let mine = pc_1440p();
    begin_in(&dir, &mine).unwrap();
    let mut half = mine.clone();
    half["msaa"] = json!(2);
    half["render_scale"] = json!("0.85");
    half["volume"] = json!(0.2);
    assert!(recover_from(&dir, &mut half));
    assert_eq!(half["msaa"], json!(4));
    assert_eq!(half["render_scale"], json!("auto"));
    assert_eq!(half["volume"], json!(0.2));
    let _ = std::fs::remove_file(file(&dir, RUNNING));
    begin_in(&dir, &half).unwrap();
    assert_eq!(backup_in(&dir).unwrap()["msaa"], json!(4));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_upscaler_at_work_leaves_the_msaa_and_the_render_scale_out_of_the_steps() {
    let hw = Machine::default();
    let mut s = pc_1440p();
    s["msaa"] = json!(4);
    s["render_scale"] = json!("0.75");
    let keys = |s: &Value| -> Vec<&'static str> {
        lighter_steps(s, Limit::Gpu, &hw)
            .iter()
            .map(|x| x.key)
            .chain(heavier_steps(s, s, &hw).iter().map(|x| x.key))
            .collect()
    };
    assert!(
        keys(&s)
            .iter()
            .any(|k| *k == "msaa" || *k == "render_scale")
    );
    s["upscaler"] = json!("dlss");
    assert!(
        !keys(&s)
            .iter()
            .any(|k| *k == "msaa" || *k == "render_scale")
    );
    s["temporal_upscalers"] = json!(["fsr3"]);
    assert!(
        keys(&s)
            .iter()
            .any(|k| *k == "msaa" || *k == "render_scale"),
        "its DLLs are gone"
    );
    // (TAA needs no DLL, and gives way to FSR 1 and to three screens)
    s["post_aa"] = crate::settings_from_text(Some("post_aa=TAA"))["post_aa"].clone();
    assert_eq!(s["post_aa"], "taa");
    s["graphics"] = json!("enhanced");
    let either = |s: &Value| keys(s).iter().any(|k| *k == "msaa" || *k == "render_scale");
    assert!(!either(&s));
    s["triple_screen"] = json!(true);
    assert!(either(&s));
    s["triple_screen"] = json!(false);
    // (the Vanilla modes take FXAA for it)
    s["graphics"] = json!("vanilla_plus");
    assert!(either(&s));
    s["graphics"] = json!("enhanced");
    s["upscaler"] = json!("fsr1");
    assert!(either(&s));
    s["post_aa"] = json!("fxaa");
    // (a Mac's MetalFX takes their place as DLSS does)
    s["upscaler"] = json!("metalfx");
    s["temporal_upscalers"] = json!(["metalfx"]);
    assert!(
        !keys(&s)
            .iter()
            .any(|k| *k == "msaa" || *k == "render_scale")
    );
}

fn at(weather: history::Weather, night: bool) -> Situation {
    Situation {
        weather,
        night,
        cab: true,
    }
}

fn session(id: u64, target: u32, fps: f32, slices: &[(Situation, f32)]) -> history::Session {
    history::Session {
        id,
        end: id,
        clean: true,
        target,
        seconds: 600.0,
        fps,
        gpu_bound: 0.9,
        width: 1920,
        height: 1080,
        situations: slices
            .iter()
            .map(|&(situation, fps)| history::Slice {
                situation,
                seconds: 300.0,
                fps,
                low_fps: fps * 0.8,
                gpu_bound: 0.9,
            })
            .collect(),
        ..Default::default()
    }
}

fn tuned(bench: &mut Bench, s: Value, target: u32, insight: Insight, now: Situation) -> Outcome {
    let mut tuner = Tuner::new(s.clone(), target, Machine::default()).with_history(insight);
    tuner.set_situation(now);
    let mut live = s;
    for _ in 0..200_000 {
        let (dt, wait) = bench.frame(tuner.settings(), &live);
        match tuner.frame(dt, wait) {
            Action::Wait => {}
            Action::Apply(steps) => steps.iter().for_each(|st| live[st.key] = st.to.clone()),
            Action::Finish(_, o) => return o,
        }
    }
    panic!("the tuner never finished");
}

#[test]
fn the_summary_sorts_the_frames_by_situation() {
    let mut rec = history::Recorder::default();
    let day = at(history::Weather::Clear, false);
    let rain = at(history::Weather::Rain, true);
    let mut flushed = 0;
    for i in 0..6000 {
        // a frame in a hundred takes 40 ms
        let dt = if i % 100 == 0 { 0.040 } else { 0.010 };
        flushed += u32::from(rec.frame(day, dt, dt * 0.5));
    }
    for _ in 0..1000 {
        flushed += u32::from(rec.frame(rain, 0.025, 0.0));
    }
    for _ in 0..10 {
        rec.frame(at(history::Weather::Fog, false), 0.02, 0.0);
    }
    assert!(!rec.frame(day, 0.9, 0.0), "a pause is no frame");
    assert_eq!(flushed, 1, "written again every minute");
    let mut s = history::Session::default();
    rec.fill(&mut s);
    assert_eq!(s.situations.len(), 2, "the fog's 0.2 s are too few: {s:?}");
    let d = &s.situations[0];
    assert_eq!(d.situation, day);
    assert!((d.fps - 97.1).abs() < 0.5, "{d:?}");
    assert!((d.low_fps - 25.0).abs() < 0.5, "{d:?}");
    assert!((d.gpu_bound - 1.0).abs() < 1e-3);
    let r = &s.situations[1];
    assert!((r.fps - 40.0).abs() < 0.1 && r.gpu_bound == 0.0, "{r:?}");
    assert!((s.gpu_bound - d.seconds / s.seconds).abs() < 1e-3);
    assert_eq!(
        Situation::of(0, 300.0, true, false).weather,
        history::Weather::Fog
    );
    assert_eq!(
        Situation::of(2, 300.0, true, false).weather,
        history::Weather::Snow
    );
    assert_eq!(
        Situation::of(0, 0.0, false, false).weather,
        history::Weather::Clear
    );
}

#[test]
fn the_history_keeps_the_last_ten_sessions() {
    let dir = scratch("history");
    for id in 1..=12 {
        history::save_in(&dir, &session(id, 60, 50.0, &[])).unwrap();
    }
    let mut again = session(12, 60, 70.0, &[]);
    again.clean = false;
    history::save_in(&dir, &again).unwrap();
    let all = history::load_in(&dir);
    assert_eq!(
        all.iter().map(|s| s.id).collect::<Vec<_>>(),
        (3..=12).collect::<Vec<_>>()
    );
    assert_eq!(all[9].fps, 70.0, "the session in progress is written over");
    forget_in(&dir);
    assert_eq!(
        history::load_in(&dir).len(),
        10,
        "undoing an optimisation keeps the history"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_interrupted_history_write_keeps_the_previous_history() {
    let dir = scratch("history-interrupted");
    history::save_in(&dir, &session(1, 60, 50.0, &[])).unwrap();
    let tmp = dir.join(format!("{}.tmp", history::HISTORY));
    std::fs::write(&tmp, "[{\"id\": 2, \"fps\"").unwrap();
    assert_eq!(
        history::load_in(&dir).len(),
        1,
        "a half-written file is not read"
    );
    std::fs::remove_file(&tmp).unwrap();
    std::fs::create_dir_all(&tmp).unwrap();
    assert!(history::save_in(&dir, &session(2, 60, 50.0, &[])).is_err());
    assert_eq!(
        history::load_in(&dir)
            .iter()
            .map(|s| s.id)
            .collect::<Vec<_>>(),
        [1],
        "a write that fails leaves the history whole"
    );
    std::fs::remove_dir_all(&tmp).unwrap();
    history::save_in(&dir, &session(2, 60, 50.0, &[])).unwrap();
    assert_eq!(history::load_in(&dir).len(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn games_saving_at_once_lose_no_session() {
    let dir = scratch("history-concurrent");
    std::thread::scope(|t| {
        for id in 1..=8 {
            let dir = &dir;
            t.spawn(move || {
                for _ in 0..20 {
                    history::save_in(dir, &session(id, 60, 50.0, &[])).unwrap();
                }
            });
        }
    });
    let mut ids: Vec<u64> = history::load_in(&dir).iter().map(|s| s.id).collect();
    ids.sort();
    assert_eq!(ids, (1..=8).collect::<Vec<_>>());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_history_tells_what_was_slow_and_what_failed() {
    let day = at(history::Weather::Clear, false);
    let rain = at(history::Weather::Rain, true);
    let mut a = session(1, 60, 70.0, &[(day, 80.0), (rain, 41.0)]);
    a.incidents.msaa_fallback = Some(4);
    let mut b = session(2, 60, 70.0, &[(day, 82.0), (rain, 43.0)]);
    b.incidents.msaa_fallback = Some(8);
    let i = Insight::of(&[a.clone(), b.clone()], 60, None);
    assert_eq!(i.slow.len(), 1, "{i:?}");
    assert_eq!(i.slow[0].0, rain);
    assert!((i.slow[0].1 - 42.0).abs() < 0.1);
    assert_eq!(i.limit, Some(Limit::Gpu));
    assert_eq!(i.msaa_failed, Some(4));
    assert!(!i.unstable);
    b.clean = false;
    assert!(
        !Insight::of(&[a.clone(), b.clone()], 60, Some(2)).unstable,
        "the session in progress is no crash"
    );
    assert!(Insight::of(&[b.clone(), a.clone()], 60, Some(1)).unstable);
    let all_slow = session(3, 60, 30.0, &[(day, 30.0), (rain, 29.0)]);
    assert!(
        Insight::of(&[all_slow], 60, None).slow.is_empty(),
        "slow everywhere: no situation stands out"
    );
    assert_eq!(Insight::of(&[], 60, None), Insight::default());
}

fn rainy_pc() -> Value {
    let mut s = pc_1440p();
    s["volumetric_fog"] = json!(true);
    s["light_glow"] = json!(true);
    s["puddles"] = json!("high");
    s["max_fps"] = json!(0);
    s["mirror_size"] = json!(256);
    s
}

#[test]
fn the_slow_situation_is_lightened_first_even_when_driven_elsewhere() {
    let rain = at(history::Weather::Rain, true);
    let day = at(history::Weather::Clear, false);
    let insight = Insight::of(
        &[
            session(1, 60, 60.0, &[(day, 75.0), (rain, 41.0)]),
            session(2, 60, 60.0, &[(day, 74.0), (rain, 40.0)]),
        ],
        60,
        None,
    );
    let mut m = Bench {
        gpu_ms: 8.0,
        cpu_ms: 6.0,
        restarts: 0,
    };
    let o = tuned(&mut m, rainy_pc(), 60, insight, day);
    for key in ["rain_quality", "puddles", "volumetric_fog", "light_glow"] {
        let c = o.changes.iter().find(|c| c.key == key);
        assert!(
            c.is_some_and(|c| matches!(c.why, Why::Slow { at, .. } if at == rain)),
            "{key}: {o:?}"
        );
    }
    let rain_quality = o.changes.iter().find(|c| c.key == "rain_quality").unwrap();
    assert_eq!(
        rain_quality.why.to_json(),
        json!({ "kind": "slow", "situation": { "weather": "rain", "night": true, "cab": true }, "fps": 41.0 })
    );
    assert_eq!(
        changed(&o, "cloud_quality"),
        None,
        "the clouds were not slow"
    );
    assert_eq!(changed(&o, "ssao"), None);
    assert_eq!(
        changed(&o, "mirror_refresh"),
        None,
        "the mirrors were not slow"
    );
    assert!(
        o.changes
            .iter()
            .all(|c| c.key != "light_shadows" || matches!(c.why, Why::Measured { .. })),
        "the street lamps' shadows go only when measured: {o:?}"
    );
    assert!(o.reached, "{o:?}");
}

#[test]
fn without_history_the_rain_is_not_touched_on_a_machine_on_target() {
    let mut m = Bench {
        gpu_ms: 8.0,
        cpu_ms: 6.0,
        restarts: 0,
    };
    let o = tuned(
        &mut m,
        rainy_pc(),
        60,
        Insight::default(),
        at(history::Weather::Clear, false),
    );
    assert!(o.changes.is_empty(), "{o:?}");
}

#[test]
fn an_msaa_level_that_failed_here_is_left_and_never_raised_again() {
    let insight = Insight {
        msaa_failed: Some(2),
        ..Default::default()
    };
    let mut m = Bench {
        gpu_ms: 11.0,
        cpu_ms: 6.0,
        restarts: 0,
    };
    let o = tuned(
        &mut m,
        pc_1440p(),
        90,
        insight.clone(),
        Situation::default(),
    );
    let msaa: Vec<&Change> = o.changes.iter().filter(|c| c.key == "msaa").collect();
    assert_eq!(msaa.len(), 1, "{o:?}");
    assert_eq!(
        (msaa[0].to.clone(), &msaa[0].why),
        (json!(1), &Why::MsaaFailed(2))
    );
    assert_eq!(
        o.changes[0].key, "msaa",
        "the failed level goes first: {o:?}"
    );
    let low = json!({ "graphics": "enhanced", "msaa": 1, "ssao": true, "render_scale": "0.75" });
    let tuner = Tuner::new(low.clone(), 60, Machine::default()).with_history(insight);
    let up = tuner.raisable(heavier_steps(&low, &low, &Machine::default()));
    assert!(up.iter().all(|(s, _)| s.key != "msaa"), "{up:?}");
    assert!(up.iter().any(|(s, _)| s.key == "render_scale"));
}

#[test]
fn a_pc_that_lost_its_card_is_not_given_more_to_draw() {
    let mut m = Bench {
        gpu_ms: 2.0,
        cpu_ms: 2.0,
        restarts: 0,
    };
    let low = json!({ "graphics": "enhanced", "msaa": 1, "ssao": false, "shadows": true, "render_scale": "0.75", "max_fps": 0 });
    let unstable = Insight {
        unstable: true,
        ..Default::default()
    };
    let o = tuned(&mut m, low.clone(), 60, unstable, Situation::default());
    assert!(o.changes.is_empty(), "{o:?}");
    let o = tuned(&mut m, low, 60, Insight::default(), Situation::default());
    assert!(!o.changes.is_empty(), "with room to spare, more is drawn");
    assert!(matches!(o.changes[0].why, Why::Room { .. }), "{o:?}");
}

#[test]
fn the_light_stays_unless_nothing_else_gets_near_the_target() {
    let mut m = Bench {
        gpu_ms: 11.0,
        cpu_ms: 6.0,
        restarts: 0,
    };
    let mut s = pc_1440p();
    s["mirror_size"] = json!(256);
    let o = tuned(
        &mut m,
        s.clone(),
        120,
        Insight::default(),
        Situation::default(),
    );
    assert!(o.before_fps >= 50.0, "{o:?}");
    assert_eq!(changed(&o, "ssao"), None, "{o:?}");
    assert_eq!(changed(&o, "shadows"), None, "{o:?}");
    let scale = o.changes.iter().position(|c| c.key == "render_scale");
    assert!(scale.is_some(), "{o:?}");
    let keys = |fps: f32| {
        let mut t = Tuner::new(s.clone(), 90, Machine::default());
        t.first = Some(Reading {
            fps,
            low_fps: fps,
            gpu_share: 0.9,
        });
        t.plan(
            lighter_steps(&s, Limit::Gpu, &Machine::default()),
            Limit::Gpu,
        )
        .into_iter()
        .map(|(st, _)| (st.key, st.to))
        .collect::<Vec<_>>()
    };
    let floor = |k: &[(&str, Value)]| {
        k.iter()
            .any(|(key, to)| matches!(*key, "ssao" | "shadows") && *to == json!(false))
    };
    assert!(!floor(&keys(50.0)));
    assert!(floor(&keys(30.0)), "hopeless: the light may go too");
    let k = keys(30.0);
    let pos = |key: &str| k.iter().position(|(x, _)| *x == key).unwrap();
    assert!(pos("render_scale") < pos("ssao"), "{k:?}");
}

#[test]
fn a_large_screen_on_a_busy_card_draws_fewer_pixels_first() {
    let hw = Machine::default();
    let s = pc_1440p();
    let plan = |insight: Insight| {
        let mut t = Tuner::new(s.clone(), 60, hw).with_history(insight);
        t.first = Some(Reading {
            fps: 45.0,
            low_fps: 40.0,
            gpu_share: 0.6,
        });
        t.plan(lighter_steps(&s, Limit::Gpu, &hw), Limit::Gpu)
            .into_iter()
            .map(|(st, _)| st.key)
            .collect::<Vec<_>>()
    };
    let at = |keys: &[&str], k: &str| keys.iter().position(|x| *x == k).unwrap();
    let small = plan(Insight::default());
    assert!(at(&small, "msaa") < at(&small, "render_scale"), "{small:?}");
    assert!(
        at(&small, "render_scale") < at(&small, "shadow_size"),
        "{small:?}"
    );
    let big = plan(Insight {
        pixels: 3840 * 2160,
        limit: Some(Limit::Gpu),
        ..Default::default()
    });
    assert_eq!(big[0], "render_scale", "{big:?}");
}

#[test]
fn a_card_bound_history_leaves_the_processor_steps_out() {
    let mut m = Bench {
        gpu_ms: 14.0,
        cpu_ms: 12.0,
        restarts: 0,
    };
    let mut s = pc_1440p();
    s["max_fps"] = json!(0);
    let gpu = Insight {
        limit: Some(Limit::Gpu),
        ..Default::default()
    };
    let o = tuned(&mut m, s.clone(), 144, gpu, Situation::default());
    assert_eq!(changed(&o, "max_obj_dist"), None, "{o:?}");
    assert_eq!(changed(&o, "min_obj_size"), None, "{o:?}");
}

#[test]
fn the_launcher_suggests_after_two_slow_sessions() {
    let slow = |id, fps| {
        session(
            id,
            60,
            fps,
            &[(at(history::Weather::Rain, true), fps - 5.0)],
        )
    };
    assert!(
        history::suggestion(&[slow(1, 45.0)], 0).is_none(),
        "one session"
    );
    let s = history::suggestion(&[slow(1, 45.0), slow(2, 47.0)], 0).unwrap();
    assert_eq!(s["fps"], json!(42.0));
    assert_eq!(s["situation"]["weather"], json!("rain"));
    assert_eq!(s["session"], json!(2));
    assert!(
        history::suggestion(&[slow(1, 45.0), slow(2, 49.0)], 0).is_none(),
        "18 % under the target is near enough"
    );
    assert!(
        history::suggestion(&[slow(1, 45.0), slow(2, 45.0)], 2).is_none(),
        "optimised since"
    );
    let mut short = slow(3, 20.0);
    short.seconds = 60.0;
    assert!(
        history::suggestion(&[slow(1, 45.0), slow(2, 45.0), short], 0).is_some(),
        "a short drive is no evidence either way"
    );
}

#[test]
fn taa_goes_before_the_render_scale_can() {
    let mut s = pc_1440p();
    s["graphics"] = json!("enhanced");
    s["upscaler"] = json!("default");
    s["post_aa"] = json!("taa");
    let keys = |s: &Value| -> Vec<&'static str> {
        lighter_steps(s, Limit::Gpu, &Machine::default())
            .iter()
            .map(|x| x.key)
            .collect()
    };
    assert!(keys(&s).contains(&"post_aa") && !keys(&s).contains(&"render_scale"));
    s["post_aa"] = json!("fxaa");
    assert!(!keys(&s).contains(&"post_aa") && keys(&s).contains(&"render_scale"));
    s["post_aa"] = json!("taa");
    s["upscaler"] = json!("dlss");
    assert!(!keys(&s).contains(&"post_aa"), "DLSS is at work, not TAA");
}
