//! The tools' own drawing: a widget kit `Ui` and its GPU pipeline, drawn over the game's
//! picture after everything else (the HUD, the pause screens), so the tools stay over all
//! of it.

use glam::Vec2;
use omsi_ui::kit::Ui;
use omsi_ui::{Draw, Gpu, Layer as UiLayer, Vertex};

struct Drawn {
    layers: Vec<UiLayer>,
    verts: Vec<Vertex>,
    ranges: Vec<(std::ops::Range<u32>, usize)>,
}

pub struct Layer {
    pub ui: Ui,
    gpu: Option<(Gpu, wgpu::TextureFormat)>,
    drawn: Option<Drawn>,
    /// Physical pixels per point.
    pub scale: f32,
}

impl Default for Layer {
    fn default() -> Self {
        let mut ui = Ui::new();
        ui.flat = true;
        Layer {
            ui,
            gpu: None,
            drawn: None,
            scale: 1.0,
        }
    }
}

impl Layer {
    /// A frame begins: the window in physical pixels, and pixels per point.
    pub fn begin(&mut self, width: f32, height: f32, scale: f32, dt: f32) {
        let captured = self.ui.active.is_some() && (self.ui.input.down || self.ui.input.released);
        let next = if captured {
            self.scale
        } else {
            scale.max(0.25)
        };
        if next != self.scale {
            self.ui.input.mouse = self.ui.input.mouse * self.scale / next;
        }
        self.scale = next;
        self.ui.begin(
            Vec2::new(width / self.scale, height / self.scale),
            self.scale,
            dt,
        );
    }

    pub fn finish(&mut self) {
        let (layers, verts, ranges) = self.ui.finish();
        self.drawn = (!verts.is_empty()).then_some(Drawn {
            layers,
            verts,
            ranges,
        });
    }

    /// Nothing is drawn (the tools are hidden).
    pub fn clear(&mut self) {
        self.drawn = None;
        self.ui.discard_input();
    }

    pub fn showing(&self) -> bool {
        self.drawn.is_some()
    }

    /// Draw the frame's widgets over `view` (`w` x `h` pixels).
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        view: &wgpu::TextureView,
        w: u32,
        h: u32,
    ) {
        let Some(d) = self.drawn.as_ref() else { return };
        if self.gpu.as_ref().is_none_or(|g| g.1 != format) {
            self.gpu = Some((Gpu::new(device, format, 1, self.ui.atlas.size), format));
            self.ui.atlas.mark_all_dirty();
        }
        let Some((gpu, _)) = self.gpu.as_mut() else {
            return;
        };
        gpu.upload(device, queue, 0, &d.verts);
        gpu.upload_atlas(queue, &mut self.ui.atlas);
        let draws: Vec<Draw> = d
            .ranges
            .iter()
            .enumerate()
            .map(|(k, (range, tex))| Draw {
                buffer: 0,
                range: range.clone(),
                layer: k,
                texture: *tex,
            })
            .collect();
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("developer tools"),
        });
        gpu.render(
            device,
            queue,
            &mut enc,
            view,
            (w, h),
            None,
            &d.layers,
            &draws,
        );
        queue.submit([enc.finish()]);
    }
}
