//! The depth the rays start from when the main pass keeps the prepass's depth.
//!
//! Without multisampling (always so with DLSS, FSR 3 and MetalFX) the main pass tests against
//! the prepass's own depth, so a model drawn in its own order leaves its opaque parts after its
//! first pane that writes depth out of it (`prepass_items`, #2059): most of a bus's inside. The
//! traced sun, occlusion and global illumination then had nothing for the floor and the seats,
//! and the coarse far shadow map stood in for as long as such a pane was in view (#3809). The
//! rays take a copy of the depth with those parts in it; the main pass keeps its own.

use super::*;
use crate::passes::{DrawPlan, FrameCtx};

impl RayTracer {
    /// The depth of everything opaque that is seen, for the passes before the main pass.
    pub(super) fn depth_view<'a>(&'a self, ao: &'a AoTargets) -> &'a wgpu::TextureView {
        self.whole_depth().unwrap_or(&ao.depth_view)
    }

    /// The copy, in a frame whose shared prepass left parts out.
    pub(crate) fn whole_depth(&self) -> Option<&wgpu::TextureView> {
        let whole = self.targets.as_ref()?.whole_depth.as_ref()?;
        self.whole_depth_on.then_some(&whole.1)
    }

    #[cfg(test)]
    pub(crate) fn lighting_texture(&self) -> Option<&wgpu::Texture> {
        self.targets.as_ref().map(|t| &t.out_tex)
    }
}

impl Renderer {
    /// Lay the parts the shared prepass left out over a copy of its depth, with their motion.
    pub(crate) fn encode_rt_whole_depth(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        scene: &Scene,
        f: &FrameCtx,
        plan: &DrawPlan,
        timers: &mut PassTimers,
    ) {
        let shared = self.shares_prepass_depth(f, plan);
        let cut = plan.masked.as_ref().map_or(&[][..], |(_, cut)| cut);
        let (Some(rt), Some(ao)) = (self.rt.as_mut(), self.targets.ao.as_ref()) else {
            return;
        };
        rt.whole_depth_on = false;
        let Some(t) = rt.targets.as_mut().filter(|_| shared && !cut.is_empty()) else {
            return;
        };
        // (made anew with the other targets when the size changes)
        let size = ao.depth_tex.size();
        let (tex, view) = t.whole_depth.get_or_insert_with(|| {
            let tex = self.device.tracked_texture(&wgpu::TextureDescriptor {
                label: Some("ray tracing depth"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: DEPTH_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let view = tex.create_view(&Default::default());
            (tex, view)
        });
        if tex.size() != size {
            return;
        }
        rt.whole_depth_on = true;
        encoder.copy_texture_to_texture(ao.depth_tex.as_image_copy(), tex.as_image_copy(), size);
        let motion = self
            .temporal_pipes
            .as_ref()
            .zip(self.temporal.as_ref())
            .filter(|_| f.temporal_frame)
            .and_then(|(p, d)| Some((p, d.targets.as_ref()?, &d.prev_models.as_ref()?.1)));
        let motion_target = motion.map(|(_, t, _)| {
            Some(wgpu::RenderPassColorAttachment {
                view: &t.motion_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("ray tracing depth"),
            color_attachments: motion_target.as_slice(),
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: pass_timer(
                timers.set.as_ref(),
                &mut timers.timed,
                "ray tracing depth",
            ),
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_bind_group(0, scene.camera_bind_group.as_ref().unwrap(), &[]);
        if let Some((_, _, bg)) = motion {
            pass.set_bind_group(3, bg, &[]);
        }
        encode_batches(&mut pass, scene, cut, |pipe| match motion {
            Some((p, _, _)) => &p.prepass[pipe as usize],
            None => &self.prepass_pipelines[pipe as usize],
        });
    }
}
