use super::{SoundCfgs, SoundPlans};

#[test]
fn a_vehicles_sounds_are_looked_up_off_the_frame() {
    let dir = std::env::temp_dir().join(format!("openomsi_plan_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("sound_AI.cfg"), "[sound]\nengine.wav\n1\n").unwrap();
    let def = |file: &str, sound: Option<&str>| omsi_vehicle::Vehicle {
        path: dir.join(file),
        sound_ai: sound.map(Into::into),
        ..Default::default()
    };
    let (bus, silent) = (def("a.bus", Some("sound_AI.cfg")), def("b.bus", None));
    let (cfgs, mut plans) = (SoundCfgs::default(), SoundPlans::default());

    assert!(plans.get(&cfgs, &silent, false).unwrap().is_none());
    assert!(plans.get(&cfgs, &bus, true).unwrap().is_some());

    let mut plans = SoundPlans::default();
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    let plan = loop {
        if let Some(plan) = plans.get(&cfgs, &bus, false) {
            break plan;
        }
        assert!(std::time::Instant::now() < until);
        std::thread::sleep(std::time::Duration::from_millis(2));
    };
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(plan.unwrap().clips, [dir.join("engine.wav")]);
}
