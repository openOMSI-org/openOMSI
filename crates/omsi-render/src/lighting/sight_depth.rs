//! The parts the shared prepass leaves out (`prepass_items`, #2059), drawn alone for the lamps'
//! sight tests: the body of a bus that lists its blinds first.

use crate::passes::{DrawPlan, FrameCtx, PassTimers};
use crate::pipelines::common::*;
use crate::*;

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
            || !glare_ahead(scene, vp_mat)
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

/// Whether a lamp that is lit stands before the eye (glare_sight.wgsl tests no other).
fn glare_ahead(scene: &Scene, vp_mat: Mat4) -> bool {
    let coronas = &scene.corona_sent[..scene.corona_sent.len().min(scene.corona_count as usize)];
    coronas.iter().any(|c| {
        let lamp = c.dir[3] >= -1.5 && c.extra[3] <= 0.5 && c.color[3] > 0.0;
        lamp && (vp_mat * Vec3::from(c.pos).extend(1.0)).w > 0.0
    })
}
