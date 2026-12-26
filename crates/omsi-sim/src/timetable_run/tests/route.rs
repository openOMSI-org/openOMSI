//! The route helpers: bays, and where a bus is on a partly loaded route.

use super::*;

#[test]
fn off_centre_bounding_boxes_align_the_physical_flank_on_either_side() {
    let mut bus = script_test_vehicle("{frame}\n{end}\n", "", "");
    let ty = std::sync::Arc::get_mut(&mut bus.ty).unwrap();
    ty.def.bounding_box = Some([2.5, 12.0, 3.0, 0.6, 0.0, 1.5]);
    let right = bay_for(4.0, ty, false, false, 0.0);
    assert!((right + 0.6 + 1.25 - 4.3).abs() < 1e-5);
    let left = bay_for(-4.0, ty, false, false, 1.0);
    assert!((left + 0.6 - 1.25 + 4.3).abs() < 1e-5);
    assert_eq!(bay_for(4.0, ty, true, false, 0.0), 0.0);
}

#[test]
fn bay_alignment_follows_the_platform_side_without_moving_rail_vehicles() {
    let bus = script_test_vehicle("{frame}\n{end}\n", "", "");
    let ty = &bus.ty;
    assert!((bay_for(4.0, ty, false, false, 0.0) - 3.05).abs() < 1e-5);
    assert!((bay_for(-4.0, ty, false, false, 1.0) + 3.05).abs() < 1e-5);
    assert!((bay_for(-4.0, ty, false, true, 0.0) + 3.05).abs() < 1e-5);
    assert!((bay_for(4.0, ty, false, true, 1.0) - 3.05).abs() < 1e-5);
    for hand in [false, true] {
        assert!((bay_for(-4.0, ty, false, hand, 2.0) + 3.05).abs() < 1e-5);
        assert!((bay_for(4.0, ty, false, hand, 2.0) - 3.05).abs() < 1e-5);
        for side in [0.0, 1.0, 2.0] {
            assert_eq!(bay_for(-4.0, ty, true, hand, side), 0.0);
            assert_eq!(bay_for(f32::NAN, ty, false, hand, side), 0.0);
        }
    }
}

#[test]
fn distant_or_opposite_side_stop_does_not_pull_bus_across_platform() {
    let bus = script_test_vehicle("{frame}\n{end}\n", "", "");
    let ty = &bus.ty;
    assert_eq!(bay_for(-14.7, ty, false, false, 0.0), 0.0);
    assert_eq!(bay_for(14.7, ty, false, false, 0.0), 0.0);
    assert_eq!(bay_for(-4.0, ty, false, false, 0.0), 0.0);
    assert_eq!(bay_for(4.0, ty, false, false, 1.0), 0.0);
    assert_eq!(bay_for(-4.0, ty, false, false, 2.0), -3.05);
}

#[test]
fn where_a_bus_is_on_a_partly_loaded_route() {
    let key = |id: i64| {
        Some(LaneKey {
            tile: (0, 0),
            id,
            path: 0,
        })
    };
    let legs = [0, 0, 1, 1, 1, 2];
    let steps: Vec<Step> = legs
        .iter()
        .enumerate()
        .map(|(i, &leg)| Step {
            key: key(i as i64),
            leg,
            length: 0.0,
        })
        .collect();
    let slots = [
        Slot::Lane(10),
        Slot::Lane(11),
        Slot::Lane(12),
        Slot::Waiting,
        Slot::Lane(14),
        Slot::Absent,
    ];
    let est = [100.0, 100.0, 50.0, 70.0, 50.0, 0.0];
    // a layover bus stands at the start
    assert_eq!(step_at(&steps, &slots, &est, 0, 0.0), Some((0, 0.0)));
    // 17 m into leg 1: on its first lane, whose part of the route ends at the gap
    let (at, off) = step_at(&steps, &slots, &est, 1, 0.1).unwrap();
    assert!(at == 2 && (off - 17.0).abs() < 1e-9, "{at} {off}");
    assert_eq!(section_around(&slots, 2), (0, 3));
    // half way: on the step still to come - the bus has to wait
    assert_eq!(step_at(&steps, &slots, &est, 1, 0.5), Some((3, 35.0)));
    // near the end of the leg: after the gap
    let (at, off) = step_at(&steps, &slots, &est, 1, 0.9).unwrap();
    assert_eq!(at, 4);
    assert!((off - 33.0).abs() < 1e-9);
    assert_eq!(section_around(&slots, 4), (4, 6));
    // a leg of absent steps only, and a leg without steps: past the end
    assert_eq!(step_at(&steps, &slots, &est, 2, 0.5), None);
    assert_eq!(step_at(&steps, &slots, &est, 3, 0.5), None);
    // a leg without a station link: at the start of the next leg
    let steps2: Vec<Step> = [0, 2, 2]
        .iter()
        .enumerate()
        .map(|(i, &leg)| Step {
            key: key(i as i64),
            leg,
            length: 0.0,
        })
        .collect();
    let slots2 = [Slot::Lane(1), Slot::Absent, Slot::Lane(3)];
    assert_eq!(
        step_at(&steps2, &slots2, &[10.0, 0.0, 10.0], 1, 0.5),
        Some((2, 0.0))
    );
    assert_eq!(section_around(&slots2, 2), (0, 3));
}

#[test]
fn bays() {
    // the stop's box offset is kept as it is until the vehicle is known
    for lat in [0.0, 2.0, -4.0] {
        assert_eq!(bay_offset(lat), lat);
    }
}

#[test]
fn a_docking_bus_stops_short_of_a_kerb_but_pulls_into_a_bay() {
    use crate::ai_traffic::bus_service::{Stop, kerb::fit_stop};
    use crate::traffic::{LaneBuilder, LaneKind, Network};
    use glam::DVec3;

    let bus = script_test_vehicle("{frame}\n{end}\n", "", "");
    let ty = &bus.ty;
    let net = Network {
        lanes: vec![LaneBuilder::polyline(
            vec![DVec3::ZERO, DVec3::new(100.0, 0.0, 0.0)],
            LaneKind::Street,
            3.0,
        )],
        ..Default::default()
    };
    // The box 4 m off a 3 m lane: Omsi.exe's alignment puts the bus's flank 0.3 m past it.
    let mut stops = [(0, 50.0, 4.0, 0.0, 42, 0.0)];
    place_stops(&net, &[0], 0, &mut stops, ty, false);
    assert!((stops[0].2 - 3.05).abs() < 1e-5, "bay {:.2}", stops[0].2);
    let stop = Stop::from_tuple(stops[0]);
    // The pole behind the pavement, the kerb at the lane's edge: the bus's 2.5 m body
    // stays on the lane instead of climbing the kerb (#3728).
    let kerb_at = |edge: f64| {
        move |_x: f64, y: f64, _top: f64| crate::rigid::GroundProbe {
            below: Some(if y.abs() > edge { 0.12 } else { 0.0 }),
            above: None,
        }
    };
    let room = 1.5 - 1.25 - 0.2;
    let bay = fit_stop(&stop, &[0], &net, ty, &kerb_at(1.5)).unwrap();
    assert!(
        (bay - room).abs() < 1e-5,
        "the bus docked {bay:.2} m off its lane"
    );
    // A bay at road level beside the lane: the bus pulls into it (#4911).
    let bay = fit_stop(&stop, &[0], &net, ty, &kerb_at(4.7)).unwrap();
    assert!(
        (bay - 3.05).abs() < 1e-5,
        "the bus stopped {bay:.2} m off its lane"
    );
}

#[test]
fn the_room_in_the_lane_is_measured_from_the_flank_facing_the_stop() {
    let bus = script_test_vehicle("{frame}\n{end}\n", "", "");
    // A lane too narrow for the bus leaves no room; without a usable width there is no limit.
    assert_eq!(flank_and_room(3.05, &bus.ty, 2.0).1, 0.0);
    assert_eq!(flank_and_room(3.05, &bus.ty, 0.0).1, f32::INFINITY);
    let mut bus = bus;
    std::sync::Arc::get_mut(&mut bus.ty)
        .unwrap()
        .def
        .bounding_box = Some([2.5, 12.0, 3.0, 0.6, 0.0, 1.5]);
    // On a 5 m lane the right flank (1.85 m from the origin) has 0.45 m of room,
    // the left flank (0.65 m) has 1.65 m, after the kerb clearance.
    let (flank, room) = flank_and_room(3.65, &bus.ty, 5.0);
    assert!((flank - 1.85).abs() < 1e-5 && (room - 0.45).abs() < 1e-5);
    let (flank, room) = flank_and_room(-3.65, &bus.ty, 5.0);
    assert!((flank - 0.65).abs() < 1e-5 && (room - 1.65).abs() < 1e-5);
}

#[test]
fn brt_authored_track_projection_keeps_bays_and_platform_guards() {
    use crate::traffic::{LaneBuilder, LaneKind, Network};
    use glam::DVec3;
    let bus = script_test_vehicle("{frame}\n{end}\n", "", "");
    for radius in [-40.0, 40.0] {
        for left_hand in [false, true] {
            let net = Network {
                lanes: vec![LaneBuilder::arc(
                    DVec3::ZERO,
                    0.0,
                    60.0,
                    radius,
                    0.0,
                    LaneKind::Street,
                    3.0,
                )],
                left_hand,
                ..Default::default()
            };
            let (point, heading) = net.lanes[0].at(30.0);
            let h = (heading as f64).to_radians();
            let right = DVec3::new(h.cos(), -h.sin(), 0.0);
            for offset in [-14.0, -4.0, 4.0, 14.0] {
                for side in [0.0, 1.0, 2.0] {
                    let (ri, s, lat) = project_stop(
                        &net,
                        &[0, 0],
                        point + right * offset,
                        Some(25.0),
                        0,
                        side,
                        StopRoute::Track(1),
                    )
                    .unwrap();
                    assert_eq!(ri, 1, "do not replace the authored repeated track visit");
                    assert!((s - 30.0).abs() < 0.5);
                    let mut stops = [(ri, s, bay_offset(lat), 0.0, 42, side)];
                    place_stops(&net, &[0, 0], 0, &mut stops, &bus.ty, false);
                    let left = if side == 2.0 {
                        lat < 0.0
                    } else {
                        left_hand != (side == 1.0)
                    };
                    if lat.abs() > 8.0 || (left && lat > 0.3) || (!left && lat < -0.3) {
                        assert_eq!(
                            stops[0].2, 0.0,
                            "never follow a distant/opposite platform box"
                        );
                    } else {
                        assert!(stops[0].2.abs() > 2.0, "retain conventional authored bays");
                    }
                }
            }
        }
    }
}
