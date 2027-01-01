use super::*;

pub fn obb_ray_hit(
    o: &Obb,
    origin: DVec3,
    dir: DVec3,
    max_dist: f64,
    skip_inside: bool,
) -> Option<f64> {
    if !origin.is_finite() || !dir.is_finite() || !max_dist.is_finite() || max_dist <= 0.0 {
        return None;
    }
    let [r, f] = o.axes();
    let rel = origin.truncate() - o.center;
    let lo = DVec2::new(rel.dot(r), rel.dot(f));
    let ld = DVec2::new(dir.truncate().dot(r), dir.truncate().dot(f));
    if skip_inside
        && lo.x.abs() <= o.half.x
        && lo.y.abs() <= o.half.y
        && origin.z >= o.z0
        && origin.z <= o.z1
    {
        return None;
    }
    let mut t0 = 0.0f64;
    let mut t1 = max_dist;
    for (p, d, lo_b, hi_b) in [
        (lo.x, ld.x, -o.half.x, o.half.x),
        (lo.y, ld.y, -o.half.y, o.half.y),
        (origin.z, dir.z, o.z0, o.z1),
    ] {
        if d.abs() < 1e-12 {
            if p < lo_b || p > hi_b {
                return None;
            }
        } else {
            let inv = 1.0 / d;
            let (u0, u1) = ((lo_b - p) * inv, (hi_b - p) * inv);
            t0 = t0.max(u0.min(u1));
            t1 = t1.min(u0.max(u1));
            if t0 > t1 {
                return None;
            }
        }
    }
    (t0 >= 0.0 && t0 <= max_dist).then_some(t0)
}

impl CollisionWorld {
    pub fn ray_distance(&self, origin: DVec3, dir: DVec3, max_dist: f64) -> Option<f64> {
        if !origin.is_finite() || !dir.is_finite() || !max_dist.is_finite() || max_dist <= 0.0 {
            return None;
        }
        let len = dir.length();
        if !len.is_finite() || len < 1e-9 {
            return None;
        }
        let dir = dir / len;
        let end = origin + dir * max_dist;
        let horiz = (end - origin).truncate().length();
        let steps = (horiz / (CELL * 0.5)).ceil().max(1.0) as usize;
        let mut best = max_dist;
        let mut hit_any = false;
        let mut seen: Vec<usize> = Vec::new();
        for k in 0..=steps {
            let q = origin + (end - origin) * (k as f64 / steps as f64);
            let cell = ((q.x / CELL).floor() as i32, (q.y / CELL).floor() as i32);
            let Some(list) = self.grid.get(&cell) else {
                continue;
            };
            for &i in list {
                if seen.contains(&i) {
                    continue;
                }
                seen.push(i);
                if let Some(t) = obb_ray_hit(&self.boxes[i], origin, dir, best, true) {
                    best = t;
                    hit_any = true;
                }
            }
        }
        let span = Obb {
            center: (origin.truncate() + end.truncate()) * 0.5,
            half: DVec2::new(0.2, horiz * 0.5 + 0.2),
            heading: dir.x.atan2(dir.y),
            z0: origin.z.min(end.z),
            z1: origin.z.max(end.z),
            velocity: DVec2::ZERO,
            mass: 0.0,
            pole: None,
            id: -1,
        };
        for i in self.meshes_near(&span) {
            let m = &self.meshes[i];
            if obb_ray_hit(&m.bounds, origin, dir, best, false).is_none() {
                continue;
            }
            let msteps = (horiz / PART_CELL).ceil().max(1.0) as usize;
            for k in 0..msteps {
                let p0 = origin + dir * (max_dist * (k as f64 / msteps as f64));
                let p1 = origin + dir * (max_dist * ((k + 1) as f64 / msteps as f64));
                if k as f64 / msteps as f64 * max_dist > best {
                    break;
                }
                let piece = Obb {
                    center: (p0.truncate() + p1.truncate()) * 0.5,
                    half: DVec2::new(0.1, (max_dist / msteps as f64) * 0.5 + 0.1),
                    heading: span.heading,
                    z0: p0.z.min(p1.z),
                    z1: p0.z.max(p1.z),
                    ..span
                };
                for p in m.parts_near(&piece, None) {
                    if let Some(t) = obb_ray_hit(&p, origin, dir, best, true) {
                        best = t;
                        hit_any = true;
                    }
                }
            }
        }
        hit_any.then_some(best)
    }
}

#[cfg(test)]
#[path = "ray_tests.rs"]
mod ray_tests;
