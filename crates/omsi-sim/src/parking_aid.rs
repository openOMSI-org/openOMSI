//! The parking aid for any bus: how far the nearest thing behind it (or in front of it) is,
//! the beeps that tell it, where a reversing camera sits on it and the guide lines over that
//! camera's picture. It only looks and tells; how the bus drives stays its scripts' own.

use crate::VehicleInstance;
use crate::collision::Obb;
use glam::DVec2;

/// Beyond this the sensors hear nothing (m).
const REACH: f64 = 3.0;
/// The same in front, where a bus stands close behind others all day.
const REACH_AHEAD: f64 = 1.5;
/// Closer than this the beeps run into one another (m).
const TOUCHING: f64 = 0.35;
/// How far beside the body the sensors still hear (m).
const BESIDE: f64 = 0.15;
/// What reaches no higher than this over the road goes under a bumper: kerbs, plates (m).
const KERB: f64 = 0.3;
/// Faster than this the sensors in front keep quiet (m/s).
const CREEP: f32 = 3.0;

/// The camera's downward look and its field of view from top to bottom (degrees).
const PITCH: f32 = 42.0;
const FOV: f32 = 76.0;

/// What the `parking_aid` setting switches on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Aid {
    pub behind: bool,
    pub ahead: bool,
    pub camera: bool,
}

impl Aid {
    pub fn from_setting(word: &str) -> Aid {
        let (behind, ahead, camera) = match word {
            "sensors" => (true, false, false),
            "camera" => (true, false, true),
            "both" => (true, true, true),
            _ => (false, false, false),
        };
        Aid {
            behind,
            ahead,
            camera,
        }
    }

    /// Without what the bus brings along itself.
    pub fn without(self, own: Own) -> Aid {
        Aid {
            behind: self.behind && !own.sensors,
            ahead: self.ahead && !own.sensors,
            camera: self.camera && !own.camera,
        }
    }
}

/// The parking aids a bus has of its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Own {
    pub sensors: bool,
    pub camera: bool,
}

/// What `v` has of its own: told by the names its scripts use, a camera also by a mirror
/// camera of the bus that sits in the middle of its rear.
pub fn own(v: &VehicleInstance) -> Own {
    let named = |words: &[&str]| {
        v.var_index()
            .keys()
            .any(|name| words.iter().any(|w| name.contains(w)))
    };
    let at_the_rear = |cameras: &[omsi_vehicle::Camera], bb: Option<[f32; 6]>| {
        bb.is_some_and(|bb| {
            let rear = bb[4] - bb[1] * 0.5;
            cameras
                .iter()
                .any(|c| c.pos[0].abs() < 0.5 && c.pos[1] < rear + 1.0)
        })
    };
    let def = match v.trailers.last() {
        Some(t) => &t.ty.def,
        None => &v.ty.def,
    };
    Own {
        sensors: named(&["parksens", "einparkhilfe", "parkpilot", "parkdist"]),
        camera: named(&["rearcam", "reversecam", "reversingcam", "rueckfahrkamera"])
            || at_the_rear(&def.cameras_reflexion, def.bounding_box),
    }
}

/// The bus has its reverse gear in: its reversing lamps say so, or its gearbox, and a bus
/// that tells neither by rolling backwards.
pub fn reversing(v: &VehicleInstance) -> bool {
    let on = |name: &str| v.var(name).map(|x| x > 0.5);
    let told = [on("lights_rueckfahr"), on("antrieb_getr_reverse")];
    if told.contains(&Some(true)) || v.var("antrieb_getr_aktugang").is_some_and(|g| g < -0.5) {
        return true;
    }
    told == [None, None] && v.physics.speed < -0.3
}

/// How far (m) the nearest thing in `obstacles` is from the end of `body` - its rear, or its
/// front with `ahead` - straight along it and as wide as it is.
fn gap(body: &Obb, ahead: bool, obstacles: &[Obb]) -> Option<f64> {
    let [right, forward] = body.axes();
    let out = if ahead { forward } else { -forward };
    let side = body.half.x + BESIDE;
    obstacles
        .iter()
        .filter(|o| o.z1 > body.z0 + KERB && o.z0 < body.z1)
        .filter_map(|o| {
            let corners = o.corners().map(|c| {
                let rel = c - body.center;
                DVec2::new(rel.dot(right), rel.dot(out) - body.half.y)
            });
            reach_of(&corners, side)
        })
        .min_by(f64::total_cmp)
}

/// The nearest point of the shape `corners` (x across, y away from the bumper) between
/// `-side` and `side`; nothing for one that lies beside or wholly behind the bumper.
fn reach_of(corners: &[DVec2; 4], side: f64) -> Option<f64> {
    let (mut near, mut far) = (f64::MAX, f64::MIN);
    let mut take = |y: f64| {
        near = near.min(y);
        far = far.max(y);
    };
    for (i, &a) in corners.iter().enumerate() {
        let b = corners[(i + 1) % 4];
        if a.x.abs() <= side {
            take(a.y);
        }
        for x in [-side, side] {
            if (a.x - x) * (b.x - x) < 0.0 {
                take(a.y + (b.y - a.y) * (x - a.x) / (b.x - a.x));
            }
        }
    }
    (far > 0.0 && near < f64::MAX).then_some(near.max(0.0))
}

/// The body (`z0` at the road under it) the sensors at that end sit on: an articulated
/// bus's rear is that of its last section.
fn body(v: &VehicleInstance, ahead: bool) -> Option<Obb> {
    let (bb, at, heading) = match v.trailers.last().filter(|_| !ahead) {
        Some(t) => (t.ty.def.bounding_box?, t.position, t.body_heading()),
        None => (v.ty.def.bounding_box?, v.position, v.heading),
    };
    let mut b = Obb::from_box(bb, at, heading);
    b.z0 = at.z;
    Some(b)
}

/// How far (m) the nearest thing is that the sensors at that end hear now.
pub fn distance(v: &VehicleInstance, ahead: bool) -> Option<f64> {
    let body = body(v, ahead)?;
    let reach = if ahead { REACH_AHEAD } else { REACH };
    let [_, forward] = body.axes();
    let out = if ahead { forward } else { -forward };
    let zone = Obb {
        center: body.center + out * (body.half.y + reach * 0.5),
        half: DVec2::new(body.half.x + BESIDE, reach * 0.5),
        z0: body.z0 + KERB,
        ..body
    };
    let mut things = match &v.collision {
        Some(world) => world.obstacles_near(&zone),
        None => Vec::new(),
    };
    things.retain(|o| o.id < 0 || !v.knocked.contains(&o.id));
    things.extend(v.dynamic_boxes.iter().chain(&v.peers.boxes).copied());
    gap(&body, ahead, &things).filter(|d| *d <= reach)
}

/// What the sensors say now: how far the thing is, and whether it is in front.
pub fn heard(v: &VehicleInstance, aid: Aid, reversing: bool) -> Option<(f64, bool)> {
    if reversing {
        return distance(v, false)
            .filter(|_| aid.behind)
            .map(|d| (d, false));
    }
    let creeping = v.physics.speed > 0.1 && v.physics.speed < CREEP;
    if !aid.ahead || !creeping {
        return None;
    }
    distance(v, true).map(|d| (d, true))
}

/// Seconds from one beep to the next at that distance (m).
fn pause(distance: f64) -> f32 {
    let t = ((distance - TOUCHING) / (REACH - TOUCHING)).clamp(0.0, 1.0) as f32;
    BEEP + 0.75 * t
}

/// A beep's length (s): at the closest the pauses are none.
pub const BEEP: f32 = 0.08;

/// The clock of the beeps.
#[derive(Clone, Copy, Debug, Default)]
pub struct Beeper {
    since: f32,
}

impl Beeper {
    /// `dt` seconds on, with something that far away: whether a beep starts now. What comes
    /// into reach is told at once.
    pub fn step(&mut self, dt: f32, distance: Option<f64>) -> bool {
        self.since += dt;
        let due = distance.is_some_and(|d| self.since >= pause(d));
        if due {
            self.since = 0.0;
        }
        due
    }
}

/// One beep, 16-bit mono, faded in and out so that it does not click.
pub fn beep(rate: u32) -> Vec<i16> {
    let n = (rate as f32 * BEEP) as usize;
    let fade = (rate as f32 * 0.005).max(1.0);
    (0..n)
        .map(|i| {
            let edge = (i.min(n - 1 - i) as f32 / fade).min(1.0);
            let t = i as f32 / rate as f32;
            ((std::f32::consts::TAU * 1000.0 * t).sin() * edge * 9000.0) as i16
        })
        .collect()
}

/// Where the reversing camera sits and looks, in the frame of the bus's last section: over
/// the middle of its rear, down at the road behind.
pub fn camera(v: &VehicleInstance) -> Option<omsi_vehicle::Camera> {
    let bb = match v.trailers.last() {
        Some(t) => t.ty.def.bounding_box?,
        None => v.ty.def.bounding_box?,
    };
    Some(omsi_vehicle::Camera {
        pos: [bb[3], bb[4] - bb[1] * 0.5 - 0.05, height(bb)],
        fov: FOV,
        yaw: 180.0,
        pitch: -PITCH,
        fixed: true,
        ..Default::default()
    })
}

fn height(bb: [f32; 6]) -> f32 {
    (bb[5] + bb[2] * 0.5 - 0.2).clamp(1.0, 2.8)
}

/// Where a point of the road, `x` m to the side and `d` m behind the camera, is in a picture
/// `aspect` wide: -1 to 1 across and up.
fn on_picture(x: f32, d: f32, h: f32, aspect: f32) -> (f32, f32) {
    let (s, c) = PITCH.to_radians().sin_cos();
    let tan = (FOV * 0.5).to_radians().tan();
    let depth = d * c + h * s;
    (x / (depth * tan * aspect), (d * s - h * c) / (depth * tan))
}

/// The guide lines over the camera's picture as RGBA pixels: the bus's width straight back,
/// with a line across at half a metre (red), a metre and a half (yellow) and three (green).
pub fn guide_lines(v: &VehicleInstance, width: u32, high: u32) -> Option<Vec<u8>> {
    let bb = match v.trailers.last() {
        Some(t) => t.ty.def.bounding_box?,
        None => v.ty.def.bounding_box?,
    };
    Some(lines(bb[0] * 0.5, height(bb), width, high))
}

fn lines(half: f32, h: f32, width: u32, high: u32) -> Vec<u8> {
    let mut rgba = vec![0u8; (width * high * 4) as usize];
    let aspect = width as f32 / high as f32;
    let mut dot = |x: f32, d: f32, colour: [u8; 3]| {
        let (px, py) = on_picture(x, d, h, aspect);
        let cx = ((px + 1.0) * 0.5 * width as f32) as i64;
        let cy = ((1.0 - py) * 0.5 * high as f32) as i64;
        for (ox, oy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            let (x, y) = (cx + ox, cy + oy);
            if x >= 0 && y >= 0 && x < width as i64 && y < high as i64 {
                let at = ((y * width as i64 + x) * 4) as usize;
                rgba[at..at + 3].copy_from_slice(&colour);
                rgba[at + 3] = 255;
            }
        }
    };
    const STEPS: u32 = 400;
    let zones = [
        (0.0, 0.5, [235, 60, 50]),
        (0.5, 1.5, [240, 200, 40]),
        (1.5, 3.0, [70, 200, 90]),
    ];
    for (from, to, colour) in zones {
        for k in 0..=STEPS {
            let t = k as f32 / STEPS as f32;
            let d = from + (to - from) * t;
            dot(-half, d, colour);
            dot(half, d, colour);
            dot(half * (2.0 * t - 1.0), to, colour);
        }
    }
    rgba
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::DVec3;

    fn bus() -> Obb {
        // 12 m long, 2.5 m wide, heading north; its rear at y = -6
        Obb::from_box([2.5, 12.0, 3.0, 0.0, 0.0, 1.5], DVec3::ZERO, 0.0)
    }

    fn thing(x: f64, y: f64, tall: f32) -> Obb {
        let bb = [1.0, 1.0, tall, 0.0, 0.0, tall * 0.5];
        Obb::from_box(bb, DVec3::new(x, y, 0.0), 0.0)
    }

    #[test]
    fn the_nearest_thing_behind_is_measured_from_the_rear() {
        let far = thing(0.0, -8.5, 1.0);
        let near = thing(0.5, -7.5, 1.0);
        let d = gap(&bus(), false, &[far, near]).unwrap();
        assert!((d - 1.0).abs() < 1e-6, "{d}");
        assert_eq!(gap(&bus(), true, &[far, near]), None);
    }

    #[test]
    fn kerbs_and_what_stands_beside_the_way_are_not_heard() {
        let kerb = thing(0.0, -7.0, 0.15);
        let beside = thing(2.5, -7.0, 1.0);
        assert_eq!(gap(&bus(), false, &[kerb, beside]), None);
    }

    #[test]
    fn a_wall_wider_than_the_bus_is_heard() {
        let bb = [40.0, 0.5, 3.0, 0.0, 0.0, 1.5];
        let wall = Obb::from_box(bb, DVec3::new(0.0, -8.25, 0.0), 0.0);
        let d = gap(&bus(), false, &[wall]).unwrap();
        assert!((d - 2.0).abs() < 1e-6, "{d}");
    }

    #[test]
    fn the_beeps_get_faster_towards_the_obstacle() {
        let count = |d: Option<f64>| {
            let mut b = Beeper::default();
            (0..500).filter(|_| b.step(0.01, d)).count()
        };
        assert_eq!(count(None), 0);
        assert!(count(Some(2.5)) < count(Some(1.0)));
        assert!(count(Some(1.0)) < count(Some(0.2)));
    }

    #[test]
    fn a_thing_coming_into_reach_is_told_at_once() {
        let mut b = Beeper::default();
        for _ in 0..200 {
            assert!(!b.step(0.01, None));
        }
        assert!(b.step(0.01, Some(2.9)));
    }

    #[test]
    fn the_setting_leaves_out_what_the_bus_has() {
        let own = Own {
            sensors: false,
            camera: true,
        };
        let aid = Aid::from_setting("both").without(own);
        assert!(aid.behind && aid.ahead && !aid.camera);
        assert_eq!(Aid::from_setting("off"), Aid::default());
        assert_eq!(Aid::from_setting("?"), Aid::default());
    }

    #[test]
    fn the_guide_lines_run_together_up_the_picture() {
        let (near, far) = (
            on_picture(1.25, 0.5, 2.8, 1.6),
            on_picture(1.25, 3.0, 2.8, 1.6),
        );
        assert!(far.0 < near.0 && far.1 > near.1);
        assert!(near.1 > -1.0 && far.1 < 1.0, "{near:?} {far:?}");
        let drawn = lines(1.25, 2.8, 320, 200);
        assert!(drawn.chunks(4).any(|p| p == [70, 200, 90, 255]));
        assert!(drawn.chunks(4).any(|p| p == [235, 60, 50, 255]));
    }

    #[test]
    fn a_beep_starts_and_ends_in_silence() {
        let b = beep(44_100);
        assert_eq!((b[0], *b.last().unwrap()), (0, 0));
        assert!(b.iter().any(|s| *s > 8000));
    }
}
