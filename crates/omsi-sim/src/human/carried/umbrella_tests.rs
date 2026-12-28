use super::*;
use crate::human::{Pose, PoseInput};
use crate::people::{BusId, PoseFacts};
use glam::DVec2;
use std::sync::Arc;

const DT: f32 = 1.0 / 60.0;

pub(in crate::human::carried) fn somebody() -> PersonFrame {
    // (every test its own files: they run at the same time)
    static NO: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let no = NO.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("omsi-umbrella-{}-{no}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("person.hum"), "[model]\nmodel.cfg\n").unwrap();
    std::fs::write(dir.join("model.cfg"), "").unwrap();
    let mut ty = HumanType::load(&dir.join("person.hum")).unwrap();
    std::fs::remove_dir_all(&dir).ok();
    ty.rig = crate::human::tests::rig();
    PersonFrame {
        id: (1..99).find(|i| owns(*i, Carry::None)).unwrap(),
        ty: Arc::new(ty),
        position: glam::DVec3::ZERO,
        heading: 0.0,
        lheading: 0.0,
        place: Place::Ground,
        vel: DVec2::ZERO,
        anim: Default::default(),
        tilt: Mat4::IDENTITY,
        interior: 0.0,
        puppet: false,
        hidden: None,
        facts: PoseFacts {
            activity: Activity::Stand,
            seat: None,
            reach: None,
            floor_lift: 0.0,
            hold: 0.0,
            seated_level: None,
            crouch: false,
            air: 0.0,
            fall: None,
        },
        state: "",
        hail_target: None,
        hail_moving: false,
        hail_bus: None,
        hail_full: false,
        hail_signal_enabled: false,
        hail_reaction_enabled: false,
        debug: None,
        carry: Carry::None,
    }
}

fn after(
    p: &PersonFrame,
    held: &mut Held,
    weather: Weather,
    secs: f32,
    dt: f32,
) -> [Affine3A; SLOTS] {
    let mut pose = Pose::new(p.id);
    let mut bones = [Affine3A::IDENTITY; SLOTS];
    for _ in 0..(secs / dt).ceil() as usize {
        pose.advance(&p.ty.rig, &PoseInput::default(), dt);
        bones = pose.bones(&p.ty.rig).bones;
        super::pose(p, &p.ty, &mut bones, held, weather, dt);
        assert!(bones.iter().all(|b| b.is_finite()), "dt {dt}");
        assert!(!held.show || held.shaft.is_finite() && held.canopy.is_finite());
    }
    bones
}

const DRY: Weather = Weather {
    rain: false,
    covered: false,
};
const RAIN: Weather = Weather {
    rain: true,
    covered: false,
};
const ROOF: Weather = Weather {
    rain: true,
    covered: true,
};

/// About half of the people with a free hand have one, never those who need both.
#[test]
fn half_of_those_with_a_free_hand_have_one() {
    for carry in [
        Carry::None,
        Carry::Backpack,
        Carry::ShoppingBag,
        Carry::Handbag,
    ] {
        let n = (0..2000).filter(|i| owns(*i, carry)).count();
        assert!((900..1200).contains(&n), "{carry:?}: {n}");
    }
    for carry in [
        Carry::Pram,
        Carry::Rollator,
        Carry::Wheelchair,
        Carry::Cane,
        Carry::Suitcase,
    ] {
        assert!((0..200).all(|i| !owns(i, carry)), "{carry:?}");
    }
    // (never in the hand with the bag)
    for id in 0..200 {
        if let Some((_, side)) = pieces(Carry::ShoppingBag, id)[0] {
            assert_ne!(hand(id, Carry::ShoppingBag), side);
        }
    }
}

/// Over the head in the rain, folded and hanging under a roof, and none on a dry day.
#[test]
fn it_goes_up_in_the_rain_and_down_under_a_roof() {
    let p = somebody();
    let mut held = Held::default();
    after(&p, &mut held, DRY, 1.0, DT);
    assert!(!held.show, "a dry day");

    let bones = after(&p, &mut held, RAIN, 3.0, DT);
    assert!(held.show && held.open == 1.0 && held.up == 1.0);
    let head = bones[HEAD].transform_point3(p.ty.rig.head_pivot);
    let crown = held.canopy.transform_point3(Vec3::ZERO);
    let off = (crown - head).truncate().length();
    assert!(off < 0.3, "the canopy is over the head: {off}");
    assert!(crown.z > head.z + 0.3, "{crown} over {head}");
    // the hand has the grip
    let side = held.raised(&p).unwrap();
    let grip = held.shaft.transform_point3(Vec3::ZERO);
    let wrist = hold::wrist_at(&p.ty.rig, &bones, side);
    assert!(grip.distance(wrist) < 0.1);

    after(&p, &mut held, ROOF, 3.0, DT);
    assert!(held.show && held.open == 0.0 && held.up == 0.0);
    let tip = held.shaft.transform_point3(Vec3::Z * TIP);
    let grip = held.shaft.transform_point3(Vec3::ZERO);
    assert!(
        tip.z > 0.0 && tip.z < grip.z - 0.4,
        "hangs down: {tip} {grip}"
    );

    // after the rain it is still in the hand, closed
    after(&p, &mut held, DRY, 3.0, DT);
    assert!(held.show && held.open == 0.0);
}

/// Who was aboard before it rained has none, and nobody opens one in a bus.
#[test]
fn none_is_put_up_in_a_bus() {
    let mut p = somebody();
    p.place = Place::Bus(BusId::Player, Vec3::ZERO);
    let mut held = Held::default();
    after(&p, &mut held, DRY, 1.0, DT);
    after(&p, &mut held, ROOF, 1.0, DT);
    assert!(!held.show);
    p.place = Place::Ground;
    after(&p, &mut held, RAIN, 3.0, DT);
    assert!(held.open == 1.0);
    p.place = Place::Bus(BusId::Player, Vec3::ZERO);
    after(&p, &mut held, RAIN, 3.0, DT);
    assert!(held.show && held.open == 0.0, "even said to be in the rain");
}

/// Posed a few times a second, or thousands of times: the same in the end.
#[test]
fn it_opens_at_any_frame_rate() {
    let p = somebody();
    for dt in [0.0005, DT, 0.25, 3.0] {
        let mut held = Held::default();
        after(&p, &mut held, ROOF, 0.1, dt);
        after(&p, &mut held, RAIN, 6.0, dt);
        assert!(held.open == 1.0 && held.up == 1.0, "dt {dt}");
    }
}

/// While it opens, the cloth stays clear of the head.
#[test]
fn it_opens_in_front_of_the_face() {
    let p = somebody();
    let rig = &p.ty.rig;
    let mut held = Held::default();
    after(&p, &mut held, ROOF, 1.0, DT);
    let mesh = canopy_mesh();
    for _ in 0..150 {
        let bones = after(&p, &mut held, RAIN, DT * 0.9, DT);
        // (the middle of the head, some 11 cm over its joint)
        let head = bones[HEAD].transform_point3(rig.head_pivot + Vec3::Z * 0.11 * rig.scale);
        let near = mesh
            .positions
            .iter()
            .map(|v| held.canopy.transform_point3(*v).distance(head))
            .fold(f32::MAX, f32::min);
        assert!(near > 0.1, "open {}: {near} m from the head", held.open);
    }
}

#[test]
fn the_meshes_are_light_and_sound() {
    for m in [shaft_mesh(), canopy_mesh()] {
        assert_eq!(m.positions.len(), m.normals.len());
        assert!(m.indices.iter().all(|&i| (i as usize) < m.positions.len()));
        assert!(m.ranges.iter().all(|r| r.2 < 2) && m.ranges.len() == 2);
        assert!(m.normals.iter().all(|n| (n.length() - 1.0).abs() < 1e-3));
        assert!(m.indices.len() / 3 < 900, "{}", m.indices.len() / 3);
    }
}
