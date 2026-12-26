//! The driver's head folded away in the cab view with the body shown (#3893).

use glam::Vec3;

/// Whether the figure seated as in OMSI 2 is to be skinned again, and with its head folded:
/// in the cab view with the body shown (`want`: the cab view, the body option) the head is
/// folded as in the openOMSI pose (#3893), and leaving the cab or switching the body off
/// brings the whole figure back. None while the seated skin is still the right one.
pub(super) fn omsi_seat_fold(settled: bool, folded: bool, want: (bool, bool)) -> Option<bool> {
    let fold = want.0 && want.1;
    (!settled || fold != folded).then_some(fold)
}

/// The head's bone slot (`omsi_sim::human`, `[setbone]` -12).
pub(super) const HEAD_SLOT: usize = 10;

/// Fold the head of a skinned driver mesh onto its own centre: the vertices weighted mostly to
/// the head's bone, so its triangles close to a point there (#3893). In the cab view the
/// camera is at the eyes; the rest of the seated figure stays as posed.
pub(super) fn fold_head(m: &omsi_sim::human::HumanMesh, pos: &mut [Vec3]) {
    let count = pos.len().min(m.skin.len());
    let head = |i: usize| {
        let inf = &m.skin[i];
        (0..inf.n.max(1) as usize)
            .filter(|&j| inf.slot[j] as usize == HEAD_SLOT)
            .map(|j| if inf.n <= 1 { 1.0 } else { inf.weight[j] })
            .sum::<f32>()
            > 0.5
    };
    let (sum, n) = (0..count)
        .filter(|&i| head(i))
        .fold((Vec3::ZERO, 0u32), |(s, n), i| (s + pos[i], n + 1));
    if n == 0 {
        return;
    }
    let centre = sum / n as f32;
    for i in (0..count).filter(|&i| head(i)) {
        pos[i] = centre;
    }
}

#[cfg(test)]
mod tests {
    use super::{HEAD_SLOT, fold_head, omsi_seat_fold};
    use glam::Vec3;
    use omsi_sim::human::{HumanMesh, Influence};

    /// Seated as in OMSI 2, the head is folded in the cab view with the body shown and the
    /// whole figure comes back when the view or the option changes (#3893).
    #[test]
    fn the_omsi_seated_driver_folds_its_head_in_the_cab_and_unfolds_outside() {
        // first seating, outside the cab: whole
        assert_eq!(omsi_seat_fold(false, false, (false, true)), Some(false));
        // into the cab with the body shown: folded, then left alone
        assert_eq!(omsi_seat_fold(true, false, (true, true)), Some(true));
        assert_eq!(omsi_seat_fold(true, true, (true, true)), None);
        // the body option off in the cab: whole again (the figure is then mirrors-only)
        assert_eq!(omsi_seat_fold(true, true, (true, false)), Some(false));
        // on again, then out of the cab: folded, then whole
        assert_eq!(omsi_seat_fold(true, false, (true, true)), Some(true));
        assert_eq!(omsi_seat_fold(true, true, (false, true)), Some(false));
        assert_eq!(omsi_seat_fold(true, false, (false, false)), None);
    }

    /// The fold closes the head's vertices onto their centre and leaves the rest.
    #[test]
    fn the_fold_closes_only_the_head() {
        let one = |slot: usize| Influence {
            n: 1,
            slot: [slot as u8, 0, 0, 0],
            weight: [1.0, 0.0, 0.0, 0.0],
        };
        let mesh = HumanMesh {
            data: Default::default(),
            materials: vec![],
            bones: vec![],
            skin: vec![one(HEAD_SLOT), one(HEAD_SLOT), one(0)],
            alpha: vec![],
            morphs: vec![],
        };
        let mut pos = vec![Vec3::new(0.0, 0.0, 1.6), Vec3::new(0.2, 0.0, 1.8), Vec3::X];
        fold_head(&mesh, &mut pos);
        assert_eq!(
            pos,
            vec![Vec3::new(0.1, 0.0, 1.7), Vec3::new(0.1, 0.0, 1.7), Vec3::X]
        );
    }
}
