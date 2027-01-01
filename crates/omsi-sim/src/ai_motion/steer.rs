//! What a driver's steering allows for beyond pure pursuit: the way's own bend.

use super::dir;
use glam::{DVec2, DVec3};
use std::f32::consts::FRAC_PI_2;

/// The way's curvature (1/m, + = to the right) at the rear axle's place (`rot_long` along the
/// body) `lag` seconds ahead, for the wheel's, over half the look and 3 m at least: a junction's
/// kink is steered as a short bend, not as one jump of the wheel, and a pull-out from right
/// behind a bus (an 8 m lane change from standing) is not followed so exactly that the nose
/// swings round into the bus's corner - read over 1 m, it did.
fn track_curvature(
    rot_long: f32,
    (speed, lag): (f32, f32),
    look: f32,
    way: &dyn Fn(f32) -> DVec3,
) -> f32 {
    let at = rot_long + lag * speed.max(0.0);
    let h = (0.5 * look).max(3.0);
    let (a, b, c) = (
        way(at - h).truncate(),
        way(at).truncate(),
        way(at + h).truncate(),
    );
    let (u, w) = (b - a, c - b);
    if u.length() < 1e-3 || w.length() < 1e-3 {
        return 0.0;
    }
    let turn = (u.x * w.y - u.y * w.x).atan2(u.dot(w));
    // (x·y' - y·x' is + for a turn to the left in east/north; the heading turns right)
    (-turn / (0.5 * (u.length() + w.length()))) as f32
}

/// What pure pursuit steers for (1/m) with the rear axle exactly on its way, heading
/// along it: the circle through the way here, `p`, and the point `aim` on it ahead.
fn chord_curvature(rot_long: f32, p: DVec2, aim: DVec2, way: &dyn Fn(f32) -> DVec3) -> f32 {
    let t = way(rot_long + 0.5).truncate() - way(rot_long - 0.5).truncate();
    let g = aim - p;
    if t.length() < 1e-3 || g.length() < 1e-3 {
        return 0.0;
    }
    let fwd = t.normalize();
    let right = DVec2::new(fwd.y, -fwd.x);
    let alpha = (g.dot(right) as f32)
        .atan2(g.dot(fwd) as f32)
        .clamp(-FRAC_PI_2, FRAC_PI_2);
    2.0 * alpha.sin() / (g.length() as f32).max(1.0)
}

/// Pure pursuit alone steers for the chord to its aim point, not for the bend: it turns in
/// early, cuts the inside by about look²/8R (0.35 m on a 12 m bend at 19 km/h, more as the look
/// grows with speed) and runs out wide where the bend ends. What it would steer standing
/// exactly on its way is taken out again and the way's own curvature put in: on the way, it
/// steers the bend; beside it, pure pursuit still pulls it back. This is what to add
/// (1/m); `here` and `aim` are the way's points at the rear axle and at the look ahead.
pub(crate) fn bend_correction(
    rot_long: f32,
    speed_lag: (f32, f32),
    look: f32,
    (here, aim): (DVec2, DVec2),
    way: &dyn Fn(f32) -> DVec3,
) -> f32 {
    track_curvature(rot_long, speed_lag, look, way) - chord_curvature(rot_long, here, aim, way)
}

/// The curvature (1/m) that takes a rear axle at `rear`, heading `heading` (deg), along its way.
pub(crate) fn pursue(
    rear: DVec2,
    heading: f64,
    rot_long: f32,
    speed_lag: (f32, f32),
    look: f32,
    way: &dyn Fn(f32) -> DVec3,
) -> f32 {
    let fwd = dir(heading);
    let right = DVec2::new(fwd.y, -fwd.x);
    let (here, aim) = (way(rot_long).truncate(), way(rot_long + look).truncate());
    let g = aim - rear;
    let alpha = (g.dot(right) as f32)
        .atan2(g.dot(fwd) as f32)
        .clamp(-FRAC_PI_2, FRAC_PI_2);
    2.0 * alpha.sin() / (g.length() as f32).max(1.0)
        + bend_correction(rot_long, speed_lag, look, (here, aim), way)
}

#[cfg(test)]
mod tests {
    use super::super::{AiBody, MotionKind, dir, tests::golf};
    use glam::{DVec2, DVec3};

    /// A way: straight north for 50 m, a quarter turn right of radius `r`, then straight east.
    fn quarter(r: f64, s: f64) -> DVec3 {
        let arc = r * std::f64::consts::FRAC_PI_2;
        if s < 50.0 {
            DVec3::new(0.0, s, 10.0)
        } else if s < 50.0 + arc {
            let a = (s - 50.0) / r;
            DVec3::new(r - r * a.cos(), 50.0 + r * a.sin(), 10.0)
        } else {
            DVec3::new(r + (s - 50.0 - arc), 50.0 + r, 10.0)
        }
    }

    /// How far `p` is beside `quarter(r, ..)` (m, + = outside the turn).
    fn beside_quarter(r: f64, p: DVec2) -> f64 {
        if p.y < 50.0 {
            -p.x
        } else if p.x < r {
            (p - DVec2::new(r, 50.0)).length() - r
        } else {
            p.y - (50.0 + r)
        }
    }

    #[test]
    fn keeps_to_its_lane_into_through_and_out_of_a_bend() {
        // at the speed the planner allows a car on each bend (3 m/s² sideways), the rear axle
        // stays within 0.2 m of its way the whole time: pure pursuit alone turned in early and
        // cut 0.3-0.5 m inside on the way in, and ran as much wide on the way out
        let def = golf();
        let wb = (def.axles[0].long - def.axles[1].long) as f64;
        for r in [8.0, 12.0, 20.0, 35.0, 60.0] {
            let speed = (3.0 * r as f32).sqrt();
            let mut body = AiBody::new(&def, MotionKind::Road);
            let dt = 1.0 / 30.0;
            let mut s = 0.0f64;
            body.place(&|d| quarter(r, s + d as f64), None, None, speed);
            let (mut rear, mut nose) = (0.0f64, 0.0f64);
            while s < 90.0 + 1.6 * r {
                s += (speed * dt) as f64;
                let at = s;
                body.step(dt, speed, &|d| quarter(r, at + d as f64), None, None);
                rear = rear.max(beside_quarter(r, body.rear).abs());
                // (the nose swings out by about wheelbase²/2r: that is the car, not the driver)
                let front = body.rear + dir(body.heading) * wb;
                nose = nose.max(-beside_quarter(r, front));
            }
            assert!(rear < 0.2, "r {r}: rear axle {rear:.2} m off its way");
            assert!(nose < 0.1, "r {r}: nose cuts {nose:.2} m inside the bend");
        }
    }
}
