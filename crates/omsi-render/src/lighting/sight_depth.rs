//! The parts the shared prepass leaves out (`prepass_items`, #2059), drawn alone for the lamps'
//! sight tests: the body of a bus that lists its blinds first. Only those that may stand
//! between the eye and a lamp whose glare shows are drawn.

use crate::passes::{DrawPlan, FrameCtx, PassTimers};
use crate::*;

/// How many times its sprite a lamp's glare quad is drawn (`GLARE_K` in corona.wgsl).
const GLARE_K: f32 = 8.0;

impl Renderer {
    pub(crate) fn encode_lamp_sights(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        scene: &Scene,
        f: &FrameCtx,
        plan: &DrawPlan,
        vp_mat: Mat4,
        timers: &mut PassTimers,
    ) {
        let cut = self.encode_sight_depth(encoder, scene, f, plan, vp_mat, timers);
        let cut = cut.as_ref();
        self.encode_glare_sight(encoder, scene, f, cut, vp_mat, timers);
        if !f.enhanced || !f.lead_view || !f.prepass_on || self.device_lost().is_some() {
            return;
        }
        if let (Some(s), Some(ao)) = (self.tone.lamp_sight.as_mut(), self.targets.ao.as_ref()) {
            s.encode(
                &self.device,
                &self.queue,
                encoder,
                [&ao.depth_view, cut.unwrap_or(&ao.depth_view)],
                vp_mat,
                f.ro,
                f.cam_rel,
            );
        }
    }

    /// None where the prepass's own depth has all that may hide a glare drawn over the picture.
    fn encode_sight_depth(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        scene: &Scene,
        f: &FrameCtx,
        plan: &DrawPlan,
        vp_mat: Mat4,
        timers: &mut PassTimers,
    ) -> Option<wgpu::TextureView> {
        let (_, cut) = plan.masked.as_ref()?;
        if cut.is_empty() || !f.enhanced || !f.lead_view || !self.shares_prepass_depth(f, plan) {
            return None;
        }
        let rt = self.rt.as_ref().filter(|_| f.rt_frame);
        if let Some(whole) = rt.and_then(|rt| rt.whole_depth()) {
            return Some(whole.clone());
        }
        if !self.options.light_glow || f.projection.is_some() || self.tone.glare_sight.is_none() {
            return None;
        }
        let picture = glam::Vec2::new(f.width as f32, f.height as f32);
        let glares = GlareTiles::new(scene, &self.tone.enh_last, vp_mat, f.cam_rel, picture)?;
        let in_the_way = |b: &Batch| {
            let mesh = &scene.meshes[b.mesh as usize];
            let entries = &plan.list[b.instances.start as usize..b.instances.end as usize];
            entries.iter().any(|&e| {
                let model = scene.cpu_models.get(e as usize);
                model.is_none_or(|m| glares.behind(vp_mat, m, mesh.bounds_center, mesh.bounds_half))
            })
        };
        let cut = &cut[cut.iter().position(in_the_way)?..];
        let size = wgpu::Extent3d {
            width: f.width.div_ceil(2),
            height: f.height.div_ceil(2),
            depth_or_array_layers: 1,
        };
        let old = self.targets.sight_depth.take();
        let view = old.filter(|v| v.texture().size() == size);
        let view = view.unwrap_or_else(|| {
            self.device
                .tracked_texture(&wgpu::TextureDescriptor {
                    label: Some("lamp sight depth"),
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: DEPTH_FORMAT,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("lamp sight depth"),
            color_attachments: &[],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(0.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: pass_timer(
                timers.set.as_ref(),
                &mut timers.timed,
                "lamp sight depth",
            ),
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_bind_group(0, scene.camera_bind_group.as_ref()?, &[]);
        encode_batches_filtered(&mut pass, scene, cut, in_the_way, |pipe| {
            &self.prepass_pipelines[pipe as usize]
        });
        drop(pass);
        self.targets.sight_depth = Some(view.clone());
        Some(view)
    }
}

const TILES: usize = 64;

/// The farthest lamp (m) whose glare may show in each tile of the picture, 0 where none does.
struct GlareTiles([[f32; TILES]; TILES]);

impl GlareTiles {
    /// By the values of `glare_scale` and `corona_vertex` in corona.wgsl, and as far round a
    /// lamp as glare_sight.wgsl samples. None without any glare.
    fn new(
        scene: &Scene,
        e: &EnhancedUniform,
        vp_mat: Mat4,
        eye: Vec3,
        picture: glam::Vec2,
    ) -> Option<GlareTiles> {
        if e.fog[0] * 400.0 + e.weather[2] * 0.7 >= 1.0 {
            return None;
        }
        // (a glare is drawn in front of everything: the far plane does not end it)
        let sides = Mat4::from_diagonal(glam::Vec4::new(1.0, 1.0, 0.0, 1.0)) * vp_mat;
        // (the shader's samples, and the pixels lost in rounding and in the depth's half size)
        let around = ((picture.x / 400.0).max(2.0) + 3.0) * 2.0 / picture;
        let mut tiles = GlareTiles([[0.0; TILES]; TILES]);
        let mut any = false;
        let count = scene.corona_sent.len().min(scene.corona_count as usize);
        for c in &scene.corona_sent[..count] {
            let flags = (c.extra[2] + 0.5) as u32;
            let brightness = c.color[3];
            if c.dir[3] < -1.5
                || c.extra[3] > 0.5
                || flags & VEHICLE_LAMP as u32 != 0
                || brightness.is_nan()
                || brightness <= 0.001
            {
                continue;
            }
            let at = Vec3::from(c.pos);
            let clip = vp_mat * at.extend(1.0);
            if clip.w <= 0.0 {
                continue;
            }
            let to_eye = eye - at;
            let dist = to_eye.length();
            let star = if flags & 8 != 0 { brightness } else { 1.0 };
            let sprite = (c.size * star).max(dist * 0.002) * 0.9;
            // (to the quad's corner, and the most it is moved towards the eye)
            let reach = sprite * GLARE_K * std::f32::consts::SQRT_2 + 0.75;
            let on_screen = clip.x.abs() <= clip.w && clip.y.abs() <= clip.w;
            if !(on_screen || sphere_in_view(&sides, at, reach))
                || turned_away(c, to_eye / dist.max(0.001))
            {
                continue;
            }
            // (off the screen: tested at the picture's edge)
            let ndc =
                (clip.truncate().truncate() / clip.w).clamp(-glam::Vec2::ONE, glam::Vec2::ONE);
            let [columns, rows] = tiles_of(ndc - around, ndc + around);
            for row in &mut tiles.0[rows] {
                for far in &mut row[columns.clone()] {
                    *far = far.max(dist);
                }
            }
            any = true;
        }
        any.then_some(tiles)
    }

    /// Whether a lamp may be behind the box of a mesh drawn with `model`.
    fn behind(&self, vp_mat: Mat4, model: &[[f32; 4]; 4], centre: Vec3, half: Vec3) -> bool {
        // (the fourth values of the axes are the shaders' own)
        let [x, y, z, t] = model.map(|c| Vec3::new(c[0], c[1], c[2]));
        let centre = vp_mat * (x * centre.x + y * centre.y + z * centre.z + t).extend(1.0);
        let [x, y, z] = [x * half.x, y * half.y, z * half.z].map(|axis| vp_mat * axis.extend(0.0));
        let nearest = centre.w - x.w.abs() - y.w.abs() - z.w.abs();
        // (round the eye, it may be anywhere in the picture)
        if nearest.is_nan() || nearest <= 0.01 {
            return true;
        }
        let (mut lo, mut hi) = (glam::Vec2::INFINITY, glam::Vec2::NEG_INFINITY);
        for corner in [x + y + z, x + y - z, x - y + z, x - y - z] {
            for p in [centre + corner, centre - corner] {
                let ndc = p.truncate().truncate() / p.w;
                (lo, hi) = (lo.min(ndc), hi.max(ndc));
            }
        }
        let [columns, rows] = tiles_of(lo, hi);
        self.0[rows]
            .iter()
            .any(|row| row[columns.clone()].iter().any(|&far| far > nearest))
    }
}

/// The columns and rows of the tiles between two places of the picture (-1 to 1 each way).
fn tiles_of(lo: glam::Vec2, hi: glam::Vec2) -> [std::ops::RangeInclusive<usize>; 2] {
    let tile = |v: f32| (((v * 0.5 + 0.5) * TILES as f32) as usize).min(TILES - 1);
    [tile(lo.x)..=tile(hi.x), tile(lo.y)..=tile(hi.y)]
}

/// Whether the eye is outside a directional lamp's cone, and outside the trace of light round it.
fn turned_away(c: &GpuCorona, to_eye: Vec3) -> bool {
    let axis = Vec3::new(c.dir[0], c.dir[1], c.dir[2]);
    if axis.length() <= 0.5 {
        return false;
    }
    let acos = |v: f32| v.clamp(-1.0, 1.0).acos();
    let angle = acos(axis.normalize().dot(to_eye));
    let outer = acos(c.dir[3]);
    let inner = if c.extra[0] >= -1.0 {
        acos(c.extra[0])
    } else {
        0.0
    };
    outer - inner >= 0.0001 && angle >= outer && (angle >= outer + 0.6 || angle >= 1.65)
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_glares_size_is_the_shaders() {
        let scale = format!("const GLARE_K: f32 = {:?};", super::GLARE_K);
        assert!(include_str!("../corona.wgsl").contains(&scale));
    }
}
