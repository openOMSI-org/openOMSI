//! Validate graphics options before rebuilding the renderer on its existing device.

use crate::*;

impl Renderer {
    pub fn rebuild_with(&mut self, scene: &mut Scene, options: RenderOptions) -> bool {
        // PBR texture residency is fixed when the scene is loaded, not by a live slider.
        let options = RenderOptions {
            classic_only: self.options.classic_only,
            ..options
        };
        // Rebuilding pipelines cannot add features to an already opened device.
        let options = if options.ray_tracing
            && !self
                .device
                .features()
                .contains(wgpu::Features::EXPERIMENTAL_RAY_QUERY)
        {
            log::warn!(
                "ray tracing requires a device opened with ray queries; restart to enable it"
            );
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
        let options = if options.ray_tracing
            && options.msaa > 4
            && !omsi_cfg::flags::OMSI_FULL_GPU.is_set()
        {
            RenderOptions { msaa: 4, ..options }
        } else {
            options
        };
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
