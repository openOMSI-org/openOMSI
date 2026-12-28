use super::*;
use crate::ai_traffic::lateral_tests::{Fixture, street, traffic};
use crate::ai_traffic::service_tests;
use crate::traffic::{LaneKind, Network};

/// A timetable's bus is put on the road a picture or two before its renders are made. Its
/// sign's text and pictures, drawn once, were handed out meanwhile and the bus drove with a
/// blank sign.
#[test]
fn a_bus_not_shown_yet_keeps_its_sign() {
    let dir = std::env::temp_dir().join(format!("openomsi-sign-kept-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("a.bus"),
        "[model]\nmodel.cfg\n[script]\n1\na.osc\n[stringvarnamelist]\n1\nstr.txt\n",
    )
    .unwrap();
    std::fs::write(dir.join("str.txt"), "Sign\n").unwrap();
    std::fs::write(dir.join("a.osc"), "{init}\n{end}\n").unwrap();
    std::fs::write(
        dir.join("model.cfg"),
        "[scripttexture]\n2\n2\n[texttexture]\nSign\nFont\n8\n8\n0\n255\n255\n255\n",
    )
    .unwrap();
    let ty = Arc::new(VehicleType::load_ai(&dir, &dir.join("a.bus")).unwrap());
    std::fs::remove_dir_all(&dir).unwrap();

    let host = crate::VehicleHost::new(crate::SimClock::default());
    let mut bus = crate::VehicleInstance::new(ty.clone(), host);
    bus.init_text_textures(&mut crate::texttex::FontLibrary::new(&dir), &|_| None);
    let sign = ty.program.str_var("Sign").unwrap();
    bus.state.str_vars[sign as usize] = "Piedade".into();
    bus.host.script_textures[0].put(0, 0, [255; 4]);

    let mut net = Network::default();
    net.lanes = vec![street(0.0, 0.0, 0.0, 100.0)];
    let mut t = traffic(&Fixture::new(), net);
    let kind = LaneKind::Street;
    t.place_car(bus, kind, 0, 10.0, ty, 1, None, None, None, None);

    let limits = LookLimits {
        displays_far: 200.0,
        skin_distance: 200.0,
        upload_budget: 1 << 20,
    };
    let (mut snap, mut sent) = (FrameSnapshot::default(), LookTracker::default());
    let mut picture = |shown: bool| {
        t.snapshot_into(&mut snap);
        snap.cars[0].shown = shown;
        t.snapshot_looks(&mut snap, &mut sent, &limits);
        let looks = snap.looks(&snap.cars[0])?;
        let sign = looks.str_changes.iter().any(|(_, s)| s == "Piedade");
        Some((sign, looks.text_uploads.len(), looks.script_uploads.len()))
    };
    assert_eq!(picture(false), None, "its renders are still to come");
    assert_eq!(picture(false), None, "made, but not shown yet");
    assert_eq!(picture(true), Some((true, 1, 1)), "the sign goes up");
    assert_eq!(picture(true), Some((false, 0, 0)), "once");
}

/// A bus whose renders are not made yet keeps what its sign shows: taken then, it was
/// lost, and the bus drove with a blank sign until its text changed (#5465).
#[test]
fn a_car_keeps_its_looks_until_it_can_be_drawn() {
    let f = service_tests::Fixture::new();
    let mut t = service_tests::road(&f);
    service_tests::add_car(&mut t, &f, 1, 100.0, 5.0);
    t.cars[0].vehicle.state.str_vars = vec!["Hauptbahnhof".into()];
    let limits = LookLimits {
        displays_far: 100.0,
        skin_distance: 100.0,
        upload_budget: 1 << 20,
    };
    let (mut out, mut tracker) = (FrameSnapshot::default(), LookTracker::default());
    let mut sent = |shown: bool, waits: bool| {
        t.snapshot_into(&mut out);
        (out.cars[0].shown, out.cars[0].waits) = (shown, waits);
        t.snapshot_looks(&mut out, &mut tracker, &limits);
        let looks = out.looks(&out.cars[0]);
        looks.map(|l| l.str_changes.clone())
    };
    assert_eq!(sent(true, true), None);
    assert_eq!(sent(false, false), None);
    assert_eq!(sent(true, false), Some(vec![(0, "Hauptbahnhof".into())]));
    assert_eq!(sent(true, false), Some(Vec::new()));
}
