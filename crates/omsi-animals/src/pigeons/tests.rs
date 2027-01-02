use super::*;
use crate::town::{DT, Town, eye};

fn run(all: &mut Pigeons, seconds: f32, wanted: usize, dangers: &[Danger]) {
    for _ in 0..(seconds / DT) as usize {
        let m = Moment {
            dt: DT,
            eye: eye(),
            dangers,
        };
        all.step(&m, &Town, wanted);
        for b in all.birds() {
            assert!(b.at.is_finite() && b.heading.is_finite());
            assert!(!Town.covered(b.at), "in a house at {}", b.at);
            assert!(b.at.z > 29.99, "under the ground at {}", b.at);
        }
    }
}

fn settled() -> Pigeons {
    let mut all = Pigeons::default();
    run(&mut all, 30.0, 2, &[]);
    assert_eq!(all.flocks.len(), 2);
    assert!(all.birds().all(|b| !b.flying()));
    all
}

#[test]
fn flocks_sit_off_the_carriageway_and_never_outgrow_their_number() {
    let mut all = Pigeons::default();
    run(&mut all, 120.0, 3, &[]);
    assert!((6..=MOST).contains(&all.birds().count()));
    for b in all.birds().filter(|b| !b.flying()) {
        assert!(Town.pavement(b.at), "on the street at {}", b.at);
    }
}

#[test]
fn a_bus_that_comes_near_sends_the_whole_flock_off_and_it_lands_elsewhere() {
    let mut all = settled();
    let home = all.flocks[0].home;
    let many = all.flocks[0].birds.len();
    let bus = Danger {
        from: home - DVec3::X * 9.0,
        to: home + DVec3::X * 9.0,
        radius: 3.0,
    };
    run(&mut all, 1.5, 2, &[bus]);
    assert!(all.flocks[0].birds.iter().all(|b| b.flying()));
    run(&mut all, 24.0, 2, &[]);
    let f = all.flocks.iter().find(|f| f.birds.len() == many);
    let f = f.expect("the flock is still about");
    assert!(f.home.distance(home) > 20.0, "{} {home}", f.home);
    assert!(f.birds.iter().all(|b| !b.flying()));
}

#[test]
fn a_car_passing_well_beside_them_leaves_them_alone() {
    let mut all = settled();
    let home = all.flocks[0].home;
    let side = DVec3::Y * (wide(all.flocks[0].birds.len()) + 4.0);
    let car = Danger {
        from: home + side - DVec3::X * 4.0,
        to: home + side + DVec3::X * 4.0,
        radius: 2.5,
    };
    run(&mut all, 1.0, 2, &[car]);
    assert!(all.flocks[0].birds.iter().all(|b| !b.flying()));
}

#[test]
fn there_are_more_by_day_in_a_warm_town_than_in_the_cold_and_none_at_night() {
    let air = Air {
        temp: 20.0,
        sun: 40.0,
        falling: 0.0,
        urban: 0.6,
    };
    assert_eq!(wanted(air), FLOCKS);
    let cold = wanted(Air { temp: -8.0, ..air });
    assert!((1..FLOCKS).contains(&cold), "{cold}");
    assert!(
        wanted(Air {
            falling: 1.0,
            ..air
        }) < FLOCKS
    );
    assert_eq!(wanted(Air { sun: -10.0, ..air }), 0);
}

#[test]
fn they_all_leave_when_none_are_wanted() {
    let mut all = settled();
    run(&mut all, 40.0, 0, &[]);
    assert!(all.is_empty());
}

#[test]
fn only_one_flock_leaves_when_one_fewer_is_wanted() {
    let mut all = settled();
    run(&mut all, 3.0, 1, &[]);
    assert!(all.flocks[0].leaving);
    assert!(!all.flocks[1].leaving);
    assert!(all.flocks[1].birds.iter().all(|b| !b.flying()));
    run(&mut all, 40.0, 1, &[]);
    assert_eq!(all.flocks.len(), 1);
    assert!(all.birds().all(|b| !b.flying()));
}

#[test]
fn a_bird_too_long_in_the_air_flies_out_of_sight_first() {
    let mut all = settled();
    let many = all.flocks[0].birds.len();
    let b = &mut all.flocks[0].birds[0];
    b.at.z += 15.0;
    b.doing = Doing::Fly(Flight {
        age: TIRED,
        ..Flight::new(b.at, &mut Rng::new(1), CRUISE)
    });
    run(&mut all, 1.0, 2, &[]);
    assert_eq!(all.flocks[0].birds.len(), many);
    run(&mut all, 25.0, 2, &[]);
    assert_eq!(all.flocks[0].birds.len(), many - 1);
}

#[test]
fn a_bus_on_a_bridge_leaves_the_birds_below_alone() {
    let mut all = settled();
    let up = all.flocks[0].home + DVec3::Z * 6.0;
    let bus = Danger {
        from: up - DVec3::X * 6.0,
        to: up + DVec3::X * 6.0,
        radius: 2.8,
    };
    run(&mut all, 1.0, 2, &[bus]);
    assert!(all.flocks[0].birds.iter().all(|b| !b.flying()));
}

#[test]
fn a_pause_and_a_jump_of_the_viewer_do_no_harm() {
    let mut all = settled();
    let before: Vec<DVec3> = all.birds().map(|b| b.at).collect();
    let still = Moment {
        dt: 0.0,
        eye: eye(),
        dangers: &[],
    };
    all.step(&still, &Town, 2);
    assert!(all.birds().map(|b| b.at).eq(before));
    let far = Moment {
        dt: DT,
        eye: DVec3::new(900.0, 0.0, 32.0),
        dangers: &[],
    };
    all.step(&far, &Town, 2);
    assert!(all.birds().all(|b| b.at.x > 800.0));
}

#[test]
fn the_meshes_are_whole_and_light() {
    let m = model::model();
    let parts = [
        &m.body,
        &m.legs,
        &m.head,
        &m.flying,
        &m.wings[0],
        &m.wings[1],
    ];
    for p in parts {
        assert!(!p.indices.is_empty() && p.indices.len() / 3 < 800);
        assert!(p.indices.iter().all(|i| (*i as usize) < p.positions.len()));
        assert_eq!(p.positions.len(), p.normals.len());
        assert_eq!(p.positions.len(), p.uvs.len());
        assert!(
            p.uvs
                .iter()
                .all(|u| u.min_element() >= 0.0 && u.max_element() <= 1.0)
        );
        assert!(p.positions.iter().all(|v| v.length() < 0.4));
    }
    for look in 0..model::LOOKS {
        assert_eq!(
            model::plumage(look).len(),
            (model::PICTURE.pow(2) * 4) as usize
        );
    }
}
