//! A player's avatar keeps the clothes its player chose: made in cold weather it does not
//! put on the weather clothes the town's people wear (#4897).

use super::*;
use crate::people::avatar::AvatarCmd;

#[derive(Default)]
struct FlatWorld {
    collision: Arc<crate::collision::CollisionWorld>,
    parked: Arc<Vec<crate::collision::Obb>>,
    objects: crate::world_data::ObjectPlaces,
}

impl World for FlatWorld {
    fn root(&self) -> &Path {
        Path::new("/nonexistent")
    }
    fn map_dir(&self) -> &Path {
        self.root()
    }
    fn walk_height(&self, _: f64, _: f64) -> Option<f64> {
        Some(0.0)
    }
    fn walk_height_near(&self, _: f64, _: f64, _: f64) -> Option<f64> {
        Some(0.0)
    }
    fn has_ground(&self, _: f64, _: f64) -> bool {
        true
    }
    fn stop_exit_weight(&self, _: i64) -> f32 {
        0.5
    }
    fn stop_enter(&self, _: i64) -> (f32, f32) {
        (1.0, 0.0)
    }
    fn stop_side(&self, _: i64) -> f32 {
        1.0
    }
    fn stop_length(&self, _: i64) -> f32 {
        30.0
    }
    fn bus_stops(&self) -> &[(i64, DVec3, f64, String)] {
        &[]
    }
    fn waiting_places(&self) -> &[crate::world_data::WaitingPlace] {
        &[]
    }
    fn object_positions(&self) -> &crate::world_data::ObjectPlaces {
        &self.objects
    }
    fn collision(&self) -> &Arc<crate::collision::CollisionWorld> {
        &self.collision
    }
    fn parked_boxes(&self) -> &Arc<Vec<crate::collision::Obb>> {
        &self.parked
    }
    fn tiles_generation(&self) -> u64 {
        0
    }
}

#[test]
fn an_avatar_made_in_the_cold_wears_everyday_clothes() {
    let dir = std::env::temp_dir().join(format!("omsi-avatar-clothes-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("person.hum"), "[model]\nmodel.cfg\n").unwrap();
    std::fs::write(dir.join("model.cfg"), "").unwrap();
    let mut ty = crate::human::HumanType::load(&dir.join("person.hum")).unwrap();
    std::fs::remove_dir_all(&dir).ok();
    let scheme = |name: &str| crate::vehicle::PaintScheme {
        name: name.into(),
        dir: std::path::PathBuf::new(),
        textures: Vec::new(),
        set_vars: Vec::new(),
    };
    ty.variants = vec![scheme("everyday"), scheme("openomsi-weather:cold")];
    let ty = Arc::new(ty);
    let cold = ClothingConditions::new(-5.0, false, false);
    let weather = ty
        .weather_variant(cold)
        .expect("the figure has cold-weather clothes");

    let mut p = PeopleSim::new(Path::new("/nonexistent"), 200);
    p.types = vec![ty.clone()];
    p.pool_types = 1;
    p.map_humans_done = true;
    p.set_clothing_conditions(cold);
    assert_eq!(p.clothing_conditions, cold);
    let world = FlatWorld::default();

    // a pedestrian made now dresses for the cold
    let i = p
        .spawn_dressed(
            &world,
            DVec3::ZERO,
            0.0,
            State::Idle,
            Some(0),
            Dress::ForWeather(None),
        )
        .unwrap();
    assert_eq!(p.people[i].variant, weather);

    // the avatar, made in the same cold, does not
    let cmd = AvatarCmd::standing(DVec3::new(100.0, 0.0, 0.0), 0.0);
    p.avatar(7, &world, cmd, Some(&ty));
    let id = p.avatars[&7];
    let a = p.people.iter().find(|q| q.id == id).unwrap();
    assert!(a.puppet.is_some());
    assert!(
        !ty.is_weather_variant(a.variant),
        "avatar wears {}",
        a.variant
    );
    assert_eq!(a.variant, a.base_variant);
}

/// A figure of the test's own, its file named `name`.
fn figure(name: &str) -> Arc<crate::human::HumanType> {
    let dir = std::env::temp_dir().join(format!("omsi-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(format!("{name}.hum")), "[model]\nmodel.cfg\n").unwrap();
    std::fs::write(dir.join("model.cfg"), "").unwrap();
    let ty = crate::human::HumanType::load(&dir.join(format!("{name}.hum"))).unwrap();
    std::fs::remove_dir_all(&dir).ok();
    Arc::new(ty)
}

/// Players on foot look as they chose, with nothing in their hands and no wheelchair: they
/// were made like passengers and drew what they carry by chance.
#[test]
fn a_player_on_foot_is_the_figure_they_chose_with_free_hands() {
    let (passenger, chosen, other) = (figure("passenger"), figure("chosen"), figure("other"));
    let mut p = PeopleSim::new(Path::new("/nonexistent"), 200);
    p.types = vec![passenger.clone(); 5];
    p.pool_types = 5;
    p.map_humans_done = true;
    p.belongings = true;
    let world = FlatWorld::default();
    let cmd = AvatarCmd::standing(DVec3::ZERO, 0.0);
    let who = |p: &PeopleSim, key: u32| {
        let q = p.people.iter().find(|q| q.id == p.avatars[&key]).unwrap();
        (q.ty.def.path.clone(), q.carry)
    };
    for key in 0..300 {
        p.avatar(key, &world, cmd, Some(&chosen));
        assert_eq!(who(&p, key), (chosen.def.path.clone(), Carry::None));
    }
    // another picked: the same player, drawn as that one from now on
    let n = p.people.len();
    p.avatar(7, &world, cmd, Some(&other));
    assert_eq!(who(&p, 7).0, other.def.path);
    assert_eq!(p.people.len(), n);
    // and the view is told that these are players, whose figure is not to be changed
    let players = |op: &&BodyOp| matches!(op, BodyOp::Spawn { player: true, .. });
    assert_eq!(p.bodies.ops.iter().filter(players).count(), 301);
}
