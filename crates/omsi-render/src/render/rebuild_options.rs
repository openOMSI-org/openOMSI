//! Validate graphics options before rebuilding the renderer on its existing device.

use crate::*;

impl Renderer {
    /// `built` in the place of this renderer, with what goes on from the old one.
    pub(super) fn take_over(
        &mut self,
        scene: &mut Scene,
        built: Option<Renderer>,
        upscaler: Option<temporal::Runtime>,
    ) {
        let Some(built) = built else {
            self.temporal_kept = upscaler;
            return;
        };
        let adapter = self.adapter.clone();
        let nightmap_glow = self.nightmap_glow;
        let (mesh_pages, frame_generation) = (self.mesh_pages, self.frame_generation.take());
        let (upscaler_retry, upscaler_retried) = (self.upscaler_retry, self.upscaler_retried);
        let rejected = self.errors.rejected.get();
        let pending_oom = self
            .errors
            .out_of_memory
            .load(std::sync::atomic::Ordering::Relaxed);
        // (the app hands the game's smoke picture over once, at the start)
        let smoke = self.lights.smoke_bind_group.clone();
        *self = Renderer {
            adapter,
            mesh_pages,
            temporal_kept: upscaler,
            vulkan_for_fsr4: self.vulkan_for_fsr4,
            frame_generation,
            nightmap_glow,
            upscaler_retry,
            upscaler_retried,
            ..built
        };
        self.lights.smoke_bind_group = smoke;
        self.errors.rejected.set(rejected);
        if pending_oom {
            self.errors
                .out_of_memory
                .store(true, std::sync::atomic::Ordering::Relaxed);
        }
        scene.dirty = true;
        scene.model_buf = None;
        scene.params_buf = None;
        scene.camera_bind_group = None;
        scene.shadow_bind_group = None;
        scene.precip_bind_group = None;
        self.remake_sky_bind_group(scene);
    }

    fn settled(&self, options: RenderOptions) -> RenderOptions {
        // PBR texture residency is fixed when the scene is loaded, not by a live slider.
        let options = RenderOptions {
            classic_only: self.options.classic_only,
            ..options
        };
        // Rebuilding pipelines cannot add features to an already opened device.
        let options = if options.ray_tracing && !self.traces_rays() {
            RenderOptions {
                ray_tracing: false,
                rt_gi: false,
                ..options
            }
        } else {
            options
        };
        let options = match ceiling() {
            Some(c) => RenderOptions {
                msaa: c.msaa_for(options.msaa),
                ssao: options.ssao && c.ssao,
                shadow_size: options.shadow_size.clamp(256, c.shadow_size),
                puddle_reflections: options.puddle_reflections && c.puddle_reflections,
                ..options
            },
            None => options,
        };
        // (an upscaler takes the place of the MSAA, whatever the settings say; the player's stays
        // for when it gives up)
        let options = match options.temporal {
            Some(_) => RenderOptions {
                msaa: 1,
                msaa_fallback: if options.msaa > 1 {
                    options.msaa
                } else {
                    options.msaa_fallback
                },
                ..options
            },
            None => options,
        };
        if options.ray_tracing && options.msaa > 4 && !omsi_cfg::flags::OMSI_FULL_GPU.is_set() {
            RenderOptions { msaa: 4, ..options }
        } else {
            options
        }
    }

    fn traces_rays(&self) -> bool {
        self.device
            .features()
            .contains(wgpu::Features::EXPERIMENTAL_RAY_QUERY)
    }

    pub fn rebuilds_for(&self, options: RenderOptions) -> bool {
        self.settled(options) != self.options
    }

    pub fn rebuild_with(&mut self, scene: &mut Scene, options: RenderOptions) -> bool {
        if options.ray_tracing && !self.traces_rays() {
            log::warn!(
                "ray tracing requires a device opened with ray queries; restart to enable it"
            );
        }
        let options = self.settled(options);
        if options == self.options {
            return false;
        }
        log::info!(
            "graphics rebuilt: {}x MSAA, shadow map {}, SSAO {}",
            options.msaa,
            options.shadow_size,
            options.ssao
        );
        self.rebuild_in_place(scene, options);
        true
    }
}
