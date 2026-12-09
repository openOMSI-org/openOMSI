//! The vehicles' view sync: what changed in a vehicle's simulation this frame, brought to
//! its renderer instances - its skinned meshes, its switched materials and free textures,
//! its interior lamps, its text and script textures - for the player's vehicle, the AI cars
//! and the coupled parts of both alike. The renders themselves are made in `scene`
//! (`World::add_vehicle*`); the vehicle's damage is in `vehicle_damage`.

use crate::scene::*;
use glam::{DVec3, Mat4};
use omsi_render::{Renderer, Scene};
use omsi_texture::Image;
use std::path::{Path, PathBuf};

/// Reshape the skinned meshes of a vehicle and its coupled parts whose bones moved (the
/// player's own, or an AI copy's - see `own_skinned_meshes`).
pub fn sync_skinned(
    renderer: &Renderer,
    scene: &mut Scene,
    vehicle: &mut omsi_sim::VehicleInstance,
    render: &mut VehicleRender,
    parts: &mut [VehicleRender],
) {
    for (i, id, last) in render.skinned.iter_mut() {
        let key = vehicle.skin_key(*i);
        if key == *last {
            continue;
        }
        if let Some((pos, nrm)) = vehicle.skinned(*i) {
            renderer.update_mesh(scene, *id, &pos, &nrm, &vehicle.ty.meshes[*i].data.uvs);
        }
        *last = key;
    }
    let n_vars = vehicle.state.vars.len();
    for (t, r) in vehicle.trailers.iter_mut().zip(parts.iter_mut()) {
        for (i, id, last) in r.skinned.iter_mut() {
            let key = t.skin_key(*i);
            if key == *last {
                continue;
            }
            if let Some((pos, nrm)) = t.skinned(*i, n_vars) {
                renderer.update_mesh(scene, *id, &pos, &nrm, &t.ty.meshes[*i].data.uvs);
            }
            *last = key;
        }
    }
}

/// Upload the text and script textures of a vehicle that changed since the last frame.
/// Switch the material of every slot a variable controls: `[matl_freetex]` loads the file a
/// string variable names, `[texchanges]` picks an entry of its master, `[matl_change]` picks
/// between the plain material and the `[matl_item]` variant.
pub fn sync_vehicle_materials(
    renderer: &Renderer,
    scene: &mut Scene,
    vehicle: &omsi_sim::VehicleInstance,
    render: &mut VehicleRender,
) {
    sync_materials(renderer, scene, vehicle, render);
}

/// A coupled part's switched materials and text textures, driven by the variables of the
/// vehicle it is coupled to (its scripts are shared with it).
pub fn sync_vehicle_part(
    renderer: &Renderer,
    scene: &mut Scene,
    main: &omsi_sim::VehicleInstance,
    part: &mut omsi_sim::vehicle::TrailerPart,
    render: &mut VehicleRender,
    budget: &mut usize,
) {
    sync_interior_lamps(
        renderer,
        scene,
        &part.ty,
        part.position,
        part.body_rotation(),
        |li| interior_lamp_on(&part.ty, li, |n| part.run_var(n).or_else(|| main.var(n))),
        render,
    );
    sync_materials(renderer, scene, &PartVars { part, main }, render);
    for i in part.update_text_textures(main) {
        if let (Some(Some(tex)), Some(img)) = (
            render.text_textures.get(i),
            part.text_textures[i].pending.take(),
        ) {
            let d = &part.text_textures[i].def;
            renderer.update_texture_mips(
                scene,
                *tex,
                &Image {
                    width: d.width.max(1) as u32,
                    height: d.height.max(1) as u32,
                    rgba: img,
                    has_alpha: true,
                },
            );
        }
    }
    if render.shared_script || render.displays_far {
        return;
    }
    let mut rebound = Vec::new();
    for (i, st) in part.script_textures.iter_mut().enumerate() {
        if let (Some(Some(tex)), true) = (render.script_textures.get(i), *budget > 0) {
            *budget = budget.saturating_sub(upload_script_texture(
                renderer,
                scene,
                *tex,
                st,
                &mut rebound,
            ));
        }
    }
    renderer.rebind_textures(scene, &rebound);
}

/// What script texture `st` drew since it last went up, into texture `tex` (with its
/// mipmaps made anew where it has them: such a texture goes into `rebound`). How many bytes
/// went up, 0 for none.
fn upload_script_texture(
    renderer: &Renderer,
    scene: &mut Scene,
    tex: omsi_render::TextureId,
    st: &mut omsi_sim::scripttex::ScriptTexture,
    rebound: &mut Vec<omsi_render::TextureId>,
) -> usize {
    let Some(rgba) = st.take_upload() else {
        return 0;
    };
    let n = rgba.len();
    let img = Image {
        width: st.width,
        height: st.height,
        rgba,
        has_alpha: true,
    };
    if !st.mipmaps {
        renderer.update_texture(scene, tex, &img);
    } else if renderer.update_texture_mips(scene, tex, &img) {
        rebound.push(tex);
    }
    n
}

/// Resolve a vehicle `[matl_freetex]` name. OMSI add-ons often write paths such as
/// `..\\Texture\\mb_pmon\\warning.bmp`: if the normal lookup misses, retry the part
/// below the `Texture` component against the vehicle's texture search directories.
pub(crate) fn find_vehicle_freetex(name: &str, dirs: &[&Path]) -> Option<PathBuf> {
    if let Some(path) = omsi_texture::find_texture(name, dirs) {
        return Some(path);
    }
    let normalized = name.trim().replace('\\', "/");
    let parts: Vec<&str> = normalized.split('/').filter(|p| !p.is_empty()).collect();
    let texture = parts
        .iter()
        .position(|p| p.eq_ignore_ascii_case("Texture"))?;
    let rel = parts.get(texture + 1..)?.join("/");
    if rel.is_empty() {
        return None;
    }
    omsi_texture::find_texture(&rel, dirs)
}

/// Whether `key` is the cache key `sync_materials` makes of the free texture `name` under
/// the light maps `mask`: the name lower-cased (ASCII), then `#` and the mask if there is
/// one.
fn freetex_key_is(key: Option<&str>, name: &str, mask: Option<u32>) -> bool {
    let Some(key) = key.map(str::as_bytes) else {
        return false;
    };
    let name = name.as_bytes();
    let Some((head, rest)) = key.split_at_checked(name.len()) else {
        return false;
    };
    if !head
        .iter()
        .zip(name)
        .all(|(k, n)| *k == n.to_ascii_lowercase())
    {
        return false;
    }
    match mask {
        None => rest.is_empty(),
        Some(m) => {
            let mut digits = [0u8; 10];
            let mut at = digits.len();
            let mut v = m;
            loop {
                at -= 1;
                digits[at] = b'0' + (v % 10) as u8;
                v /= 10;
                if v == 0 {
                    break;
                }
            }
            rest.first() == Some(&b'#') && rest[1..] == digits[at..]
        }
    }
}

/// What a vehicle's materials and lamps are switched by: its variables by name. The player's
/// vehicle is read in place; an AI car through its copy in the frame's snapshot ([`CarVars`]).
pub(crate) trait LookVars {
    fn var(&self, name: &str) -> Option<f32>;
    /// String variable `name`, trimmed ("" if there is none).
    fn str_var(&self, name: &str) -> &str;
}

impl LookVars for omsi_sim::VehicleInstance {
    fn var(&self, name: &str) -> Option<f32> {
        omsi_sim::VehicleInstance::var(self, name)
    }

    fn str_var(&self, name: &str) -> &str {
        self.ty
            .program
            .str_var(name)
            .and_then(|i| self.state.str_vars.get(i as usize))
            .map_or("", |s| s.trim())
    }
}

/// A coupled part's variables: its own where it runs its scripts, else the vehicle's it is
/// coupled to.
struct PartVars<'a> {
    part: &'a omsi_sim::vehicle::TrailerPart,
    main: &'a omsi_sim::VehicleInstance,
}

impl LookVars for PartVars<'_> {
    fn var(&self, name: &str) -> Option<f32> {
        self.part
            .run_var(name)
            .or_else(|| LookVars::var(self.main, name))
    }

    fn str_var(&self, name: &str) -> &str {
        match self.part.run.as_deref().and_then(|r| r.get_str(name)) {
            Some(s) => s.trim(),
            None => LookVars::str_var(self.main, name),
        }
    }
}

/// An AI car's variables as the snapshot has them (`omsi_sim::view_events::CarLooks`), with
/// the string variables the view keeps of it (`CarRender::strs`).
pub(crate) struct CarVars<'a> {
    pub(crate) ty: &'a omsi_sim::VehicleType,
    pub(crate) index: &'a hashbrown::HashMap<String, omsi_script::VarId>,
    pub(crate) vars: &'a [f32],
    pub(crate) strs: &'a [String],
}

impl LookVars for CarVars<'_> {
    fn var(&self, name: &str) -> Option<f32> {
        omsi_script::compile::with_lower(name, |k| self.index.get(k).copied())
            .and_then(|i| self.vars.get(i as usize).copied())
    }

    fn str_var(&self, name: &str) -> &str {
        self.ty
            .program
            .str_var(name)
            .and_then(|i| self.strs.get(i as usize))
            .map_or("", |s| s.trim())
    }
}

/// Whether `[interiorlight]` `li` of `ty` is on: OMSI enables the lamp when its variable is
/// 0.5 or more, there is no dimming.
pub(crate) fn interior_lamp_on(
    ty: &omsi_sim::VehicleType,
    li: usize,
    var: impl Fn(&str) -> Option<f32>,
) -> bool {
    let il = &ty.model.interior_lights[li];
    il.variable
        .trim()
        .parse::<f32>()
        .ok()
        .or_else(|| var(&il.variable))
        .unwrap_or(0.0)
        >= 0.5
}

pub(crate) fn sync_materials(
    renderer: &Renderer,
    scene: &mut Scene,
    vehicle: &impl LookVars,
    render: &mut VehicleRender,
) {
    for v in &mut render.variants {
        // the light maps switched on now (several `[matl_lightmap]`s, see `MultiLight`)
        let mask = v.lights.as_ref().map(|l| {
            let mut mask = 0u32;
            for (k, (_, var)) in l.maps.iter().enumerate() {
                let x = var
                    .trim()
                    .parse::<f32>()
                    .ok()
                    .or_else(|| vehicle.var(var))
                    .unwrap_or(0.0);
                // (on at 0.5, as each map's texture stage is, 0x7fe51f: a variable a script
                // dims through 0.1 lit the map at full)
                if x >= 0.5 {
                    mask |= 1 << k;
                }
            }
            mask
        });
        // A free texture under several light maps (an on-board unit's display dimmed by
        // two of them, #1650) is made with the maps switched on: the light maps' own
        // materials knew nothing of the free texture and put the slot's default texture
        // over the display, and a new picture came with the last map whatever its variable.
        // All free textures of the slot are laid into one material: an item records the
        // slot's list and its own after it, so a powered display whose item swaps the night
        // map keeps the picture the slot's string put on it, not the model's stand-in.
        let mut changed = !v.free.is_empty() && v.free_lights != Some(mask);
        for f in &mut v.free {
            // (the string read in place and compared with the name it had last time: the
            // name was copied, lower-cased and formatted for every free texture of every
            // vehicle each frame, though it changes only when a display does)
            let current = if f.remote.is_some() {
                f.remote_key.as_str()
            } else {
                vehicle.str_var(&f.var)
            };
            if freetex_key_is(f.current.as_deref(), current, None) {
                continue;
            }
            changed = true;
            let name = current.to_ascii_lowercase();
            if !f.pictures.contains_key(&name) {
                let dirs: Vec<&Path> = f.dirs.iter().map(|p| p.as_path()).collect();
                let found = if let Some(remote) = f.remote {
                    remote
                } else if current.is_empty() {
                    None
                } else {
                    let resolved = find_vehicle_freetex(current, &dirs);
                    if resolved.is_none() {
                        log::warn!(
                            "vehicle [matl_freetex] '{}' = {:?}: texture not found",
                            f.var,
                            current
                        );
                    }
                    resolved.and_then(|path| f.load_picture(renderer, scene, path))
                };
                f.pictures.insert(name.clone(), found);
            }
            f.image = f.pictures.get(&name).copied().flatten();
            f.current = Some(name);
        }
        if changed {
            v.free_lights = Some(mask);
            // (the pictures by name, and the light maps: what the materials are made of)
            let mut key = mask.map(|m| format!("#{m}")).unwrap_or_default();
            for f in &v.free {
                key.push('|');
                key.push_str(f.current.as_deref().unwrap_or(""));
            }
            if !v.free_built.contains_key(&key) {
                let mut spec = v.spec.clone();
                // the halves something is laid on; the others keep the slot's materials
                let mut halves = 0u32;
                for f in &v.free {
                    // (an empty string or a file not found leaves the slot its own texture
                    // from the mesh, with its addressing: a roller blind's idle "next" band
                    // then stays out of sight in its transparent border instead of covering
                    // the display as an untextured white plane)
                    if let Some(Some(tex)) = f.current.as_ref().and_then(|n| f.pictures.get(n)) {
                        spec = spec.with_freetex(f.key, *tex, f.diffuse, f.halves);
                    }
                    halves |= f.halves;
                }
                if let (Some(m), Some(l)) = (mask, v.lights.as_mut()) {
                    let tex = if m == 0 {
                        None
                    } else {
                        l.composite(renderer, scene, m)
                    };
                    spec.set_lightmap(tex);
                    halves = u32::MAX;
                }
                let built = spec.build_halves(renderer, scene, v.base_tex, halves, |_, m| m);
                v.free_built.insert(key.clone(), built);
            }
            let built = &v.free_built[&key];
            if let Some(m) = built.base {
                v.base = m;
            }
            if let Some(m) = built.item {
                v.item = m;
            }
            for (slot, m) in v.more.iter_mut().zip(&built.more) {
                if let Some(m) = m {
                    *slot = *m;
                }
            }
            v.trim_free_textures(renderer, scene);
        }
        if let (Some(l), Some(mask)) = (&mut v.lights, mask) {
            // (with a free texture, the free texture's materials above carry the maps)
            if mask != l.current && v.free.is_empty() {
                l.current = mask;
                let pair = if let Some(p) = l.cache.get(&mask) {
                    *p
                } else {
                    // none on: no light map at all (the set's own materials have the last
                    // map, lit whatever its variable said)
                    let tex = if mask == 0 {
                        None
                    } else {
                        l.composite(renderer, scene, mask)
                    };
                    let mut spec = v.spec.clone();
                    spec.set_lightmap(tex);
                    let p = spec.build(renderer, scene, v.base_tex);
                    l.cache.insert(mask, p);
                    p
                };
                v.base = pair.0;
                v.item = pair.1;
            }
        }
        if let Some(inst) = render.instances.get(v.mesh) {
            let m = v.material(|n| vehicle.var(n));
            if omsi_cfg::flags::OMSI_DEBUG_VARIANTS.var().is_some_and(|f| {
                !f.is_empty() && v.var.to_ascii_lowercase().contains(&f.to_ascii_lowercase())
            }) {
                log::info!(
                    "variant mesh {} slot {} var {} = {:?}: material {m} (base {}, item {})",
                    v.mesh,
                    v.slot,
                    v.var,
                    vehicle.var(&v.var),
                    v.base,
                    v.item
                );
            }
            renderer.set_material(scene, *inst, v.slot, m);
        }
    }
}

/// A vehicle's `[interiorlight]`s (`variable range r g b x y z`) as lamps for this frame:
/// points of light at their place in the vehicle, as strong as their variable (0..1) times
/// `range` (1 for a saloon lamp, 0.4 for a door lamp, 2 for the LiAZ's saloon rows - a door
/// lamp 0.4 m across could not reach the step 2 m below it, so it is no distance), each
/// lighting only the meshes that list it in
/// their `[illumination_interior]` - OMSI's four per mesh, or as many as a model lists
/// (up to `omsi_render::MAX_LAMPS_PER_MESH`), as OMSI switches those lights on
/// for just that mesh. Every set of lamps some mesh names gets a run of slots of its own
/// (the LiAZ 5292 has 32 lamps; only the first eight were drawn, and its saloon stayed dark).
/// The seats' sets (`PassPos::illumination`, the lamps that light a person sitting there)
/// get theirs too: see [`VehicleRender::seat_lamps`].
pub(crate) fn sync_interior_lamps(
    renderer: &Renderer,
    scene: &mut Scene,
    ty: &omsi_sim::VehicleType,
    position: DVec3,
    rotation: Mat4,
    on: impl Fn(usize) -> bool,
    render: &VehicleRender,
) {
    let n = ty.model.interior_lights.len();
    if n == 0 || render.instances.is_empty() {
        return;
    }
    let blocks = render.interior_blocks.get_or_init(|| {
        let mut blocks: Vec<(u32, Vec<usize>)> = Vec::new();
        let mut sets: Vec<(usize, Vec<usize>)> = Vec::new();
        for (i, _) in render.instances.iter().enumerate() {
            let Some(vm) = ty.meshes.get(i) else { continue };
            let set = lamp_set(&ty.model.meshes[vm.def_index].illumination_interior, n);
            if !set.is_empty() {
                sets.push((i, set));
            }
        }
        let mut distinct: Vec<Vec<usize>> = Vec::new();
        for (_, set) in &sets {
            if !distinct.contains(set) {
                distinct.push(set.clone());
            }
        }
        if let Some(cabin) = crate::driver::cabin_of(&ty.def) {
            for seat in cabin.driver_positions.iter().chain(&cabin.pass_positions) {
                let set = lamp_set(&seat.illumination, n);
                if !set.is_empty() && !distinct.contains(&set) {
                    distinct.push(set);
                }
            }
        }
        let total: u32 = distinct.iter().map(|d| d.len() as u32).sum();
        if omsi_cfg::flags::OMSI_DEBUG_INTERIOR.is_set() {
            log::info!(
                "interior lamps of {}: {} lamps, {} instances, {} meshes lit by sets {:?}",
                ty.def.path.display(),
                n,
                render.instances.len(),
                sets.len(),
                distinct
            );
        }
        if total == 0 {
            return blocks;
        }
        let first = renderer.alloc_interior_lights(scene, total);
        render.interior_lamps.set(Some((first, total)));
        let mut at = first;
        for d in distinct {
            blocks.push((at, d.clone()));
            at += d.len() as u32;
        }
        for (i, set) in &sets {
            if let Some(b) = blocks.iter().find(|b| &b.1 == set) {
                renderer.set_interior_lamps(scene, render.instances[*i], b.0, set.len() as u32);
            }
        }
        blocks
    });
    for (first, set) in blocks {
        for (k, &li) in set.iter().enumerate() {
            let il = &ty.model.interior_lights[li];
            // on or off (`interior_lamp_on`)
            let on = on(li);
            let at = rotation.transform_vector3(glam::Vec3::from(il.pos));
            renderer.set_interior_light(
                scene,
                first + k as u32,
                omsi_render::PointLight {
                    position: position + at.as_dvec3(),
                    // OMSI's Direct3D light: a point light of the
                    // colour / 255, Range 100 m, attenuation 1 / (d² / range²) - full
                    // light at `range` metres, stronger closer in, a quarter at twice
                    radius: 100.0,
                    core: il.range.max(0.01),
                    color: [
                        il.color[0] / 255.0,
                        il.color[1] / 255.0,
                        il.color[2] / 255.0,
                    ],
                    intensity: if on { 1.0 } else { 0.0 },
                    ..Default::default()
                },
            );
        }
    }
}

/// The pending vehicle textures among `candidates` whose upload may wait: owned by this
/// vehicle's own materials alone, and sampled by no visible instance, overlay or PBR map.
/// Unknown usages (an instance or material that is not there) fail open: then none waits.
///
/// One pass over the scene's materials and instances for all of them: a pass for each
/// texture cost tens of microseconds on a full map (4.7k materials, 4.2k instances), every
/// frame, for every hidden display that keeps redrawing.
fn private_textures_that_can_wait(
    scene: &Scene,
    instances: &[usize],
    far: &[usize],
    own_materials: &[omsi_render::MaterialId],
    candidates: &[omsi_render::TextureId],
) -> Vec<omsi_render::TextureId> {
    const NONE: u32 = u32::MAX;
    let mut candidates = candidates.to_vec();
    candidates.sort_unstable();
    candidates.dedup();
    let Some(&top) = candidates.last() else {
        return Vec::new();
    };
    // each candidate's place by texture id; `wait[k]` until a use of it is found
    let mut slot = vec![NONE; top + 1];
    for (k, &t) in candidates.iter().enumerate() {
        slot[t] = k as u32;
    }
    let at = |t: Option<omsi_render::TextureId>| {
        t.and_then(|t| slot.get(t).copied())
            .filter(|&k| k != NONE)
            .map(|k| k as usize)
    };
    let mut wait = vec![true; candidates.len()];
    let mut owned = vec![false; candidates.len()];
    // the textures a visible instance samples may not wait (none may if one is unknown)
    let mark_visible = |i: usize, wait: &mut [bool], users: Option<&[bool]>| -> bool {
        let Some(inst) = scene.instances.get(i) else {
            return false;
        };
        if !inst.visible {
            return true;
        }
        for &m in &inst.materials {
            if users.is_some_and(|u| !u.get(m).copied().unwrap_or(true)) {
                continue;
            }
            let Some(mat) = scene.materials.get(m) else {
                return false;
            };
            for t in mat.textures() {
                if let Some(k) = at(t) {
                    wait[k] = false;
                }
            }
        }
        true
    };
    // the usual visible display needs only the vehicle's own instances
    for (&id, maps) in &scene.pbr_maps {
        for t in [Some(id), maps.normal, maps.orm] {
            if let Some(k) = at(t) {
                wait[k] = false;
            }
        }
    }
    for (id, _) in &scene.overlays {
        if let Some(k) = at(Some(*id)) {
            wait[k] = false;
        }
    }
    for &i in instances.iter().chain(far) {
        if !mark_visible(i, &mut wait, None) {
            return Vec::new();
        }
    }
    if !wait.contains(&true) {
        return Vec::new();
    }
    // Do not defer a texture that other vehicles or future material switches could
    // sample. Private ownership must be established, not assumed.
    let mut users = vec![false; scene.materials.len()];
    for (id, mat) in scene.materials.iter().enumerate() {
        for t in mat.textures() {
            if let Some(k) = at(t) {
                users[id] = true;
                if own_materials.contains(&id) {
                    owned[k] = true;
                } else {
                    wait[k] = false;
                }
            }
        }
    }
    for i in 0..scene.instances.len() {
        if !mark_visible(i, &mut wait, Some(&users)) {
            return Vec::new();
        }
    }
    (0..candidates.len())
        .filter(|&k| wait[k] && owned[k])
        .map(|k| candidates[k])
        .collect()
}

pub fn sync_vehicle_textures(
    renderer: &Renderer,
    scene: &mut Scene,
    vehicle: &mut omsi_sim::VehicleInstance,
    render: &VehicleRender,
    budget: &mut usize,
) {
    vehicle.update_html_textures();
    sync_interior_lamps(
        renderer,
        scene,
        &vehicle.ty,
        vehicle.position,
        vehicle.body_rotation(),
        |li| interior_lamp_on(&vehicle.ty, li, |n| vehicle.var(n)),
        render,
    );
    // Coupled vehicles may share a texture whose material is switched later in
    // this frame. Keep those uploads eager until all parts are synchronized.
    let defer_private = vehicle.trailers.is_empty() && !render.shared_script;
    let _ = vehicle.update_text_textures();
    let scripts_due = !render.displays_far && *budget > 0;
    let waiting = if defer_private {
        let text = vehicle
            .text_textures
            .iter()
            .zip(&render.text_textures)
            .filter(|(t, _)| t.pending.is_some())
            .filter_map(|(_, tex)| *tex);
        let script = vehicle
            .host
            .script_textures
            .iter()
            .zip(&render.script_textures)
            .filter(|(st, _)| scripts_due && st.has_pending_upload())
            .filter_map(|(_, tex)| *tex);
        let candidates: Vec<_> = text.chain(script).collect();
        private_textures_that_can_wait(
            scene,
            &render.instances,
            &render.far,
            &render.own_materials,
            &candidates,
        )
    } else {
        Vec::new()
    };
    let mut rebound = Vec::new();
    // A deferred image remains pending even if the string did not change again.
    for (i, text) in vehicle.text_textures.iter_mut().enumerate() {
        if text.pending.is_none() {
            continue;
        }
        let Some(Some(tex)) = render.text_textures.get(i) else {
            text.pending = None;
            continue;
        };
        if waiting.contains(tex) {
            continue;
        }
        if let Some(img) = text.pending.take() {
            let d = &text.def;
            let img = Image {
                width: d.width.max(1) as u32,
                height: d.height.max(1) as u32,
                rgba: img,
                has_alpha: true,
            };
            if renderer.update_texture_mips(scene, *tex, &img) {
                rebound.push(*tex);
            }
        }
    }
    for (i, st) in vehicle.host.script_textures.iter_mut().enumerate() {
        // (far away what the scripts redraw goes up every half second: `displays_far`)
        if !render.displays_far {
            if let Some(Some(tex)) = render.script_textures.get(i) {
                if *budget == 0
                    || !st.has_pending_upload()
                    || waiting.contains(tex)
                {
                    continue;
                }
                *budget = budget.saturating_sub(upload_script_texture(
                    renderer,
                    scene,
                    *tex,
                    st,
                    &mut rebound,
                ));
            }
        }
    }
    renderer.rebind_textures(scene, &rebound);
}

#[cfg(test)]
mod freetex_key_tests {
    use super::freetex_key_is;

    /// The key as `sync_materials` makes it.
    fn key(name: &str, mask: Option<u32>) -> String {
        match mask {
            Some(m) => format!("{}#{m}", name.to_ascii_lowercase()),
            None => name.to_ascii_lowercase(),
        }
    }

    #[test]
    fn matches_the_key_made_of_the_same_name() {
        for name in ["", "Anz_Linie.BMP", "x#0", "Ä_Ziel", "a/b\\c"] {
            for mask in [None, Some(0), Some(3), Some(10), Some(u32::MAX)] {
                assert!(
                    freetex_key_is(Some(&key(name, mask)), name, mask),
                    "{name:?} {mask:?}"
                );
            }
        }
    }

    #[test]
    fn differs_from_any_other_key() {
        let names = ["", "x", "X#0", "x#0", "xy", "y", "Ä", "ä"];
        let masks = [None, Some(0), Some(3), Some(30)];
        for a in names {
            for ma in masks {
                for b in names {
                    for mb in masks {
                        let same = key(a, ma) == key(b, mb);
                        assert_eq!(
                            freetex_key_is(Some(&key(a, ma)), b, mb),
                            same,
                            "{a:?} {ma:?} / {b:?} {mb:?}"
                        );
                    }
                }
            }
        }
        assert!(!freetex_key_is(None, "", None));
    }
}

#[cfg(test)]
mod freetex_path_tests {
    use super::*;

    #[test]
    fn vehicle_freetex_retries_paths_below_texture_component() {
        let root = std::env::temp_dir().join("openomsi-freetex-path-test");
        let vehicle_texture = root.join("Vehicles/TestBus/Texture");
        let wanted = vehicle_texture.join("mb_pmon/alerta_FalhaCambio.bmp");
        std::fs::create_dir_all(wanted.parent().unwrap()).unwrap();
        std::fs::write(&wanted, b"x").unwrap();
        let dirs = [vehicle_texture.as_path()];
        let found = find_vehicle_freetex(r"..\Texture\mb_pmon\alerta_FalhaCambio.bmp", &dirs);
        assert_eq!(found.as_deref(), Some(wanted.as_path()));
        let _ = std::fs::remove_dir_all(root);
    }
}

#[cfg(test)]
mod private_texture_tests {
    use super::private_textures_that_can_wait;
    use omsi_render::{AlphaMode, MaterialId, PbrMaps, Scene, TextureId};

    /// The rule one texture at a time, as it was first written: the reference.
    fn can_wait_alone(
        scene: &Scene,
        instances: &[usize],
        far: &[usize],
        own: &[MaterialId],
        tex: TextureId,
    ) -> bool {
        let uses_material = |&m: &usize| match scene.materials.get(m) {
            Some(mat) => mat.uses_texture(tex),
            None => true,
        };
        let uses = |i: usize| {
            let Some(inst) = scene.instances.get(i) else {
                return true;
            };
            inst.visible && inst.materials.iter().any(uses_material)
        };
        let used_by_pbr = scene
            .pbr_maps
            .iter()
            .any(|(&id, maps)| id == tex || maps.normal == Some(tex) || maps.orm == Some(tex));
        let overlay = scene.overlays.iter().any(|(id, _)| *id == tex);
        if instances.iter().copied().any(uses)
            || far.iter().copied().any(uses)
            || overlay
            || used_by_pbr
        {
            return false;
        }
        let mut owned = false;
        for (id, mat) in scene.materials.iter().enumerate() {
            if mat.uses_texture(tex) {
                if !own.contains(&id) {
                    return false;
                }
                owned = true;
            }
        }
        owned && !(0..scene.instances.len()).any(uses)
    }

    /// xorshift: the same scenes on every run
    struct Rng(u64);
    impl Rng {
        fn next(&mut self, n: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % n as u64) as usize
        }
        fn chance(&mut self, percent: usize) -> bool {
            self.next(100) < percent
        }
    }

    #[test]
    fn one_pass_matches_the_rule_for_each_texture() {
        let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
        descriptor.backends = wgpu::Backends::NOOP;
        descriptor.backend_options.noop = wgpu::NoopBackendOptions { enable: true };
        let instance = wgpu::Instance::new(descriptor);
        let r = pollster::block_on(omsi_render::Renderer::new_with(
            &instance,
            None,
            Some(wgpu::TextureFormat::Rgba8UnormSrgb),
            Default::default(),
        ))
        .expect("renderer on the no-op device");
        let pixel = omsi_texture::Image {
            width: 1,
            height: 1,
            rgba: vec![255; 4],
            has_alpha: false,
        };
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
        let (mut deferred, mut eager) = (0, 0);
        for round in 0..60 {
            let mut scene = r.new_scene();
            let textures: Vec<TextureId> =
                (0..10).map(|_| r.add_texture(&mut scene, &pixel, false)).collect();
            let mesh = r.add_mesh(
                &mut scene,
                &omsi_geometry::MeshData {
                    positions: vec![glam::Vec3::ZERO; 3],
                    normals: vec![glam::Vec3::Y; 3],
                    uvs: vec![glam::Vec2::ZERO; 3],
                    indices: vec![0, 1, 2],
                    ranges: vec![(0, 3, 0)],
                    one_sided: false,
                },
            );
            let pick = |rng: &mut Rng| textures[rng.next(textures.len())];
            let materials: Vec<MaterialId> = (0..14)
                .map(|_| {
                    let diffuse = rng.chance(80).then(|| pick(&mut rng));
                    let night = rng.chance(25).then(|| pick(&mut rng));
                    r.add_material_night(
                        &mut scene,
                        diffuse,
                        AlphaMode::Opaque,
                        [1.0; 4],
                        false,
                        None,
                        night,
                    )
                })
                .collect();
            let instances: Vec<usize> = (0..18)
                .map(|_| {
                    let mut mats = vec![materials[rng.next(materials.len())]];
                    if rng.chance(30) {
                        mats.push(materials[rng.next(materials.len())]);
                    }
                    // (now and then a material that is not there: everything fails open)
                    if round % 15 == 7 && rng.chance(10) {
                        mats.push(10_000);
                    }
                    let i = r.add_instance(
                        &mut scene,
                        mesh,
                        glam::DVec3::ZERO,
                        glam::Mat4::IDENTITY,
                        mats,
                    );
                    scene.instances[i].visible = rng.chance(40);
                    i
                })
                .collect();
            if rng.chance(30) {
                scene.pbr_maps.insert(
                    pick(&mut rng),
                    PbrMaps {
                        normal: rng.chance(50).then(|| pick(&mut rng)),
                        orm: None,
                        flags: [0.0; 4],
                    },
                );
            }
            if rng.chance(20) {
                scene.overlays.push((pick(&mut rng), [0.0; 4]));
            }
            let own: Vec<MaterialId> = materials.iter().copied().filter(|_| rng.chance(70)).collect();
            let mut here: Vec<usize> = instances.iter().copied().filter(|_| rng.chance(30)).collect();
            let far: Vec<usize> = instances.iter().copied().filter(|_| rng.chance(10)).collect();
            // (an instance that is not there: fails open too)
            if round % 20 == 11 {
                here.push(99_999);
            }
            let candidates: Vec<TextureId> = (0..6).map(|_| pick(&mut rng)).collect();
            let mut batch = private_textures_that_can_wait(&scene, &here, &far, &own, &candidates);
            batch.sort_unstable();
            let mut alone: Vec<TextureId> = candidates
                .iter()
                .copied()
                .filter(|&t| can_wait_alone(&scene, &here, &far, &own, t))
                .collect();
            alone.sort_unstable();
            alone.dedup();
            assert_eq!(batch, alone, "round {round}");
            deferred += alone.len();
            eager += candidates.len() - alone.len();
        }
        // (the scenes exercised both answers)
        assert!(deferred > 20 && eager > 20, "{deferred} deferred, {eager} eager");
    }
}
