//! Making a vehicle instance from its type, restoring its script state, and its text textures.

use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

// (the address of a local was the seed: the same for every vehicle made from one place)
static SEEDS: AtomicU64 = AtomicU64::new(0x9e37_79b9_7f4a_7c15);

impl VehicleInstance {
    /// Borrowed fleet number (`number` string var, or `""`).
    pub fn number_str(&self) -> &str {
        self.ty
            .program
            .str_var("number")
            .and_then(|i| self.state.str_vars.get(i as usize))
            .map(String::as_str)
            .unwrap_or("")
    }

    /// The fleet number the scripts know as `number` (empty for a vehicle without one).
    pub fn number(&self) -> String {
        self.number_str().to_string()
    }

    /// Borrowed license plate (`ident` string var, or `""`).
    pub fn ident_str(&self) -> &str {
        self.ty
            .program
            .str_var("ident")
            .and_then(|i| self.state.str_vars.get(i as usize))
            .map(String::as_str)
            .unwrap_or("")
    }

    /// The license plate the scripts know as `ident` (empty for a vehicle without one).
    pub fn ident(&self) -> String {
        self.ident_str().to_string()
    }

    /// The compression of every sprung wheel of every coupled part, for force feedback (#3745).
    /// The part writes the negative of this into the leading bus's `Axle_Suspension_*` variables
    /// each frame, while its `RigidBody` has no wheels of its own.
    pub fn trailer_bump_travel(&self, out: &mut Vec<f32>) {
        for part in &self.trailers {
            for axle in &part.axle_ids.suspension {
                for &id in axle.iter().flatten() {
                    out.push(-self.state.vars[id as usize]);
                }
            }
        }
    }

    pub fn new(ty: Arc<VehicleType>, host: VehicleHost) -> VehicleInstance {
        let program = ty.program.clone();
        let mut state = State::new(&program);
        let mut vm = Vm::new();
        let mut host = host;
        host.script_textures = crate::scripttex::ScriptTexture::slots_of(&ty.model);
        host.content_dir = ty.def.dir().to_path_buf();
        host.devices = (ty.def.devices.iter())
            .map(|d| (d.def.dir().to_path_buf(), d.first_script_texture))
            .collect();
        let html_textures: Vec<crate::htmltex::HtmlTexture> = ty
            .model
            .html_textures
            .iter()
            .map(|d| {
                let dirs = [ty.model_dir.as_path(), ty.def.dir()];
                let html = crate::htmltex::load_page(&dirs, &d.path);
                crate::htmltex::HtmlTexture::new(d.script_index, d.width, d.height, &html)
                    .with_asset_dirs(crate::htmltex::asset_dirs(&dirs, &d.path))
            })
            .collect();
        host.number_var = program.str_var("number");
        // The vehicle dialog has already chosen these. They must exist before {init}: many
        // mods branch on the fleet number to choose equipment, textures or script state.
        if let (Some(i), Some(number)) = (program.str_var("number"), host.initial_number.as_ref()) {
            state.str_vars[i as usize] = number.clone();
        }
        if let (Some(i), Some(ident)) = (program.str_var("ident"), host.initial_ident.as_ref()) {
            state.str_vars[i as usize] = ident.clone();
        }
        // defaults every bus expects before {init}
        let mut var_index = HashMap::new();
        for (i, n) in program.var_names.iter().enumerate() {
            var_index.insert(n.to_ascii_lowercase(), i as omsi_script::VarId);
        }
        // engine-provided defaults
        if let Some(i) = var_index.get("envir_brightness") {
            state.vars[*i as usize] = 1.0;
        }
        // no ticket printed yet
        if let Some(i) = var_index.get("giventicket") {
            state.vars[*i as usize] = -1.0;
        }
        // `wearlifespan` (varlist_roadvehicle.txt, written by the engine from the
        // difficulty settings): every random part lifetime the scripts draw at {init} is
        // multiplied by it - the rear-door automatic, bulbs, the matrix display. Left at 0
        // the SD200's rear door was worn out on its first closing and reopened by itself,
        // with the opening sound, from then on; the matrix "spinnt" for the same reason.
        if let Some(i) = var_index.get("wearlifespan") {
            state.vars[*i as usize] = host.wear_lifespan.max(0.01);
        }
        init_engine_visual_inputs(&mut state, &mut var_index);
        let model_only_vars = collect_model_vars(&ty, &var_index);

        // `Axle_Springfactor_*` (varlist_roadvehicle.txt): the engine's spring scale, which
        // air-suspension scripts overwrite with their bellows pressure; a steel-sprung bus
        // never writes it and must not ride on springs of zero
        for n in program
            .var_names
            .iter()
            .filter(|n| n.to_ascii_lowercase().starts_with("axle_springfactor_"))
        {
            if let Some(i) = var_index.get(&n.to_ascii_lowercase()) {
                state.vars[*i as usize] = 1.0;
            }
        }
        // `$.yard` is the depot the bus runs from, the [name] of its .hof, known before
        // {init}: the matrix displays build their line list and palette paths from it
        // (`Linienlisten\<yard>_ANX.jpg`, `palettes\<yard>.bmp`), the roller blind its
        // line list, and some IBIS scripts branch on it.
        if let (Some(i), Some(h)) = (program.str_var("yard"), host.hof.as_ref()) {
            state.str_vars[i as usize] = h.name.clone();
        }
        let before_paint = scheme_values(&ty, &var_index, &state.vars);
        let put = |state: &mut State,
                   var_index: &mut HashMap<String, omsi_script::VarId>,
                   name: &str,
                   v: f32| {
            let key = name.to_ascii_lowercase();
            match var_index.get(&key) {
                Some(id) => state.vars[*id as usize] = v,
                None if model_only_vars.contains(&key) => {
                    var_index.insert(key, state.vars.len() as omsi_script::VarId);
                    state.vars.push(v);
                }
                None => {}
            }
        };
        if let Some(scheme) = host.paint_scheme {
            let scheme = scheme.filter(|i| *i < ty.paint_schemes.len());
            let index = scheme.map(|i| i as f32).unwrap_or(-1.0);
            put(&mut state, &mut var_index, "Colorscheme", index);
        }
        // What the player chose for this vehicle (the launcher's onboard computer: an IBIS
        // unit, a ticket printer): over the repaint's [setvar]s, and before {init}, which
        // reads the unit's type to build its keys, its display and its tickets. The value is
        // kept over the scheme's each frame too (see `scheme_overrides`), as --setvar's is.
        let chosen_vars = host.initial_vars.clone();
        for (name, value) in &chosen_vars {
            put(&mut state, &mut var_index, name, *value);
        }
        if let Some(i) = var_index.get("schedule_active") {
            state.vars[*i as usize] = host.schedule_active;
        }
        vm.run_init(&program, &mut state, &mut host);
        let paint_base = unpainted_values(&program, before_paint, &var_index, &state.vars);
        let scheme = host.paint_scheme.flatten();
        if let Some(s) = scheme.and_then(|i| ty.paint_schemes.get(i)) {
            for (name, v) in &s.set_vars {
                let chosen = chosen_vars
                    .iter()
                    .find(|(n, _)| n.eq_ignore_ascii_case(name));
                let v = chosen.map_or(*v, |(_, c)| *c);
                put(&mut state, &mut var_index, name, v);
            }
        }
        let mut animators: Vec<MeshAnimator> = ty
            .meshes
            .iter()
            .map(|m| {
                MeshAnimator::new(&ty.model.meshes[m.def_index], m.pivot, |n| {
                    program
                        .var(n)
                        .or_else(|| var_index.get(&n.to_ascii_lowercase()).copied())
                })
            })
            .collect();
        crate::anim::link_parents(
            &mut animators,
            &ty.meshes
                .iter()
                .map(|m| &ty.model.meshes[m.def_index])
                .collect::<Vec<_>>(),
        );
        let anim_parent_order = crate::anim::parent_order(&animators);
        let n = ty.meshes.len();
        let physics = VehiclePhysics::from_definition(&ty.def);
        let v = |name: &str| program.var(name);
        let v_wheels = (0..physics.wheels.len())
            .map(|a| {
                let side = |s: &str| {
                    [
                        v(&format!("Wheel_Rotation_{a}_{s}")),
                        v(&format!("Wheel_RotationSpeed_{a}_{s}")),
                        v(&format!("Axle_Steering_{a}_{s}")),
                        v(&format!("Axle_Suspension_{a}_{s}")),
                        v(&format!("Axle_Brakeforce_{a}_{s}")),
                    ]
                };
                [side("L"), side("R")]
            })
            .collect();
        let v_springfactor = (0..physics.wheels.len())
            .map(|a| {
                [
                    v(&format!("Axle_Springfactor_{a}_L")),
                    v(&format!("Axle_Springfactor_{a}_R")),
                ]
            })
            .collect();
        let v_surface = (0..physics.wheels.len())
            .map(|a| {
                [
                    v(&format!("Axle_SurfaceID_{a}_L")),
                    v(&format!("Axle_SurfaceID_{a}_R")),
                ]
            })
            .collect();
        let (rest_sag, ai_lift) = rest_sag_and_ai_lift(&ty, physics.wheels.len());
        let seed = SEEDS.fetch_add(0x9e37_79b9_7f4a_7c15, Ordering::Relaxed);
        let trolley = TrolleyGear::for_type(&ty.def.trolley, seed);
        let mut instance = VehicleInstance {
            pending_destination: None,
            a_trans: OmsiFrames::default(),
            particles: ParticleSet::new(ty.model.particle_systems(), seed ^ 0x9e37_79b9),
            light_fade: Vec::new(),
            v_springfactor,
            v_surface,
            rest_sag,
            ai_lift,
            contact: None,
            knocked: Vec::new(),
            knocked_now: Vec::new(),
            touching: Vec::new(),
            v_velocity: v("Velocity"),
            v_velocity_ground: v("Velocity_Ground"),
            v_n_wheel: v("n_Wheel"),
            v_m_wheel: v("M_Wheel"),
            v_throttle: v("Throttle").or_else(|| v("throttle_pedal")),
            v_brake: v("Brake").or_else(|| v("brake_pedal")),
            v_brakeforce: v("Brakeforce"),
            v_clutch: v("Clutch").or_else(|| v("clutch_pedal")),
            v_pax_req: (0..PAX_DOORS)
                .flat_map(|i| {
                    [
                        format!("PAX_Entry{i}_Req"),
                        format!("PAX_Exit{i}_Req"),
                        format!("PAX_Entry{i}_Busy"),
                        format!("PAX_Exit{i}_Busy"),
                    ]
                })
                .filter_map(|n| v(&n))
                .collect(),
            v_cables: control_cables(&ty),
            v_accel: [v("A_Trans_X"), v("A_Trans_Y"), v("A_Trans_Z")],
            v_wheels,
            ty,
            state,
            vm,
            host,
            position: DVec3::ZERO,
            heading: 0.0,
            pitch: 0.0,
            bank: 0.0,
            animated_indices: animators
                .iter()
                .enumerate()
                .filter_map(|(i, a)| a.has_animations().then_some(i))
                .collect(),
            animators,
            anim_parent_order,
            cab_wheel_rotation: 0,
            cab_wheel: Default::default(),
            cab_wheel_shake: 0.0,
            mesh_transforms: vec![Mat4::IDENTITY; n],
            mesh_props: vec![MeshProps::default(); n],
            physics,
            text_textures: Vec::new(),
            html_textures,
            ground: None,
            trailers: Vec::new(),
            skin_rest: Vec::new(),
            skin_plans: SkinPlans::default(),
            collision: None,
            dynamic_boxes: Vec::new(),
            dynamic_impacts: Vec::new(),
            peers: Default::default(),
            marks: Default::default(),
            damage: DamageState::default(),
            broken_glass: Default::default(),
            collided: false,
            last_crash: 0.0,
            wheel_walls: true,
            rear_section_body: true,
            radio_text: None,
            radio_frequency: None,
            crashes: 0,
            last_impact: 0.0,
            dirt: 0.0,
            road_dirt: RoadDirt::default(),
            road_dirt_drawn: Default::default(),
            wiper_sweeps: Vec::new(),
            rigid: None,
            wheel_seats: None,
            ai_odometer: 0.0,
            seat: (0.0, 0.0, Vec3::ZERO),
            driven_km: 0.0,
            km_started: false,
            cabin_air: None,
            ai_visuals: true,
            ai_script_period: 0.0,
            stock_ramp: Default::default(),
            bogie_turn: None,
            ai_visuals_missed: 0.0,
            trailers_stepped: false,
            var_index: std::sync::Arc::new(var_index),
            model_only_vars,
            scheme_overrides: chosen_vars,
            scheme_vars_cache: None,
            paint_base,
            props_plan: PropsPlan::default(),
            pax_vars: std::sync::OnceLock::new(),
            engine_ids: std::sync::OnceLock::new(),
            cables: Default::default(),
            turned: false,
            rail_sway: false,
            sway_rolls: Vec::new(),
            sway_cars: Vec::new(),
            active_cab: None,
            program_ids: std::sync::OnceLock::new(),
            engine_running_plan: std::sync::OnceLock::new(),
            glazed_box: std::sync::OnceLock::new(),
            supply: std::sync::OnceLock::new(),
            battery: Default::default(),
            brake_force: 0.0,
            bonnet: std::sync::OnceLock::new(),
            trolley,
            rail_env: None,
            rail_scripted: false,
            rail_out: None,
            rail_log: 0.0,
            rail_brake_sys: None,
            rail_chain: None,
            rail_broken: false,
            panto: None,
        };
        instance.declare_trolley_vars();
        instance.init_pantograph();
        instance.set_livery_pages(instance.host.paint_scheme.flatten());
        instance
    }

    /// The numbers and strings of the vehicle's scripts by name, as `restore_script_state`
    /// takes them.
    #[allow(clippy::type_complexity)]
    pub fn script_state(&self) -> (Vec<(String, f32)>, Vec<(String, String)>) {
        let p = &self.ty.program;
        let var = |i: usize| self.state.vars.get(i).copied().unwrap_or(0.0) as f32;
        let text = |i: usize| self.state.str_vars.get(i).cloned().unwrap_or_default();
        let named = |names: &[String]| names.iter().cloned().enumerate().collect::<Vec<_>>();
        (
            named(&p.var_names)
                .into_iter()
                .map(|(i, n)| (n, var(i)))
                .collect(),
            named(&p.str_var_names)
                .into_iter()
                .map(|(i, n)| (n, text(i)))
                .collect(),
        )
    }

    /// Restore a situation without running scripts against an incomplete host. Nothing is
    /// ticked here: the caller attaches the timetable callbacks (`PlayerDuty::resume`) and
    /// then runs the frames, the first of which rebuilds the displays from the restored
    /// state. Returns how many numeric and string variables the program knew.
    pub fn restore_script_state(
        &mut self,
        vars: &[(String, f32)],
        strings: &[(String, String)],
    ) -> (usize, usize) {
        self.pending_destination = None;
        let mut numeric = 0;
        let mut textual = 0;
        for (name, value) in vars {
            numeric += usize::from(self.set_var(name, *value));
            if name.eq_ignore_ascii_case("Dirt_Norm") {
                self.dirt = value.clamp(0.0, 1.0);
                // (and the road dirt by it: a bus saved dirty comes back dirty)
                self.road_dirt = RoadDirt::from_dirt_norm(self.dirt);
            }
        }
        for (name, value) in strings {
            if let Some(i) = self.ty.program.str_var(name) {
                self.state.str_vars[i as usize] = value.clone();
                textual += 1;
            }
        }
        // Text images are per instance. An unchanged string still needs an upload when
        // a snapshot is applied to a vehicle whose previous images were already synced.
        for t in &mut self.text_textures {
            t.last_text = None;
        }
        for part in &mut self.trailers {
            for t in &mut part.text_textures {
                t.last_text = None;
            }
        }
        // The stock bitmap matrices - Script/Matrix.osc of the MAN_SD200/SD202 and
        // Matrix_D.osc / VMatrix*.osc of the MAN_NL_NG (EN92, GN92) - redraw their
        // script texture only when the IBIS line or terminus differs from
        // Matrix_Nr_Last / Matrix_TerminusIndex_Last. The texture is not in an .osn, so
        // the saved "last" values would leave this fresh instance's matrix blank: they
        // are reset to force one redraw. Text/roller displays keep all their saved
        // state; no destination or power trigger is fired here.
        if !self.host.script_textures.is_empty()
            && self.ty.program.macro_block("Matrix_frame").is_some()
        {
            self.set_var("Matrix_Nr_Last", -1.0);
            self.set_var("Matrix_TerminusIndex_Last", -1.0);
        }
        self.update_visuals(0.0);
        (numeric, textual)
    }

    /// Prepare the text textures with fonts from `lib`.
    pub fn init_text_textures(
        &mut self,
        lib: &mut crate::texttex::FontLibrary,
        decode: &dyn Fn(&Path) -> Option<(u32, u32, Vec<u8>)>,
    ) {
        self.text_textures = self
            .ty
            .model
            .text_textures
            .iter()
            .map(|t| crate::texttex::TextTextureState::new(t.clone(), lib.get(&t.font, decode)))
            .collect();
    }

    /// Apply a replacement to missing fonts only; keep this bus's font table indices.
    /// A script that saved a missing index in its init may need the vehicle reloaded.
    pub fn set_font_fallback(&mut self, fallback: Option<String>) -> bool {
        let Some(lib) = self.host.font_lib.clone() else {
            return false;
        };
        let mut lib = lib.lock();
        if let Some(name) = fallback.as_deref() {
            if !lib.has_exact(name) || lib.load(name).is_none() {
                return false;
            }
        }
        self.host.font_fallback = fallback;
        let fallback = self.host.font_fallback.as_deref();
        for (name, atlas) in &mut self.host.fonts.entries {
            *atlas = lib.load_script_font(name, fallback);
        }
        for texture in &mut self.text_textures {
            texture.refresh_font(&mut lib, fallback);
        }
        for part in &mut self.trailers {
            for texture in &mut part.text_textures {
                texture.refresh_font(&mut lib, fallback);
            }
        }
        true
    }

    /// Current text of a string variable (empty when it does not exist).
    pub fn str_var(&self, name: &str) -> String {
        self.ty
            .program
            .str_var(name)
            .map(|i| self.state.str_vars[i as usize].clone())
            .unwrap_or_default()
    }

    /// The string a `[texttexture]` names: its first field is either a script variable's name
    /// or - as the Chinese AI cars write it, `[texttexture] 0 CN_REG ...` - the *number* of a
    /// built-in string (`program/stringvarlist_roadvehicle.txt`: 0 ident, 1 number, ...).
    /// Omsi.exe takes a number as that index (the scenery objects' `[texttexture]` do the same,
    /// see `resolve_scenery_freetex_name`); taken for a variable's name it matches nothing and
    /// the plate stays empty. See `Program::text_texture_var`.
    pub fn text_texture_string(&self, field: &str) -> String {
        self.text_texture_str(field).to_string()
    }

    /// [`Self::text_texture_string`] without a copy.
    pub fn text_texture_str(&self, field: &str) -> &str {
        self.ty
            .program
            .text_texture_var(field)
            .map(|i| self.state.str_vars[i as usize].as_str())
            .unwrap_or("")
    }

    /// Re-render changed text textures; returns the indices with a pending image.
    pub fn update_text_textures(&mut self) -> Vec<usize> {
        let mut changed = Vec::new();
        // `Refresh_Strings` is reset; an unchanged string would draw the same picture again
        if let Some(id) = self.program_ids().refresh_strings {
            self.state.vars[id as usize] = 0.0;
        }
        // (the field and the text are read where they are: both were copied for every text
        // texture every frame)
        for (i, t) in self.text_textures.iter_mut().enumerate() {
            let text = self
                .ty
                .program
                .text_texture_var(&t.def.variable)
                .map(|v| self.state.str_vars[v as usize].as_str())
                .unwrap_or("");
            if t.update(text) {
                changed.push(i);
            }
        }
        changed
    }

    /// The variables a paint scheme sets: its `[setvar]` lines, and `Colorscheme` - the
    /// scheme's index in the `.cti` list, −1 for the model's own textures (OMSI
    /// the original at the spawn; the original reads it back as the index).
    pub fn apply_paint_vars(&mut self, scheme: Option<usize>) {
        let scheme = scheme.filter(|i| *i < self.ty.paint_schemes.len());
        // (an engine variable: a model may switch meshes by it without declaring it)
        self.set_engine_var("Colorscheme", scheme.map(|i| i as f32).unwrap_or(-1.0));
        if let Some(i) = scheme {
            for (var, v) in self.ty.paint_schemes[i].set_vars.clone() {
                self.set_var(&var, v);
            }
        }
        // the cars that run their scripts themselves wear it too
        for part in &mut self.trailers {
            if let Some(run) = part.run.as_deref_mut() {
                run.apply_paint(&part.ty, scheme);
            }
        }
    }

    /// The scheme's `[setvar]`s set again, before every frame of the scripts and after it:
    /// Omsi.exe writes them each frame, not once, and scripts count on it. The Ikarbus
    /// cockpit turns `v_font` to the Cyrillic font (7) while its switch is on and leaves it
    /// there when the switch goes off; the scheme's `v_font 0` every frame is what brings the
    /// Latin font back, which the matrix then draws at the next terminus. Set once, the
    /// display stayed Cyrillic for good.
    /// After the scripts too, so that what is drawn is the scheme's: the Kajosoft Jelcz's
    /// `cockpit_frame` writes `v_drzwi` from its constant (0, standard doors) every frame,
    /// and its repaints choose the glazed doors with `[setvar] v_drzwi 1` - which Omsi.exe
    /// shows. Set before the scripts alone, the script's 0 was drawn: the JGSP Novi Sad
    /// Vectus had the standard doors' white frames where the original has black (#3183).
    /// A variable chosen over the scheme ([`Self::set_var_over_scheme`]) gets the value chosen.
    pub(crate) fn apply_scheme_vars_each_frame(&mut self) {
        let Some(Some(i)) = self.host.paint_scheme else {
            return;
        };
        let var_count = self.var_index.len();
        if let Some((cached_scheme, cached_len, vars)) = self.scheme_vars_cache.as_ref() {
            if *cached_scheme == Some(i) && *cached_len == var_count {
                for &(id, v) in vars {
                    self.state.vars[id as usize] = v;
                }
                return;
            }
        }
        let Some(s) = self.ty.paint_schemes.get(i) else {
            return;
        };
        let mut resolved = Vec::with_capacity(s.set_vars.len());
        if !s.set_vars.is_empty() {
            let vars = s.set_vars.clone();
            for (var, v) in vars {
                let v = self
                    .scheme_overrides
                    .iter()
                    .find(|(n, _)| n.eq_ignore_ascii_case(&var))
                    .map_or(v, |(_, o)| *o);
                self.set_var(&var, v);
                if let Some(&id) = self.var_index.get(&var.to_ascii_lowercase()) {
                    resolved.push((id, v));
                }
            }
        }
        self.scheme_vars_cache = Some((Some(i), self.var_index.len(), resolved));
    }

    pub fn repaint(&mut self, scheme: Option<usize>) {
        let scheme = scheme.filter(|i| *i < self.ty.paint_schemes.len());
        let old = self.host.paint_scheme.flatten();
        for (k, v) in self.paint_base.clone() {
            if scheme_sets(&self.ty, old, &k)
                && !scheme_sets(&self.ty, scheme, &k)
                && !self
                    .scheme_overrides
                    .iter()
                    .any(|(n, _)| n.eq_ignore_ascii_case(&k))
            {
                self.set_var(&k, v);
            }
        }
        for part in &mut self.trailers {
            if let Some(run) = part.run.as_deref_mut() {
                run.release_paint(&part.ty, old, scheme);
            }
        }
        self.host.paint_scheme = Some(scheme);
        self.scheme_vars_cache = None;
        self.apply_paint_vars(scheme);
        self.set_livery_pages(scheme);
    }

    /// Set `name` to `v` and keep it over the paint scheme's own value (`--setvar`). A scheme
    /// that sets the same variable writes it every frame (see
    /// [`Self::apply_scheme_vars_each_frame`]), so a value set once lasted a frame: a
    /// launcher's door or mirror type chosen over the repaint's was the repaint's again in the
    /// game, and only the variables the repaint does not set were the player's. A variable
    /// the scheme does not set is set once, as [`Self::set_var`] does, for the scripts to
    /// change. False: the vehicle has no such variable.
    pub fn set_var_over_scheme(&mut self, name: &str, v: f32) -> bool {
        if !self.set_var(name, v) {
            return false;
        }
        self.scheme_overrides
            .retain(|(n, _)| !n.eq_ignore_ascii_case(name));
        self.scheme_overrides.push((name.to_string(), v));
        self.scheme_vars_cache = None;
        true
    }
}

pub(super) fn scheme_var_names(ty: &VehicleType) -> Vec<String> {
    let mut names: Vec<String> = ty
        .paint_schemes
        .iter()
        .flat_map(|s| &s.set_vars)
        .map(|(n, _)| n.to_ascii_lowercase())
        .collect();
    names.sort_unstable();
    names.dedup();
    names
}

fn scheme_values(
    ty: &VehicleType,
    var_index: &HashMap<String, omsi_script::VarId>,
    vars: &[f32],
) -> Vec<(String, Option<f32>)> {
    scheme_var_names(ty)
        .into_iter()
        .map(|k| {
            let v = var_index.get(&k).map(|id| vars[*id as usize]);
            (k, v)
        })
        .collect()
}

fn unpainted_values(
    program: &omsi_script::Program,
    before: Vec<(String, Option<f32>)>,
    var_index: &HashMap<String, omsi_script::VarId>,
    vars: &[f32],
) -> Vec<(String, f32)> {
    before
        .into_iter()
        .map(|(k, before)| {
            let after_init = program
                .var(&k)
                .filter(|id| program.init_stores(*id))
                .and_then(|_| var_index.get(&k))
                .map(|id| vars[*id as usize]);
            (k, after_init.or(before).unwrap_or(0.0))
        })
        .collect()
}

pub(super) fn scheme_sets(ty: &VehicleType, scheme: Option<usize>, name: &str) -> bool {
    scheme
        .and_then(|i| ty.paint_schemes.get(i))
        .is_some_and(|s| s.set_vars.iter().any(|(n, _)| n.eq_ignore_ascii_case(name)))
}

pub(super) fn control_cables(ty: &VehicleType) -> Vec<(omsi_script::VarId, omsi_script::VarId)> {
    let v = |name: &str| ty.program.var(name);
    let mut cables: Vec<_> = ty
        .def
        .control_cable_front
        .iter()
        .chain(&ty.def.control_cable_back)
        .filter_map(|c| Some((v(c.lines.get(3)?)?, v(c.lines.get(2)?)?)))
        .collect();
    cables.sort_unstable();
    cables.dedup();
    cables
}

/// The variables only the model names (its visibility conditions and animations), which the
/// scripts do not declare. They stay out of `var_index` until something sets them
/// ([`VehicleInstance::set_var`]): a visibility condition on a missing variable is ignored,
/// while one on a variable at zero is compared (`MeshDef::visible_by`).
fn collect_model_vars(
    ty: &VehicleType,
    var_index: &HashMap<String, omsi_script::VarId>,
) -> Vec<String> {
    let mut model_only_vars: Vec<String> = Vec::new();
    let mut add = |name: &str| {
        let key = name.to_ascii_lowercase();
        if !key.is_empty()
            && key.parse::<f32>().is_err()
            && !var_index.contains_key(&key)
            && !model_only_vars.contains(&key)
        {
            model_only_vars.push(key);
        }
    };
    for m in &ty.model.meshes {
        for c in m.visible_groups().flatten() {
            add(&c.variable);
        }
        for a in &m.animations {
            add(&a.variable);
        }
    }
    model_only_vars
}

/// Initialise engine visual inputs before `{init}` so stock buses (like the GN92) do not start with full dirt until the first tick.
fn init_engine_visual_inputs(
    state: &mut State,
    var_index: &mut HashMap<String, omsi_script::VarId>,
) {
    for (name, value) in [
        ("Dirt_Norm", 0.0),
        ("DirtRate", 0.0),
        ("PrecipRate", 0.0),
        ("StreetCond", 0.0),
    ] {
        let key = name.to_ascii_lowercase();
        let id = match var_index.get(&key).copied() {
            Some(id) => id,
            None => {
                let id = state.vars.len() as omsi_script::VarId;
                state.vars.push(value);
                var_index.insert(key, id);
                id
            }
        };
        state.vars[id as usize] = value;
    }
}

fn rest_sag_and_ai_lift(ty: &VehicleType, wheel_count: usize) -> (Vec<(f32, f32)>, f32) {
    let rb = crate::rigid::RigidBody::from_definition(&ty.def, &ty.hub_heights(0));
    let rest_sag: Vec<(f32, f32)> = (0..wheel_count)
        .map(|a| {
            let w = &rb.wheels[a * 2];
            (
                w.rest_compression().min(crate::rigid::BUMP),
                w.radius - w.attach.z,
            )
        })
        .collect();
    // An AI copy has no rigid body: it stands on the contact plane of its wheels
    // (`ai_motion::AiBody`), and what the modelled tyre reaches below its hub less than
    // the model thinks lifts it. An axle the model does not move with `Axle_Suspension`
    // got the spring sag taken off its hub height (`VehicleType::hub_heights`), which an
    // AI copy without springs must not stand on.
    let ai_lift = rest_sag
        .iter()
        .enumerate()
        .map(|(a, (comp, off))| {
            if ty.suspension_axles.contains(&a) {
                *off
            } else {
                off - comp
            }
        })
        .sum::<f32>()
        / rest_sag.len().max(1) as f32;
    (rest_sag, ai_lift)
}
