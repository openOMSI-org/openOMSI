use super::*;
use crate::town::{Town, eye};

const DT: f32 = 1.0 / 30.0;

fn fair(temp: f32) -> Air {
    Air {
        temp,
        sun: 30.0,
        falling: 0.0,
        urban: 0.5,
    }
}

#[test]
fn each_time_of_the_year_has_its_birds() {
    assert_eq!(abroad(290, fair(8.0))[0], Kind::Goose);
    assert_eq!(abroad(70, fair(6.0))[0], Kind::Goose);
    assert_eq!(abroad(180, fair(22.0))[0], Kind::Swift);
    assert_eq!(abroad(180, fair(5.0)), [Kind::Rook]);
    assert_eq!(abroad(10, fair(0.0)), [Kind::Rook]);
    let night = Air {
        sun: -12.0,
        ..fair(20.0)
    };
    let storm = Air {
        falling: 0.8,
        ..fair(20.0)
    };
    assert!(abroad(180, night).is_empty() && abroad(290, storm).is_empty());
}

#[test]
fn flocks_cross_the_sky_above_the_houses_and_go() {
    for day in [290, 180, 10] {
        let mut sky = Sky::default();
        let (mut near, mut seen) = (f64::MAX, 0);
        for _ in 0..(400.0 / DT) as usize {
            let m = Moment {
                dt: DT,
                eye: eye(),
                dangers: &[],
            };
            sky.step(&m, &Town, day, fair(18.0));
            assert!(sky.flocks.len() <= FLOCKS);
            for f in sky.figures() {
                assert!(!Town.covered(f.at), "{day}: {}", f.at);
                assert!(f.parts.iter().flatten().all(|p| p.is_finite()));
                near = near.min((f.at - eye()).truncate().length());
            }
            seen = seen.max(sky.figures().count());
        }
        assert!(
            near < 120.0 && (6..=46).contains(&seen),
            "{day}: {near} {seen}"
        );
    }
}

#[test]
fn geese_fly_south_west_in_autumn_and_back_in_spring() {
    let mut rng = Rng::new(3);
    let way = |f: Flock| ahead(f.heading);
    let autumn = way(Flock::new(Kind::Goose, 290, eye(), &mut rng));
    let spring = way(Flock::new(Kind::Goose, 70, eye(), &mut rng));
    assert!(autumn.x < 0.0 && autumn.y < 0.0);
    assert!(spring.x > 0.0 && spring.y > 0.0);
}

#[test]
fn a_bird_goes_where_it_looks_without_a_jump() {
    for (kind, fastest) in [(Kind::Goose, 20.0), (Kind::Swift, 32.0), (Kind::Rook, 14.0)] {
        let mut f = Flock::new(kind, 180, eye(), &mut Rng::new(9));
        f.step(DT, &Town);
        for _ in 0..600 {
            let was: Vec<DVec3> = f.birds.iter().map(|b| b.at).collect();
            f.step(DT, &Town);
            for (b, was) in f.birds.iter().zip(was) {
                let goes = (b.at - was).truncate() / f64::from(DT);
                assert!(goes.length() < fastest, "{kind:?} {}", goes.length());
                assert!(goes.dot(ahead(b.heading)) > 0.0, "{kind:?}");
            }
        }
    }
}
