//! Persistent wetness on the player's glass, cleared by the animated blade's swept area.
//! A small mask uses the existing transmap binding: no extra draw or offscreen pass.

use glam::{Vec2, Vec3};
use omsi_geometry::MeshData;
use omsi_render::{MaterialId, Renderer, Scene, TextureId};
use omsi_sim::VehicleInstance;
#[cfg(test)]
use omsi_sim::vehicle::wiper_blades::{blade_ends, combined_blade_ends};
use omsi_weather::window_drops::{Canvas, Drops};
use rayon::prelude::*;

// (the shader reads the mask at this size: `WIPE_MASK_SIZE` in shader.wgsl)
const SIZE: usize = 128;
const WIPED_FILM: f32 = -0.04;
// Snow settles more slowly than rain wets: a heavy snowfall closes a pane in about half
// a minute, where a downpour soaks it in a few seconds.
const SNOW_SETTLING: f32 = 0.3;

// Eight codes below zero identify a short-lived residual film, without another texture.
fn encode_wetness(wet: f32) -> u8 {
    (wet * (247.0 / 2.0) + 8.0).round() as u8
}

/// Rewrite the mask's wetness channels and return the range of changed rows.
/// Depth channels stay untouched; unchanged rows need no GPU upload. Only the finite
/// `spans` (row, first, end) carry a wetness of their own; the gaps between them encode
/// the uniform wetness.
fn update_wetness_pixels(
    pixels: &mut [u8],
    spans: &[(u16, u16, u16)],
    wet: &[f32],
    unwiped: f32,
    local: &mut bool,
) -> Option<[u32; 4]> {
    *local = false;
    let uniform = (unwiped * 255.0).round() as u8;
    let uniform_alpha = encode_wetness(unwiped);
    let set = |px: &mut [u8], alpha: u8| {
        let changed = px[3] != alpha || px[2] != uniform;
        px[2] = uniform;
        px[3] = alpha;
        changed
    };
    let (mut first, mut last) = (SIZE, 0);
    let mut span_idx = 0usize;
    for y in 0..SIZE {
        let mut row = false;
        let mut x = 0usize;
        while span_idx < spans.len() && spans[span_idx].0 as usize == y {
            let (_, sx0, sx1) = spans[span_idx];
            span_idx += 1;
            let (sx0, sx1) = (sx0 as usize, sx1 as usize);
            for px in pixels[(y * SIZE + x) * 4..(y * SIZE + sx0) * 4].chunks_exact_mut(4) {
                row |= set(px, uniform_alpha);
            }
            let (a, b) = (y * SIZE + sx0, y * SIZE + sx1);
            for (w, px) in wet[a..b]
                .iter()
                .zip(pixels[a * 4..b * 4].chunks_exact_mut(4))
            {
                *local |= *w != unwiped;
                row |= set(px, encode_wetness(*w));
            }
            x = sx1;
        }
        for px in pixels[(y * SIZE + x) * 4..(y * SIZE + SIZE) * 4].chunks_exact_mut(4) {
            row |= set(px, uniform_alpha);
        }
        if row {
            first = first.min(y);
            last = y;
        }
    }
    (first < SIZE).then(|| [0, first as u32, SIZE as u32, (last + 1 - first) as u32])
}

fn advance_wetness(wet: f32, rate: f32, dt: f32) -> f32 {
    let ridge = (wet - 1.0).max(0.0);
    let mut base = wet.min(1.0);
    let mut remaining = dt;
    if base < 0.0 {
        let drying = -base / 0.08;
        if dt < drying {
            return base + dt * 0.08;
        }
        base = 0.0;
        remaining -= drying;
    }
    (base + rate * remaining).clamp(0.0, 1.0) + ridge
}

struct Blade {
    mesh: usize,
    ends: [Vec3; 2],
    previous: [Vec3; 2],
    current: [Vec3; 2],
}

struct Film {
    mesh: usize,
    slot: usize,
    material: MaterialId,
    snow_material: MaterialId,
    texture: TextureId,
    drops: Drops,
    drops_texture: TextureId,
    paint_phase: f32,
    paint_due: bool,
    painted: bool,
    pending: Option<std::sync::mpsc::Receiver<(Canvas, bool)>>,
    runoff_time: f32,
    points: Vec<Vec3>,
    /// Contiguous finite-point spans per row (`y, x0, x1`), built once from `points`
    /// (which never move): the advance and encode loops walk these instead of testing
    /// every cell's finiteness. Cells outside the spans are never read from `wet`.
    spans: Vec<(u16, u16, u16)>,
    /// Min/max pane depth over the finite points: lets `blade_reaches` dismiss a blade
    /// that passes nowhere near the pane in depth without scanning cells.
    depth_range: (f32, f32),
    // Negative is a recent wipe's residual film; 0..1 droplets; 1..2 the pushed ridge.
    wet: Vec<f32>,
    unwiped: f32,
    local: bool,
    /// A blade has swept this pane: the washer's water lands only on such a one (it wetted
    /// every window of the bus, #1884).
    swept: bool,
    image: omsi_texture::Image,
    /// The `(unwiped, encoded)` bytes the `image` currently holds for a uniform
    /// (not `local`) pane: while both are unchanged the encode loop and its upload
    /// are skipped, as they would rewrite the same bytes.
    enc_key: Option<(u8, u8)>,
    bounds: [f32; 4],
    /// Another film's glass lies over this one (`under_layers`): it shows no snow.
    under: bool,
}

/// A pane with a rain film and no wetness mask: its layer's material while it rains and the
/// snow variant it wears while it snows (`Renderer::add_window_snow_material`).
struct SnowPane {
    mesh: usize,
    slot: usize,
    rain: MaterialId,
    snow: MaterialId,
    /// Another film's glass lies over this one (`under_layers`): it shows no snow.
    under: bool,
}

/// A slot of the player's bus whose layer is a rain film its script's wetness drives
/// (`Rain_Window_*_Wetness`), not taken over by a material variant or a script texture.
fn rain_film_slot(
    vehicle: &VehicleInstance,
    render: &crate::VehicleRender,
    mesh: usize,
    slot: usize,
) -> bool {
    let vm = &vehicle.ty.meshes[mesh];
    // (a mesh only the traffic's copies draw, `[viewpoint]` 4: a far LOD of a door; its glass
    // would lie over the drawn one's in `under_layers`)
    let viewpoint = vehicle.ty.model.meshes[vm.def_index].viewpoint;
    if viewpoint != 0 && viewpoint & 3 == 0 {
        return false;
    }
    let controlled = vm.overrides.iter().any(|m| {
        omsi_sim::vehicle::override_slot(&vm.materials, m) == Some(slot)
            && m.alphascale.as_deref().is_some_and(|v| {
                matches!(
                    v.trim().to_ascii_lowercase().as_str(),
                    "rain_window_front_wetness"
                        | "rain_window_wiped_wetness"
                        | "rain_window_norm_wetness"
                )
            })
    });
    controlled
        && !render
            .variants
            .iter()
            .any(|v| v.mesh == mesh && v.slot == slot)
        && !vm.overrides.iter().any(|m| {
            omsi_sim::vehicle::override_slot(&vm.materials, m) == Some(slot)
                && (m.use_script_texture.is_some() || m.use_text_texture.is_some())
        })
}

impl SnowPane {
    fn material(&self, liquid: bool, cover: f32) -> MaterialId {
        if liquid || cover < 0.5 {
            self.rain
        } else {
            self.snow
        }
    }
}

pub struct WindowWipers {
    blades: Vec<Blade>,
    films: Vec<Film>,
    snow_panes: Vec<SnowPane>,
    time: f64,
    runoff: Vec<f32>,
    /// Cover on un-masked snow panes (0 = manually cleared .. 1 = snow-covered).
    snow_pane_cover: f32,
}

// (one choice for the material uploader and the wipers; a bus's texture rain drew rings, #5018)
pub(crate) fn procedural_wipers_enabled(rain_quality: u8, texture_rain: bool) -> bool {
    rain_quality > 0 && !texture_rain
}

impl WindowWipers {
    pub fn new(
        renderer: &Renderer,
        scene: &mut Scene,
        vehicle: &VehicleInstance,
        render: &crate::VehicleRender,
        rain_quality: u8,
    ) -> Self {
        // Only procedural liquid films are optional. Every eligible pane still
        // needs its snow material and manual snow clearing, even with texture rain.
        let procedural =
            procedural_wipers_enabled(rain_quality, omsi_cfg::flags::OMSI_TEXTURE_RAIN.is_set());
        let instances = &render.instances;
        // (the blades are found once per type: `omsi_sim::vehicle::wiper_blades`, which the
        // road dirt's wiper fields use too)
        // (found with texture rain too: the panes they sweep get no settled snow then)
        let mut blades: Vec<Blade> = omsi_sim::vehicle::wiper_blades::blades(&vehicle.ty)
            .iter()
            .map(|b| {
                let previous = b
                    .ends
                    .map(|p| vehicle.mesh_transforms[b.mesh].transform_point3(p));
                Blade {
                    mesh: b.mesh,
                    ends: b.ends,
                    previous,
                    current: previous,
                }
            })
            .collect();
        // Panes the blades sweep, without procedural films: snow on them could not be wiped.
        let mut swept: Vec<(usize, usize)> = Vec::new();
        let mut films = Vec::new();
        if !blades.is_empty() {
            for (mesh, vm) in vehicle.ty.meshes.iter().enumerate() {
                for slot in 0..vm.materials.len() {
                    if !rain_film_slot(vehicle, render, mesh, slot) {
                        continue;
                    }
                    let Some(data) = vehicle.ty.mesh_data(mesh) else {
                        continue;
                    };
                    let cab = blades
                        .iter()
                        .map(|b| (b.current[0] + b.current[1]) * 0.5)
                        .sum::<Vec3>()
                        / blades.len() as f32;
                    let cab = vehicle.mesh_transforms[mesh]
                        .inverse()
                        .transform_point3(cab);
                    let Some((points, bounds)) = film_points_in_cab(&data, slot, Some(cab)) else {
                        continue;
                    };
                    // Include the cab's side windows; distant passenger panes retain
                    // the procedural path and do not need individual drop simulations.
                    if !points.iter().filter(|p| p.is_finite()).any(|p| {
                        let p = vehicle.mesh_transforms[mesh].transform_point3(*p);
                        blades.iter().any(|b| {
                            let [a, c] = b.previous;
                            let t = ((p - a).dot(c - a) / a.distance_squared(c)).clamp(0.0, 1.0);
                            p.distance_squared(a.lerp(c, t)) < 1.8 * 1.8
                        })
                    }) {
                        continue;
                    }
                    if !procedural {
                        swept.push((mesh, slot));
                        continue;
                    }
                    // (a mesh left out by OMSI_HIDE_MESH / OMSI_ONLY_MESH keeps an empty
                    // placeholder instance: there is no material to put a film on)
                    let Some(base) = instances
                        .get(mesh)
                        .and_then(|&inst| scene.instances.get(inst))
                        .and_then(|inst| inst.materials.get(slot))
                        .copied()
                    else {
                        continue;
                    };
                    // Keep custom transmaps and material variants under their script's control.
                    if scene.materials[base].transmap.is_some() {
                        continue;
                    }
                    let wetness = vehicle
                        .var("Rain_Window_Norm_Wetness")
                        .map(|wet| (wet * 1.8).clamp(0.0, 1.0))
                        .unwrap_or(vehicle.mesh_props[mesh].slot_alpha[slot]);
                    let mut image = omsi_texture::Image {
                        width: SIZE as u32,
                        height: SIZE as u32,
                        rgba: vec![255; SIZE * SIZE * 4],
                        has_alpha: true,
                    };
                    for (pixel, point) in image.rgba.chunks_exact_mut(4).zip(&points) {
                        // Store depth to distinguish panes which overlap in X/Z (a
                        // wraparound windscreen's side must not inherit a front wipe).
                        let depth =
                            ((pane_depth(*point, bounds) + 32.0) / 64.0 * 65535.0).round() as u16;
                        pixel[0] = (depth >> 8) as u8;
                        pixel[1] = depth as u8;
                        pixel[2] = (wetness * 255.0).round() as u8;
                        pixel[3] = encode_wetness(wetness);
                    }
                    let texture = renderer.add_data_texture(scene, &image);
                    let drops = Drops::new(
                        Vec2::new(bounds[2].abs().recip(), bounds[3].recip()),
                        wetness,
                        (mesh * 7919 + slot * 104729 + 1) as u32,
                    );
                    let drops_texture = renderer.add_data_texture(scene, &drops.canvas.image);
                    let material = renderer
                        .add_window_wetness_material(
                            scene,
                            base,
                            texture,
                            drops_texture,
                            bounds,
                            false,
                        )
                        .unwrap();
                    // the same pane wearing the snow the mask holds while it snows
                    let snow_material = renderer
                        .add_window_wetness_material(
                            scene,
                            base,
                            texture,
                            drops_texture,
                            bounds,
                            true,
                        )
                        .unwrap();
                    // Finite row spans, depth range and any initial ridge, from the
                    // points (fixed for the film's life).
                    let mut spans = Vec::new();
                    let mut depth_lo = f32::INFINITY;
                    let mut depth_hi = f32::NEG_INFINITY;
                    for y in 0..SIZE {
                        let mut x = 0usize;
                        while x < SIZE {
                            if points[y * SIZE + x].is_finite() {
                                let x0 = x;
                                while x < SIZE && points[y * SIZE + x].is_finite() {
                                    let d = pane_depth(points[y * SIZE + x], bounds);
                                    depth_lo = depth_lo.min(d);
                                    depth_hi = depth_hi.max(d);
                                    x += 1;
                                }
                                spans.push((y as u16, x0 as u16, x as u16));
                            } else {
                                x += 1;
                            }
                        }
                    }
                    films.push(Film {
                        mesh,
                        slot,
                        material,
                        snow_material,
                        texture,
                        drops,
                        drops_texture,
                        paint_phase: 1.0,
                        paint_due: false,
                        painted: false,
                        pending: None,
                        runoff_time: 0.0,
                        points,
                        spans,
                        depth_range: (depth_lo, depth_hi),
                        wet: vec![wetness; SIZE * SIZE],
                        unwiped: wetness,
                        local: false,
                        swept: false,
                        image,
                        enc_key: Some(((wetness * 255.0).round() as u8, encode_wetness(wetness))),
                        bounds,
                        under: false,
                    });
                }
            }
        }
        // Every other pane with a rain film (the doors, the opening windows, the side windows
        // away from the wipers) has no mask: it shows the script's wetness as water drops, and
        // while it snows the same wetness as settled snow, as the masked panes do.
        let mut snow_panes = Vec::new();
        for (mesh, vm) in vehicle.ty.meshes.iter().enumerate() {
            for slot in 0..vm.materials.len() {
                if !rain_film_slot(vehicle, render, mesh, slot)
                    || films.iter().any(|f| f.mesh == mesh && f.slot == slot)
                    || swept.contains(&(mesh, slot))
                {
                    continue;
                }
                let Some(&inst) = instances.get(mesh) else {
                    continue;
                };
                let Some(&base) = scene.instances[inst].materials.get(slot) else {
                    continue;
                };
                // (a custom transmap stays under its script's control, as on the films)
                if scene.materials[base].transmap.is_some() {
                    continue;
                }
                if let Some(snow) = renderer.add_window_snow_material(scene, base) {
                    snow_panes.push(SnowPane {
                        mesh,
                        slot,
                        rain: base,
                        snow,
                        under: false,
                    });
                }
            }
        }
        // (the snow panes' glass on the same grid as the films', for `under_layers`)
        let pane_points: Vec<Option<(Vec<Vec3>, [f32; 4])>> = snow_panes
            .iter()
            .map(|p| {
                vehicle
                    .ty
                    .mesh_data(p.mesh)
                    .and_then(|data| film_points_in_cab(&data, p.slot, None))
            })
            .collect();
        let layers: Vec<(usize, &[Vec3], [f32; 4])> = films
            .iter()
            .map(|f| (f.mesh, f.points.as_slice(), f.bounds))
            .chain(
                snow_panes
                    .iter()
                    .zip(&pane_points)
                    .filter_map(|(p, pts)| pts.as_ref().map(|(v, b)| (p.mesh, v.as_slice(), *b))),
            )
            .collect();
        let mut under = under_layers(&layers, &vehicle.mesh_transforms).into_iter();
        for film in &mut films {
            film.under = under.next().unwrap_or(false);
        }
        for (pane, pts) in snow_panes.iter_mut().zip(&pane_points) {
            if pts.is_some() {
                pane.under = under.next().unwrap_or(false);
            }
        }
        let count = films.len();
        for (k, film) in films.iter_mut().enumerate() {
            film.paint_phase = first_paint_phase(k, count);
        }
        log::debug!(
            "window wipers: {} blades, {} wetness masks, {} panes without one, {} under another",
            blades.len(),
            films.len(),
            snow_panes.len(),
            films.iter().filter(|f| f.under).count()
                + snow_panes.iter().filter(|p| p.under).count()
        );
        if !procedural {
            blades.clear();
        }
        let runoff = if films.is_empty() {
            Vec::new()
        } else {
            vec![0.0; SIZE * SIZE]
        };
        Self {
            blades,
            films,
            snow_panes,
            time: vehicle.host.clock.run_time,
            runoff,
            snow_pane_cover: 1.0,
        }
    }

    /// Manually clear settled snow from all windows and side panes (#2283).
    pub fn clear_snow(&mut self) {
        self.snow_pane_cover = 0.0;
        for film in &mut self.films {
            film.unwiped = 0.0;
            film.wet.fill(0.0);
            film.drops.drops.clear();
            film.drops.canvas.reset();
            film.local = false;
            film.enc_key = None;
            // (due at once, paused or not: the cleared pane shows without waiting a repaint)
            film.paint_phase += 1.0; // (keeps the panes' turns: see `first_paint_phase`)
        }
    }

    pub fn textures(&self) -> impl Iterator<Item = TextureId> + '_ {
        self.films.iter().flat_map(|f| [f.texture, f.drops_texture])
    }

    pub fn materials(&self) -> impl Iterator<Item = MaterialId> + '_ {
        self.films
            .iter()
            .flat_map(|f| [f.material, f.snow_material])
            .chain(self.snow_panes.iter().map(|p| p.snow))
    }

    /// `rain_quality`: the rain's (see `rain::quality_of`): below high the films are drawn
    /// half as often.
    pub fn update(
        &mut self,
        renderer: &Renderer,
        scene: &mut Scene,
        vehicle: &VehicleInstance,
        instances: &[usize],
        rain_quality: u8,
    ) {
        let now = vehicle.host.clock.run_time;
        let dt = (now - self.time).max(0.0) as f32;
        self.time = now;
        let liquid = vehicle.host.precip_type != 2.0 || vehicle.host.temperature > 0.0;
        if liquid {
            self.snow_pane_cover = 1.0;
        } else if dt > 0.0 {
            let falling = vehicle.host.falling_precip();
            if falling > 0.0 {
                self.snow_pane_cover = (self.snow_pane_cover + falling * 0.04 * dt).clamp(0.0, 1.0);
            }
        }
        for pane in &self.snow_panes {
            let inst = instances[pane.mesh];
            let material = pane.material(liquid, self.snow_pane_cover);
            if scene.instances[inst].materials.get(pane.slot) != Some(&material) {
                renderer.set_material(scene, inst, pane.slot, material);
            }
            // (the snow lies once, on the outer layer: see `under_layers`)
            if !liquid && pane.under {
                let mut alpha = scene.instances[inst].slot_alpha.clone();
                if alpha.get(pane.slot).is_some_and(|a| *a != 0.0) {
                    alpha[pane.slot] = 0.0;
                    let visible = scene.instances[inst].visible;
                    renderer.set_params(
                        scene,
                        inst,
                        &alpha,
                        visible,
                        &vehicle.mesh_props[pane.mesh].slot_uv,
                    );
                }
            }
        }
        if self.films.is_empty() {
            return;
        }
        let washer = vehicle.var("wiper_wash").unwrap_or(0.0).clamp(0.0, 1.0);
        // Do not read Front/Wiped wetness: the script resets those for the whole pane.
        // Keep rainfall local and let a dry pane evaporate gradually after the shower.
        for blade in &mut self.blades {
            blade.current = blade
                .ends
                .map(|p| vehicle.mesh_transforms[blade.mesh].transform_point3(p));
        }
        // One mesh can carry several films (its inner and outer face): its inverse world
        // matrix, the relative airflow and gravity in its frame are the same for all of
        // them, so they are worked out once a frame per mesh, not once per film.
        let mut mesh_cache: Vec<Option<(glam::Mat4, Vec3, Vec3)>> =
            vec![None; vehicle.mesh_transforms.len()];
        for film in &mut self.films {
            let liquid = vehicle.host.precip_type != 2.0 || vehicle.host.temperature > 0.0;
            let previous_wetness = film.unwiped;
            let pane_washer = if film.swept { washer } else { 0.0 };
            // A pane whose mesh is not drawn now (a door-glass variant the script has
            // switched away, a face turned off) still gets its scalar wetness below, but
            // the per-pixel work — draining, drops, wiping, encoding, slot params — is
            // skipped until it is shown again; its state resumes where it left off.
            let film_visible = vehicle.mesh_props[film.mesh].visible
                && scene.instances[instances[film.mesh]].visible;
            if dt > 0.0 {
                let entry = mesh_cache[film.mesh].get_or_insert_with(|| {
                    let inverse_world = scene.instances[instances[film.mesh]].transform.inverse();
                    let air = inverse_world.transform_vector3(
                        vehicle.host.wind - crate::lights::vehicle_velocity(vehicle),
                    );
                    let gravity = inverse_world.transform_vector3(-Vec3::Z);
                    (vehicle.mesh_transforms[film.mesh].inverse(), air, gravity)
                });
                // Gravity follows the pane's actual inclination. Relative airflow can
                // carry mobile water sideways/upwards; small pinned beads stay put.
                let inverse = entry.0;
                let mut air = entry.1;
                let gravity = entry.2;
                let normal_air = pane_depth(air, film.bounds).abs();
                let falling = vehicle.host.falling_precip();
                let rain = falling * (1.0 + normal_air * 0.035).min(2.0);
                let rate = if !liquid && rain > 0.0 {
                    rain * (0.09 + falling * 0.10) * SNOW_SETTLING
                } else if rain > 0.0 || pane_washer > 0.0 {
                    rain * (0.09 + falling * 0.10) + pane_washer * 0.8
                } else if !liquid {
                    0.0 // settled snow neither runs off nor dries in the frost
                } else {
                    -0.025
                };
                film.unwiped = (film.unwiped + rate * dt).clamp(0.0, 1.0);
                // An untouched pane has uniform wetness. Once it is saturated,
                // only its moving drops need updates, not every mask pixel.
                if film.local {
                    // Only finite cells are ever read back (every reader guards on
                    // finiteness), so the rest of the grid keeps its stale values here:
                    // the uniform fill below rewrites them if the pane re-uniformizes.
                    for si in 0..film.spans.len() {
                        let (y, x0, x1) = film.spans[si];
                        let a = y as usize * SIZE + x0 as usize;
                        let b = y as usize * SIZE + x1 as usize;
                        for wet in &mut film.wet[a..b] {
                            *wet = advance_wetness(*wet, rate, dt);
                        }
                    }
                } else if previous_wetness != film.unwiped {
                    film.wet.fill(film.unwiped);
                }
                air.z += normal_air * 0.6;
                let tangent = pane_project(air, film.bounds[2] < 0.0);
                let air_force =
                    tangent.normalize_or_zero() * (tangent.length_squared() / 130.0).min(9.0);
                let force =
                    gravity + air.normalize_or_zero() * (air.length_squared() / 130.0).min(3.0);
                if liquid && film_visible {
                    if film.local {
                        drain_water(
                            &mut film.wet,
                            &film.points,
                            film.bounds,
                            force * 0.12,
                            dt,
                            &mut self.runoff,
                        );
                    }
                    let wet = &film.wet;
                    let points = &film.points;
                    let bounds = film.bounds;
                    film.drops.advance(
                        dt,
                        rain + pane_washer,
                        pane_project(gravity, bounds[2] < 0.0),
                        air_force,
                        if bounds[2] > 0.0 {
                            (normal_air * normal_air / 260.0).min(3.0)
                        } else {
                            0.0
                        },
                        |p| {
                            let i = drop_pixel(p, bounds);
                            if points[i].is_finite() {
                                wet[i]
                            } else {
                                f32::NAN
                            }
                        },
                    );
                }
                // (a dry pane with no drop on it has nothing to wipe: a blade sweeping it in
                // the sun cost a quarter of a millisecond a frame)
                let dry = !film.local && film.unwiped <= 0.004;
                let drops = liquid && !film.drops.drops.is_empty();
                for blade in &self.blades {
                    let current = blade.current.map(|p| inverse.transform_point3(p));
                    // (a dry pane is not wiped, so whether the blade reaches it at all is
                    // looked at here, while the washer runs)
                    if !film.swept
                        && washer > 0.0
                        && vehicle.mesh_props[blade.mesh].visible
                        && blade_reaches(&film.points, film.bounds, film.depth_range, current)
                    {
                        film.swept = true;
                    }
                    if !vehicle.mesh_props[blade.mesh].visible || !film_visible || (dry && !drops) {
                        continue;
                    }
                    let previous = blade.previous.map(|p| inverse.transform_point3(p));
                    // A blade that moved far since the last update (a hitch, or a render that
                    // runs only now and then) is swept in short steps: one long step pushed
                    // its whole load to where the blade happened to stand and left a bank of
                    // snow there in the middle of the sweep.
                    let travel = previous[0]
                        .distance(current[0])
                        .max(previous[1].distance(current[1]));
                    // (steps narrower than the blade, so the water it pushes up at its ends
                    // stays one ridge and does not settle as a comb of separate blobs; but
                    // no narrower than a cell of this pane's grid — a finer step cannot be
                    // told apart in the mask, yet the washer's fast blade used to pay up to
                    // 96 of them per pane per frame)
                    let cell = (1.0 / (SIZE as f32 * film.bounds[2].abs()))
                        .hypot(1.0 / (SIZE as f32 * film.bounds[3].abs()))
                        .max(0.015);
                    let steps = (travel / cell).ceil().clamp(1.0, 96.0) as usize;
                    let at = |k: usize| {
                        let t = k as f32 / steps as f32;
                        [
                            previous[0].lerp(current[0], t),
                            previous[1].lerp(current[1], t),
                        ]
                    };
                    if steps <= 4 {
                        // One full-frame sweep quad instead of `steps` substeps: the quad is
                        // the union of the substep wedges, so the same trajectory is covered
                        // and the collected water is pushed to the final leading edge in a
                        // single `push_water`. A short step's intermediate ridges would be
                        // re-wiped by the next substep anyway; only the long travel below
                        // needs them along the path (the bank-of-snow hitch above).
                        if !dry {
                            let wiped =
                                wipe(&mut film.wet, &film.points, film.bounds, previous, current);
                            film.local |= wiped;
                            film.swept |= wiped;
                        }
                        if drops {
                            wipe_drops(film, previous, current);
                        }
                    } else if !sweep_misses(previous, current, film.bounds) {
                        // Every substep lies inside the frame's sweep, so a miss for the
                        // whole frame is a miss for each substep: test once here instead
                        // of paying the projection test per substep on a hitch.
                        for k in 0..steps {
                            let (from, to) = (at(k), at(k + 1));
                            if !dry {
                                let wiped =
                                    wipe(&mut film.wet, &film.points, film.bounds, from, to);
                                film.local |= wiped;
                                film.swept |= wiped;
                            }
                            if drops {
                                wipe_drops(film, from, to);
                            }
                        }
                    }
                }
                // The ridge lets a runner go now and then, at uneven times: at a fixed
                // interval a moving blade left its runners' trails evenly spaced, a fence.
                film.runoff_time -= dt;
                if liquid && film_visible && film.local && film.runoff_time <= 0.0 {
                    film.runoff_time = 0.08 + film.drops.random() * 0.3;
                    release_runoff(
                        &mut film.wet,
                        &film.points,
                        film.bounds,
                        &mut film.drops,
                        pane_project(force * 0.12, film.bounds[2] < 0.0),
                    );
                }
            }
            // (painted and uploaded 30 times a second; 15 at a lower rain quality)
            let every = if rain_quality >= 2 {
                1.0 / 30.0
            } else {
                1.0 / 15.0
            };
            let repaint = repaint_due(&mut film.paint_phase, dt, every);
            if repaint {
                if liquid {
                    // Also discard initial seeds which landed outside the mesh's slot.
                    film.drop_strays();
                } else {
                    film.drops.drops.clear();
                }
                film.paint_due = true;
            }
            let mut rect = None;
            // A uniform pane encodes to the same byte everywhere, so while its
            // `(unwiped, encoded)` key is unchanged the image already holds it:
            // neither the 16384-pixel loop nor the upload runs. The key mismatch is
            // part of the trigger, not just of the skip below: a pane hidden while
            // its wetness advanced has a stale key on re-show, and may then sit at a
            // constant wetness for the rest of the drive — `previous_wetness` alone
            // would never re-encode it.
            // The mask is encoded and uploaded with the drops, not every frame: at 230 fps
            // the 16384-pixel encode of each wiped pane was most of what the wipers cost.
            // Skipped frames lose nothing: `local` stays set and a stale key stays
            // different, so the next due frame writes all that changed since.
            let uniform_key = (!film.local).then_some((
                (film.unwiped * 255.0).round() as u8,
                encode_wetness(film.unwiped),
            ));
            if film_visible
                && repaint
                && (film.local || previous_wetness != film.unwiped || film.enc_key != uniform_key)
            {
                let key = if film.local { None } else { uniform_key };
                if !(key.is_some() && film.enc_key == key) {
                    let was_local = film.local;
                    rect = update_wetness_pixels(
                        &mut film.image.rgba,
                        &film.spans,
                        &film.wet,
                        film.unwiped,
                        &mut film.local,
                    );
                    film.enc_key = if was_local { None } else { key };
                }
            }
            // (only the rows that changed go up)
            if let Some(rect) = rect {
                if rect[3] == SIZE as u32 {
                    renderer.update_texture(scene, film.texture, &film.image);
                } else {
                    renderer.update_texture_rect(scene, film.texture, &film.image, rect);
                }
            }
            if !film_visible {
                // The encode above was skipped: drop the key so the re-show trigger
                // (the `enc_key` mismatch) re-encodes the advanced uniform wetness
                // even if it has stopped changing by then.
                if previous_wetness != film.unwiped {
                    film.enc_key = None;
                }
                continue;
            }
            let inst = instances[film.mesh];
            let wanted_material = if liquid {
                film.material
            } else {
                film.snow_material
            };
            if scene.instances[inst].materials.get(film.slot) != Some(&wanted_material) {
                renderer.set_material(scene, inst, film.slot, wanted_material);
            }
            // the mask owns wetness; scripts still own visibility. A pane that shows nothing
            // (dry, no drop on it, nothing wiped) keeps its alpha at 0, as its script had it on
            // a dry day: the frame leaves such a layer out (`passes/batch.rs`), drawn it ran
            // the rain shader over the whole windscreen for nothing.
            let shows = (film.local || film.unwiped > 0.0 || !film.drops.drops.is_empty())
                && (liquid || !film.under);
            // (a slot the drawn mesh has no triangles of has no alpha of its own: the
            // instance's list ends at the last slot it draws, while the film's slot comes from
            // the model's materials - indexing past it ended the game on Android)
            // Skip the call when the slot already carries the alpha this film would set (after
            // `set_params`' own clamping for the slot's material): the call would only re-clamp
            // the same values into place, at a clone of the whole alpha list per film per frame.
            let visible = scene.instances[inst].visible;
            let slot_uv = &vehicle.mesh_props[film.mesh].slot_uv;
            let unchanged = {
                let i = &scene.instances[inst];
                // Verify every slot, not just this film's: `set_params` re-clamps all
                // of them, and after a material swap another slot's clamped alpha may
                // no longer match its stored one — the unconditional call used to
                // repair that as a side effect this skip must not lose.
                let clamped = |k: usize, a: f32| {
                    i.materials
                        .get(k)
                        .and_then(|id| scene.materials.get(*id))
                        .map_or(a, |m| {
                            Renderer::clamp_slot_alpha(a, m.alpha, m.transmap_declared())
                        })
                };
                i.slot_alpha.iter().enumerate().all(|(k, &a)| {
                    let requested = if k == film.slot {
                        if shows { 1.0 } else { 0.0 }
                    } else {
                        a
                    };
                    a == clamped(k, requested)
                }) && i
                    .slot_uv
                    .iter()
                    .enumerate()
                    .all(|(k, &u)| u == slot_uv.get(k).copied().unwrap_or([0.0; 2]))
            };
            if !unchanged {
                let mut alpha = scene.instances[inst].slot_alpha.clone();
                if let Some(a) = alpha.get_mut(film.slot) {
                    *a = if shows { 1.0 } else { 0.0 };
                }
                renderer.set_params(scene, inst, &alpha, visible, slot_uv);
            }
        }
        let pool = drops_pool();
        for film in &mut self.films {
            film.take_back(renderer, scene, false);
        }
        let first = |film: &Film| film.paint_due && (!film.painted || pool.is_none());
        if self.films.iter().any(first) {
            let paint = |films: &mut Vec<Film>| -> Vec<bool> {
                films
                    .par_iter_mut()
                    .map(|film| first(film) && film.drops.paint())
                    .collect()
            };
            let painted = match pool {
                Some(pool) => pool.install(|| paint(&mut self.films)),
                None => paint(&mut self.films),
            };
            for (film, painted) in self.films.iter_mut().zip(painted) {
                if first(film) {
                    film.paint_due = false;
                    film.painted = true;
                    if painted {
                        renderer.update_texture(
                            scene,
                            film.drops_texture,
                            &film.drops.canvas.image,
                        );
                    }
                }
            }
        }
        if let Some(pool) = pool {
            for film in &mut self.films {
                if !film.paint_due || film.pending.is_some() {
                    continue;
                }
                film.paint_due = false;
                film.drop_strays();
                let mut canvas = film.drops.canvas.take();
                let drops = film.drops.drops.clone();
                let (done, receiver) = std::sync::mpsc::channel();
                film.pending = Some(receiver);
                pool.spawn(move || {
                    let changed = canvas.paint(&drops);
                    let _ = done.send((canvas, changed));
                });
            }
        }
        for blade in &mut self.blades {
            blade.previous = blade.current;
        }
    }

    pub fn finish_paints(&mut self, renderer: &Renderer, scene: &mut Scene) {
        for film in &mut self.films {
            film.take_back(renderer, scene, true);
        }
    }
}

impl Film {
    fn drop_strays(&mut self) {
        let (bounds, points) = (self.bounds, &self.points);
        self.drops.drops.retain(|d| {
            d.pos.cmpge(Vec2::ZERO).all()
                && (d.pos * Vec2::new(bounds[2].abs(), bounds[3]))
                    .cmplt(Vec2::ONE)
                    .all()
                && points[drop_pixel(d.pos, bounds)].is_finite()
        });
    }

    fn take_back(&mut self, renderer: &Renderer, scene: &mut Scene, wait: bool) {
        let Some(pending) = &self.pending else { return };
        let got = if wait {
            pending
                .recv()
                .map_err(|_| std::sync::mpsc::TryRecvError::Disconnected)
        } else {
            pending.try_recv()
        };
        match got {
            Ok((canvas, changed)) => {
                self.drops.canvas = canvas;
                self.pending = None;
                if changed {
                    for rect in self.drops.canvas.changed() {
                        renderer.update_texture_rect(
                            scene,
                            self.drops_texture,
                            &self.drops.canvas.image,
                            rect,
                        );
                    }
                }
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.pending = None;
                self.drops.canvas.reset();
                self.painted = false;
                self.paint_due = true;
            }
        }
    }
}

fn drops_pool() -> Option<&'static rayon::ThreadPool> {
    static POOL: std::sync::OnceLock<Option<rayon::ThreadPool>> = std::sync::OnceLock::new();
    POOL.get_or_init(|| {
        rayon::ThreadPoolBuilder::new()
            .num_threads(2)
            .thread_name(|_| "window drops".into())
            .build()
            .ok()
    })
    .as_ref()
}

fn first_paint_phase(k: usize, count: usize) -> f32 {
    1.0 + k as f32 / count.max(1) as f32
}

fn repaint_due(phase: &mut f32, dt: f32, every: f32) -> bool {
    *phase += dt / every;
    let due = *phase >= 1.0;
    if due {
        *phase %= 1.0;
    }
    due
}

// A signed inverse width selects X/Z for the front or Y/Z for a side pane.
// The same convention is used by the vertex shader and the two texture maps.
fn pane_project(p: Vec3, side: bool) -> Vec2 {
    Vec2::new(if side { p.y } else { p.x }, p.z)
}

fn pane_depth(p: Vec3, bounds: [f32; 4]) -> f32 {
    if bounds[2] < 0.0 { p.x } else { p.y }
}

fn pane_pixel(p: Vec3, bounds: [f32; 4]) -> Vec2 {
    (pane_project(p, bounds[2] < 0.0) - Vec2::new(bounds[0], bounds[1]))
        * Vec2::new(bounds[2].abs(), bounds[3])
        * SIZE as f32
}

fn drop_pixel(p: Vec2, bounds: [f32; 4]) -> usize {
    let uv = (p * Vec2::new(bounds[2].abs(), bounds[3]) * SIZE as f32)
        .clamp(Vec2::ZERO, Vec2::splat((SIZE - 1) as f32));
    uv.y as usize * SIZE + uv.x as usize
}

fn wipe_drops(film: &mut Film, previous: [Vec3; 2], current: [Vec3; 2]) {
    let triangles = [
        SweepTriangle::new(previous[0], previous[1], current[1], film.bounds[2] < 0.0),
        SweepTriangle::new(previous[0], current[1], current[0], film.bounds[2] < 0.0),
    ];
    let edge = current[1] - current[0];
    let length2 = edge.length_squared();
    if length2 < 1e-8 {
        return;
    }
    // Most drops are nowhere near this blade's sweep. `crosses` works in barycentric
    // coordinates of the depth-projected segment against the projected triangles, so
    // a drop whose pane-plane segment lies wholly outside the sweep quad's pane-plane
    // box cannot cross either triangle and is skipped before any 3D work. (Guarded by
    // the projection being non-degenerate: where a triangle is nearly edge-on to the
    // pane the projected area collapses and the box test is not trusted.)
    let side = film.bounds[2] < 0.0;
    let quad = [previous[0], previous[1], current[1], current[0]].map(|p| pane_project(p, side));
    let projected_ok = |a: Vec3, b: Vec3, c: Vec3| {
        let (pa, pb, pc) = (
            pane_project(a, side),
            pane_project(b, side),
            pane_project(c, side),
        );
        let area2 = (pb - pa).x * (pc - pa).y - (pb - pa).y * (pc - pa).x;
        let area3 = (b - a).cross(c - a).length();
        area3 <= 1e-12 || area2.abs() >= 0.25 * area3
    };
    let use_box = projected_ok(previous[0], previous[1], current[1])
        && projected_ok(previous[0], current[1], current[0]);
    let (q_lo, q_hi) = (
        quad.iter().fold(Vec2::splat(f32::MAX), |m, p| m.min(*p)),
        quad.iter().fold(Vec2::splat(f32::MIN), |m, p| m.max(*p)),
    );
    for drop in &mut film.drops.drops {
        if use_box {
            // Drop endpoints in the same pane-plane metres (`pos`/`previous` are
            // relative to the pane origin, the quad is absolute: shift by it).
            let origin = Vec2::new(film.bounds[0], film.bounds[1]);
            let seg_lo = drop.pos.min(drop.previous) + origin;
            let seg_hi = drop.pos.max(drop.previous) + origin;
            if seg_hi.x < q_lo.x || seg_lo.x > q_hi.x || seg_hi.y < q_lo.y || seg_lo.y > q_hi.y {
                continue;
            }
        }
        let mut p = film.points[drop_pixel(drop.pos, film.bounds)];
        if film.bounds[2] < 0.0 {
            p.y = drop.pos.x + film.bounds[0];
        } else {
            p.x = drop.pos.x + film.bounds[0];
        }
        p.z = drop.pos.y + film.bounds[1];
        let old = drop.previous + Vec2::new(film.bounds[0], film.bounds[1]);
        let mut before = p;
        if film.bounds[2] < 0.0 {
            before.y = old.x;
        } else {
            before.x = old.x;
        }
        before.z = old.y;
        if !triangles.iter().flatten().any(|t| t.crosses(before, p)) {
            continue;
        }
        let t = ((p - current[0]).dot(edge) / length2).clamp(0.0, 1.0);
        let motion = current[0].lerp(current[1], t) - previous[0].lerp(previous[1], t);
        let across = (motion - edge * (motion.dot(edge) / length2)).normalize_or_zero();
        let pushed = current[0] + edge * t + across * 0.008;
        drop.displace(
            pane_project(pushed, film.bounds[2] < 0.0) - Vec2::new(film.bounds[0], film.bounds[1]),
            pane_project(across * 0.15, film.bounds[2] < 0.0),
        );
    }
}

/// Rasterise only the precipitation slot, once. Mesh coordinates rather than texture UV keep
/// the mask unique when rain textures repeat or several windows share a texture atlas.
#[cfg(test)]
fn film_points(data: &MeshData, slot: usize) -> Option<(Vec<Vec3>, [f32; 4])> {
    film_points_in_cab(data, slot, None)
}

/// Which of the rain films' layers lie under another one. A bus's glass is often two meshes,
/// its outer face and its inner one, each with its films, and the two split the glass into
/// their slots each their own way (the EN92's windscreen: the wipers' fields on the outer
/// one, a band across on the inner). The rain drawn on both hardly showed it; the snow, a
/// layer of its own cover on each, was twice as thick where the two overlapped and showed
/// every edge where they split the glass differently - straight seams over the windscreen.
/// The snow lies once, on the outer face. A layer is under when most of its glass has
/// another layer's within five centimetres in front of it (further from the vehicle's
/// middle along the pane's depth), or at the same depth on a layer listed before it.
/// `layers`: each one's mesh, its points on the pane's grid and their bounds
/// (`film_points_in_cab`).
fn under_layers(layers: &[(usize, &[Vec3], [f32; 4])], transforms: &[glam::Mat4]) -> Vec<bool> {
    let world = |mesh: usize| {
        transforms
            .get(mesh)
            .copied()
            .unwrap_or(glam::Mat4::IDENTITY)
    };
    layers
        .iter()
        .enumerate()
        .map(|(i, &(mi, pi, bi))| {
            let to_vehicle = world(mi);
            let others: Vec<(usize, glam::Mat4, glam::Mat4, &[Vec3], [f32; 4])> = layers
                .iter()
                .enumerate()
                .filter(|&(j, &(_, _, bj))| j != i && (bj[2] < 0.0) == (bi[2] < 0.0))
                .map(|(j, &(mj, pj, bj))| (j, world(mj).inverse() * to_vehicle, world(mj), pj, bj))
                .collect();
            if others.is_empty() {
                return false;
            }
            let (mut glass, mut covered) = (0usize, 0usize);
            // (every other point of the grid each way: a quarter of them tell it)
            for y in (0..SIZE).step_by(2) {
                for x in (0..SIZE).step_by(2) {
                    let p = pi[y * SIZE + x];
                    if !p.is_finite() {
                        continue;
                    }
                    glass += 1;
                    let depth = pane_depth(to_vehicle.transform_point3(p), bi).abs();
                    let over = others.iter().any(|&(j, to_j, from_j, pj, bj)| {
                        let q = to_j.transform_point3(p);
                        let px = pane_pixel(q, bj).floor();
                        if px.x < 0.0 || px.y < 0.0 || px.x >= SIZE as f32 || px.y >= SIZE as f32 {
                            return false;
                        }
                        let o = pj[px.y as usize * SIZE + px.x as usize];
                        if !o.is_finite() || (pane_depth(o, bj) - pane_depth(q, bj)).abs() > 0.05 {
                            return false;
                        }
                        let other = pane_depth(from_j.transform_point3(o), bi).abs();
                        other > depth + 0.003 || (other >= depth - 0.003 && j < i)
                    });
                    covered += usize::from(over);
                }
            }
            glass > 0 && covered * 2 > glass
        })
        .collect()
}

fn film_points_in_cab(
    data: &MeshData,
    slot: usize,
    cab: Option<Vec3>,
) -> Option<(Vec<Vec3>, [f32; 4])> {
    let triangles: Vec<[Vec3; 3]> = data
        .ranges
        .iter()
        .filter(|r| r.2 as usize == slot)
        .flat_map(|&(start, count, _)| {
            data.indices[start as usize..(start + count) as usize].chunks_exact(3)
        })
        .map(|i| {
            [
                data.positions[i[0] as usize],
                data.positions[i[1] as usize],
                data.positions[i[2] as usize],
            ]
        })
        .collect();
    let (mut lo3, mut hi3) = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
    for &p in triangles.iter().flatten() {
        lo3 = lo3.min(p);
        hi3 = hi3.max(p);
    }
    let side = hi3.y - lo3.y > (hi3.x - lo3.x) * 1.5;
    let (mut lo, mut hi) = (Vec2::splat(f32::INFINITY), Vec2::splat(f32::NEG_INFINITY));
    for p in triangles.iter().flatten() {
        let p = pane_project(*p, side);
        lo = lo.min(p);
        hi = hi.max(p);
    }
    if side {
        if let Some(cab) = cab {
            lo.x = lo.x.max(cab.y - 1.8);
            hi.x = hi.x.min(cab.y + 1.8);
        }
    }
    let size = hi - lo;
    if !size.is_finite() || size.min_element() < 0.05 {
        return None;
    }
    let mut points = vec![Vec3::NAN; SIZE * SIZE];
    for y in 0..SIZE {
        for x in 0..SIZE {
            let p = lo
                + size
                    * Vec2::new(
                        (x as f32 + 0.5) / SIZE as f32,
                        (y as f32 + 0.5) / SIZE as f32,
                    );
            for &[a, b, c] in &triangles {
                let (a2, b2, c2) = (
                    pane_project(a, side),
                    pane_project(b, side),
                    pane_project(c, side),
                );
                let det = (b2 - a2).perp_dot(c2 - a2);
                if det.abs() < 1e-8 {
                    continue;
                }
                let u = (p - a2).perp_dot(c2 - a2) / det;
                let v = (b2 - a2).perp_dot(p - a2) / det;
                if u >= -0.001 && v >= -0.001 && u + v <= 1.001 {
                    points[y * SIZE + x] = a + (b - a) * u + (c - a) * v;
                    break;
                }
            }
        }
    }
    Some((
        points,
        [
            lo.x,
            lo.y,
            if side { -1.0 / size.x } else { 1.0 / size.x },
            1.0 / size.y,
        ],
    ))
}

/// Whether a blade standing at `blade` (its two ends, in the pane's frame) lies on the pane:
/// some point of the pane within ten centimetres of it. Only the cells inside the blade's
/// bounding box (grown by those ten centimetres, plus a cell) are looked at: a point closer
/// than that to the blade lies inside that box, so the answer is the one a scan of the whole
/// grid gives — but a blade nowhere near this pane (most blades of most films) costs a cell
/// or two instead of the grid's 16384 points, which the washer paid tens of times a frame.
fn blade_reaches(
    points: &[Vec3],
    bounds: [f32; 4],
    depth_range: (f32, f32),
    blade: [Vec3; 2],
) -> bool {
    let [a, b] = blade;
    // O(1) dismissal before any cell scan: a pane point is at least as far from the
    // blade segment as its pane-plane or depth coordinate gaps, so a blade whose
    // plane box (expanded by the 0.1 m reach) misses the pane rectangle, or whose
    // depth interval misses the pane's depth range by the same, reaches nothing.
    // (`depth_range` is empty — lo > hi — for a pane with no finite point.)
    {
        let side = bounds[2] < 0.0;
        let (pa, pb) = (pane_project(a, side), pane_project(b, side));
        let rect_lo = Vec2::new(bounds[0], bounds[1] + (1.0 / bounds[3]).min(0.0));
        let rect_hi = Vec2::new(
            bounds[0] + 1.0 / bounds[2].abs(),
            bounds[1] + (1.0 / bounds[3]).max(0.0),
        );
        if pa.x.max(pb.x) < rect_lo.x - 0.1
            || pa.x.min(pb.x) > rect_hi.x + 0.1
            || pa.y.max(pb.y) < rect_lo.y - 0.1
            || pa.y.min(pb.y) > rect_hi.y + 0.1
        {
            return false;
        }
        let (da, db) = (pane_depth(a, bounds), pane_depth(b, bounds));
        if da.max(db) < depth_range.0 - 0.1 || da.min(db) > depth_range.1 + 0.1 {
            return false;
        }
    }
    let len2 = a.distance_squared(b).max(1e-6);
    let pixel = |p: Vec3| pane_pixel(p, bounds);
    let lo = pixel(a.min(b) - Vec3::splat(0.1)).floor() - 1.0;
    let hi = pixel(a.max(b) + Vec3::splat(0.1)).ceil() + 1.0;
    let lo = lo.clamp(Vec2::ZERO, Vec2::splat((SIZE - 1) as f32));
    let hi = hi.clamp(Vec2::ZERO, Vec2::splat((SIZE - 1) as f32));
    for y in lo.y as usize..=hi.y as usize {
        for x in lo.x as usize..=hi.x as usize {
            let p = points[y * SIZE + x];
            if !p.is_finite() {
                continue;
            }
            let t = ((p - a).dot(b - a) / len2).clamp(0.0, 1.0);
            if p.distance_squared(a.lerp(b, t)) < 0.1 * 0.1 {
                return true;
            }
        }
    }
    false
}

/// Whether the sweep quad (expanded by the same 0.1 m the scan box uses) lies wholly
/// outside the pane's grid: every substep's quad is inside it, so this also dismisses
/// all of them at once. (Coverage itself reaches only ~half a cell past the quad, far
/// inside the 0.1 m expansion, so a miss here is a miss for every cell.)
fn sweep_misses(previous: [Vec3; 2], current: [Vec3; 2], bounds: [f32; 4]) -> bool {
    let lo = previous[0].min(previous[1]).min(current[0]).min(current[1]) - Vec3::splat(0.1);
    let hi = previous[0].max(previous[1]).max(current[0]).max(current[1]) + Vec3::splat(0.1);
    let (lo_px, hi_px) = (pane_pixel(lo, bounds), pane_pixel(hi, bounds));
    hi_px.x < 0.0 || hi_px.y < 0.0 || lo_px.x > (SIZE - 1) as f32 || lo_px.y > (SIZE - 1) as f32
}

/// Only visit the small rectangle crossed this frame; stationary blades cost no scan.
fn wipe(
    wet: &mut [f32],
    points: &[Vec3],
    bounds: [f32; 4],
    previous: [Vec3; 2],
    current: [Vec3; 2],
) -> bool {
    if previous[0]
        .distance_squared(current[0])
        .max(previous[1].distance_squared(current[1]))
        < 1e-8
    {
        return false; // a parked blade must not continually erase fresh rain
    }
    let lo = previous[0].min(previous[1]).min(current[0]).min(current[1]) - Vec3::splat(0.1);
    let hi = previous[0].max(previous[1]).max(current[0]).max(current[1]) + Vec3::splat(0.1);
    let pixel = |p: Vec3| pane_pixel(p, bounds);
    // (a sweep that misses the pane altogether wipes nothing there: the clamped box below
    // would still visit the edge cell at every substep)
    if sweep_misses(previous, current, bounds) {
        return false;
    }
    let lo = pixel(lo)
        .floor()
        .clamp(Vec2::ZERO, Vec2::splat((SIZE - 1) as f32));
    let hi = pixel(hi)
        .ceil()
        .clamp(Vec2::ZERO, Vec2::splat((SIZE - 1) as f32));
    let triangles = [
        SweepTriangle::new(previous[0], previous[1], current[1], bounds[2] < 0.0),
        SweepTriangle::new(previous[0], current[1], current[0], bounds[2] < 0.0),
    ];
    let cell = if bounds[2] < 0.0 { Vec3::Y } else { Vec3::X } / (SIZE as f32 * bounds[2].abs())
        + Vec3::Z / (SIZE as f32 * bounds[3]);
    let filters = triangles
        .each_ref()
        .map(|t| t.as_ref().map(|t| t.edge_filter(cell)));
    let mut water = 0.0;
    // The scan box above is the quad's axis-aligned box (±0.1 m), which for a diagonal
    // blade is mostly corners the sweep never reaches: in rain those cells all pass the
    // wet test below and pay a full coverage computation for a zero. Instead the cells
    // visited are clipped per row to where coverage can be non-zero at all. Coverage
    // is positive only where every barycentric coordinate exceeds `-0.5 / filter`
    // (its `+ 0.5` before the clamp), and those coordinates are affine in the pane
    // plane — hence in pixel coordinates too, with gradients from the pixel-space
    // corners — so each triangle gives three half-planes whose intersection with the
    // row is an exact x-interval (padded by one cell for the strictness of the edge).
    // The row is evaluated at `y + 0.5`: film points are cell centres
    // (`film_points_in_cab` samples at `(index + 0.5) / SIZE`), so `pane_pixel` of a
    // point in row `y` has pixel-y `y + 0.5` — evaluating at `y` instead would shift
    // the interval along shallow edges by half a row's slope and lose the fringe
    // cells there. A triangle degenerate in pixel space (a sliver far thinner than
    // a cell) falls back to the box scan.
    let corners = [previous[0], previous[1], current[1], current[0]].map(|p| pixel(p));
    struct TriClip {
        grad: [Vec2; 3],
        rhs: [f32; 3],
    }
    let mut clips: [Option<TriClip>; 2] = [None, None];
    let mut clip_fallback = false;
    for (slot, &(ia, ib, ic)) in [(0usize, 1usize, 2usize), (0, 2, 3)].iter().enumerate() {
        let (Some(_), Some(filter)) = (triangles[slot].as_ref(), filters[slot]) else {
            continue;
        };
        let (q0, q1, q2) = (corners[ia], corners[ib], corners[ic]);
        let d = (q1.y - q2.y) * (q0.x - q2.x) + (q2.x - q1.x) * (q0.y - q2.y);
        if d.abs() < 0.01 {
            clip_fallback = true;
            break;
        }
        let ga = Vec2::new((q1.y - q2.y) / d, (q2.x - q1.x) / d);
        let gb = Vec2::new((q2.y - q0.y) / d, (q0.x - q2.x) / d);
        let gc = -ga - gb;
        let grad = [ga, gb, gc];
        // Filter components order is (weight of b, weight of c, weight of a).
        let margins = [0.5 / filter.z, 0.5 / filter.x, 0.5 / filter.y];
        let mut rhs = [0.0f32; 3];
        for i in 0..3 {
            let b = -grad[i].dot(q2) + if i == 2 { 1.0 } else { 0.0 };
            rhs[i] = -margins[i] - b;
        }
        clips[slot] = Some(TriClip { grad, rhs });
    }
    {
        let mut wipe_cell = |i: usize| {
            // A cell at or below the wiped threshold contributes no water and is not
            // changed whatever its coverage, so its coverage is not computed: on a
            // multi-substep sweep most of the box is already-wiped cells like this.
            if points[i].is_finite() && wet[i] > 0.004 {
                // Sum the two disjoint triangles so their shared diagonal leaves no seam.
                // Coverage is never negative, so once the sum reaches 1 the second
                // triangle cannot change the clamped result and is not evaluated: most
                // cells in the box are fully inside the sweep after the first triangle.
                let mut coverage = 0.0;
                for (t, f) in triangles.iter().zip(&filters) {
                    if let (Some(t), Some(f)) = (t, f) {
                        coverage += t.coverage(points[i], *f);
                        if coverage >= 1.0 {
                            break;
                        }
                    }
                }
                let coverage = coverage.min(1.0);
                water += (wet[i] - 0.004) * coverage;
                wet[i] = if coverage >= 1.0 {
                    WIPED_FILM
                } else {
                    wet[i] + (WIPED_FILM - wet[i]) * coverage
                };
            }
        };
        if clip_fallback {
            for y in lo.y as usize..=hi.y as usize {
                for x in lo.x as usize..=hi.x as usize {
                    wipe_cell(y * SIZE + x);
                }
            }
        } else {
            let (x_bound_lo, x_bound_hi) = (lo.x as i32, hi.x as i32);
            for y in lo.y as usize..=hi.y as usize {
                let yf = y as f32 + 0.5;
                let mut intervals = [(0.0f32, 0.0f32); 2];
                let mut n = 0usize;
                for clip in clips.iter().flatten() {
                    let (mut lo_x, mut hi_x) = (f32::NEG_INFINITY, f32::INFINITY);
                    let mut ok = true;
                    for (grad, rhs) in clip.grad.iter().zip(&clip.rhs) {
                        let rem = rhs - grad.y * yf;
                        if grad.x > 1e-12 {
                            lo_x = lo_x.max(rem / grad.x);
                        } else if grad.x < -1e-12 {
                            hi_x = hi_x.min(rem / grad.x);
                        } else if rem > 0.0 {
                            ok = false;
                            break;
                        }
                    }
                    if ok && lo_x <= hi_x {
                        intervals[n] = (lo_x, hi_x);
                        n += 1;
                    }
                }
                if n == 2 && intervals[1].0 < intervals[0].0 {
                    intervals.swap(0, 1);
                }
                // Merge with the one-cell padding about to be applied included, or
                // cells between two near-touching intervals would be wiped twice.
                if n == 2 && intervals[1].0 <= intervals[0].1 + 2.0 {
                    intervals[0].1 = intervals[0].1.max(intervals[1].1);
                    n = 1;
                }
                for &(ix0, ix1) in &intervals[..n] {
                    let xs = ((ix0 - 1.0).ceil() as i32).max(x_bound_lo);
                    let xe = ((ix1 + 1.0).floor() as i32).min(x_bound_hi);
                    for x in xs..=xe {
                        wipe_cell(y * SIZE + x as usize);
                    }
                }
            }
        }
    }
    if water > 0.0 {
        if let Some(plane) = triangles.iter().flatten().next() {
            push_water(wet, points, bounds, previous, current, plane.normal, water);
        }
    }
    water > 0.0
}

/// Move collected water to the leading side of the blade. The bounded ridge holds
/// a little water; excess runs off, rather than growing an opaque wall indefinitely.
fn push_water(
    wet: &mut [f32],
    points: &[Vec3],
    bounds: [f32; 4],
    previous: [Vec3; 2],
    current: [Vec3; 2],
    normal: Vec3,
    water: f32,
) {
    const WIDTH: f32 = 0.018;
    let edge = current[1] - current[0];
    let length2 = edge.length_squared();
    if length2 < 1e-8 {
        return;
    }
    let pixels = length2.sqrt() * WIDTH * (SIZE * SIZE) as f32 * bounds[2].abs() * bounds[3] * 0.5;
    let amount = water / pixels.max(1.0);
    // The ridge starts a cell's half diagonal ahead of the blade: a cell the blade has only
    // partly wiped must not be filled again, or the next sweep takes only the rest of it
    // and leaves a stripe on the glass at every place the blade stood at a frame's end.
    let clear = (0.5f32 / (SIZE as f32 * bounds[2].abs()))
        .hypot(0.5 / (SIZE as f32 * bounds[3].abs()))
        .min(WIDTH * 0.5);
    let pixel = |p: Vec3| pane_pixel(p, bounds);
    let lo = pixel(current[0].min(current[1]) - Vec3::splat(WIDTH))
        .floor()
        .clamp(Vec2::ZERO, Vec2::splat((SIZE - 1) as f32));
    let hi = pixel(current[0].max(current[1]) + Vec3::splat(WIDTH))
        .ceil()
        .clamp(Vec2::ZERO, Vec2::splat((SIZE - 1) as f32));
    // The blade ends' own motion: the per-cell motion below is its lerp by the cell's
    // position along the blade, so the end differences are worked out once, not per cell.
    let motion0 = current[0] - previous[0];
    let motion1 = current[1] - previous[1];
    for y in lo.y as usize..=hi.y as usize {
        for x in lo.x as usize..=hi.x as usize {
            let i = y * SIZE + x;
            let p = points[i];
            if !p.is_finite() {
                continue;
            }
            let t = (p - current[0]).dot(edge) / length2;
            if !(0.0..=1.0).contains(&t) {
                continue;
            }
            let d = p - current[0] - edge * t;
            // The cheap plane test first: most cells in the box lie off the sweep plane,
            // and only cells on it can be in the ridge band at all.
            if d.dot(normal).abs() > 0.1 {
                continue;
            }
            let motion = motion0.lerp(motion1, t);
            let across = motion - edge * (motion.dot(edge) / length2);
            // The ridge is ahead of the blade: the signed distance to it must be
            // positive (`clear` is never negative), which the un-normalized direction
            // already decides — cells behind the blade need no normalization at all.
            if d.dot(across) <= 0.0 {
                continue;
            }
            let distance = d.dot(across.normalize_or_zero());
            if distance > clear && distance < WIDTH {
                // Values above one mark mobile water, even when the wiped
                // pane carried only a few newly landed drops.
                wet[i] = (wet[i].max(1.0) + amount * (1.0 - (distance - clear) / (WIDTH - clear)))
                    .min(2.0);
            }
        }
    }
}

/// Conservative forward transport of mobile water. The grid stores pinned beads
/// below one; only the surplus moves. Water falling off the pane leaves the system.
fn drain_water(
    wet: &mut [f32],
    points: &[Vec3],
    bounds: [f32; 4],
    velocity: Vec3,
    dt: f32,
    scratch: &mut [f32],
) {
    let step = (pane_project(velocity, bounds[2] < 0.0)
        * Vec2::new(bounds[2].abs(), bounds[3])
        * (SIZE as f32 * dt))
        .clamp(Vec2::splat(-0.95), Vec2::splat(0.95));
    if step.length_squared() < 1e-8 {
        return;
    }
    for (dst, &src) in scratch.iter_mut().zip(wet.iter()) {
        *dst = src.min(1.0);
    }
    for y in 0..SIZE {
        for x in 0..SIZE {
            let i = y * SIZE + x;
            let water = (wet[i] - 1.0).max(0.0);
            if water == 0.0 || !points[i].is_finite() {
                continue;
            }
            let destination = Vec2::new(x as f32, y as f32) + step;
            let cell = destination.floor();
            let fraction = destination - cell;
            for dy in 0..2 {
                for dx in 0..2 {
                    let (nx, ny) = (cell.x as i32 + dx, cell.y as i32 + dy);
                    if nx < 0 || ny < 0 || nx >= SIZE as i32 || ny >= SIZE as i32 {
                        continue;
                    }
                    let j = ny as usize * SIZE + nx as usize;
                    if !points[j].is_finite()
                        || (pane_depth(points[j], bounds) - pane_depth(points[i], bounds)).abs()
                            > 0.1
                    {
                        continue;
                    }
                    let wx = if dx == 0 {
                        1.0 - fraction.x
                    } else {
                        fraction.x
                    };
                    let wy = if dy == 0 {
                        1.0 - fraction.y
                    } else {
                        fraction.y
                    };
                    scratch[j] += water * wx * wy;
                }
            }
        }
    }
    for (dst, &src) in wet.iter_mut().zip(scratch.iter()) {
        *dst = src.min(2.0);
    }
}

/// A bank drains as distinct runners instead of remaining only a ridge in the mask.
/// Its excess is transferred, not duplicated; keep the same pane depth and drop limit.
fn release_runoff(
    wet: &mut [f32],
    points: &[Vec3],
    bounds: [f32; 4],
    drops: &mut Drops,
    velocity: Vec2,
) {
    let side = bounds[2] < 0.0;
    let down = velocity.normalize_or_zero();
    let score = |i: usize| wet[i] + pane_project(points[i], side).dot(down) * 0.1;
    let Some(i) = (0..wet.len())
        .filter(|&i| wet[i] > 1.15 && points[i].is_finite())
        .max_by(|&a, &b| score(a).total_cmp(&score(b)))
    else {
        return;
    };
    // Gather a small pool so it can overcome adhesion instead of emitting pinned specks.
    let (x, y) = (i % SIZE, i / SIZE);
    let mut pool = Vec::with_capacity(9);
    let mut water = 0.0;
    for y in y.saturating_sub(1)..=(y + 1).min(SIZE - 1) {
        for x in x.saturating_sub(1)..=(x + 1).min(SIZE - 1) {
            let j = y * SIZE + x;
            if wet[j] > 1.0
                && points[j].is_finite()
                && (pane_depth(points[j], bounds) - pane_depth(points[i], bounds)).abs() < 0.1
            {
                pool.push(j);
                water += wet[j] - 1.0;
            }
        }
    }
    // Calibrate mobile excess as a thin film (~20 micrometres), not total pane wetness.
    let volume = water * 20000.0 / (SIZE * SIZE) as f32 / (bounds[2].abs() * bounds[3]);
    let pos = pane_project(points[i], side) - Vec2::new(bounds[0], bounds[1]);
    if drops.feed(pos, volume, velocity) {
        for j in pool {
            // The runner takes the collected water with it; only a thin film remains.
            wet[j] = WIPED_FILM;
        }
    }
}

struct SweepTriangle {
    origin: Vec3,
    normal: Vec3,
    u: Vec3,
    v: Vec3,
    depth: Vec3,
}

impl SweepTriangle {
    fn new(a: Vec3, b: Vec3, c: Vec3, side: bool) -> Option<Self> {
        let (ab, ac) = (b - a, c - a);
        let n = ab.cross(ac);
        let det = n.length_squared();
        if det < 1e-12 {
            return None;
        }
        let axis = if side { Vec3::X } else { Vec3::Y };
        let facing = axis.dot(n);
        if facing.abs() < 1e-8 {
            return None;
        }
        let depth = n / facing;
        let u = ac.cross(n) / det;
        let v = n.cross(ab) / det;
        Some(Self {
            origin: a,
            normal: n.normalize(),
            u: u - depth * u.dot(axis),
            v: v - depth * v.dot(axis),
            depth,
        })
    }

    fn coordinates(&self, p: Vec3) -> Option<Vec2> {
        let d = p - self.origin;
        let offset = d.dot(self.depth);
        if !offset.is_finite() || offset.abs() > 0.12 {
            return None;
        }
        // Project along the pane depth, not the slanted sweep's normal: an
        // offset rain mesh must keep the same blade endpoints in the glass plane.
        Some(Vec2::new(d.dot(self.u), d.dot(self.v)))
    }

    #[cfg(test)]
    fn contains(&self, p: Vec3) -> bool {
        self.coordinates(p)
            .is_some_and(|uv| uv.min_element() >= -1e-5 && uv.element_sum() <= 1.00001)
    }

    // Barycentric edge widths are constant over a sweep: calculate them once,
    // then filter partial mask cells without increasing the mask or its uploads.
    fn edge_filter(&self, cell: Vec3) -> Vec3 {
        Vec3::new(
            (self.u * cell).abs().element_sum(),
            (self.v * cell).abs().element_sum(),
            ((self.u + self.v) * cell).abs().element_sum(),
        )
        .max(Vec3::splat(1e-6))
        .recip()
    }

    fn coverage(&self, p: Vec3, filter: Vec3) -> f32 {
        let Some(uv) = self.coordinates(p) else {
            return 0.0;
        };
        ((Vec3::new(uv.x, uv.y, 1.0 - uv.element_sum()) * filter + Vec3::splat(0.5)).min_element())
            .clamp(0.0, 1.0)
    }

    fn crosses(&self, a: Vec3, b: Vec3) -> bool {
        let (Some(a), Some(b)) = (self.coordinates(a), self.coordinates(b)) else {
            return false;
        };
        let mut enter: f32 = 0.0;
        let mut leave: f32 = 1.0;
        for (start, end) in [
            (a.x, b.x),
            (a.y, b.y),
            (1.0 - a.element_sum(), 1.0 - b.element_sum()),
        ] {
            if start < 0.0 && end < 0.0 {
                return false;
            }
            if start < 0.0 {
                enter = enter.max(start / (start - end));
            }
            if end < 0.0 {
                leave = leave.min(start / (start - end));
            }
        }
        enter <= leave
    }
}

#[cfg(test)]
#[path = "window_wipers_tests.rs"]
mod tests;
