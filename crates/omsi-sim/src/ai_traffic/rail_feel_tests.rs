//! What an AI tram tells its scripts of the track, and the signals behind a train's last cars.

use super::scenario_tests::{Fixture, traffic};
use super::*;
use crate::traffic::{LaneBuilder, LaneKey};
use omsi_map::ailists::SignalRoute;

/// Three rail lanes in a row, map ids 1 to 3, the middle one in a curve of `radius` m.
fn track(radius: f64) -> Network {
    let mut net = Network::default();
    let (mut at, mut heading) = (DVec3::ZERO, 0.0);
    for (k, r) in [0.0, radius, 0.0].into_iter().enumerate() {
        let mut lane = LaneBuilder::arc(at, heading, 80.0, r, 0.0, LaneKind::Rail, 1.435);
        lane.key = Some(LaneKey {
            tile: (0, 0),
            id: k as i64 + 1,
            path: 0,
        });
        let end;
        (end, heading) = crate::traffic::arc_point(at, heading, 80.0, r);
        at = end.extend(0.0);
        net.lanes.push(lane);
    }
    net.link(1.5);
    net
}

fn rail_vehicle(f: &Fixture) -> Arc<VehicleType> {
    let vars = "boogie_0_rot\nboogie_1_rot\nAxle_Steering_0_L\nboogie_0_invradius\n\
                boogie_1_invradius\nwire\n";
    std::fs::write(f.dir.join("vars.txt"), vars).unwrap();
    let osc = "{frame_ai}\n6 0 5 (M.V.GetHeightAbovePoint) (S.L.wire)\n{end}\n\
               {frame}\n6 0 5 (M.V.GetHeightAbovePoint) (S.L.wire)\n{end}\n";
    std::fs::write(f.dir.join("tram.osc"), osc).unwrap();
    let path = f.dir.join("tram.bus");
    std::fs::write(
        &path,
        "[type]\n2\n[boogies]\n5\n0\n[boundingbox]\n2.4\n14\n3\n0\n0\n1.5\n[model]\nmodel.cfg\n\
         [varnamelist]\n1\nvars.txt\n[script]\n1\ntram.osc\n",
    )
    .unwrap();
    Arc::new(VehicleType::load_ai(&f.dir, &path).unwrap())
}

fn put(t: &mut TrafficSim, ty: &Arc<VehicleType>, lane: usize, s: f32, speed: f32) -> usize {
    let vehicle = VehicleInstance::new(
        ty.clone(),
        crate::VehicleHost::new(crate::SimClock::default()),
    );
    let id = t.place_car(
        vehicle,
        LaneKind::Rail,
        lane,
        s,
        ty.clone(),
        1,
        None,
        None,
        Some(speed),
        None,
    );
    t.cars.iter().position(|c| c.id == id).unwrap()
}

/// A wire 7 m over the road.
struct Wire;

impl crate::rigid::Ground for Wire {
    fn probe(&self, _: f64, _: f64, _: f64) -> crate::rigid::GroundProbe {
        crate::rigid::GroundProbe {
            below: Some(0.0),
            above: Some(7.0),
        }
    }
}

#[test]
fn an_ai_trams_bogies_turn_with_the_curve() {
    let f = Fixture::new();
    let ty = rail_vehicle(&f);
    assert!(ty.def.is_rail());
    let turn = |radius: f64| {
        let mut t = traffic(&f, track(radius));
        let i = put(&mut t, &ty, 1, 40.0, 4.0);
        for _ in 0..10 {
            t.tick(0.05, None);
        }
        let v = &t.cars[i].vehicle;
        let get = |n: &str| v.var(n).unwrap_or_else(|| panic!("no {n}"));
        assert!((get("Axle_Steering_0_L") - get("boogie_0_rot").to_radians()).abs() < 1e-5);
        (
            get("boogie_0_rot"),
            get("boogie_1_rot"),
            get("boogie_0_invradius"),
        )
    };
    // to the right, 10 m between the bogies on a radius of 50 m: 5 / 50 rad each way
    let (front, rear, bend) = turn(50.0);
    assert!((front - 5.7).abs() < 1.0, "{front}");
    assert!((rear + 5.7).abs() < 1.0, "{rear}");
    assert!((bend.abs() - 0.02).abs() < 0.003, "{bend}");
    let (left, _, other) = turn(-50.0);
    assert!((left + 5.7).abs() < 1.0, "{left}");
    assert!(bend * other < 0.0, "{bend} {other}");
    let (straight, _, none) = turn(0.0);
    assert!(
        straight.abs() < 0.01 && none.abs() < 1e-5,
        "{straight} {none}"
    );
}

#[test]
fn an_ai_trams_script_finds_the_wire() {
    let f = Fixture::new();
    let ty = rail_vehicle(&f);
    let mut t = traffic(&f, track(0.0));
    let i = put(&mut t, &ty, 1, 40.0, 4.0);
    let read = |t: &mut TrafficSim| {
        for _ in 0..10 {
            t.tick(0.05, None);
        }
        t.cars[i].vehicle.var("wire").unwrap()
    };
    let nothing = read(&mut t);
    t.cars[i].vehicle.contact = Some(Arc::new(Wire));
    let wire = read(&mut t);
    assert!((wire - nothing).abs() > 0.5, "{nothing} {wire}");
    // and it is still on its rails, not standing on that ground
    assert!(t.cars[i].vehicle.position.z.abs() < 0.5);
}

#[test]
fn rail_at_looks_back_over_the_lanes_before_the_first_one() {
    let f = Fixture::new();
    let ty = rail_vehicle(&f);
    let mut t = traffic(&f, track(0.0));
    let i = put(&mut t, &ty, 1, 10.0, 0.0);
    let st = &t.cars[i].state;
    let at = |d: f32| st.rail_at(&t.net, d).map(|(l, s)| (l, s.round()));
    let s = st.s.round();
    assert_eq!(at(0.0), Some((1, s)));
    assert_eq!(at(-s - 20.0), Some((0, 60.0)));
    assert_eq!(at(-s - 200.0), None, "past the end of the track");
}

#[test]
fn a_signal_stays_at_stop_until_the_last_car_has_left_its_route() {
    let f = Fixture::new();
    let ty = rail_vehicle(&f);
    let mut t = traffic(&f, track(0.0));
    let routes = [SignalRoute {
        kind: 0,
        signal: (900, 0),
        entries: vec![[2, 0, 0, 0]],
        dist_signal: None,
        next_signal: None,
        speed_limit: None,
    }];
    // one train has its first car on the lane after the route, another comes up to the signal
    let ahead = put(&mut t, &ty, 2, 40.0, 0.0);
    let behind = put(&mut t, &ty, 0, 30.0, 0.0);
    for (car, lane) in [(ahead, 2), (behind, 0)] {
        t.cars[car].state.route = vec![0, 1, 2];
        t.cars[car].state.route_index = lane;
    }
    t.cars[ahead].tail = 60.0;
    let aspect = |t: &mut TrafficSim| t.signal_aspects(&routes, None).get(&900).copied();
    assert_eq!(aspect(&mut t), Some(0.0), "its last cars are on the route");
    t.cars[ahead].tail = 20.0;
    assert_eq!(aspect(&mut t), Some(1.0), "the route is clear");
}
