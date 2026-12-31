use super::trailer::{AxleVarIds, TrailerPart, part_speed};
use super::*;

impl AxleVarIds {
    pub(super) fn refresh_for_run(
        &mut self,
        prog: &Arc<Program>,
        names: &HashMap<String, omsi_script::VarId>,
        axles: usize,
    ) {
        let key = (Arc::as_ptr(prog) as usize, names.len());
        if self.made_for == Some(key) {
            return;
        }
        let sides = |f: &dyn Fn(&str) -> Option<omsi_script::VarId>| ["L", "R"].map(f);
        let n = 0..axles;
        self.rotation = n
            .clone()
            .map(|k| sides(&|side| prog.var(&format!("Wheel_Rotation_{k}_{side}"))))
            .collect();
        self.rotation_speed = n
            .clone()
            .map(|k| sides(&|side| prog.var(&format!("Wheel_RotationSpeed_{k}_{side}"))))
            .collect();
        self.suspension = n
            .clone()
            .map(|k| sides(&|side| prog.var(&format!("Axle_Suspension_{k}_{side}"))))
            .collect();
        self.steering = n
            .clone()
            .map(|k| sides(&|side| prog.var(&format!("Axle_Steering_{k}_{side}"))))
            .collect();
        self.surface = n
            .clone()
            .map(|k| sides(&|side| prog.var(&format!("Axle_SurfaceID_{k}_{side}"))))
            .collect();
        self.spring_factor = n
            .map(|k| {
                ["L", "R"].map(|side| {
                    omsi_script::compile::with_lower(
                        &format!("Axle_Springfactor_{k}_{side}"),
                        |lower| names.get(lower).copied(),
                    )
                })
            })
            .collect();
        self.made_for = Some(key);
    }
}

impl TrailerPart {
    pub(super) fn show_followers_wheels(
        &mut self,
        main: &mut VehicleInstance,
        dt: f32,
        alpha: f32,
    ) {
        if self.virtual_coupled {
            return;
        }
        let lead_speed = main.physics.velocity_kmh() / 3.6;
        let speed = if main.ty.def.is_rail() {
            lead_speed
        } else {
            part_speed(lead_speed, alpha)
        };
        let speed = if self.reversed { -speed } else { speed };
        let turned = self.odometer / self.wheel_radius;
        let rolled = (turned - self.turned_put) * self.wheel_radius;
        let rolled = if self.reversed { -rolled } else { rolled };
        self.turned_put = turned;
        let spinning = self.drive_slipping.then_some(self.drive_spin);
        let (def, axle_long, kappa, reversed) =
            (&self.ty.def, self.axle_long, self.kappa, self.reversed);
        write_follower_wheels(
            &self.axle_ids,
            &mut main.state.vars,
            def,
            self.axle_count,
            self.wheel_radius,
            speed,
            rolled,
            spinning,
            dt,
            |a| wheel_steer(def, axle_long, kappa, reversed, a),
        );
    }

    pub(super) fn axle_steer(&self, a: usize) -> Option<f32> {
        wheel_steer(&self.ty.def, self.axle_long, self.kappa, self.reversed, a)
    }

    pub(super) fn spring_wheels(&self, main: &mut VehicleInstance, rot: Mat4) {
        for (a, sides) in self.collect_spring_travel(main, rot) {
            if let Some(ids) = self.axle_ids.suspension.get(a) {
                for (id, c) in ids.iter().zip(sides) {
                    if let (Some(c), Some(id)) = (c, *id) {
                        main.state.vars[id as usize] = -c;
                    }
                }
            }
        }
    }

    pub(super) fn show_own_wheels(&mut self, main: &VehicleInstance, dt: f32, alpha: f32) {
        let Some(run) = self.run.as_deref_mut() else {
            return;
        };
        self.own_axle_ids
            .refresh_for_run(&run.prog, &run.names, self.axle_count);
        let (def, axle_long, kappa, reversed) =
            (&self.ty.def, self.axle_long, self.kappa, self.reversed);
        if let Some(body) = &self.body {
            write_body_wheels(
                body,
                &mut self.wheels_shown,
                &self.own_axle_ids,
                &mut run.state.vars,
                |axle| wheel_steer(def, axle_long, kappa, reversed, axle),
            );
            return;
        }
        let lead_speed = main.physics.velocity_kmh() / 3.6;
        let speed = if main.ty.def.is_rail() {
            lead_speed
        } else {
            part_speed(lead_speed, alpha)
        };
        let speed = if reversed { -speed } else { speed };
        let turned = self.odometer / self.wheel_radius;
        let rolled = (turned - self.turned_put) * self.wheel_radius;
        let rolled = if reversed { -rolled } else { rolled };
        self.turned_put = turned;
        let spinning = self.drive_slipping.then_some(self.drive_spin);
        write_follower_wheels(
            &self.own_axle_ids,
            &mut run.state.vars,
            def,
            self.axle_count,
            self.wheel_radius,
            speed,
            rolled,
            spinning,
            dt,
            |a| wheel_steer(def, axle_long, kappa, reversed, a),
        );
    }

    pub(super) fn spring_own_wheels(&mut self, main: &VehicleInstance, rot: Mat4) {
        if self.run.is_none() {
            return;
        }
        let travel = self.collect_spring_travel(main, rot);
        let Some(run) = self.run.as_deref_mut() else {
            return;
        };
        self.own_axle_ids
            .refresh_for_run(&run.prog, &run.names, self.axle_count);
        for (a, sides) in travel {
            if let Some(ids) = self.own_axle_ids.suspension.get(a) {
                for (id, c) in ids.iter().zip(sides) {
                    if let (Some(c), Some(id)) = (c, *id)
                        && let Some(v) = run.state.vars.get_mut(id as usize)
                    {
                        *v = -c;
                    }
                }
            }
        }
    }

    pub(super) fn collect_spring_travel(
        &self,
        main: &VehicleInstance,
        rot: Mat4,
    ) -> Vec<(usize, [Option<f32>; 2])> {
        let probe = |x: f64, y: f64, top: f64| -> Option<f64> {
            match (&main.contact, &main.ground) {
                (Some(g), _) => g.probe(x, y, top).below,
                (None, Some(g)) => g(x, y),
                _ => None,
            }
        };
        let mut travel: Vec<(usize, [Option<f32>; 2])> = Vec::new();
        for (a, (offset, _, _)) in self.rest.iter().enumerate() {
            let axle = if self.virtual_coupled {
                a
            } else {
                self.first_axle + a
            };
            if !self.ty.suspension_axles.contains(&axle) {
                continue;
            }
            let Some(def) = self.ty.def.axles.get(a) else {
                continue;
            };
            let r = (def.wheel_diameter / 2.0).max(0.15);
            let hub = r - offset;
            let outer = (def.max_width / 2.0).max(0.3);
            let across = if def.min_width > 0.0 && def.min_width < def.max_width {
                (def.max_width + def.min_width) / 4.0
            } else {
                outer * 0.85
            };
            let mut sides = [None, None];
            for (si, x) in [-across, across].into_iter().enumerate() {
                let p =
                    self.position + rot.transform_point3(Vec3::new(x, def.long, hub)).as_dvec3();
                let Some(g) = probe(p.x, p.y, p.z + 1.0) else {
                    continue;
                };
                sides[si] = Some(((g + r as f64 - p.z) as f32).clamp(0.0, crate::rigid::BUMP));
            }
            travel.push((a, sides));
        }
        travel
    }
}

pub(super) fn wheel_steer(
    def: &omsi_vehicle::Vehicle,
    axle_long: f32,
    kappa: f32,
    reversed: bool,
    a: usize,
) -> Option<f32> {
    if def.is_rail() || reversed {
        return None;
    }
    let axle = def.axles.get(a)?;
    Some(((axle.long - axle_long) * kappa).atan().clamp(-1.05, 1.05))
}

pub(super) fn write_body_wheels(
    body: &crate::rigid::RigidBody,
    wheels_shown: &mut [f32],
    ids: &AxleVarIds,
    vars: &mut [f32],
    steers: impl Fn(usize) -> Option<f32>,
) {
    let wheels = body.wheels.iter().zip(wheels_shown.iter_mut());
    for (index, (wheel, shown)) in wheels.enumerate() {
        let (axle, side) = (index / 2, index % 2);
        let step = wheel.turned - std::mem::replace(shown, wheel.turned);
        let slot =
            |list: &[[Option<omsi_script::VarId>; 2]]| list.get(axle).and_then(|sides| sides[side]);
        if let Some(id) = slot(&ids.rotation)
            && let Some(v) = vars.get_mut(id as usize)
        {
            *v += step;
        }
        if let Some(id) = slot(&ids.rotation_speed)
            && let Some(v) = vars.get_mut(id as usize)
        {
            *v = wheel.spin * 60.0 / std::f32::consts::TAU;
        }
        if let Some(id) = slot(&ids.suspension)
            && let Some(v) = vars.get_mut(id as usize)
        {
            *v = -wheel.compression.max(0.0);
        }
    }
    for (axle, sides) in ids.steering.iter().enumerate() {
        if let Some(angle) = steers(axle) {
            for id in sides.iter().flatten() {
                if let Some(v) = vars.get_mut(*id as usize) {
                    *v = angle;
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn write_follower_wheels(
    ids: &AxleVarIds,
    vars: &mut [f32],
    def: &omsi_vehicle::Vehicle,
    axle_count: usize,
    wheel_radius: f32,
    speed: f32,
    rolled: f32,
    spinning: Option<f32>,
    dt: f32,
    steers: impl Fn(usize) -> Option<f32>,
) {
    for a in 0..axle_count {
        let steer = steers(a);
        let diameter = def
            .axles
            .get(a)
            .map_or(2.0 * wheel_radius, |x| x.wheel_diameter.max(0.2));
        let rpm = super::update::ai_wheel_rpm(speed, diameter);
        let step = rolled / (diameter / 2.0);
        let (step, rpm) = match spinning {
            Some(w) if def.axles.get(a).is_some_and(|x| x.driven) => {
                (w * dt, w * 60.0 / std::f32::consts::TAU)
            }
            _ => (step, rpm),
        };
        for side in 0..2 {
            if let (Some(Some(id)), Some(s)) = (ids.steering.get(a).map(|s| s[side]), steer)
                && let Some(v) = vars.get_mut(id as usize)
            {
                *v = s;
            }
            if let Some(Some(id)) = ids.rotation.get(a).map(|r| r[side])
                && let Some(v) = vars.get_mut(id as usize)
            {
                *v += step;
            }
            if let Some(Some(id)) = ids.rotation_speed.get(a).map(|r| r[side])
                && let Some(v) = vars.get_mut(id as usize)
            {
                *v = rpm;
            }
        }
    }
}
