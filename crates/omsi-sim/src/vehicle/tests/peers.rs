use super::super::tests::coupling_test_type;
use super::*;
use crate::host::VehicleHost;
use std::sync::Arc;

const BOX: [f32; 6] = [2.5, 12.0, 3.0, 0.0, 0.0, 1.5];

fn bus(rigid: bool) -> VehicleInstance {
    let mut ty = coupling_test_type(None);
    let def = &mut Arc::get_mut(&mut ty).unwrap().def;
    def.bounding_box = Some(BOX);
    def.rolling_resistance = 0.0;
    let mut v = VehicleInstance::new(ty, VehicleHost::new(Default::default()));
    v.physics.mass_kg = 10_000.0;
    if rigid {
        v.enable_rigid_body();
        v.rigid.as_mut().unwrap().mass = 10_000.0;
    }
    v
}

fn forward(v: &VehicleInstance) -> f32 {
    v.rigid.as_ref().map_or(v.physics.speed, |rb| rb.velocity.y)
}

fn standing(y: f64, player: u32) -> Obb {
    peer_box(
        Obb::from_box(BOX, DVec3::new(0.0, y, 0.0), 0.0),
        DVec2::ZERO,
        10_000.0,
        player,
    )
}

#[test]
fn running_into_a_player_is_an_accident_once() {
    for rigid in [false, true] {
        let mut v = bus(rigid);
        v.set_speed(10.0);
        v.peers.boxes = vec![standing(12.2, 7)];
        for _ in 0..4 {
            v.step_physics(1.0 / 30.0);
        }
        let hits = v.take_peer_hits();
        assert_eq!(hits.len(), 1, "rigid {rigid}: {hits:?}");
        assert_eq!(hits[0].0, 7);
        assert!(hits[0].1.energy > 1000.0 && hits[0].1.push.y > 0.9);
        assert!(v.take_dynamic_impacts().is_empty());
        assert_eq!(v.crashes, 1);
        assert!(v.last_crash > 1000.0);
    }
}

#[test]
fn a_settled_accident_stops_the_bus_and_does_no_more_harm() {
    for rigid in [false, true] {
        let mut v = bus(rigid);
        v.set_speed(10.0);
        v.peers.boxes = vec![standing(12.2, 7)];
        v.peers.settled = vec![7];
        for _ in 0..20 {
            v.step_physics(1.0 / 30.0);
        }
        assert_eq!(v.crashes, 0, "rigid {rigid}");
        assert!(v.take_peer_hits().is_empty());
        assert!(v.position.y < 1.0, "rigid {rigid}: {}", v.position.y);
    }
}

#[test]
fn a_bus_run_into_leaves_the_accident_to_the_one_that_did_it() {
    for rigid in [false, true] {
        // (behind the bus and coming on, head on at the same speed)
        for (v0, y, coming, crashes) in [(0.0, -11.9, 10.0, 0), (8.0, 12.2, -8.0, 1)] {
            let mut v = bus(rigid);
            v.set_speed(v0);
            let mut other = standing(y, 7);
            other.velocity = DVec2::new(0.0, coming);
            v.peers.boxes = vec![other];
            for _ in 0..4 {
                v.step_physics(1.0 / 30.0);
            }
            assert_eq!(v.crashes, crashes, "rigid {rigid} v0 {v0}");
            assert_eq!(v.take_peer_hits().len() as u32, crashes);
        }
    }
}

#[test]
fn a_struck_bus_is_thrown_once_to_the_speed_they_part_at() {
    let blow = Blow {
        point: DVec3::new(0.0, -6.0, 1.0),
        push: DVec3::Y,
        speed: 10.0,
        before: 0.0,
        mass: 10_000.0,
    };
    for rigid in [false, true] {
        let mut v = bus(rigid);
        v.thrown_by(&blow);
        assert!((forward(&v) - 6.0).abs() < 0.1, "{}", forward(&v));
        v.thrown_by(&blow);
        assert!((forward(&v) - 6.0).abs() < 0.1, "{}", forward(&v));
        // head on: it came at 5 m/s and its own step has stopped it already
        let mut v = bus(rigid);
        v.thrown_by(&Blow {
            before: -5.0,
            ..blow
        });
        assert!((forward(&v) - 1.0).abs() < 0.1, "{}", forward(&v));
    }
}

#[test]
fn a_blow_dents_the_struck_side() {
    let mut v = bus(false);
    v.heading = 90.0;
    v.position = DVec3::new(100.0, 200.0, 0.0);
    // (its rear is to the west; the point is outside the box, where the copy stood)
    v.dented_by(DVec3::new(92.0, 200.0, 1.0), DVec3::X, 5.0, 50_000.0);
    assert_eq!(v.crashes, 1);
    assert!(
        (v.host.coll_pos[1] + 6.0).abs() < 0.01,
        "{:?}",
        v.host.coll_pos
    );
    assert_eq!(v.last_impact, 50_000.0);
}
