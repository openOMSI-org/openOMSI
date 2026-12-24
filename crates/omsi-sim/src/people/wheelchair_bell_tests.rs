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
