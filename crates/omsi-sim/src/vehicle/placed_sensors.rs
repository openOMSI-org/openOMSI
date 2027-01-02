use super::*;
use crate::collision::{Obb, strip};
use omsi_script::VarId;

const SENSORS: usize = 8;
const MAX_OFFSET: f32 = 30.0;
const MAX_REACH: f64 = 50.0;
const MAX_WIDTH: f64 = 20.0;
const KERB: f64 = 0.3;
const TOP: f64 = 2.5;

#[derive(Clone, Copy, Default)]
struct SensorIds {
    /// `_X1`, `_Y1`, `_X2`, `_Y2`, `_Width`, `_Section`.
    place: [Option<VarId>; 6],
    /// The sensor itself, `_Dist`, `_Type`.
    told: [Option<VarId>; 3],
}

#[derive(Clone, Copy)]
pub(crate) struct PlacedSensorIds([SensorIds; SENSORS]);

impl PlacedSensorIds {
    pub(super) fn of(p: &Program) -> Option<Self> {
        let ids: [SensorIds; SENSORS] = std::array::from_fn(|i| {
            let var = |suffix: &str| p.var(&format!("BSM_Sensor{}{suffix}", i + 1));
            SensorIds {
                place: ["_X1", "_Y1", "_X2", "_Y2", "_Width", "_Section"].map(var),
                told: ["", "_Dist", "_Type"].map(var),
            }
        });
        ids.iter()
            .any(|s| s.told.iter().any(Option::is_some))
            .then_some(Self(ids))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sensed {
    Vehicle = 1,
    Object = 2,
    Person = 3,
}

/// The strips a bus's sensors look along and the nearest thing found in each.
#[derive(Debug, Default)]
pub struct PlacedSensors {
    strips: [Option<Obb>; SENSORS],
    nearest: [Option<(f64, Sensed)>; SENSORS],
}

impl PlacedSensors {
    /// A box round every strip, `None` while no sensor is placed.
    pub fn area(&self) -> Option<Obb> {
        let mut strips = self.strips.iter().flatten();
        let first = strips.next()?;
        let corners = |s: &Obb| {
            let r = glam::DVec2::splat(s.radius());
            (s.center - r, s.center + r, s.z0, s.z1)
        };
        let (lo, hi, z0, z1) = strips.map(corners).fold(corners(first), |a, b| {
            (a.0.min(b.0), a.1.max(b.1), a.2.min(b.2), a.3.max(b.3))
        });
        Some(Obb {
            center: (lo + hi) * 0.5,
            half: (hi - lo) * 0.5,
            z0,
            z1,
            ..Obb::point(DVec3::ZERO, 0.0)
        })
    }

    pub fn see(&mut self, thing: &Obb, what: Sensed) {
        for (strip, nearest) in self.strips.iter().zip(&mut self.nearest) {
            let Some(d) = (strip.as_ref())
                .and_then(|s| strip::first(s, std::slice::from_ref(thing)))
                .filter(|d| nearest.is_none_or(|(n, _)| *d < n))
            else {
                continue;
            };
            *nearest = Some((d, what));
        }
    }
}

impl VehicleInstance {
    /// The sensors where the scripts have them now, `None` for a bus that reads none.
    pub fn placed_sensors(&self) -> Option<PlacedSensors> {
        let ids = self.program_ids().sensors?;
        Some(PlacedSensors {
            strips: ids.0.map(|s| self.sensor_strip(&s)),
            ..Default::default()
        })
    }

    fn sensor_strip(&self, ids: &SensorIds) -> Option<Obb> {
        let [x1, y1, x2, y2, width, section] = (ids.place)
            .map(|id| id.and_then(|id| self.state.vars.get(id as usize).copied()))
            .map(|v| v.unwrap_or(0.0));
        if section < 0.0 || section.fract() != 0.0 || x1.hypot(y1) > MAX_OFFSET {
            return None;
        }
        let (at, turned) = match section as usize {
            0 => (self.position, self.body_rotation()),
            n => {
                let t = self.trailers.get(n - 1)?;
                (t.position, t.body_rotation())
            }
        };
        let world = |x, y| at + turned.transform_point3(Vec3::new(x, y, 0.0)).as_dvec3();
        let (from, to) = (world(x1, y1), world(x2, y2));
        let line = (to - from).truncate();
        let reach = line.length();
        if !reach.is_finite() || reach < 0.05 || !width.is_finite() {
            return None;
        }
        let width = if width > 0.0 { width as f64 } else { 1.0 };
        Some(strip::ahead(
            from + DVec3::Z * KERB,
            line.x.atan2(line.y).to_degrees(),
            reach.min(MAX_REACH),
            width.min(MAX_WIDTH),
            TOP - KERB,
        ))
    }

    pub fn apply_placed_sensors(&mut self, seen: &PlacedSensors) {
        let Some(ids) = self.program_ids().sensors else {
            return;
        };
        for (s, nearest) in ids.0.iter().zip(&seen.nearest) {
            let told = nearest.map_or([0.0; 3], |(d, what)| [1.0, d as f32, what as u8 as f32]);
            for (id, value) in s.told.iter().zip(told) {
                if let Some(v) = id.and_then(|id| self.state.vars.get_mut(id as usize)) {
                    *v = value;
                }
            }
        }
    }
}
