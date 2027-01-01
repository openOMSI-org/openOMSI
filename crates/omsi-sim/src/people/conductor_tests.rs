use super::entry_doors::EntryDoors;
use super::ticket_hook_tests::{boarding, human_type};
use super::*;

fn ticket_pack() -> omsi_content::tickets::TicketPack {
    let t = |name: &str, value: f32| omsi_content::tickets::Ticket {
        name: name.into(),
        age_min: 14,
        age_max: 200,
        value,
        probability: 1.0,
        ..Default::default()
    };
    omsi_content::tickets::TicketPack {
        tickets: vec![t("Single", 2.7)],
        ticketbuy_prop: 1.0,
        stamper_prop: 0.0,
        ..Default::default()
    }
}

fn make_bus(tag: &str, id: BusId, with_sale: bool, front_button: bool) -> (PeopleSim, BusNow) {
    let dir = std::env::temp_dir().join(format!("omsi-conductor-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let sale = if with_sale {
        "[ticket_sale]\n3\n0\n4\n1\n\n[ticket_sale_money_point]\n0\n4\n0.9\n0\n0.5\n\n"
    } else {
        ""
    };
    let button = if front_button { "{withbutton}\n" } else { "" };
    std::fs::write(
        dir.join("test.bus"),
        "[boundingbox]\n2.5\n12\n3\n0\n0\n1.5\n\n[passengercabin]\ncabin.cfg\n\n[paths]\npaths.cfg\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("paths.cfg"),
        "[pathpnt]\n-1.1\n4\n0.5\n\n[pathpnt]\n-1.1\n0\n0.5\n\n[pathpnt]\n-1.1\n-4\n0.5\n\n[pathpnt]\n0\n4\n0.5\n\n[pathlink]\n0\n1\n\n[pathlink]\n1\n2\n\n[pathlink]\n0\n3\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("cabin.cfg"),
        format!(
            "[entry]\n0\n{button}\n[entry]\n1\n{{noticketsale}}\n\n[exit]\n2\n\n{sale}[passpos]\n-0.5\n-4\n0.9\n0.45\n0\n"
        ),
    )
    .unwrap();
    let def = omsi_vehicle::Vehicle::load(&dir.join("test.bus")).unwrap();
    let cabin = Arc::new(Cabin::load_train(&[(&def, Vec3::ZERO, f32::INFINITY, false)]).unwrap());
    std::fs::remove_dir_all(&dir).ok();

    let ty = human_type(&format!("conductor-{tag}"));
    let mut h = PeopleSim::new(Path::new("/nonexistent"), 200);
    h.tickets = Some(Arc::new(ticket_pack()));
    h.boarding = "pay".into();
    let mut person = boarding(&ty, 1, Task::WalkingToBus);
    if let State::Pax(pax) = &mut person.state {
        pax.stop = Some(42);
        pax.bus = Some(id);
        pax.pos = DVec3::new(-3.0, -4.0, 0.0);
        pax.seat = Some(0);
    }
    h.people.push(person);
    h.stops.insert(
        42,
        PaxStop {
            name: "Kerb".into(),
            alias: String::new(),
            pos: DVec3::new(-4.0, 0.0, 0.0),
            heading: 0.0,
            side: 1,
            gather: DVec3::new(-3.0, 1.0, 0.0),
            spots: Vec::new(),
            taken: Vec::new(),
            enter_max: 1.0,
            enter_min: 0.0,
            length: 30.0,
            lane: None,
            was_near: false,
            near: false,
            out_of_reach: 0.0,
            clock_ms: 0.0,
            want: 0,
            factor: 1.0,
            buses: Vec::new(),
            dests: Vec::new(),
            lines: Vec::new(),
        },
    );
    let bus = BusNow {
        id,
        cabin,
        pos: DVec3::ZERO,
        rot: Mat4::IDENTITY,
        heading: 0.0,
        speed: 0.0,
        entry_open: vec![true, true],
        exit_open: vec![true],
        ramp_ready: true,
        ramp_doors_ready: Vec::new(),
        ramp_anchor: None,
        lift_at: None,
        walk_open: None,
        interior: 1.0,
        air: CabinAir::default(),
        half: DVec2::new(1.25, 6.0),
        centre: DVec2::ZERO,
        accel: DVec2::ZERO,
        trailers: Vec::new(),
        terminus: None,
        takes: Takes::Terminus,
        next_stop: Some(RequestStop {
            id: 42,
            name: "Kerb".into(),
            alias: String::new(),
            pos: DVec3::new(-4.0, 0.0, 0.0),
        }),
        places_off: Vec::new(),
        served: Some(42),
        route: None,
    };
    (h, bus)
}

fn door_chosen(h: &mut PeopleSim, bus: &BusNow) -> Option<usize> {
    let bus_ix: HashMap<BusId, usize> = [(bus.id, 0)].into_iter().collect();
    h.choose_entry(0, std::slice::from_ref(bus), &bus_ix);
    let p = h.pax(0).unwrap();
    p.access_door_point
        .or_else(|| p.door.and_then(|d| bus.cabin.entries.get(d)?.point))
}

#[test]
fn conductor_defaults_off() {
    let h = PeopleSim::new(Path::new("/nonexistent"), 200);
    assert!(!h.conductor);
}

#[test]
fn conductor_boards_ticket_buyers_through_all_open_doors() {
    let (mut h, mut bus) = make_bus("doors", BusId::Player, true, true);
    assert_eq!(door_chosen(&mut h, &bus), Some(0));

    h.conductor = true;
    h.entry_doors = EntryDoors::First;
    h.pax_mut(0).unwrap().pos = DVec3::new(-3.0, -4.0, 0.0);
    assert_eq!(door_chosen(&mut h, &bus), Some(2));
    h.pax_mut(0).unwrap().pos = DVec3::new(-3.0, 0.0, 0.0);
    assert_eq!(door_chosen(&mut h, &bus), Some(1));
    h.pax_mut(0).unwrap().pos = DVec3::new(-3.0, 4.0, 0.0);
    assert_eq!(door_chosen(&mut h, &bus), Some(0));

    bus.entry_open = vec![false, true];
    bus.exit_open = vec![true];
    h.pax_mut(0).unwrap().pos = DVec3::new(-3.0, 4.0, 0.0);
    assert_eq!(door_chosen(&mut h, &bus), Some(1));

    bus.entry_open = vec![false, false];
    bus.exit_open = vec![false];
    h.pax_mut(0).unwrap().pos = DVec3::new(-3.0, -4.0, 0.0);
    assert_eq!(door_chosen(&mut h, &bus), Some(2));
}

#[test]
fn conductor_collects_fares_without_driver_desk() {
    for (tag, with_sale, no_ticket) in [
        ("sale-ticket", true, false),
        ("nosale-ticket", false, false),
        ("nosale-noticket", false, true),
    ] {
        let (mut h, bus) = make_bus(tag, BusId::Player, with_sale, false);
        h.conductor = true;
        h.no_ticket = no_ticket;
        let (tk, id) = h.decide_pax_ticket(0, &bus);
        assert_eq!((tk, id), (TICKET_BUY, 1));
        h.new_ticket(0, tk, id, 2.7, true);
        let bus_ix: HashMap<BusId, usize> = [(BusId::Player, 0)].into_iter().collect();
        let world = crate::world_data::WorldData::default();
        h.set_task(
            0,
            Task::InBusToPlace,
            std::slice::from_ref(&bus),
            &bus_ix,
            &world,
        );
        let p = h.pax(0).unwrap();
        assert_eq!(p.ticket, TICKET_NONE);
        assert_eq!(p.pt_target, Some(2));
        assert!((h.ticket_cash - 2.7).abs() < 1e-6);
        assert_eq!((h.boarded, h.served), (1, 1));
        assert_eq!((h.ticket_requests, h.ticket_points), (0, 0));
        assert!(h.desk_busy.is_none());
        assert!(h.request.is_none());
        assert!(h.paid.is_none());
        assert!(h.change_due.is_none());
        assert!(h.take_sale_events().is_empty());
        assert!(h.bodies.ops.is_empty());
        if no_ticket {
            assert_eq!((h.tickets_sold, h.fares_no_ticket), (0, 1));
            assert!(h.take_sales().is_empty());
        } else {
            assert_eq!((h.tickets_sold, h.fares_no_ticket), (1, 0));
            assert_eq!(h.take_sales(), vec![("Single".to_string(), 2.7)]);
        }
    }

    let (mut h, bus) = make_bus("walk", BusId::Player, false, false);
    h.conductor = true;
    h.boarding = "walk".into();
    assert_eq!(h.decide_pax_ticket(0, &bus), (TICKET_NONE, 0));
}

#[test]
fn conductor_enabled_mid_drive_collects_and_ignores_ai_buses() {
    let (mut h, bus) = make_bus("mid", BusId::Player, true, false);
    let bus_ix: HashMap<BusId, usize> = [(BusId::Player, 0)].into_iter().collect();
    let world = crate::world_data::WorldData::default();
    let p = h.pax_mut(0).unwrap();
    p.inside = Some(BusId::Player);
    p.task = Task::InBusToPlace;
    p.pt = Some(2);
    p.pt_target = Some(3);
    p.st = 5;
    p.sub = 0;

    h.conductor = true;
    let mut taken = false;
    h.task_to_place(
        0,
        0.0,
        std::slice::from_ref(&bus),
        &bus_ix,
        &world,
        None,
        &mut taken,
    );
    assert!(!taken);
    assert_eq!(h.pax(0).unwrap().ticket, TICKET_NONE);
    assert_eq!(h.pax(0).unwrap().pt_target, Some(2));
    assert_eq!(h.tickets_sold, 1);
    assert!((h.ticket_cash - 2.7).abs() < 1e-6);

    let ai_id = BusId::Ai(9);
    let (mut h, ai_bus) = make_bus("ai", ai_id, false, false);
    h.conductor = true;
    assert_eq!(h.decide_pax_ticket(0, &ai_bus), (TICKET_NONE, 0));
    let bus_ix: HashMap<BusId, usize> = [(ai_id, 0)].into_iter().collect();
    let p = h.pax_mut(0).unwrap();
    p.inside = Some(ai_id);
    p.task = Task::InBusToPlace;
    p.ticket = TICKET_BUY;
    p.pt = Some(2);
    p.pt_target = Some(3);
    p.st = 5;
    p.sub = 0;
    let mut taken = false;
    h.task_to_place(
        0,
        0.0,
        std::slice::from_ref(&ai_bus),
        &bus_ix,
        &world,
        None,
        &mut taken,
    );
    assert_eq!((h.tickets_sold, h.boarded), (0, 0));
}
