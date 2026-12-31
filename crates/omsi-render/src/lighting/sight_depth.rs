//! The parts the shared prepass leaves out (`prepass_items`, #2059), drawn alone for the lamps'
//! sight tests: the body of a bus that lists its blinds first.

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

    /// None where the prepass's own depth has everything, or no glare is drawn over the picture.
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
        if !self.options.light_glow
            || f.projection.is_some()
            || self.tone.glare_sight.is_none()
            || !glare_shows(scene, &self.tone.enh_last, vp_mat, f.cam_rel)
        {
            return None;
        }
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
        encode_batches(&mut pass, scene, cut, |pipe| {
            &self.prepass_pipelines[pipe as usize]
        });
        drop(pass);
        self.targets.sight_depth = Some(view.clone());
        Some(view)
    }
}

/// Whether a lamp's glare may show in the picture, by the values of `glare_scale` and
/// `corona_vertex` in corona.wgsl.
fn glare_shows(scene: &Scene, e: &EnhancedUniform, vp_mat: Mat4, eye: Vec3) -> bool {
    if e.fog[0] * 400.0 + e.weather[2] * 0.7 >= 1.0 {
        return false;
    }
    // (a glare is drawn in front of everything: the far plane does not end it)
    let sides = Mat4::from_diagonal(glam::Vec4::new(1.0, 1.0, 0.0, 1.0)) * vp_mat;
    let count = scene.corona_sent.len().min(scene.corona_count as usize);
    scene.corona_sent[..count].iter().any(|c| {
        let flags = (c.extra[2] + 0.5) as u32;
        let brightness = c.color[3];
        if c.dir[3] < -1.5
            || c.extra[3] > 0.5
            || flags & VEHICLE_LAMP as u32 != 0
            || brightness.is_nan()
            || brightness <= 0.001
        {
            return false;
        }
        let at = Vec3::from(c.pos);
        let to_eye = eye - at;
        let dist = to_eye.length();
        let star = if flags & 8 != 0 { brightness } else { 1.0 };
        let sprite = (c.size * star).max(dist * 0.002) * 0.9;
        // (to the quad's corner, and the most it is moved towards the eye)
        let reach = sprite * GLARE_K * std::f32::consts::SQRT_2 + 0.75;
        (vp_mat * at.extend(1.0)).w > 0.0
            && sphere_in_view(&sides, at, reach)
            && !turned_away(c, to_eye / dist.max(0.001))
    })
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
