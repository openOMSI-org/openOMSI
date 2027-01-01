use super::*;

fn fixture(tag: &str) -> (PeopleSim, BusNow, Arc<HumanType>) {
    let dir = std::env::temp_dir().join(format!("omsi-driver-swap-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("test.bus"),
        "[model]\nmodel.cfg\n[passengercabin]\ncabin.cfg\n[paths]\npaths.cfg\n",
    )
    .unwrap();
    std::fs::write(dir.join("model.cfg"), "").unwrap();
    std::fs::write(
        dir.join("paths.cfg"),
        "[pathpnt]\n1.1\n4\n0.4\n[pathpnt]\n1.1\n-3\n0.4\n",
    )
    .unwrap();
    std::fs::write(dir.join("cabin.cfg"), "[entry]\n0\n[exit]\n1\n").unwrap();
    std::fs::write(dir.join("person.hum"), "[model]\nmodel.cfg\n").unwrap();
    let ty = Arc::new(crate::VehicleType::load(&dir, &dir.join("test.bus")).unwrap());
    let human_ty = Arc::new(HumanType::load(&dir.join("person.hum")).unwrap());
    let mut vehicle = VehicleInstance::new(ty, crate::VehicleHost::new(Default::default()));
    let mut people = PeopleSim::new(&dir, 0);
    people.set_cabin(&mut vehicle);
    let cabin = people.cabin_for(&vehicle).unwrap();
    std::fs::remove_dir_all(&dir).ok();
    let bus = BusNow {
        id: BusId::Ai(7),
        cabin,
        pos: DVec3::new(0.0, 0.0, 0.0),
        rot: Mat4::IDENTITY,
        heading: 0.0,
        speed: 0.0,
        entry_open: vec![false],
        exit_open: vec![false],
        ramp_ready: true,
        ramp_doors_ready: Vec::new(),
        ramp_anchor: None,
        lift_at: None,
        walk_open: None,
        interior: 0.0,
        air: CabinAir::default(),
        half: DVec2::new(1.25, 6.0),
        centre: DVec2::ZERO,
        accel: DVec2::ZERO,
        trailers: Vec::new(),
        terminus: None,
        takes: Takes::Nobody,
        next_stop: None,
        places_off: Vec::new(),
        served: Some(42),
        route: None,
    };
    (people, bus, human_ty)
}

fn avatar(ty: &Arc<HumanType>, pos: DVec3, vel: DVec2, place: Place) -> Person {
    Person {
        id: 1,
        ty: ty.clone(),
        variant: 0,
        base_variant: 0,
        position: pos,
        heading: 0.0,
        lheading: 0.0,
        place,
        vel,
        pace: 1.4,
        activity: Activity::Stand,
        anim: OmsiAnim::default(),
        state: State::Idle,
        t_state: 0.0,
        interior: 0.0,
        tilt: Mat4::IDENTITY,
        age: 35.0,
        stuck: 0.0,
        ghost: 0.0,
        stuck_total: 0.0,
        car_wait: 0.0,
        detour: 0.0,
        detour_side: 0.0,
        why: "",
        puppet: Some(Puppet {
            mode: PuppetMode::Avatar,
        }),
        remote: false,
        carry: Default::default(),
    }
}

#[test]
fn waiting_player_avatar_requests_entry_on_stopped_ai_bus() {
    let (mut people, mut bus, ty) = fixture("entry-req");
    let door = bus.world(bus.cabin.entries[0].outside);
    let cases = [
        (
            door + DVec3::new(1.5, 0.0, 0.0),
            DVec2::ZERO,
            false,
            0.0,
            true,
        ),
        (
            door + DVec3::new(1.5, 0.0, 0.0),
            DVec2::ZERO,
            true,
            0.0,
            false,
        ),
        (
            door + DVec3::new(1.5, 0.0, 0.0),
            DVec2::new(1.2, 0.0),
            false,
            0.0,
            false,
        ),
        (
            door + DVec3::new(1.5, 0.0, 0.0),
            DVec2::ZERO,
            false,
            3.0,
            false,
        ),
        (
            door + DVec3::new(12.0, 0.0, 0.0),
            DVec2::ZERO,
            false,
            0.0,
            false,
        ),
    ];
    for (pos, vel, open, speed, want) in cases {
        bus.entry_open = vec![open];
        bus.speed = speed;
        people.pax_req.insert(bus.id, (vec![false], vec![false]));
        people.people = vec![avatar(&ty, pos, vel, Place::Ground)];
        people.avatar_stop_entry_requests(&[bus.clone()]);
        assert_eq!(people.pax_req[&bus.id].0[0], want);
    }
}

#[test]
fn approaching_player_avatar_holds_open_ai_bus_door() {
    let (mut people, mut bus, ty) = fixture("hold");
    let door = bus.world(bus.cabin.entries[0].outside);
    let near = door + DVec3::new(3.0, 0.0, 0.0);
    let cases = [
        (near, DVec2::new(-1.4, 0.0), true, vec![(7, Some(42), 2.5)]),
        (near, DVec2::new(1.4, 0.0), true, vec![]),
        (near, DVec2::ZERO, true, vec![]),
        (near, DVec2::new(-1.4, 0.0), false, vec![]),
    ];
    for (pos, vel, open, want) in cases {
        bus.entry_open = vec![open];
        people.people = vec![avatar(&ty, pos, vel, Place::Ground)];
        let mut holds = Vec::new();
        people.avatar_door_holds(&[bus.clone()], &mut holds);
        assert_eq!(holds, want);
    }
}

#[test]
fn driver_swap_ray_hits_seated_box_within_reach() {
    let seat = DVec3::new(-0.8, 4.5, 1.0);
    assert!(ray_hits_driver(
        seat,
        0.0,
        DVec3::new(0.5, 4.5, 1.3),
        DVec3::new(-1.0, 0.0, 0.0),
        2.8,
    ));
    assert!(!ray_hits_driver(
        seat,
        0.0,
        DVec3::new(3.0, 4.5, 1.3),
        DVec3::new(-1.0, 0.0, 0.0),
        2.8,
    ));
    assert!(!ray_hits_driver(
        seat,
        0.0,
        DVec3::new(0.5, 4.5, 1.3),
        DVec3::new(1.0, 0.0, 0.0),
        2.8,
    ));
    assert!(ray_hits_driver(
        seat,
        90.0,
        DVec3::new(-0.8, 6.0, 1.2),
        DVec3::new(0.0, -1.0, 0.0),
        2.8,
    ));
}
