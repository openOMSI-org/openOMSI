//! Devices of other packs (a ticket printer, a validator) fitted into a bus as the bus is
//! read: their meshes, displays, scripts and variables join the bus's own. A device is a file
//! with the grammar of a `.bus`; an unseen mesh its meshes hang on by `[animparent]` puts it
//! in place.

use super::*;
use omsi_model::{AnimKind, AnimOrigin, Animation, MeshDef};
use omsi_vehicle::vehicle::FittedDevice;

/// Begins the `[mesh_ident]` of the mesh that carries a device; its number follows.
const DEVICE_MOUNT: &str = "openomsi_device_mount";

/// Metres in the bus's frame, degrees to the right and down.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Place {
    pub pos: [f32; 3],
    pub turn: f32,
    pub tilt: f32,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Fitting {
    pub device: PathBuf,
    pub place: Place,
    /// The bus's own parts taken out for it, by the file names in its model.cfg.
    pub hidden: Vec<String>,
}

/// What `VehicleType::load_with` needs to read a model a device was joined to.
pub(super) struct Joined {
    dir: PathBuf,
    model_dir: PathBuf,
    /// The mount's index in `Model::meshes`; the device's meshes follow it up to `end`.
    mount: usize,
    end: usize,
    first_script_texture: usize,
    hidden: Vec<usize>,
    place: Place,
}

pub(super) fn compile_input(root: &Path, def: &Vehicle) -> CompileInput {
    let mut set = def.scripts.clone();
    let mut added = Vec::new();
    for d in &def.devices {
        let mut own = d.def.scripts.clone();
        if d.again {
            own = Default::default();
        }
        set.varlists.extend(own.varlists);
        set.stringvarlists.extend(own.stringvarlists);
        set.constfiles.extend(own.constfiles);
        added.push(own.scripts);
    }
    CompileInput {
        builtin_vars: builtin_vars(root),
        builtin_str_vars: builtin_str_vars(root),
        varlists: set.varlists,
        stringvarlists: set.stringvarlists,
        constfiles: set.constfiles,
        scripts: set.scripts,
        added,
        declare_unknown: !super::types::has_program_varlist(root),
    }
}

fn model_path(device: &Vehicle) -> Option<PathBuf> {
    (device.model.as_ref()).map(|m| omsi_cfg::resolve_path(device.dir(), m))
}

pub(super) fn texture_dirs(device: &Vehicle) -> Vec<PathBuf> {
    let model_dir = model_path(device).and_then(|p| Some(p.parent()?.to_path_buf()));
    let mut dirs = vec![omsi_cfg::resolve_path(device.dir(), "Texture")];
    if let Some(model_dir) = model_dir {
        dirs.push(omsi_cfg::resolve_path(&model_dir, "Texture"));
        dirs.push(model_dir);
    }
    dirs
}

/// Turns and moves a model about `centre`, the first three always the way back from it.
fn mount_animations(centre: Vec3, place: &Place) -> Vec<Animation> {
    let (x, y, z) = (
        None,
        Some(AnimOrigin::RotZ(-90.0)),
        Some(AnimOrigin::RotY(90.0)),
    );
    let step = |axis: &Option<AnimOrigin>, kind, offset| Animation {
        origins: axis.iter().cloned().collect(),
        kind: Some(kind),
        offset,
        ..Default::default()
    };
    let back = [(&x, -centre.x), (&y, -centre.y), (&z, -centre.z)];
    let [tilt, turn, right, ahead, up] = offsets(place);
    let mut all: Vec<Animation> = back.map(|(a, v)| step(a, AnimKind::Trans, v)).into();
    all.extend([
        step(&x, AnimKind::Rot, tilt),
        step(&z, AnimKind::Rot, turn),
        step(&x, AnimKind::Trans, right),
        step(&y, AnimKind::Trans, ahead),
        step(&z, AnimKind::Trans, up),
    ]);
    all
}

fn offsets(place: &Place) -> [f32; 5] {
    let [x, y, z] = place.pos;
    [place.tilt, place.turn, x, y, z]
}

fn first_level(model: &Model) -> std::ops::Range<usize> {
    let start = model.lods.first().map_or(0, |l| l.first_mesh);
    start
        ..model
            .lods
            .get(1)
            .map_or(model.meshes.len(), |l| l.first_mesh)
}

/// The mesh the devices' begin with; `usize::MAX` without one.
pub(super) fn first_device_mesh(model: &Model) -> usize {
    let mount =
        |m: &MeshDef| (m.mesh_ident.as_deref()).is_some_and(|i| i.starts_with(DEVICE_MOUNT));
    (model.meshes.iter().position(mount)).unwrap_or(usize::MAX)
}

/// `\S:2` names script texture 2 of the device.
fn shift_slot(texture: &mut String, by: usize) {
    if let Some(n) = crate::htmltex::script_slot(texture) {
        *texture = format!("\\S:{}", n.saturating_add(by));
    }
}

impl Joined {
    /// Join device `number`, that of `fitting`, to a bus read from its files; None, and the bus
    /// as it was, when the device cannot be read.
    pub(super) fn join(
        number: usize,
        fitting: &Fitting,
        bus: &mut Vehicle,
        model: &mut Model,
    ) -> Option<Self> {
        let read = || -> Result<(Vehicle, PathBuf, Model)> {
            let def = Vehicle::load(&fitting.device)?;
            let path = model_path(&def).context("the device has no [model]")?;
            let model = Model::load(&path)?;
            Ok((def, path, model))
        };
        let (def, path, own) = match read() {
            Ok(r) => r,
            Err(e) => {
                log::warn!("device {}: {e:#}", fitting.device.display());
                return None;
            }
        };
        let level = first_level(model);
        let of_bus = level.start..first_device_mesh(model).min(level.end);
        let hidden: Vec<usize> = of_bus
            .clone()
            .filter(|&i| {
                let file = &model.meshes[i].file;
                fitting.hidden.iter().any(|h| h.eq_ignore_ascii_case(file))
            })
            .collect();
        // (lit by the lamps of the part it replaces, else by those of the bus's first lit part)
        let lit = |i: &usize| !model.meshes[*i].illumination_interior.is_empty();
        let lamps = (hidden.iter().copied())
            .chain(of_bus)
            .find(lit)
            .map(|i| model.meshes[i].illumination_interior.clone())
            .unwrap_or_default();
        let mount_ident = format!("{DEVICE_MOUNT}{number}");
        // (a bus and two devices may use one name)
        let scoped = |ident: &str| format!("{}@{number}", ident.trim());
        let mut joining = vec![MeshDef {
            mesh_ident: Some(mount_ident.clone()),
            anim_parent: (hidden.iter()).find_map(|&i| model.meshes[i].anim_parent.clone()),
            ..Default::default()
        }];
        let twin = bus.devices.iter().find(|d| d.def.path == def.path);
        let again = twin.is_some();
        let (texts, scripts) = match twin {
            Some(d) => (d.first_text_texture, d.first_script_texture),
            None => (model.text_textures.len(), model.script_textures.len()),
        };
        let meshes = &own.meshes[first_level(&own)];
        for mesh in meshes {
            let mut mesh = mesh.clone();
            let known = mesh.anim_parent.as_deref().is_some_and(|parent| {
                let idents = meshes.iter().filter_map(|m| m.mesh_ident.as_deref());
                idents
                    .into_iter()
                    .any(|i| i.trim().eq_ignore_ascii_case(parent.trim()))
            });
            mesh.anim_parent = match mesh.anim_parent {
                Some(parent) if known => Some(scoped(&parent)),
                _ => Some(mount_ident.clone()),
            };
            mesh.mesh_ident = mesh.mesh_ident.as_deref().map(scoped);
            mesh.illumination_interior = lamps.clone();
            mesh.light_emitter_interior = None;
            for m in &mut mesh.materials {
                m.use_text_texture = m.use_text_texture.map(|i| i.saturating_add(texts as i32));
                m.use_script_texture =
                    (m.use_script_texture).map(|i| i.saturating_add(scripts as i32));
                shift_slot(&mut m.texture, scripts);
                for map in [&mut m.transmap, &mut m.nightmap].into_iter().flatten() {
                    shift_slot(map, scripts);
                }
            }
            joining.push(mesh);
        }
        for &i in &hidden {
            model.meshes[i].light_enh.clear();
            model.meshes[i].light_enh_2.clear();
        }
        let (mount, added) = (level.end, joining.len());
        model.meshes.splice(mount..mount, joining);
        for l in model.lods.iter_mut().skip(1) {
            l.first_mesh += added;
        }
        if !again {
            model.text_textures.extend(own.text_textures);
            model.script_textures.extend(own.script_textures);
        }
        let joined = Joined {
            dir: def.dir().to_path_buf(),
            model_dir: path.parent().map(Path::to_path_buf).unwrap_or_default(),
            mount,
            end: mount + added,
            first_script_texture: scripts,
            hidden,
            place: fitting.place,
        };
        bus.devices.push(FittedDevice {
            def,
            number,
            first_text_texture: texts,
            first_script_texture: scripts,
            again,
            hidden: fitting.hidden.clone(),
        });
        Some(joined)
    }

    /// Whether a mesh of the model is one of the device.
    pub(super) fn has(&self, mesh: usize) -> bool {
        (self.mount..self.end).contains(&mesh)
    }

    pub(super) fn first_mesh(&self) -> usize {
        self.mount + 1
    }

    /// The device's and its model's folder.
    pub(super) fn dirs(&self) -> (&Path, &Path) {
        (&self.dir, &self.model_dir)
    }

    pub(super) fn read_mesh(
        &self,
        mesh: usize,
        path: &Path,
    ) -> std::result::Result<omsi_o3d::Mesh, omsi_o3d::O3dError> {
        if mesh == self.mount {
            return Ok(Default::default());
        }
        let mut read = omsi_o3d::load_mesh(path)?;
        for m in &mut read.materials {
            shift_slot(&mut m.texture, self.first_script_texture);
        }
        Ok(read)
    }

    /// Once the meshes are read: empty the parts taken out (their children keep hanging on
    /// them) and put the device's middle on its place.
    pub(super) fn settle(&self, model: &mut Model, meshes: &mut [VehicleMesh]) {
        let (mut lo, mut hi) = (Vec3::MAX, Vec3::MIN);
        for m in meshes.iter_mut() {
            if self.hidden.contains(&m.def_index) || m.def_index == self.mount {
                m.data = MeshData::default();
                m.materials.clear();
                m.overrides.clear();
                m.file = PathBuf::new();
                m.stamp = 0;
            } else if self.has(m.def_index) && !model.meshes[m.def_index].is_shadow {
                for p in &m.data.positions {
                    (lo, hi) = (lo.min(*p), hi.max(*p));
                }
            }
        }
        let centre = if lo.x <= hi.x {
            (lo + hi) * 0.5
        } else {
            Vec3::ZERO
        };
        model.meshes[self.mount].animations = mount_animations(centre, &self.place);
    }
}

impl VehicleInstance {
    fn device_mount(&self, number: usize) -> Option<usize> {
        let (ty, ident) = (&self.ty, format!("{DEVICE_MOUNT}{number}"));
        ty.meshes
            .iter()
            .position(|m| ty.model.meshes[m.def_index].mesh_ident.as_ref() == Some(&ident))
    }

    /// Where the model of fitted device `number` stands, told from `origin`.
    pub fn device_transform(&self, number: usize, origin: DVec3) -> Mat4 {
        match self.device_mount(number) {
            Some(i) => {
                let at = (self.position - origin).as_vec3();
                Mat4::from_translation(at) * self.mesh_local_transform(i)
            }
            None => self.transform_from(origin),
        }
    }

    /// Move fitted device `number`, when it is the one of the file `device`, while the bus
    /// stands or drives.
    pub fn place_device(&mut self, number: usize, device: &Path, place: &Place) {
        let mut fitted = self.ty.def.devices.iter();
        if !fitted.any(|d| d.number == number && d.def.path == device) {
            return;
        }
        let Some(i) = self.device_mount(number) else {
            return;
        };
        let steps = self.animators[i].anims.iter_mut().skip(3);
        for ((step, _, state), offset) in steps.zip(offsets(place)) {
            step.offset = offset;
            state.initialized = false;
        }
    }
}

impl VehicleType {
    /// Names what the type's meshes and materials were made of: its file, and the devices
    /// fitted into it. The renderer shares them between the vehicles of one name.
    pub fn made_of(&self) -> PathBuf {
        let mut name = self.def.path.clone();
        for d in &self.def.devices {
            let hidden = d.hidden.join("|");
            (name.as_mut_os_string()).push(format!("|{}|{hidden}", d.def.path.display()));
        }
        name
    }

    /// Mesh `i` with the smaller parts that stand in its box (a printer's keys on its case),
    /// by their files, and the middle of the box. None for a part no device replaces: one of
    /// the bus's body, a wheel, or one of a device.
    pub fn part_to_take_out(&self, i: usize) -> Option<(Vec<String>, [f32; 3])> {
        const LARGEST: f32 = 1.5;
        let (lo, hi) = *self.mesh_boxes.get(i)?;
        let of_bus = first_device_mesh(&self.model);
        let size = (hi - lo).max_element();
        let turned = |a: &Animation| {
            let var = a.variable.to_ascii_lowercase();
            var.starts_with("wheel_rotation_") || var.starts_with("axle_suspension_")
        };
        let parent = |def: &usize| {
            let name = self.model.meshes[*def].anim_parent.as_deref()?.trim();
            let named = |m: &MeshDef| {
                let ident = m.mesh_ident.as_deref();
                ident.is_some_and(|i| i.trim().eq_ignore_ascii_case(name))
            };
            self.model.meshes.iter().position(named)
        };
        // (a hub cap hangs on the wheel; 16: a chain may be a loop)
        let wheel = |def: usize| {
            let mut chain = std::iter::successors(Some(def), parent).take(16);
            chain.any(|k| self.model.meshes[k].animations.iter().any(turned))
        };
        let clicked = self.meshes[i].def_index;
        if clicked >= of_bus || !(0.0001..=LARGEST).contains(&size) || wheel(clicked) {
            log::info!("equipment: {} stays in", self.model.meshes[clicked].file);
            return None;
        }
        let near = Vec3::splat(0.01);
        let inside = |c: Vec3| c.cmpge(lo - near).all() && c.cmple(hi + near).all();
        let mut files: Vec<String> = Vec::new();
        for (k, (a, b)) in self.mesh_boxes.iter().enumerate() {
            let def = self.meshes[k].def_index;
            let small = (*b - *a).max_element();
            let on_it = small > 0.0 && small < size && inside((*a + *b) * 0.5);
            let file = &self.model.meshes[def].file;
            if def < of_bus && (k == i || on_it && !wheel(def)) && !files.contains(file) {
                files.push(file.clone());
            }
        }
        Some((files, ((lo + hi) * 0.5).to_array()))
    }
}

#[cfg(test)]
#[path = "tests/device.rs"]
mod tests;
