//! A strip of ground looked along, as a parking sensor does.

use super::Obb;
use glam::{DVec2, DVec3};

/// The strip on the ground looked at, its near edge at `from`.
pub fn ahead(from: DVec3, heading: f64, reach: f64, width: f64, height: f64) -> Obb {
    let (s, c) = heading.to_radians().sin_cos();
    Obb {
        center: from.truncate() + DVec2::new(s, c) * reach * 0.5,
        half: DVec2::new(width, reach) * 0.5,
        heading: heading.to_radians(),
        z0: from.z,
        z1: from.z + height,
        ..Obb::point(from, 0.0)
    }
}

/// How far along the strip the first of `found` is.
pub fn first(strip: &Obb, found: &[Obb]) -> Option<f64> {
    let edge = Obb {
        center: strip.center - strip.axes()[1] * strip.half.y,
        half: DVec2::new(strip.half.x, 0.0),
        ..*strip
    };
    (found.iter())
        .filter(|o| o.z0 < strip.z1 && o.z1 > strip.z0 && strip.separation(o) < 0.0)
        .map(|o| edge.separation(o).max(0.0))
        .min_by(f64::total_cmp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_thing_in_the_strip_is_measured_and_what_lies_beside_or_under_it_is_not() {
        let at = |x: f64, y: f64, top: f64| Obb {
            z0: 0.0,
            z1: top,
            ..Obb::point(DVec3::new(x, y, 0.0), 0.1)
        };
        // (looking west from the origin, over a kerb)
        let s = ahead(DVec3::new(0.0, 0.0, 0.25), 270.0, 3.0, 1.0, 1.95);
        let kerb = at(-0.5, 0.0, 0.15);
        let beside = at(-0.5, 0.8, 1.0);
        let behind = at(0.5, 0.0, 1.0);
        let far = at(-3.5, 0.0, 1.0);
        assert_eq!(first(&s, &[kerb, beside, behind, far]), None);
        let d = first(&s, &[at(-2.1, 0.3, 1.0), at(-1.1, -0.3, 1.0)]).unwrap();
        assert!((d - 1.0).abs() < 1e-6, "{d}");
    }
}
