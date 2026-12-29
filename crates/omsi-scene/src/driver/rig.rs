//! Finding what the driver's hands take in the bus's model: the steering wheel (its mesh,
//! axis, centre and rim) and the gear lever (its knob and foot).

use super::*;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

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

/// How far from `axis` through `centre` the outermost vertices are, a few stray ones left out.
fn outer_radius(positions: &[Vec3], centre: Vec3, axis: Vec3) -> f32 {
    let mut radii: Vec<f32> = positions
        .iter()
        .map(|p| {
            (*p - centre)
                .reject_from(axis.normalize_or(Vec3::Z))
                .length()
        })
        .collect();
    radii.sort_by(f32::total_cmp);
    radii
        .get((radii.len() as f32 * 0.93) as usize)
        .copied()
        .unwrap_or(0.0)
}

/// Which of the meshes `files` that turn with a wheel is its rim: `find` says so the first time
/// they are asked for together (every bus of the traffic would read them all from the disk).
fn pick_once(files: Vec<PathBuf>, find: impl FnOnce() -> usize) -> usize {
    static PICKS: Mutex<BTreeMap<Vec<PathBuf>, usize>> = Mutex::new(BTreeMap::new());
    if files.len() < 2 {
        return 0;
    }
    let known = PICKS.lock().ok().and_then(|p| p.get(&files).copied());
    known.unwrap_or_else(|| {
        let pick = find().min(files.len() - 1);
        if let Ok(mut p) = PICKS.lock() {
            p.insert(files, pick);
        }
        pick
    })
}

/// The steering wheel: the mesh turned by `Axle_Steering_*` with the largest factor (a
/// road wheel turns by the steering angle itself, a steering wheel by 15-20 times it) that
/// lies within arm's reach of the seat.
pub(super) fn find_wheel(v: &impl DriverCar, hip: Vec3) -> Option<Wheel> {
    let mut found: Vec<(usize, usize, Mat4, String, f32)> = Vec::new();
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
            if (c - hip).length() <= 1.2 {
                found.push((i, j, origin, a.variable.clone(), a.factor));
            }
        }
    }
    let most = found.iter().map(|f| f.4.abs()).fold(0.0, f32::max);
    found.retain(|f| f.4.abs() > most * 0.98);
    let mesh_points = |i: usize| -> std::borrow::Cow<'_, [Vec3]> {
        let vm = &v.ty().meshes[i];
        if vm.data.positions.len() >= 12 {
            return (&vm.data.positions[..]).into();
        }
        omsi_o3d::load_mesh(&vm.file)
            .ok()
            .map(|m| omsi_geometry::mesh_from_o3d(&m).positions)
            .unwrap_or_default()
            .into()
    };
    // (the hub, its badge and a timetable clipped to it turn with the rim: the rim is the
    // widest of them that a pair of arms could hold)
    if found.is_empty() {
        return None;
    }
    let files = found.iter().map(|f| v.ty().meshes[f.0].file.clone());
    let pick = pick_once(files.collect(), || {
        let widths: Vec<i32> = found
            .iter()
            .map(|f| {
                let (c, axis) = (
                    f.2.transform_point3(Vec3::ZERO),
                    f.2.transform_vector3(Vec3::X).normalize_or_zero(),
                );
                let r = outer_radius(&mesh_points(f.0), c, axis);
                if r < 0.4 { (r * 100.0) as i32 } else { 0 }
            })
            .collect();
        let most = widths.iter().copied().max().unwrap_or(0);
        // (not the simpler copy for far away, a little wider)
        widths.iter().position(|w| *w + 2 >= most).unwrap_or(0)
    });
    let (mesh, anim, origin, var, factor) = found.swap_remove(pick);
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
    // the rim: the ring the farthest vertices form round the axis (a spoke or the hub is
    // nearer; a few stray vertices are left out). An AI copy of a bus keeps no vertices on
    // the CPU: its wheel is read from the file (a guessed size left the AI drivers' hands
    // floating over the rim).
    let positions = mesh_points(mesh);
    let radius_of = |p: &Vec3| {
        let d = *p - centre;
        (d - axis * axis.dot(d)).length()
    };
    // (an AI copy of a bus keeps no vertices on the CPU: a bus wheel's size then)
    let rim = if positions.len() < 12 {
        0.26
    } else {
        outer_radius(&positions, centre, axis)
    };
    // The rim's cross-section, from the ring of its vertices (a spoke or the hub is nearer
    // the axis): the middle of the tube across and along the axis, and how thick it is. The
    // animation's origin may be anywhere on the axis, the foot of the column as often as the
    // hub; and a guessed tube - a fixed 93 % of the outer radius, 8 mm over the ring's mean
    // height - put the fingers' fist 2-3 cm beside the SD202's rim, closed round the air.
    let pct = |v: &mut Vec<f32>, f: f32| {
        v.sort_by(|a, b| a.total_cmp(b));
        v[((v.len() - 1) as f32 * f) as usize]
    };
    let ring: Vec<&Vec3> = positions
        .iter()
        .filter(|p| radius_of(p) > rim * 0.8)
        .collect();
    let (radius, along, tube) = if ring.len() >= 8 {
        let mut rs: Vec<f32> = ring.iter().map(|p| radius_of(p)).collect();
        let mut zs: Vec<f32> = ring.iter().map(|p| axis.dot(**p - origin_point)).collect();
        let (r0, r1) = (pct(&mut rs, 0.02), pct(&mut rs, 0.98));
        let (z0, z1) = (pct(&mut zs, 0.02), pct(&mut zs, 0.98));
        (
            (r0 + r1) * 0.5,
            (z0 + z1) * 0.5,
            ((r1 - r0).max(z1 - z0) * 0.5).clamp(0.01, 0.03),
        )
    } else {
        (rim * 0.93, 0.0, 0.017)
    };
    let centre = origin_point + axis * along.clamp(-0.3, 0.3);
    let radius = radius.clamp(0.14, 0.32);
    log::debug!(
        "driver: steering wheel rim {radius:.3} m round the axis, tube {tube:.3} m thick (radius)"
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
        tube,
    })
}

#[cfg(test)]
mod grade_tests {
    use super::{grade, lever_file};
    use std::path::Path;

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

#[cfg(test)]
mod wheel_tests {
    use super::pick_once;

    #[test]
    fn buses_that_share_a_hub_each_get_their_own_rim() {
        let files = |names: &[&str]| {
            names
                .iter()
                .map(|n| format!("wheel_tests/{n}").into())
                .collect()
        };
        assert_eq!(pick_once(files(&["hub", "rim"]), || 1), 1);
        assert_eq!(pick_once(files(&["hub", "badge", "rim"]), || 2), 2);
        assert_eq!(pick_once(files(&["hub", "rim"]), || unreachable!()), 1);
        assert_eq!(pick_once(files(&["rim"]), || unreachable!()), 0);
    }
}
