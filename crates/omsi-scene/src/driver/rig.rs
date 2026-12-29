//! Finding what the driver's hands take in the bus's model: the steering wheel (its mesh,
//! axis, centre and rim) and the gear lever (its knob and foot).

use super::*;

/// The foot of the lever and where a hand holds its knob: the knob is the far end of the mesh
/// from `pivot` (the lever's turning axis; without one, the lowest part of the mesh), a little
/// below the very tip; the lever's axis is the line from the foot to the knob.
pub(super) fn lever_knob(positions: &[Vec3], pivot: Option<Vec3>) -> Option<(Vec3, Vec3)> {
    if positions.len() < 8 {
        return None;
    }
    let base = pivot.unwrap_or_else(|| {
        let mut zs: Vec<f32> = positions.iter().map(|p| p.z).collect();
        zs.sort_by(|a, b| a.total_cmp(b));
        let z = zs[zs.len() / 10];
        let low: Vec<&Vec3> = positions.iter().filter(|p| p.z <= z).collect();
        low.iter().fold(Vec3::ZERO, |s, p| s + **p) / low.len().max(1) as f32
    });
    let max = positions
        .iter()
        .map(|p| (*p - base).length())
        .fold(0.0f32, f32::max);
    let (tip, axis) = if max >= 0.06 {
        let far: Vec<&Vec3> = positions
            .iter()
            .filter(|p| (**p - base).length() >= max * 0.9)
            .collect();
        let tip = far.iter().fold(Vec3::ZERO, |s, p| s + **p) / far.len().max(1) as f32;
        (tip, (tip - base).normalize_or(Vec3::Z))
    } else {
        // The pivot sits in the knob itself: the knob is the top of the mesh.
        let mut zs: Vec<f32> = positions.iter().map(|p| p.z).collect();
        zs.sort_by(|a, b| a.total_cmp(b));
        let z = zs[(zs.len() - 1) * 9 / 10];
        let top: Vec<&Vec3> = positions.iter().filter(|p| p.z >= z).collect();
        (
            top.iter().fold(Vec3::ZERO, |s, p| s + **p) / top.len().max(1) as f32,
            Vec3::Z,
        )
    };
    if !tip.is_finite() || !axis.is_finite() {
        return None;
    }
    Some((tip - axis * 0.02, axis))
}

const STRONG: &[&str] = &[
    "gearlever",
    "gear_lever",
    "gearshift",
    "gear_shift",
    "shiftlever",
    "shift_lever",
    "shifter",
    "gearstick",
    "gear_stick",
    "gearselector",
    "schalthebel",
    "schaltknueppel",
    "schaltknauf",
    "schaltstock",
    "schaltung",
    "ganghebel",
    "gang_hebel",
    "gangknueppel",
    "gang_knueppel",
    "gangwahlhebel",
    "antriebshebel",
    "antriebhebel",
    "antrieb_hebel",
];
// "Antrieb" is what OMSI models usually call the gearbox / its lever.
const WEAK: &[&str] = &[
    "antrieb",
    "gear",
    "shift",
    "schalt",
    "getriebe",
    "transmission",
    "gear_selector",
    "кпп",
];
const NOT: &[&str] = &[
    "light",
    "lamp",
    "display",
    "indic",
    "anzeige",
    "sound",
    "retard",
    "park",
    "door",
    "wiper",
    "wisch",
    "blink",
    "drehschalt",
    "kippschalt",
    "text",
    "warn",
    "oil",
    "temp",
    "rpm",
    "tacho",
    "taster",
    "button",
    "btn",
];
const BY_FILE: &[&str] = &["antrieb", "transmission", "кпп"];

fn has_weak_gang_hint(name: &str) -> bool {
    name.split(|c: char| !c.is_ascii_alphanumeric())
        .any(|segment| segment.starts_with("gang"))
}

fn lever_file(path: &std::path::Path, forced: Option<&str>) -> bool {
    let file = path
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    match forced {
        Some(f) => file.contains(f),
        None => STRONG.iter().chain(BY_FILE).any(|w| file.contains(w)),
    }
}

fn grade(name: &str, forced: Option<&str>) -> u8 {
    let n = name.to_lowercase();
    if let Some(f) = forced {
        return if n.contains(f) { 3 } else { 0 };
    }
    if NOT.iter().any(|w| n.contains(w)) {
        0
    } else if STRONG.iter().any(|w| n.contains(w)) {
        2
    } else if WEAK.iter().any(|w| n.contains(w)) || has_weak_gang_hint(&n) {
        1
    } else {
        0
    }
}

/// The gear lever of a manual bus: the mesh near the seat that a gear/shift variable animates
/// (or, failing that, one whose file name says it is a gear lever), the one best named and
/// nearest winning. `OMSI_DRIVER_SHIFTER=<part of a variable or file name>` forces the pick.
/// The hand that works it is the one on the lever's side of the seat (the lever stands right
/// of a left-hand-drive driver and left of a right-hand-drive one).
pub(super) fn find_shifter(v: &impl DriverCar, hip: Vec3, heading: f32) -> Option<Shifter> {
    let forced = omsi_cfg::flags::OMSI_DRIVER_SHIFTER
        .var()
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty());
    // OMSI_DRIVER_SHIFTER=off: no lever, both hands on the wheel
    if matches!(forced.as_deref(), Some("off") | Some("none") | Some("0")) {
        return None;
    }
    let grade = |name: &str| grade(name, forced.as_deref());
    let positions_of = |i: usize| -> Vec<Vec3> {
        let vm = &v.ty().meshes[i];
        let have: &[Vec3] = &vm.data.positions;
        if have.len() >= 12 {
            have.to_vec()
        } else {
            omsi_o3d::load_mesh(&vm.file)
                .ok()
                .map(|m| omsi_geometry::mesh_from_o3d(&m).positions)
                .unwrap_or_default()
        }
    };
    let shoulder = hip + Vec3::Z * 0.5;
    let mut best: Option<(f32, usize, Vec<String>, Vec3, Vec3)> = None;
    for (i, vm) in v.ty().meshes.iter().enumerate() {
        let def = &v.ty().model.meshes[vm.def_index];
        let mut grade_of_mesh = 0u8;
        let mut pivot: Option<Vec3> = None;
        let mut vars: Vec<String> = Vec::new();
        for a in &def.animations {
            let g = grade(&a.variable);
            if g == 0 {
                continue;
            }
            grade_of_mesh = grade_of_mesh.max(g);
            if pivot.is_none() {
                let origin = omsi_sim::anim::origin_matrix(&a.origins, vm.pivot);
                pivot = Some(origin.transform_point3(Vec3::ZERO));
            }
            if !vars.contains(&a.variable) {
                vars.push(a.variable.clone());
            }
        }
        if grade_of_mesh == 0 {
            // No variable says so: the mesh's own file name may.
            if !lever_file(&vm.file, forced.as_deref()) {
                continue;
            }
            grade_of_mesh = 1;
        }
        let positions = positions_of(i);
        if positions.len() < 8 {
            continue;
        }
        let centroid = positions.iter().fold(Vec3::ZERO, |s, p| s + *p) / positions.len() as f32;
        let dist = (centroid - hip).length();
        if dist > 1.4 {
            continue;
        }
        let Some((grab, axis)) = lever_knob(&positions, pivot) else {
            continue;
        };
        if (grab - shoulder).length() > LEVER_REACH {
            continue;
        }
        let score = grade_of_mesh as f32 * 2.0 - dist;
        if best.as_ref().map(|b| score > b.0).unwrap_or(true) {
            best = Some((score, i, vars, grab, axis));
        }
    }
    let (_, mesh, mut vars, grab, axis) = best?;
    for n in GEAR_VARS {
        if v.var(n).is_some() && !vars.iter().any(|x| x == n) {
            vars.push(n.to_string());
        }
    }
    let clutch = CLUTCH_VARS
        .iter()
        .find(|n| v.var(n).is_some())
        .map(|n| n.to_string());
    let h = heading.to_radians();
    let d = grab - hip;
    let side = d.x * h.cos() - d.y * h.sin();
    let hand = if side >= 0.0 { 1 } else { 0 };
    Some(Shifter {
        mesh,
        vars,
        clutch,
        grab,
        axis,
        hand,
    })
}

/// The steering wheel: the mesh turned by `Axle_Steering_*` with the largest factor (a
/// road wheel turns by the steering angle itself, a steering wheel by 15-20 times it) that
/// lies within arm's reach of the seat.
pub(super) fn find_wheel(v: &impl DriverCar, hip: Vec3) -> Option<Wheel> {
    let mut best: Option<(f32, usize, usize, Mat4, String, f32)> = None;
    for (i, vm) in v.ty().meshes.iter().enumerate() {
        let def = &v.ty().model.meshes[vm.def_index];
        for (j, a) in def.animations.iter().enumerate() {
            if !a.variable.to_ascii_lowercase().starts_with("axle_steering")
                || a.factor.abs() < 200.0
                || a.kind != Some(omsi_model::AnimKind::Rot)
            {
                continue;
            }
            let origin = omsi_sim::anim::origin_matrix(&a.origins, vm.pivot);
            let c = origin.transform_point3(Vec3::ZERO);
            if (c - hip).length() > 1.2 {
                continue;
            }
            if best.as_ref().map(|b| a.factor.abs() > b.0).unwrap_or(true) {
                best = Some((a.factor.abs(), i, j, origin, a.variable.clone(), a.factor));
            }
        }
    }
    let (_, mesh, anim, origin, var, factor) = best?;
    let origin_point = origin.transform_point3(Vec3::ZERO);
    let centre = origin_point;
    let mut axis = origin.transform_vector3(Vec3::X).normalize_or_zero();
    // the axis points at the driver: at his shoulders, not his hips - a bus's wheel lies
    // nearly flat at the height of the hips, whose direction then says nothing (the SD202's
    // axis came out pointing down and the hands held the air under the rim); a wheel that
    // lies anywhere near flat faces up
    let shoulders = hip + Vec3::Z * 0.5;
    if (axis.z.abs() > 0.4 && axis.z < 0.0)
        || (axis.z.abs() <= 0.4 && axis.dot(shoulders - centre) < 0.0)
    {
        axis = -axis;
    }
    let mut up = (Vec3::Z - axis * axis.dot(Vec3::Z)).normalize_or_zero();
    if up.length_squared() < 0.5 {
        up = (Vec3::Y - axis * axis.dot(Vec3::Y)).normalize_or_zero();
    }
    // right as the driver sees it: facing the wheel along -axis
    let right = up.cross(axis).normalize_or_zero();
    let right = if right.x < 0.0 { -right } else { right };
    // Measure the rim cross-section and the true front plane of the rim, spokes, and button pods
    // (`measure_wheel_rim`), so open-palm steering and resting hands stay clear on any wheel
    // shape (flat bus wheels, deep-dished wheels, or multifunction wheels like Mercedes/Citaro).
    let vm = &v.ty().meshes[mesh];
    let loaded;
    let positions: &[Vec3] = if vm.data.positions.len() >= 12 {
        &vm.data.positions
    } else {
        loaded = omsi_o3d::load_mesh(&vm.file)
            .ok()
            .map(|m| omsi_geometry::mesh_from_o3d(&m).positions)
            .unwrap_or_default();
        &loaded
    };
    let (centre, radius, outer, tube, front) = measure_wheel_rim(positions, origin_point, axis);
    log::debug!(
        "driver: steering wheel rim {radius:.3} m (outer {outer:.3} m), tube {tube:.3} m, front {front:.3} m"
    );
    Some(Wheel {
        mesh,
        anim,
        var,
        factor,
        axis,
        centre,
        up,
        right,
        radius,
        outer,
        tube,
        front,
    })
}

/// Measure a steering wheel's centre, rim radius, outer edge, tube thickness, and true front
/// face clearance (including protruding spokes and multifunction button pods).
fn measure_wheel_rim(
    positions: &[Vec3],
    origin_point: Vec3,
    axis: Vec3,
) -> (Vec3, f32, f32, f32, f32) {
    let radius_of = |p: &Vec3| {
        let d = *p - origin_point;
        (d - axis * axis.dot(d)).length()
    };
    let mut radii: Vec<f32> = positions.iter().map(radius_of).collect();
    radii.sort_by(|a, b| a.total_cmp(b));
    let rim = if radii.len() < 12 {
        0.26
    } else {
        radii[(radii.len() as f32 * 0.93) as usize]
    };
    let pct = |v: &mut Vec<f32>, f: f32| {
        v.sort_by(|a, b| a.total_cmp(b));
        v[((v.len() - 1) as f32 * f) as usize]
    };
    // Prefer the tighter rim band (`r > 0.86 * rim`) so multifunction button pods on spokes do
    // not skew the rim's tube thickness or axial centre; fall back to `0.80 * rim` for sparse meshes.
    let mut ring: Vec<&Vec3> = positions
        .iter()
        .filter(|p| radius_of(p) > rim * 0.86)
        .collect();
    if ring.len() < 8 {
        ring = positions
            .iter()
            .filter(|p| radius_of(p) > rim * 0.80)
            .collect();
    }
    let (radius, along, outer, tube, rim_front) = if ring.len() >= 8 {
        let mut rs: Vec<f32> = ring.iter().map(|p| radius_of(p)).collect();
        let mut zs: Vec<f32> = ring.iter().map(|p| axis.dot(**p - origin_point)).collect();
        let (r0, r1) = (pct(&mut rs, 0.02), pct(&mut rs, 0.98));
        let (z0, z1) = (pct(&mut zs, 0.02), pct(&mut zs, 0.98));
        let along = (z0 + z1) * 0.5;
        let tube = ((r1 - r0).max(z1 - z0) * 0.5).clamp(0.01, 0.03);
        let radius = (r0 + r1) * 0.5;
        (radius, along, r1, tube, (z1 - along).max(tube))
    } else {
        (rim * 0.93, 0.0, rim, 0.017, 0.017)
    };
    // Measure the outermost wheel face across spokes/button pods (`r > 0.45 * rim`) so an open
    // palm sweeping over them clears protruding parts on any wheel design.
    let mut face_zs: Vec<f32> = positions
        .iter()
        .filter(|p| radius_of(p) > rim * 0.45)
        .map(|p| axis.dot(*p - origin_point))
        .collect();
    let spoke_front = if face_zs.len() >= 8 {
        pct(&mut face_zs, 0.99) - along
    } else {
        rim_front
    };
    let radius = radius.clamp(0.14, 0.32);
    let outer = outer.clamp(radius + tube, 0.36);
    let front = rim_front.max(spoke_front).clamp(tube, 0.14);
    let centre = origin_point + axis * along.clamp(-0.3, 0.3);
    (centre, radius, outer, tube, front)
}

#[cfg(test)]
mod grade_tests {
    use super::{grade, lever_file};
    use std::path::Path;

    #[test]
    fn dished_multifunction_wheel_reports_front_clearance_over_buttons() {
        use glam::Vec3;
        let origin = Vec3::ZERO;
        let axis = Vec3::Z;
        let mut pts = Vec::new();
        // Rim ring: radius 0.24 m, tube 0.016 m, centered at z = 0.05 m.
        for i in 0..32 {
            let a = (i as f32 / 32.0) * std::f32::consts::TAU;
            let (s, c) = a.sin_cos();
            for dz in [-0.016f32, 0.016] {
                for dr in [-0.016f32, 0.016] {
                    let r = 0.24 + dr;
                    pts.push(Vec3::new(c * r, s * r, 0.05 + dz));
                }
            }
        }
        // Multifunction spoke button pods jutting out to z = 0.095 m at r = 0.16 m.
        for i in 0..16 {
            let x = -0.17 + (i as f32 / 15.0) * 0.04;
            pts.push(Vec3::new(x, 0.0, 0.095));
            pts.push(Vec3::new(-x, 0.0, 0.095));
        }
        let (centre, radius, outer, tube, front) = super::measure_wheel_rim(&pts, origin, axis);
        assert!((radius - 0.24).abs() < 0.01, "radius {radius}");
        assert!(outer >= radius + tube - 1e-4, "outer {outer}");
        assert!(tube <= 0.02, "button pods skewed tube: {tube}");
        // Front face measured from `centre` must clear the protruding z = 0.095 button pods.
        let world_front = centre.z + front;
        assert!(
            world_front >= 0.094,
            "world front {world_front:.3} did not clear 0.095 button pods"
        );
    }

    #[test]
    fn a_gear_lever_is_told_from_the_switches_beside_it() {
        assert_eq!(grade("cockpit_wischer_drehschalter", None), 0);
        assert_eq!(grade("cockpit_blinker_schalter", None), 0);
        assert_eq!(grade("рычаг_КПП", None), 1);
        assert_eq!(grade("transmission_lever", None), 1);
        assert_eq!(grade("Gang", None), 1);
        assert_eq!(grade("Gang_Display", None), 0);
        assert_eq!(grade("Gear_Button", None), 0);
        assert_eq!(grade("Schalthebel_x", None), 2);
        assert_eq!(grade("Ganghebel", None), 2);
        assert_eq!(grade("gear_selector", None), 1);
        assert_eq!(grade("cockpit.gang_1", None), 1);
        assert_eq!(grade("Ausgang", None), 0);
        assert_eq!(grade("Eingang", None), 0);
        assert_eq!(grade("Mittelgang", None), 0);
        assert_eq!(grade("Durchgang", None), 0);
        assert_eq!(grade("Ganganzeige", None), 0);
        assert_eq!(grade("my_lever", Some("my_lever")), 3);
        assert!(lever_file(Path::new("model/рычаг_КПП.o3d"), None));
        assert!(lever_file(Path::new("model/Transmission_lever.o3d"), None));
        assert!(lever_file(Path::new("model/ganghebel.o3d"), None));
        assert!(!lever_file(
            Path::new("Vehicles/Bus_КПП/model/wiper.o3d"),
            None
        ));
        assert!(lever_file(Path::new("model/x_hebel.o3d"), Some("x_hebel")));
    }
}
