use super::*;
use omsi_script::VarId;

pub(super) fn init_extended_defaults(
    state: &mut State,
    var_index: &HashMap<String, VarId>,
    rot_pnt_long: f32,
) {
    for (name, val) in [
        ("rot_pnt_long", rot_pnt_long),
        ("mass_factor", 1.0),
        ("path_width", -1.0),
        ("path_offset", -999.0),
        ("ff_resistance", 1.0),
    ] {
        if let Some(&i) = var_index.get(name) {
            state.vars[i as usize] = val;
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct ExtendedVarIds {
    pub(super) steering: Option<VarId>,
    pub(super) inv_turnradius: Option<VarId>,
    pub(super) rot_pnt_long: Option<VarId>,
    pub(super) ff_force: Option<VarId>,
    pub(super) ff_resistance: Option<VarId>,
    pub(super) altitude: Option<VarId>,
    pub(super) mass_factor: Option<VarId>,
    pub(super) path_width: Option<VarId>,
    pub(super) path_offset: Option<VarId>,
    pub(super) uses_mass: bool,
    pub(super) uses_difflock: bool,
    pub(super) uses_raycast_envir: bool,
    pub(super) uses_raycast_ai: bool,
    pub(super) uses_droppoint: bool,
    pub(super) uses_reflection: bool,
    pub(super) uses_human_id_on_path_link: bool,
}

impl ExtendedVarIds {
    pub(super) fn of(p: &Program) -> Self {
        let cbs = p.callbacks_used();
        let has_cb = |name: &str| cbs.iter().any(|c| c.eq_ignore_ascii_case(name));
        Self {
            steering: p.var("Steering"),
            inv_turnradius: p.var("inv_turnradius"),
            rot_pnt_long: p.var("rot_pnt_long"),
            ff_force: p.var("FF_Force"),
            ff_resistance: p.var("FF_Resistance"),
            altitude: p.var("Altitude"),
            mass_factor: p.var("mass_factor"),
            path_width: p.var("path_width"),
            path_offset: p.var("path_offset"),
            uses_mass: has_cb("getmass") || has_cb("setmass"),
            uses_difflock: has_cb("getdifflock") || has_cb("setdifflock"),
            uses_raycast_envir: has_cb("raycast_envir"),
            uses_raycast_ai: has_cb("raycast_ai"),
            uses_droppoint: has_cb("setdroppoint") || has_cb("getdroppoint"),
            uses_reflection: has_cb("getreflection") || has_cb("setreflection"),
            uses_human_id_on_path_link: has_cb("gethumanidonpathlink"),
        }
    }

    pub(super) fn any(self) -> bool {
        self.steering.is_some()
            || self.inv_turnradius.is_some()
            || self.rot_pnt_long.is_some()
            || self.ff_force.is_some()
            || self.ff_resistance.is_some()
            || self.altitude.is_some()
            || self.mass_factor.is_some()
            || self.path_width.is_some()
            || self.path_offset.is_some()
            || self.uses_mass
            || self.uses_difflock
            || self.uses_raycast_envir
            || self.uses_raycast_ai
            || self.uses_droppoint
            || self.uses_reflection
            || self.uses_human_id_on_path_link
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct ExtendedOverrides {
    pub(super) steering: Option<f32>,
    pub(super) inv_turnradius: Option<f32>,
    pub(super) ff_force: Option<f32>,
    pub(super) ff_resistance: Option<f32>,
    /// Where the driver's wheel would put the tyres while a script steers.
    own_steering: f32,
    prev_steering: f32,
    prev_inv: f32,
    prev_ff_force: f32,
}

impl VehicleInstance {
    pub fn wants_path_info(&self) -> bool {
        let ext = self.program_ids().ext;
        ext.path_width.is_some() || ext.path_offset.is_some()
    }

    pub fn wants_raycast_ai(&self) -> bool {
        self.program_ids().ext.uses_raycast_ai
    }

    pub fn wants_path_link_ids(&self) -> bool {
        self.program_ids().ext.uses_human_id_on_path_link
    }

    pub fn wants_reflections(&self) -> bool {
        self.program_ids().ext.uses_reflection
    }

    pub fn apply_path_info(&mut self, info: Option<(f32, f32)>) {
        let ext = self.program_ids().ext;
        if let Some(id) = ext.path_width {
            if let Some(s) = self.state.vars.get_mut(id as usize) {
                *s = info.map_or(-1.0, |p| p.0);
            }
        }
        if let Some(id) = ext.path_offset {
            if let Some(s) = self.state.vars.get_mut(id as usize) {
                *s = info.map_or(-999.0, |p| p.1);
            }
        }
    }

    pub fn script_ff(&self) -> (Option<f32>, Option<f32>) {
        (self.extended.ff_force, self.extended.ff_resistance)
    }

    pub fn set_ff_feedback(&mut self, force: f32) {
        if force.is_finite() {
            self.host.extended.ff_force = force.clamp(-1.0, 1.0);
        }
    }

    fn reflection_camera_at(&self, index: usize) -> Option<&omsi_vehicle::Camera> {
        let lead = self.ty.def.cameras_reflexion.len();
        if index < lead {
            return self.ty.def.cameras_reflexion.get(index);
        }
        let mut idx = index - lead;
        for t in &self.trailers {
            if idx < t.ty.def.cameras_reflexion.len() {
                return t.ty.def.cameras_reflexion.get(idx);
            }
            idx -= t.ty.def.cameras_reflexion.len();
        }
        None
    }

    fn reflection_camera_count(&self) -> usize {
        self.ty.def.cameras_reflexion.len()
            + self
                .trailers
                .iter()
                .map(|t| t.ty.def.cameras_reflexion.len())
                .sum::<usize>()
    }

    pub fn sync_reflection_base(
        &mut self,
        shifts: &[[f32; 3]],
        offsets: &[[f32; 2]],
        fovs: &[f32],
    ) {
        let count = self.reflection_camera_count();
        let mut cams = Vec::with_capacity(count);
        for i in 0..count {
            let Some(c) = self.reflection_camera_at(i) else {
                break;
            };
            let base_fov = if c.fov > 1.0 { c.fov } else { 50.0 };
            let s = shifts.get(i).copied().unwrap_or([0.0; 3]);
            let o = offsets.get(i).copied().unwrap_or([0.0; 2]);
            let dfov = fovs.get(i).copied().unwrap_or(0.0);
            let written = self.host.extended.reflection_writes.contains(&i);
            if let Some(&cam) = self.host.extended.reflections.get(i).filter(|_| written) {
                cams.push(cam);
                continue;
            }
            cams.push([
                c.pos[0] + s[0],
                c.pos[1] + s[1],
                c.pos[2] + s[2],
                c.yaw + o[0],
                c.pitch + o[1],
                (base_fov + dfov).clamp(8.0, 110.0),
            ]);
        }
        self.host.extended.reflections = cams;
    }

    pub fn take_reflection_writes(&mut self) -> Vec<(usize, [f32; 3], [f32; 2], f32)> {
        let writes = std::mem::take(&mut self.host.extended.reflection_writes);
        let mut out = Vec::with_capacity(writes.len());
        for i in writes {
            let (Some(base), Some(&cam)) = (
                self.reflection_camera_at(i),
                self.host.extended.reflections.get(i),
            ) else {
                continue;
            };
            let base_fov = if base.fov > 1.0 { base.fov } else { 50.0 };
            let shift = [
                (cam[0] - base.pos[0]).clamp(-5.0, 5.0),
                (cam[1] - base.pos[1]).clamp(-5.0, 5.0),
                (cam[2] - base.pos[2]).clamp(-5.0, 5.0),
            ];
            let offset = [
                (cam[3] - base.yaw).clamp(-180.0, 180.0),
                (cam[4] - base.pitch).clamp(-90.0, 90.0),
            ];
            let dfov = (cam[5].clamp(8.0, 110.0) - base_fov).clamp(-60.0, 60.0);
            out.push((i, shift, offset, dfov));
        }
        out
    }

    pub(super) fn effective_steering(&mut self, driver: f32, dt: f32) -> f32 {
        let own = self.damaged_steering(self.extended.steering.unwrap_or(driver), dt);
        self.extended.own_steering = own;
        self.extended.inv_turnradius.unwrap_or(own)
    }

    pub(super) fn sync_extended_physics_inputs(&mut self) {
        let ext = self.program_ids().ext;
        if let Some(id) = ext.rot_pnt_long {
            if let Some(&v) = self.state.vars.get(id as usize) {
                if v.is_finite() {
                    let v = v.clamp(-50.0, 50.0);
                    self.physics.rot_pnt_long = v;
                    if let Some(rb) = self.rigid.as_mut() {
                        let delta = v - rb.rot_pnt_long;
                        rb.rot_pnt_long = v;
                        rb.pivot_long += delta;
                    }
                }
            }
        }
        if let Some(id) = ext.mass_factor {
            if let Some(&v) = self.state.vars.get(id as usize) {
                if v.is_finite() {
                    let v = v.clamp(0.1, 10.0);
                    self.physics.mass_factor = v;
                    if let Some(rb) = self.rigid.as_mut() {
                        rb.mass_factor = v;
                    }
                }
            }
        }
    }

    pub(super) fn sync_extended_before_scripts(&mut self) {
        let ext = self.program_ids().ext;
        if !ext.any() {
            return;
        }
        if let Some(id) = ext.steering {
            let driver = self.physics.controls.steering.clamp(-1.0, 1.0);
            if let Some(s) = self.state.vars.get_mut(id as usize) {
                *s = driver;
            }
            self.extended.prev_steering = driver;
        }
        if let Some(id) = ext.inv_turnradius {
            let cur = match &self.rigid {
                _ if self.extended.inv_turnradius.is_some() => {
                    self.extended.own_steering.clamp(-1.0, 1.0)
                }
                Some(rb) if rb.inv_min_turn_radius.abs() > 1e-6 => {
                    (rb.kappa / rb.inv_min_turn_radius).clamp(-1.0, 1.0)
                }
                _ => {
                    (self.physics.steer_deg / self.physics.max_steer_deg.max(1.0)).clamp(-1.0, 1.0)
                }
            };
            if let Some(s) = self.state.vars.get_mut(id as usize) {
                *s = cur;
            }
            self.extended.prev_inv = cur;
        }
        if let Some(id) = ext.altitude {
            if let Some(s) = self.state.vars.get_mut(id as usize) {
                *s = self.position.z as f32;
            }
        }
        if let Some(id) = ext.ff_force {
            let f = self.host.extended.ff_force.clamp(-1.0, 1.0);
            if let Some(s) = self.state.vars.get_mut(id as usize) {
                *s = f;
            }
            self.extended.prev_ff_force = f;
        }
        if ext.uses_mass {
            self.apply_mass_writes();
            let lead_mass = self
                .rigid
                .as_ref()
                .map_or(self.physics.mass_kg, |rb| rb.mass)
                / 1000.0;
            let masses = &mut self.host.extended.consist_mass_t;
            masses.clear();
            masses.push(lead_mass);
            for t in &self.trailers {
                let kg = t.body.as_ref().map(|b| b.mass).unwrap_or_else(|| {
                    t.mass_override_kg
                        .unwrap_or_else(|| t.ty.def.mass_kg().max(0.0) + t.load_kg)
                });
                masses.push(kg / 1000.0);
            }
        }
        if ext.uses_difflock {
            self.apply_difflock_writes();
            let n = 1 + self.trailers.len();
            let locks = &mut self.host.extended.consist_difflock;
            locks.resize_with(n, Vec::new);
            let lead_axles = self.physics.wheels.len();
            locks[0].clear();
            for a in 0..lead_axles {
                locks[0].push(self.rigid.as_ref().map_or(0.0, |rb| rb.difflock(a)));
            }
            for (i, t) in self.trailers.iter().enumerate() {
                locks[i + 1].clear();
                for a in 0..t.axle_count {
                    locks[i + 1].push(t.body.as_ref().map_or(0.0, |rb| rb.difflock(a)));
                }
            }
        }
        if ext.uses_droppoint || ext.uses_raycast_envir || ext.uses_raycast_ai {
            let lead_pose = (self.position, Quat::from_mat4(&self.body_rotation()));
            let trailer_poses: Vec<(DVec3, Quat)> = self
                .trailers
                .iter()
                .map(|t| (t.position, Quat::from_mat4(&t.body_rotation())))
                .collect();
            let poses = &mut self.host.extended.consist_poses;
            poses.clear();
            poses.push(lead_pose);
            poses.extend(trailer_poses);
            if ext.uses_raycast_envir {
                self.host.extended.raycast_envir = Some(crate::host::extended::build_envir_probe(
                    self.host.extended.consist_poses.clone(),
                    self.collision.clone(),
                    self.contact.clone(),
                    self.ground.clone(),
                ));
            }
        }
        if ext.uses_reflection && self.host.extended.reflections.is_empty() {
            self.sync_reflection_base(&[], &[], &[]);
        }
    }

    pub(super) fn sync_extended_after_scripts(&mut self) {
        let ext = self.program_ids().ext;
        if !ext.any() {
            return;
        }
        if let Some(id) = ext.steering {
            if let Some(&v) = self.state.vars.get(id as usize) {
                if v.is_finite() && (v - self.extended.prev_steering).abs() > 1e-6 {
                    let c = v.clamp(-1.0, 1.0);
                    self.state.vars[id as usize] = c;
                    self.extended.steering = Some(c);
                } else {
                    self.extended.steering = None;
                }
            }
        }
        if let Some(id) = ext.inv_turnradius {
            if let Some(&v) = self.state.vars.get(id as usize) {
                if v.is_finite() && (v - self.extended.prev_inv).abs() > 1e-6 {
                    let c = v.clamp(-1.0, 1.0);
                    self.state.vars[id as usize] = c;
                    self.extended.inv_turnradius = Some(c);
                    self.apply_inv_turnradius_now(c);
                } else {
                    self.extended.inv_turnradius = None;
                }
            }
        }
        if let Some(id) = ext.ff_force {
            if let Some(&v) = self.state.vars.get(id as usize) {
                if v.is_finite() && (v - self.extended.prev_ff_force).abs() > 1e-6 {
                    let c = v.clamp(-1.0, 1.0);
                    self.state.vars[id as usize] = c;
                    self.extended.ff_force = Some(c);
                } else {
                    self.extended.ff_force = None;
                }
            }
        }
        if let Some(id) = ext.ff_resistance {
            if let Some(&v) = self.state.vars.get(id as usize) {
                if v.is_finite() {
                    let c = v.clamp(0.0, 1.0);
                    self.state.vars[id as usize] = c;
                    self.extended.ff_resistance = Some(c);
                }
            }
        }
        self.sync_extended_physics_inputs();
        self.apply_mass_writes();
        self.apply_difflock_writes();
    }

    fn apply_mass_writes(&mut self) {
        for (veh, mass_t) in std::mem::take(&mut self.host.extended.mass_writes) {
            let kg = (mass_t * 1000.0).clamp(100.0, 500_000.0);
            if veh == 0 {
                self.physics.mass_kg = kg;
                if let Some(rb) = self.rigid.as_mut() {
                    rb.set_total_mass_kg(kg);
                }
            } else if let Some(t) = self.trailers.get_mut(veh - 1) {
                t.mass_override_kg = Some(kg);
                if let Some(rb) = t.body.as_mut() {
                    rb.set_total_mass_kg(kg);
                }
            }
        }
    }

    fn apply_difflock_writes(&mut self) {
        for (veh, axle, lock) in std::mem::take(&mut self.host.extended.difflock_writes) {
            let body = match veh {
                0 => self.rigid.as_mut(),
                _ => self.trailers.get_mut(veh - 1).and_then(|t| t.body.as_mut()),
            };
            if let Some(rb) = body {
                rb.set_difflock(axle, lock);
            }
        }
    }

    pub(super) fn sync_extended_altitude(&mut self) {
        if let Some(id) = self.program_ids().ext.altitude {
            if let Some(s) = self.state.vars.get_mut(id as usize) {
                *s = self.position.z as f32;
            }
        }
    }

    fn apply_inv_turnradius_now(&mut self, value: f32) {
        if let Some(rb) = self.rigid.as_mut() {
            rb.steer_to_curvature(value * rb.inv_min_turn_radius);
            self.physics.steer_deg = rb.steer_deg;
            for ai in 0..self.v_wheels.len() {
                for si in 0..2 {
                    if let Some(var_id) = self.v_wheels[ai][si][2] {
                        self.state.vars[var_id as usize] = rb.axle_steer(ai * 2 + si);
                    }
                }
            }
        } else {
            self.physics.steer_deg = value * self.physics.max_steer_deg;
            let steer_rad = self.physics.steer_deg.to_radians();
            let steered = self.steered_axle();
            if !self.ty.def.is_rail() {
                for ai in 0..self.v_wheels.len() {
                    let angle = if ai == steered { steer_rad } else { 0.0 };
                    for si in 0..2 {
                        if let Some(var_id) = self.v_wheels[ai][si][2] {
                            self.state.vars[var_id as usize] = angle;
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "extended_vars_tests.rs"]
mod extended_vars_tests;
