//! Which button a wheelchair user asks for the stop with.

use super::*;
use std::sync::Arc;

/// A wheelchair user rings the wheelchair stop button where the bus has one
/// (`*_pcd_request`, the VIP6's), not the ordinary bell; anybody else the bell.
#[test]
fn a_wheelchair_user_rings_the_wheelchair_stop_button() {
    use super::ticket_hook_tests::{boarding, human_type, player_bus};
    let ty = human_type("pcd-stop");
    let world = crate::world_data::WorldData::default();
    let mut bus = player_bus("pcd-stop");
    bus.id = BusId::Ai(5);
    Arc::get_mut(&mut bus.cabin)
        .unwrap()
        .access_signals
        .pcd_triggers = vec!["vip6_pcd_request".to_string()];
    let buses = vec![bus];
    let bus_ix: HashMap<BusId, usize> = [(BusId::Ai(5), 0)].into_iter().collect();
    let mut h = PeopleSim::new(Path::new("/nonexistent"), 200);
    h.people = vec![
        boarding(&ty, 1, Task::SittingInBus),
        boarding(&ty, 2, Task::SittingInBus),
    ];
    h.people[0].carry = Carry::Wheelchair;
    h.people[1].carry = Carry::None;
    for i in 0..2 {
        let p = h.pax_mut(i).unwrap();
        p.bus = Some(BusId::Ai(5));
        p.inside = Some(BusId::Ai(5));
    }
    h.set_task(0, Task::InBusToExit, &buses, &bus_ix, &world);
    assert!(
        h.take_ai_stop_requests().is_empty(),
        "not the ordinary bell"
    );
    assert_eq!(
        h.take_ai_ramp_requests(),
        [(5, "vip6_pcd_request".to_string())]
    );
    // anybody else: the ordinary bell
    h.set_task(1, Task::InBusToExit, &buses, &bus_ix, &world);
    assert_eq!(h.take_ai_stop_requests(), vec![5]);
    assert!(h.take_ai_ramp_requests().is_empty());
}

/// A wheelchair only at a stop where a bus that takes it goes their way; the person is there
/// either way.
#[test]
fn nobody_waits_in_a_wheelchair_for_buses_without_a_ramp() {
    let (mut h, _) = pax_stops::brt_tests::setup("chair-served", None);
    let world = crate::world_data::WorldData::default();
    h.types = vec![h.people.remove(0).ty];
    h.belongings = true;
    let s = h.stops.get_mut(&42).unwrap();
    s.lines = vec![("Far".into(), ["Far".to_string()].into_iter().collect())];
    s.dests = vec![("Far".into(), 1.0)];
    let chair = (1..)
        .find(|id| Carry::pick(*id, 40.0, false) == Carry::Wheelchair)
        .unwrap();
    let mut waits = |accessible: bool, shows: &str| {
        let (_, mut bus) = pax_stops::brt_tests::setup("chair-served-bus", None);
        Arc::get_mut(&mut bus.cabin).unwrap().accessible = accessible;
        (bus.terminus, bus.takes) = (Some(shows.into()), Takes::Terminus);
        h.last_buses = Arc::new(vec![bus]);
        let s = h.stops.get_mut(&42).unwrap();
        s.taken = vec![false];
        s.spots = vec![WaitSpot {
            pos: s.pos,
            face: 0.0,
            height: 0.0,
        }];
        h.next_id = chair;
        let i = h.spawn_waiting(&world, 42).expect("somebody waits");
        h.people.remove(i).carry
    };
    assert_eq!(waits(false, "Far"), Carry::None);
    assert_eq!(waits(true, "Elsewhere"), Carry::None);
    assert_eq!(waits(true, "Far"), Carry::Wheelchair);
}
