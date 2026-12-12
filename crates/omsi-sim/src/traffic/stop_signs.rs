//! Stop signs (#1941): OMSI has no rule for them. A side road with a stop sign gives way
//! just as one with a give-way sign does (`[rule] priority`), so the AI rolled over the
//! line whenever the main road was clear. A stop sign is known here by its object's file:
//! the paths of a junction that start beside one are marked (`Lane::stop_sign`), and an
//! AI driver halts at their line before going on (`TrafficSim::junction_stop`).

use super::{DEFAULT_PRIORITY, Lane, LaneKind, wrap_deg};
use glam::DVec3;

/// Is this object file a stop sign? By its name, as the add-ons and the stock signs call
/// them: "stop sign", "Stoppschild", German sign 206 ("VZ 206", "Z206"), Polish B-20.
/// A bus stop, a stop light or a stop line is not one.
pub fn is_stop_sign(file: &str) -> bool {
    let f = file.replace('\\', "/").to_ascii_lowercase();
    let name = f.rsplit('/').next().unwrap_or(&f);
    let stem = name.strip_suffix(".sco").unwrap_or(name);
    let squeezed: String = stem.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    let words: Vec<&str> = stem
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let not_a_sign = [
        "bus", "halt", "light", "ampel", "line", "linie", "lamp", "licht",
    ];
    if words
        .iter()
        .any(|w| not_a_sign.iter().any(|n| w.contains(n)))
    {
        return false;
    }
    if ["stopsign", "stopschild", "stoppschild", "stopptafel"]
        .iter()
        .any(|k| squeezed.contains(k))
    {
        return true;
    }
    // (in a folder of signs: the folder says what the number is)
    let signs = ["zeichen", "sign", "schild", "znak", "vz", "signs"]
        .iter()
        .any(|k| f.contains(k));
    let number = |n: &str| {
        words
            .iter()
            .any(|w| *w == n || w.strip_prefix('z') == Some(n))
    };
    signs
        && (words.contains(&"stop")
            || words.contains(&"stopp")
            || number("206")
            || squeezed.contains("vz206")
            || (f.contains("znak") && (words.contains(&"b20") || squeezed.contains("b20"))))
}

/// How far before a path's start (m) its stop sign may stand, and how far after.
const SIGN_BEFORE: f64 = 12.0;
const SIGN_AFTER: f64 = 4.0;
/// How far to the side of the path (m).
const SIGN_SIDE: (f64, f64) = (1.0, 9.0);

/// Mark the junction paths (objects' paths, not rails, not of the main road) that start
/// beside one of these stop signs (where it stands, its heading), facing along the path
/// or against it: the paths out of that side road.
pub fn mark_stop_signs(lanes: &mut [Lane], signs: &[(DVec3, f64)]) {
    if signs.is_empty() {
        return;
    }
    for l in lanes.iter_mut() {
        if l.source != 2
            || l.kind == LaneKind::Rail
            || l.priority > DEFAULT_PRIORITY + 0.5
            || l.points.len() < 2
        {
            continue;
        }
        let h = l.start_heading();
        let dir = DVec3::new(
            (h as f64).to_radians().sin(),
            (h as f64).to_radians().cos(),
            0.0,
        );
        let right = DVec3::new(dir.y, -dir.x, 0.0);
        let start = l.points[0];
        l.stop_sign = signs.iter().any(|&(at, heading)| {
            let d = at - start;
            let (along, side) = (d.dot(dir), d.dot(right).abs());
            let turned = wrap_deg(heading as f32 - h).abs();
            (-SIGN_BEFORE..=SIGN_AFTER).contains(&along)
                && (SIGN_SIDE.0..=SIGN_SIDE.1).contains(&side)
                && !(35.0..=145.0).contains(&turned)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stop_signs_are_known_by_their_files() {
        for f in [
            "Sceneryobjects\\Verkehrszeichen\\VZ_206.sco",
            "Sceneryobjects/Signs/Z206.sco",
            "Sceneryobjects\\My_Signs\\Stop_Sign.sco",
            "Sceneryobjects\\Addon\\stopschild_2.sco",
            "Sceneryobjects\\Znaki\\znak_B-20.sco",
            "Sceneryobjects\\US_Signs\\stop.sco",
        ] {
            assert!(is_stop_sign(f), "{f}");
        }
        for f in [
            "Sceneryobjects\\Haltestellen\\Bus_Stop.sco",
            "Sceneryobjects\\Signs\\busstop_sign.sco",
            "Sceneryobjects\\Ampeln\\Stop_Light.sco",
            "Sceneryobjects\\Signs\\stop_line.sco",
            "Sceneryobjects\\Verkehrszeichen\\VZ_205.sco",
            "Sceneryobjects\\Haus\\Stop_Shop.sco",
            "Sceneryobjects\\Kreuzung\\X_206.sco",
        ] {
            assert!(!is_stop_sign(f), "{f}");
        }
    }

    /// A path going north from (0, 0), of a junction object.
    fn path(priority: f32) -> Lane {
        let mut l = super::super::LaneBuilder::polyline(
            vec![DVec3::ZERO, DVec3::new(0.0, 20.0, 0.0)],
            LaneKind::Street,
            3.0,
        );
        l.source = 2;
        l.priority = priority;
        l
    }

    #[test]
    fn the_paths_starting_beside_a_stop_sign_are_marked() {
        // the sign on the right, 3 m before the line, facing the drivers coming up to it
        let sign = (DVec3::new(3.0, -3.0, 0.0), 180.0);
        let mut lanes = vec![path(64.0), path(DEFAULT_PRIORITY), path(192.0)];
        mark_stop_signs(&mut lanes, &[sign]);
        assert!(
            lanes[0].stop_sign && lanes[1].stop_sign,
            "the side road's paths"
        );
        assert!(!lanes[2].stop_sign, "not the main road's");
        // too far off, behind the line, turned across the road, or a spline's lane
        for (at, heading) in [
            (DVec3::new(3.0, -20.0, 0.0), 180.0),
            (DVec3::new(3.0, 10.0, 0.0), 180.0),
            (DVec3::new(15.0, -3.0, 0.0), 180.0),
            (DVec3::new(3.0, -3.0, 0.0), 90.0),
        ] {
            let mut lanes = vec![path(64.0)];
            mark_stop_signs(&mut lanes, &[(at, heading)]);
            assert!(!lanes[0].stop_sign, "{at} {heading}");
        }
        let mut lanes = vec![path(64.0)];
        lanes[0].source = 1;
        mark_stop_signs(&mut lanes, &[sign]);
        assert!(!lanes[0].stop_sign);
    }
}
