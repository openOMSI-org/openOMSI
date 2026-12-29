//! Strollers on a long straight street, where everything ahead is in the player's view: some
//! are out when the drive begins, and later ones walk in too far off to be noticed.

use super::spawn::STROLL_IN_VIEW;
use super::stuck_tests::Bare;
use super::*;
use std::path::Path;

/// A straight pavement along y, 400 m to either side of the origin, in pieces of 20 m.
fn street() -> Network {
    let mut net = Network::default();
    for i in -20..20 {
        let y = i as f64 * 20.0;
        net.lanes.push(crate::traffic::LaneBuilder::polyline(
            vec![DVec3::new(6.0, y, 0.0), DVec3::new(6.0, y + 20.0, 0.0)],
            LaneKind::Sidewalk,
            2.5,
        ));
    }
    net.link(1.5);
    net
}

/// A driver at the origin looking along the street.
pub(super) fn driver(net: &Network, name: &str) -> PeopleSim {
    let mut sim = PeopleSim::new(Path::new("/nonexistent"), 200);
    let dir = std::env::temp_dir().join(format!("omsi-stroll-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("person.hum"), "[model]\nmodel.cfg\n").unwrap();
    std::fs::write(dir.join("model.cfg"), "").unwrap();
    sim.types
        .push(Arc::new(HumanType::load(&dir.join("person.hum")).unwrap()));
    std::fs::remove_dir_all(&dir).unwrap();
    sim.eye = Some(Eye::looking(DVec3::Z * 2.0, DVec3::Y, 50.0, 16.0 / 9.0));
    sim.ped = Some(PedNet::build(net));
    sim
}

#[test]
fn the_street_ahead_has_people_when_the_drive_begins() {
    let net = street();
    let mut sim = driver(&net, "begins");
    sim.density = 3.0; // enough of them that some always land ahead
    sim.populate_on_foot(&Bare::default(), &net, 1.0);
    let ahead = sim.people.iter().filter(|p| sim.seen(p.position)).count();
    assert!(ahead > 0, "nobody of {} in view", sim.people.len());
}

#[test]
fn later_strollers_come_in_far_ahead_and_never_close_by_in_view() {
    let net = street();
    let mut sim = driver(&net, "later");
    sim.populate_on_foot(&Bare::default(), &net, 1.0);
    let mut far = 0;
    for _ in 0..200 {
        sim.people.clear();
        sim.populate_on_foot(&Bare::default(), &net, 1.0);
        for p in sim.people.iter().filter(|p| sim.seen(p.position)) {
            let away = (p.position - sim.eye.unwrap().pos).length();
            assert!(away >= STROLL_IN_VIEW, "{away} m");
            far += 1;
        }
    }
    assert!(far > 0, "nobody ever came in ahead");
}

#[test]
fn strollers_left_behind_do_not_keep_the_street_ahead_empty() {
    let net = street();
    let mut sim = driver(&net, "behind");
    sim.populate_on_foot(&Bare::default(), &net, 1.0);
    let before = sim.people.len();
    for p in &mut sim.people {
        p.position = DVec3::new(6.0, -300.0, 0.0);
    }
    for _ in 0..20 {
        sim.populate_on_foot(&Bare::default(), &net, 1.0);
    }
    assert!(sim.people.len() > before);
    assert!(sim.people.len() <= sim.max_people / 2);
}

#[test]
fn a_street_that_was_empty_by_choice_does_not_fill_in_view_later() {
    let net = street();
    let mut sim = driver(&net, "density");
    sim.density = 0.0;
    sim.populate_on_foot(&Bare::default(), &net, 1.0);
    assert!(sim.people.is_empty());
    sim.density = 1.0;
    for _ in 0..200 {
        sim.people.clear();
        sim.populate_on_foot(&Bare::default(), &net, 1.0);
        for p in sim.people.iter().filter(|p| sim.seen(p.position)) {
            let away = (p.position - sim.eye.unwrap().pos).length();
            assert!(away >= STROLL_IN_VIEW, "{away} m");
        }
    }
}

/// Every player of an online session gets their own strollers, however many play.
#[test]
fn many_players_do_not_share_one_players_strollers() {
    let net = street();
    let mut sim = driver(&net, "online");
    sim.density = 5.0 / 3.0; // 14 strollers around each player
    let players: Vec<DVec3> = (0..12).map(|i| DVec3::X * (i as f64 * 1000.0)).collect();
    // (the same street for each of them, 1 km apart)
    for x in &players {
        let mut there = street();
        for lane in &mut there.lanes {
            let (a, b) = (lane.start() + *x, lane.end() + *x);
            *lane = crate::traffic::LaneBuilder::polyline(vec![a, b], LaneKind::Sidewalk, 2.5);
        }
        there.link(1.5);
        sim.ped = Some(PedNet::build(&there));
        sim.center = *x;
        for _ in 0..40 {
            sim.populate_on_foot(&Bare::default(), &there, 1.0);
        }
        let around = sim
            .people
            .iter()
            .filter(|p| (p.position - *x).length() < STROLL_RADIUS)
            .count();
        assert!(around >= 12, "{around} around the player at {x}");
    }
    assert!(sim.pool_used() <= sim.max_people);
}

/// With the pool full, nobody who just got off a bus is taken away for a new stroller.
#[test]
fn a_full_pool_takes_nobody_away_for_a_stroller() {
    let net = street();
    let mut sim = driver(&net, "full");
    sim.density = 3.0;
    sim.populate_on_foot(&Bare::default(), &net, 1.0);
    // all are left behind; three still stroll, the others just got off a bus
    let mut alighted = Vec::new();
    for (i, p) in sim.people.iter_mut().enumerate() {
        p.position = DVec3::new(6.0, -300.0, 0.0);
        if i >= 3 {
            p.state = State::Standing;
            alighted.push(p.id);
        }
    }
    // (somebody who got off is found first when the pool looks for a person to take)
    sim.people.reverse();
    sim.max_people = sim.people.len();
    assert!(sim.max_people >= 10);
    for _ in 0..20 {
        sim.populate_on_foot(&Bare::default(), &net, 1.0);
    }
    for id in alighted {
        assert!(sim.people.iter().any(|p| p.id == id), "{id} is gone");
    }
}
