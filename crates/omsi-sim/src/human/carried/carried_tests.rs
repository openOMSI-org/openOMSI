use super::mesh::build;
use super::*;

#[test]
fn every_piece_has_a_mesh_with_its_slots() {
    for piece in [
        Piece::Handbag,
        Piece::ShoppingBag,
        Piece::Briefcase,
        Piece::Backpack,
        Piece::Suitcase,
        Piece::Cane,
        Piece::Rollator,
        Piece::Pram,
        Piece::Wheelchair,
    ] {
        let m = build(piece);
        assert!(!m.indices.is_empty(), "{piece:?}");
        assert_eq!(m.positions.len(), m.normals.len());
        assert_eq!(m.positions.len(), m.uvs.len());
        assert!(m.indices.iter().all(|&i| (i as usize) < m.positions.len()));
        assert!(m.ranges.iter().all(|r| r.2 < 4));
        assert!(m.normals.iter().all(|n| (n.length() - 1.0).abs() < 1e-3));
        // (a handful of draws a person: none of them heavy)
        assert!(
            m.indices.len() / 3 < 2500,
            "{piece:?}: {} triangles",
            m.indices.len() / 3
        );
    }
}

#[test]
fn wheels_stand_on_the_floor() {
    for piece in [
        Piece::Suitcase,
        Piece::Rollator,
        Piece::Pram,
        Piece::Wheelchair,
    ] {
        let low = build(piece)
            .positions
            .iter()
            .map(|p| p.z)
            .fold(f32::INFINITY, f32::min);
        assert!(low.abs() < 0.012, "{piece:?}: lowest point {low}");
    }
}

#[test]
fn two_shopping_bags_take_both_hands() {
    let [a, b] = pieces(Carry::ShoppingBags, 5);
    assert_eq!(a, Some((Piece::ShoppingBag, 0)));
    assert_eq!(b, Some((Piece::ShoppingBag, 1)));
    assert_eq!(pieces(Carry::None, 5), [None, None]);
}

#[test]
fn the_handle_reaches_the_hand() {
    let sh = [Vec3::new(-0.18, 0.0, 1.43), Vec3::new(0.18, 0.0, 1.43)];
    let reach = 0.6;
    let (mid, y, z) = push_grips(sh, reach, PRAM_BAR, 0.19);
    assert!(mid.abs() < 1e-6 && (z - PRAM_BAR).abs() < 1e-6);
    let d = Vec3::new(0.19, y, z).distance(sh[1]);
    assert!(d <= reach + 1e-4 && d > reach * 0.9, "{d}");
}

#[test]
fn the_same_person_gets_the_same_variant() {
    for id in [0, 1, 77, 1 << 30, u32::MAX] {
        for piece in Piece::ALL {
            assert_eq!(
                variant_index(id, piece, 3, false),
                variant_index(id, piece, 3, false),
                "{piece:?}"
            );
            assert!(variant_index(id, piece, 3, false) < 3);
        }
    }
    // no model and one model are the one shape there is
    assert_eq!(variant_index(42, Piece::Wheelchair, 0, false), 0);
    assert_eq!(variant_index(42, Piece::Wheelchair, 1, false), 0);
    // and the variants all come up, roughly evenly, over many people
    let mut counts = [0usize; 3];
    for id in 0..30_000 {
        counts[variant_index(id, Piece::Wheelchair, 3, false)] += 1;
    }
    assert!(
        counts.iter().all(|&c| (8_500..11_500).contains(&c)),
        "{counts:?}"
    );
    let rare = |id: &u32| variant_index(*id, Piece::ShoppingBag, 4, true) == 3;
    let seen = (0..30_000).filter(rare).count();
    assert!((60..140).contains(&seen), "{seen}");
}

#[test]
fn every_piece_answers_to_its_props_name() {
    for piece in Piece::ALL {
        assert_eq!(Piece::from_name(piece.name()), Some(piece));
    }
    assert_eq!(Piece::from_name("skateboard"), None);
}

#[test]
fn a_piece_at_a_corner_place_is_kept_in_the_saloon() {
    // a corner seat (x = -0.93) facing forwards, a backpack anchored behind the
    // sitter: it fits, no shift; further into the corner it is shifted inwards
    // by the excess, and a standing place facing the wall (lheading -90 degrees)
    // shifts a pram anchored in front back towards the saloon
    let anchor = Vec3::new(0.0, -0.3, 0.9);
    let d = contain_delta(anchor, Vec3::new(-0.93, 0.0, 0.0), 0.0, 0.28);
    assert!(d.length() < 1e-6, "{d:?}");
    let d = contain_delta(anchor, Vec3::new(-1.05, 0.0, 0.0), 0.0, 0.28);
    assert!((d.x - 0.11).abs() < 1e-5 && d.y.abs() < 1e-5, "{d:?}");
    let pram = Vec3::new(0.0, 0.45, 0.0);
    let d = contain_delta(pram, Vec3::new(-0.631, 0.378, 0.0), -90.0, 0.34);
    // in the model frame the shift is backwards, towards the saloon
    assert!(d.y < -0.15 && d.x.abs() < 1e-5, "{d:?}");
    // on the lift's platform or in the doorway the chair stays under its sitter
    for x in [1.7, 1.226, -1.226] {
        let d = contain_delta(Vec3::new(0.0, 0.1, 0.0), Vec3::new(x, 4.8, 0.0), 0.0, 0.4);
        assert_eq!(d, Vec3::ZERO, "x {x}");
    }
    // the middle of the saloon never shifts anything
    let d = contain_delta(pram, Vec3::ZERO, 0.0, 0.4);
    assert!(d.length() < 1e-6, "{d:?}");
}
