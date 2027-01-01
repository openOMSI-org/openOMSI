//! Wheels of AI road vehicles that climb a kerb, for `OMSI_TRAFFIC_STATS`.

use super::*;

/// The ground rising this much (m) under a wheel from one tick to the next is a kerb.
const KERB_STEP: f64 = 0.06;
/// A face this far over the wheel's last one is still looked for (m).
const PROBE_UP: f64 = 0.5;
/// Further than this in one tick (m) the vehicle was put somewhere else.
const JUMP: f64 = 2.0;

struct Wheels {
    at: DVec2,
    /// Per wheel: the height of its ground, and whether it stands on a kerb.
    z: Vec<(f64, bool)>,
    steer: f32,
}

#[derive(Default)]
pub struct Kerbs {
    cars: HashMap<u64, Wheels>,
}

fn wheel_places(v: &VehicleInstance) -> Vec<DVec2> {
    let parts = std::iter::once((&v.ty, v.position, v.heading)).chain(
        v.trailers
            .iter()
            .map(|t| (&t.ty, t.position, t.body_heading())),
    );
    parts
        .flat_map(|(ty, position, heading)| {
            let h = heading.to_radians();
            let (fwd, right) = (DVec2::new(h.sin(), h.cos()), DVec2::new(h.cos(), -h.sin()));
            ty.def.axles.iter().flat_map(move |a| {
                let half = (a.max_width * 0.5).max(0.4) as f64;
                [-half, half].map(|x| position.truncate() + fwd * a.long as f64 + right * x)
            })
        })
        .collect()
}

impl Kerbs {
    pub(super) fn look(&mut self, cars: &[AiCar], dt: f32, t: f32, w: &mut Counts) {
        let debug = omsi_cfg::flags::OMSI_DEBUG_STUCK.is_set();
        let mut last = std::mem::take(&mut self.cars);
        for c in cars.iter().filter(|c| c.body.kind == MotionKind::Road) {
            let v = &c.vehicle;
            let Some(ground) = v.contact.as_deref() else {
                continue;
            };
            let at = v.position.truncate();
            let before = (last.remove(&c.id)).filter(|l| (l.at - at).length() < JUMP);
            if let Some(b) = before.as_ref().filter(|_| c.state.speed > 1.0) {
                w.steered += (c.body.steer - b.steer).abs() as f64;
            }
            let mut was = before.map_or(Vec::new(), |l| l.z);
            let places = wheel_places(v);
            was.resize(places.len(), (f64::NAN, false));
            for (k, (p, (z, up))) in places.iter().zip(was.iter_mut()).enumerate() {
                let from = if z.is_finite() { *z } else { v.position.z };
                let Some(now) = ground.probe(p.x, p.y, from + PROBE_UP).below else {
                    *z = f64::NAN;
                    continue;
                };
                if now - *z > KERB_STEP {
                    *up = true;
                    if c.is_bus() {
                        w.kerbs_bus += 1;
                    } else {
                        w.kerbs_car += 1;
                    }
                    if debug {
                        log::info!(
                            "stats t={t:.1}: kerb {} {} wheel {k} of {} up {:.2} at ({:.1}, {:.1}) lane {} s {:.1} v {:.1} steer {:.0} lateral {:.2} stop {} {}",
                            if c.is_bus() { "bus" } else { "car" },
                            c.id,
                            places.len(),
                            now - *z,
                            p.x,
                            p.y,
                            c.state.lane,
                            c.state.s,
                            c.state.speed,
                            c.body.steer,
                            c.state.lateral,
                            c.at_stop(),
                            v.ty.def.path.display(),
                        );
                    }
                } else if now - *z < -KERB_STEP {
                    *up = false;
                }
                *z = now;
                if *up && c.state.speed > 0.5 {
                    w.kerb_secs += dt as f64;
                }
            }
            self.cars.insert(
                c.id,
                Wheels {
                    at,
                    z: was,
                    steer: c.body.steer,
                },
            );
        }
    }
}
