//! The two passes temporal upscaling adds after the main pass (see `temporal/frame.rs`).

use super::*;

impl Renderer {
    /// Even when FSR 4 ignores the reactive mask, the cab motion pass reads the glass.
    fn needs_late_motion(&self, f: &FrameCtx, plan: &DrawPlan) -> bool {
        f.temporal_frame
            && plan.prefill.is_some()
            && self.shares_prepass_depth(f, plan)
            && plan.masked.as_ref().is_some_and(|(_, cut)| !cut.is_empty())
    }

    /// The motion of the parts the shared prefill left out of the prepass (a model drawn in its
    /// own order, after its first pane that writes depth: most buses' cabs). They would have only
    /// the street's motion behind the windscreen, and the dashboard would smear while driving.
    /// Drawn after the main pass, over the depth it left, without writing depth (#2059).
    pub(crate) fn encode_temporal_late_motion(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        scene: &Scene,
        f: &FrameCtx,
        plan: &DrawPlan,
    ) {
        if !self.needs_late_motion(f, plan) {
            return;
        }
        let Some((_, cut_batches)) = &plan.masked else {
            return;
        };
        let (Some(d), Some(ao)) = (self.temporal.as_ref(), self.targets.ao.as_ref()) else {
            return;
        };
        let (Some(p), Some(t), Some((_, bg))) = (
            self.temporal_pipes.as_ref(),
            d.targets.as_ref(),
            d.prev_models.as_ref(),
        ) else {
            return;
        };
        let (Some(late), Some(glass)) = (p.late_motion.as_ref(), t.late_glass_bg.as_ref()) else {
            return;
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("temporal late motion"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &t.motion_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &ao.depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_bind_group(0, scene.camera_bind_group.as_ref().unwrap(), &[]);
        pass.set_bind_group(2, glass, &[]);
        pass.set_bind_group(3, bg, &[]);
        // (plain opaque parts only, prepass codes 0 and 1: a cut-out or transmap layer, the dirt
        // on a windscreen, left its depth in scattered texels, and the motion through the glass
        // would come out speckled)
        encode_batches_filtered(
            &mut pass,
            scene,
            cut_batches,
            |b: &Batch| b.pipe < 2,
            |pipe| &late[pipe as usize],
        );
    }

    /// The transparency mask's panes, before the late motion that reads them (`t_glass` in
    /// `motion.wgsl`): its parts lay their motion behind a pane only.
    pub(crate) fn encode_temporal_glass_mask(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        scene: &Scene,
        f: &FrameCtx,
        plan: &DrawPlan,
    ) {
        if !f.temporal_frame
            || !(self.temporal.as_ref().is_some_and(|d| d.uses_mask())
                || self.needs_late_motion(f, plan))
        {
            return;
        }
        let Some((mut pass, p)) = self.temporal_mask_pass(
            encoder,
            scene,
            f,
            wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
        ) else {
            return;
        };
        let blended = |b: &Batch| matches!(pipe_kind(b.pipe), PIPE_BLEND | PIPE_BLEND_NO_WRITE);
        for batches in [&plan.main_batches, &plan.cab_batches] {
            encode_batches_filtered(&mut pass, scene, batches, blended, |pipe| {
                &p.glass_mask[mask_cull(pipe)]
            });
        }
    }

    /// The rest of the transparency mask, over the panes: the rain on them and the bus's screens.
    pub(crate) fn encode_temporal_mask(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        scene: &Scene,
        f: &FrameCtx,
        plan: &DrawPlan,
    ) {
        if !f.temporal_frame || !self.temporal.as_ref().is_some_and(|d| d.uses_mask()) {
            return;
        }
        let screens = self
            .options
            .temporal
            .is_some_and(|t| t.upscaler.masks_screens());
        if !screens && plan.rain_batches.is_empty() {
            return;
        }
        let Some((mut pass, p)) = self.temporal_mask_pass(encoder, scene, f, wgpu::LoadOp::Load)
        else {
            return;
        };
        encode_batches(&mut pass, scene, &plan.rain_batches, |pipe| {
            &p.rain_mask[mask_cull(pipe)]
        });
        if !screens {
            return;
        }
        let screen = |b: &Batch| scene.materials[b.material as usize].uniform.flags[0] > 0.5;
        for batches in [&plan.main_batches, &plan.cab_batches] {
            encode_batches_filtered(&mut pass, scene, batches, screen, |pipe| {
                &p.screen_mask[mask_cull(pipe)]
            });
        }
    }

    fn temporal_mask_pass<'e>(
        &'e self,
        encoder: &'e mut wgpu::CommandEncoder,
        scene: &Scene,
        f: &FrameCtx,
        load: wgpu::LoadOp<wgpu::Color>,
    ) -> Option<(wgpu::RenderPass<'e>, &'e TemporalPipelines)> {
        if !f.temporal_frame {
            return None;
        }
        let (Some(d), Some(ao)) = (self.temporal.as_ref(), self.targets.ao.as_ref()) else {
            return None;
        };
        let (Some(p), Some(t)) = (self.temporal_pipes.as_ref(), d.targets.as_ref()) else {
            return None;
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("temporal transparency mask"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &t.mask_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &ao.depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_bind_group(0, scene.camera_bind_group.as_ref().unwrap(), &[]);
        Some((pass, p))
    }
}

fn mask_cull(pipe: u8) -> usize {
    ((pipe >> 1) & 1) as usize
}
