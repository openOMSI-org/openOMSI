use super::super::umbrella::tests::somebody;
use super::*;

const DT: f32 = 1.0 / 60.0;

/// Every triangle faces the way its normals say, or it would be seen through, and nothing is
/// larger than it should be.
#[test]
fn the_things_are_closed_and_light() {
    for thing in Thing::ALL {
        let m = mesh(thing);
        let tris = m.indices.len() / 3;
        assert!(tris < 500, "{thing:?}: {tris} triangles");
        for t in m.indices.chunks(3) {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| m.positions[i as usize]);
            let n = (b - a).cross(c - a);
            let said = t.iter().map(|&i| m.normals[i as usize]).sum::<Vec3>();
            assert!(n.dot(said) > -1e-9, "{thing:?}: {a} {b} {c}");
        }
        for (p, n) in m.positions.iter().zip(&m.normals) {
            assert!((n.length() - 1.0).abs() < 1e-3, "{thing:?}: {n}");
            assert!(p.length() < 0.2, "{thing:?}: {p}");
        }
        assert!(m.ranges.iter().all(|r| r.2 < 4));
        assert_eq!(Thing::ALL[thing as usize], thing);
    }
}

#[test]
fn a_few_have_something_and_most_have_not() {
    let share = |f: &dyn Fn(u32) -> bool| (0..4000).filter(|i| f(*i)).count() as f32 / 4000.0;
    assert!((0.07..0.13).contains(&share(&|i| drink(i, Carry::None).is_some())));
    assert!((0.05..0.09).contains(&share(&|i| wears(i))));
    assert!((0.18..0.26).contains(&share(&|i| reading(i, false).is_some())));
    assert!(share(&|i| reading(i, true) == Some(Thing::Paper)) == 0.0);
    // (no drink in a hand that has a bag, and no umbrella in one that has a drink)
    for i in 0..4000 {
        assert_eq!(drink(i, Carry::ShoppingBags), None);
        if drink(i, Carry::Handbag).is_some() {
            assert_eq!(pieces(Carry::Handbag, i)[0].unwrap().1, 1);
        }
        assert!(drink(i, Carry::None).is_none() || !super::super::umbrella::owns(i, Carry::None));
    }
}

fn drinker() -> (PersonFrame, Heads, Head) {
    let mut p = somebody();
    p.id = (0..500)
        .find(|i| drink(*i, Carry::None) == Some(Thing::Cup) && wears(*i))
        .unwrap_or_else(|| {
            (0..500)
                .find(|i| drink(*i, Carry::None) == Some(Thing::Cup))
                .unwrap()
        });
    let pivot = p.ty.rig.head_pivot;
    let head = Head {
        mouth: pivot + Vec3::new(0.0, 0.11, 0.08),
        ears: pivot + Vec3::new(0.0, 0.0, 0.13),
        half: 0.08,
        top: 0.13,
    };
    let key = std::sync::Arc::as_ptr(&p.ty) as usize;
    (p, Heads::from_iter([(key, Some(head))]), head)
}

/// The arms hanging.
fn rest(p: &PersonFrame) -> [Affine3A; SLOTS] {
    crate::human::Pose::of(1, p.ty.manner())
        .bones(&p.ty.rig)
        .bones
}

#[test]
fn a_drink_is_held_upright_and_goes_to_the_mouth_now_and_then() {
    let (p, heads, head) = drinker();
    let ty = p.ty.clone();
    let mut held = Held::default();
    let (mut sips, mut at_mouth) = (0, false);
    let mut last: Option<Vec3> = None;
    for _ in 0..(150.0 / DT) as usize {
        let mut bones = rest(&p);
        pose(&p, &ty, &mut bones, &mut held, &heads, true, DT);
        let (_, at) = held.drink.expect("the cup stays in the hand");
        let middle = at.w_axis.truncate();
        // (no jumps, on the way up and down either)
        if let Some(last) = last {
            let v = middle.distance(last) / DT;
            assert!(v < 1.6, "{v} m/s");
        }
        last = Some(middle);
        let mouth = bones[HEAD].transform_point3(head.mouth);
        let (_, rim, wide) = shape_of(Thing::Cup);
        let (up, near) = (at.z_axis.truncate(), -at.y_axis.truncate());
        let lips = middle + up * rim + near * wide;
        if held.sip.is_none() {
            assert!(up.z > 0.999, "spills: {up}");
            assert!(middle.z < mouth.z - 0.25);
        }
        let now = lips.distance(mouth) < 0.012;
        sips += (now && !at_mouth) as u32;
        at_mouth = now;
        // (the wrist is where the hand is: the arm reaches)
        let wrist = hold::wrist_at(&ty.rig, &bones, LEFT);
        assert!(wrist.distance(middle) < 0.13 * ty.rig.scale);
    }
    assert!((2..=8).contains(&sips), "{sips} sips in 150 s");
}

#[test]
fn nobody_has_anything_where_people_carry_nothing() {
    let (mut p, heads, _) = drinker();
    let ty = p.ty.clone();
    let mut held = Held::default();
    let mut bones = rest(&p);
    pose(&p, &ty, &mut bones, &mut held, &heads, false, DT);
    assert!(held.drink.is_none() && held.worn.is_none() && bones == rest(&p));
    // (nor the player's own figure)
    p.puppet = true;
    pose(&p, &ty, &mut bones, &mut held, &heads, true, DT);
    assert!(held.drink.is_none() && bones == rest(&p));
}

#[test]
fn everybody_has_a_mouth_in_front_of_the_neck() {
    let (p, _, head) = drinker();
    let bones = rest(&p);
    let neck = bones[HEAD].transform_point3(p.ty.rig.head_pivot);
    for head in [Some(&head), None] {
        let (at, forward) = mouth(head, &p.ty, &bones);
        assert!((0.03..0.16).contains(&(at - neck).length()), "{at}");
        assert!((at - neck).dot(forward) > 0.03, "{forward}");
    }
}
