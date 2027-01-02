use super::*;
use crate::town::{DT, Town, eye};
use glam::Vec3;

fn stroller(id: u32, x: f64) -> Stroller {
    Stroller {
        id,
        at: DVec3::new(x, 8.0, 30.0),
        heading: std::f64::consts::FRAC_PI_2,
        vel: DVec2::new(1.3, 0.0),
    }
}

fn owner() -> Stroller {
    (0..)
        .map(|id| stroller(id, -15.0))
        .find(Stroller::has_a_dog)
        .unwrap()
}

fn step(pets: &mut Pets, people: &[Stroller], cats: usize, dangers: &[Danger]) {
    let m = Moment {
        dt: DT,
        eye: eye(),
        dangers,
    };
    pets.step(&m, &Town, people, cats);
}

#[test]
fn a_dog_keeps_beside_its_owner_and_sits_down_when_they_stand() {
    let (mut pets, mut o) = (Pets::default(), owner());
    for i in 0..900 {
        o.at.x += f64::from(DT) * o.vel.x;
        step(&mut pets, &[o], 0, &[]);
        let dog = &pets.dogs[0];
        let apart = dog.body.at.distance(o.at);
        assert!((0.3..1.8).contains(&apart), "{i}: {apart}");
    }
    assert!((pets.dogs[0].body.speed - 1.3).abs() < 0.6);
    o.vel = DVec2::ZERO;
    for _ in 0..360 {
        step(&mut pets, &[o], 0, &[]);
    }
    assert_eq!(pets.dogs[0].sitting, 1.0);
    step(&mut pets, &[], 0, &[]);
    assert!(pets.is_empty(), "the dog goes with its owner");
}

#[test]
fn few_people_have_a_dog() {
    let dogs = (0..900).filter(|i| stroller(*i, 0.0).has_a_dog()).count();
    assert!((110..190).contains(&dogs), "{dogs}");
}

#[test]
fn a_cat_sits_by_a_house_and_runs_from_somebody_who_comes_near() {
    let mut pets = Pets::default();
    for _ in 0..1200 {
        step(&mut pets, &[], 1, &[]);
        if !pets.cats.is_empty() {
            break;
        }
    }
    let at = pets.cats[0].body.at;
    assert!(Town.pavement(at) && !Town.covered(at));
    let near = at + DVec3::new(1.0, 0.0, 0.0);
    let walker = Danger {
        from: near,
        to: near,
        radius: 0.9,
    };
    let mut fastest: f32 = 0.0;
    for _ in 0..360 {
        step(&mut pets, &[], 1, &[walker]);
        let b = &pets.cats[0].body;
        assert!(!Town.covered(b.at));
        fastest = fastest.max(b.speed);
    }
    assert!(fastest > 3.0, "{fastest}");
    assert!(walker.clear(pets.cats[0].body.at) > 2.0);
}

/// A yard with a wall all round whoever is in it.
struct Yard(std::cell::Cell<usize>);

impl Surroundings for Yard {
    fn floor(&self, _: DVec2, _: f64) -> Option<f64> {
        self.0.set(self.0.get() + 1);
        Some(30.0)
    }
    fn covered(&self, _: DVec3) -> bool {
        true
    }
    fn pavement(&self, _: DVec3) -> bool {
        false
    }
    fn off_road(&self, _: DVec3) -> bool {
        true
    }
}

#[test]
fn a_cat_without_a_way_out_looks_for_one_only_now_and_then() {
    let (yard, mut rng) = (Yard(Default::default()), Rng::new(5));
    let at = DVec3::new(0.0, 8.0, 30.0);
    let mut cat = Cat {
        look: DOGS,
        body: Body::new(at, 0.0, &mut rng),
        sitting: 1.0,
        doing: Doing::Sit(99.0),
        trapped: 0.0,
    };
    let walker = Danger {
        from: at,
        to: at,
        radius: 0.9,
    };
    let m = Moment {
        dt: DT,
        eye: eye(),
        dangers: &[walker],
    };
    for _ in 0..60 {
        cat.step(&m, DT, 0.2, &yard, &mut rng);
    }
    let asked = yard.0.get();
    assert!((1..=3 * 18).contains(&asked), "{asked}");
    assert!(matches!(cat.doing, Doing::Sit(_)));
}

#[test]
fn no_cats_in_the_rain_or_hard_frost() {
    let air = |temp, falling| Air {
        temp,
        sun: 30.0,
        falling,
        urban: 0.5,
    };
    assert_eq!(cats_wanted(air(18.0, 0.0)), 1);
    assert_eq!(cats_wanted(air(18.0, 0.6)), 0);
    assert_eq!(cats_wanted(air(-12.0, 0.0)), 0);
}

#[test]
fn the_feet_stay_on_the_ground_standing_and_sitting() {
    for kind in [Kind::Retriever, Kind::Shepherd, Kind::Terrier, Kind::Cat] {
        let meshes = stance::meshes(model::model(kind));
        let joints = model::model(kind).joints;
        for sitting in [0.0, 1.0] {
            let stance = Stance {
                sitting,
                ..Default::default()
            };
            let parts = stance.parts(&joints, 0.7);
            let lowest = |range: std::ops::Range<usize>| {
                let all = range.flat_map(|i| {
                    let xf = parts[i].unwrap();
                    let points = meshes[i].positions.iter();
                    points.map(move |v| xf.transform_point3(Vec3::from(*v)).z)
                });
                all.fold(f32::MAX, f32::min)
            };
            let tall = joints.front.z;
            assert!(
                lowest(3..7).abs() < 0.07 * tall,
                "{kind:?} {sitting}: {}",
                lowest(3..7)
            );
            assert!(
                lowest(7..11).abs() < 0.08 * tall,
                "{kind:?} {sitting}: {}",
                lowest(7..11)
            );
        }
    }
}

#[test]
fn a_pause_and_a_jump_of_the_viewer_do_no_harm() {
    let (mut pets, o) = (Pets::default(), owner());
    step(&mut pets, &[o], 1, &[]);
    let mut m = Moment {
        dt: 0.0,
        eye: eye(),
        dangers: &[],
    };
    pets.step(&m, &Town, &[o], 1);
    m.dt = DT;
    m.eye.x = f64::NAN;
    pets.step(&m, &Town, &[o], 1);
    m.eye.x = 900.0;
    pets.step(&m, &Town, &[o], 1);
    assert!(pets.dogs.is_empty());
    for f in pets.figures() {
        assert!(f.parts.iter().flatten().all(|p| p.is_finite()));
    }
}
