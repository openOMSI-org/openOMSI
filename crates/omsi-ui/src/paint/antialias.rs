//! Analytic anti-aliasing for pixel shapes: a one-physical-pixel band across the true
//! edge, full alpha half a pixel inside fading to nothing half a pixel outside, so the
//! edge lands at half coverage wherever it falls between texels. This works at any
//! MSAA count (the game GUI is drawn after the scene with one sample) and at any
//! target size the same vertices are resolved into.
use glam::Vec2;

use super::{Color, Painter, Rect, corner_n, rounded_outline_n};

type ColFn<'a> = &'a dyn Fn(Vec2) -> Color;

fn faded(c: Color) -> Color {
    Color([c.0[0], c.0[1], c.0[2], 0.0])
}

fn scaled(c: Color, f: f32) -> Color {
    Color([c.0[0], c.0[1], c.0[2], c.0[3] * f])
}

/// Coverage across a band of `width`, `s` from its near edge: half coverage on both
/// true edges, reaching 1 only `2h` (one physical pixel) in from them — a band
/// narrower than that peaks below 1, so thin frames and rings do not grow heavier.
fn profile_alpha(s: f32, width: f32, h: f32) -> f32 {
    (0.5 + s.min(width - s) / (2.0 * h)).clamp(0.0, 1.0)
}

/// `r` shrunk by `inset` on every side, collapsed about the true centre: unlike
/// `Rect::inset`, a dimension smaller than `2 * inset` collapses at the centre
/// instead of shifting the origin, so tiny shapes keep their centre.
fn ring_rect(r: Rect, inset: f32) -> Rect {
    let (w, h) = ((r.w - 2.0 * inset).max(0.0), (r.h - 2.0 * inset).max(0.0));
    let c = r.center();
    Rect::new(c.x - w * 0.5, c.y - h * 0.5, w, h)
}

impl Painter {
    /// Half the edge-band width in painter units: half a physical pixel (`scale` is
    /// physical pixels per unit), the band straddling the true edge.
    pub(crate) fn aa_half(&self) -> f32 {
        0.5 / self.scale.max(0.25)
    }

    fn fan(&mut self, m: Vec2, pts: &[Vec2], col: ColFn) {
        let cm = col(m);
        for k in 0..pts.len() {
            let j = (k + 1) % pts.len();
            self.tri(m, pts[k], pts[j], cm, col(pts[k]), col(pts[j]));
        }
    }

    /// The band between two outlines of equal length, colour per point.
    fn band_cols(&mut self, a: &[Vec2], b: &[Vec2], ca: ColFn, cb: ColFn) {
        self.band_mode(a, b, ca, cb, true);
    }

    /// The same for an open outline (an arc's rings): only adjacent points are
    /// joined, nothing wraps from the last point back to the first.
    fn band_cols_open(&mut self, a: &[Vec2], b: &[Vec2], ca: ColFn, cb: ColFn) {
        self.band_mode(a, b, ca, cb, false);
    }

    fn band_mode(&mut self, a: &[Vec2], b: &[Vec2], ca: ColFn, cb: ColFn, wrap: bool) {
        let n = a.len().min(b.len());
        let segs = if wrap { n } else { n.saturating_sub(1) };
        for k in 0..segs {
            let j = (k + 1) % n;
            self.tri(a[k], b[k], b[j], ca(a[k]), cb(b[k]), cb(b[j]));
            self.tri(a[k], b[j], a[j], ca(a[k]), cb(b[j]), ca(a[j]));
        }
    }

    /// A rounded box: the fan at the true edge shrunk by half a pixel, plus its edge band.
    pub(crate) fn rounded_aa(&mut self, r: Rect, radius: f32, col: ColFn) {
        // an empty box was zero-area geometry before the band existed; the band
        // alone would draw a ghost pill where a control shrank to nothing
        if r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        let h = self.aa_half();
        let rad = radius.min(r.w * 0.5).min(r.h * 0.5).max(0.0);
        let n = corner_n(rad);
        // a shape narrower than the band never reaches full coverage
        let peak = profile_alpha(r.w.min(r.h) * 0.5, r.w.min(r.h), h);
        let inner = rounded_outline_n(ring_rect(r, h), (rad - h).max(0.0), Some(n));
        let outer = rounded_outline_n(r.inset(-h), rad + h, Some(n));
        self.fan(r.center(), &inner, &|p| scaled(col(p), peak));
        self.band_cols(&inner, &outer, &|p| scaled(col(p), peak), &|p| {
            faded(col(p))
        });
    }

    /// A disc: the fan shrunk by half a pixel, plus its edge band.
    pub(crate) fn circle_aa(&mut self, center: Vec2, radius: f32, c: Color) {
        if radius <= 0.0 {
            return;
        }
        let h = self.aa_half();
        let n = ((radius * 0.9) as usize).clamp(12, 72);
        let ring = |r: f32| {
            (0..n)
                .map(|k| {
                    let a = std::f32::consts::TAU * k as f32 / n as f32;
                    center + Vec2::new(a.cos(), a.sin()) * r
                })
                .collect::<Vec<_>>()
        };
        let inner = ring((radius - h).max(0.0));
        let outer = ring(radius + h);
        let peak = profile_alpha(radius, 2.0 * radius, h);
        self.fan(center, &inner, &|_| scaled(c, peak));
        self.band_cols(&inner, &outer, &|_| scaled(c, peak), &|_| faded(c));
    }

    /// A ring sector: edge bands on both radial edges, plain across the ends.
    pub(crate) fn arc_aa(&mut self, center: Vec2, r0: f32, r1: f32, a0: f32, a1: f32, c: Color) {
        if r0 < 0.0 || r1 <= r0 || a0 == a1 {
            return;
        }
        let h = self.aa_half();
        let n = (((a1 - a0).abs() * r1 * 0.35) as usize).clamp(6, 96);
        let ring = |r: f32| {
            (0..=n)
                .map(|k| {
                    let t = a0 + (a1 - a0) * k as f32 / n as f32;
                    center + Vec2::new(t.cos(), t.sin()) * r
                })
                .collect::<Vec<_>>()
        };
        let wdt = r1 - r0;
        let mut radii = vec![(r0 - h).max(0.0), r0 + h.min(wdt * 0.5)];
        if r1 - h.min(wdt * 0.5) > radii[1] {
            radii.push(r1 - h.min(wdt * 0.5));
        }
        radii.push(r1 + h);
        let rings: Vec<Vec<Vec2>> = radii.iter().map(|&r| ring(r)).collect();
        for k in 0..rings.len() - 1 {
            let (ca, cb) = (
                profile_alpha(radii[k] - r0, wdt, h),
                profile_alpha(radii[k + 1] - r0, wdt, h),
            );
            self.band_cols_open(&rings[k], &rings[k + 1], &|_| scaled(c, ca), &|_| {
                scaled(c, cb)
            });
        }
    }

}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paint::Vertex;

    fn alphas(p: &Painter) -> Vec<f32> {
        p.verts.iter().map(|v: &Vertex| v.color[3]).collect()
    }

    #[test]
    fn rounded_shape_has_a_fading_edge() {
        let mut p = Painter::new();
        let r = Rect::new(10.0, 10.0, 100.0, 40.0);
        p.rounded(r, 8.0, Color::WHITE);
        assert_eq!(p.verts.len() % 3, 0);
        let a = alphas(&p);
        assert!(
            a.iter().any(|&x| x == 0.0),
            "no transparent edge-band vertex"
        );
        assert!(a.iter().any(|&x| x == 1.0), "no solid vertex");
        // the edge band reaches half a pixel past every side of the true box
        assert!(p.verts.iter().any(|v| v.pos[0] < r.x - 0.4));
        assert!(p.verts.iter().any(|v| v.pos[0] > r.right() + 0.4));
        assert!(p.verts.iter().any(|v| v.pos[1] < r.y - 0.4));
        assert!(p.verts.iter().any(|v| v.pos[1] > r.bottom() + 0.4));
        // nothing solid sits outside the true box
        assert!(
            p.verts
                .iter()
                .filter(|v| v.color[3] > 0.5)
                .all(|v| v.pos[0] >= r.x
                    && v.pos[0] <= r.right()
                    && v.pos[1] >= r.y
                    && v.pos[1] <= r.bottom())
        );
    }

    #[test]
    fn circle_has_a_fading_edge() {
        let mut p = Painter::new();
        p.circle(Vec2::ZERO, 6.5, Color::WHITE);
        assert_eq!(p.verts.len() % 3, 0);
        let reach = p
            .verts
            .iter()
            .map(|v| (v.pos[0] * v.pos[0] + v.pos[1] * v.pos[1]).sqrt())
            .fold(0.0f32, f32::max);
        assert!(reach > 6.9 && reach < 7.1, "outer edge band at {reach}");
        let solid_reach = p
            .verts
            .iter()
            .filter(|v| v.color[3] > 0.5)
            .map(|v| (v.pos[0] * v.pos[0] + v.pos[1] * v.pos[1]).sqrt())
            .fold(0.0f32, f32::max);
        assert!(
            solid_reach < 6.51 && solid_reach > 5.9,
            "solid inside at {solid_reach}"
        );
    }

    /// At one MSAA sample (how the game GUI is drawn, over the finished scene) the
    /// the edge band alone must soften an edge: intermediate pixels between the dark ground
    /// and the white shape, where without it the row steps straight from one to the other.
    #[test]
    fn antialias_smooths_at_one_sample() {
        use crate::gpu::{Draw, Gpu, Layer};
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let Ok(adapter) =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        else {
            eprintln!("no graphics adapter: skipped");
            return;
        };
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).unwrap();
        let (w, h) = (128u32, 64u32); // row stride a multiple of the 256-byte alignment
        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = target.create_view(&Default::default());
        let mut p = Painter::new();
        p.rect(
            Rect::new(0.0, 0.0, w as f32, h as f32),
            Color::rgba(20, 22, 26, 1.0),
        );
        // fractional placement, as a slider knob's centre lands from its value
        p.circle(Vec2::new(24.3, 32.4), 10.0, Color::WHITE);
        p.rounded(Rect::new(48.3, 22.4, 40.0, 19.6), 9.8, Color::WHITE);
        let mut gpu = Gpu::new(&device, format, 1, 256);
        gpu.upload(&device, &queue, 0, &p.verts);
        let layer = Layer::flat([0.0, 0.0, w as f32, h as f32], 0.0, 1.0);
        let mut enc = device.create_command_encoder(&Default::default());
        gpu.render(
            &device,
            &queue,
            &mut enc,
            &view,
            (w, h),
            Some(wgpu::Color::TRANSPARENT),
            &[layer],
            &[Draw {
                buffer: 0,
                range: 0..p.len(),
                layer: 0,
                texture: 0,
            }],
        );
        let stride = w * 4;
        let buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (stride * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        enc.copy_texture_to_buffer(
            target.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buf,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: None,
                },
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        queue.submit([enc.finish()]);
        buf.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        device.poll(wgpu::PollType::wait_indefinitely()).ok();
        let data = buf.slice(..).get_mapped_range();
        let red = |x: u32, y: u32| data[(y * w + x) as usize * 4] as i32;
        // across the circle's left edge on its middle row, and the pill's rounded end
        for (y, x0, x1) in [(32u32, 8u32, 24u32), (32, 42, 60)] {
            let mid: Vec<u32> = (x0..x1)
                .filter(|&x| (40..220).contains(&red(x, y)))
                .collect();
            assert!(
                !mid.is_empty(),
                "no intermediate pixel on row {y} in {x0}..{x1}"
            );
            assert!(
                red(x0, y) < 40 && red(x1 - 1, y) > 220,
                "row {y} does not cross the edge"
            );
        }
        // and down the pill's top edge
        let mid: Vec<u32> = (16..28)
            .filter(|&y| (40..220).contains(&red(68, y)))
            .collect();
        assert!(
            !mid.is_empty(),
            "no intermediate pixel down the pill's top edge"
        );
    }

    /// Zero-size primitives were zero-area (nothing drawn) before the edge band;
    /// the band must not invent a ghost dot or frame for them.
    #[test]
    fn zero_dimensions_draw_nothing() {
        let mut p = Painter::new();
        p.circle(Vec2::new(10.5, 10.5), 0.0, Color::WHITE);
        p.rounded_border(Rect::new(10.5, 10.5, 100.0, 40.0), 8.0, 0.0, Color::WHITE);
        p.rounded(Rect::new(10.5, 10.5, 0.0, 40.0), 8.0, Color::WHITE);
        p.rounded(Rect::new(10.5, 10.5, 100.0, 0.0), 8.0, Color::WHITE);
        p.arc(Vec2::ZERO, 10.0, 10.0, 0.0, 3.0, Color::WHITE);
        p.arc(Vec2::ZERO, 10.0, 12.0, 1.0, 1.0, Color::WHITE);
        assert!(
            p.verts.is_empty(),
            "zero geometry drew {} vertices",
            p.verts.len()
        );
        // and the same shapes at a real size still draw
        p.circle(Vec2::new(10.5, 10.5), 5.0, Color::WHITE);
        assert!(!p.verts.is_empty());
    }

    /// An open arc must not be closed back on itself: no triangle may span from
    /// the sector's first angle to its last (the steering wheel's rim is drawn
    /// as partial arcs and would double-draw where the strip crossed the gap).
    #[test]
    fn partial_arc_has_no_closing_strip() {
        let mut p = Painter::new();
        p.arc(Vec2::ZERO, 9.0, 13.0, 0.3, 1.6, Color::WHITE);
        assert_eq!(p.verts.len() % 3, 0);
        for tri in p.verts.chunks(3) {
            let angs: Vec<f32> = tri.iter().map(|v| v.pos[1].atan2(v.pos[0])).collect();
            for a in &angs {
                for b in &angs {
                    assert!(
                        (a - b).abs() < 0.5,
                        "triangle spans the arc's opening: {angs:?}"
                    );
                }
            }
        }
    }

    /// A fill narrower than the band collapses about its true centre (no shifted
    /// outline, no full-alpha sliver outside) and peaks below full coverage.
    #[test]
    fn tiny_fill_fades_in_place() {
        let mut p = Painter::new();
        let r = Rect::new(10.0, 10.0, 0.6, 20.0);
        p.rounded(r, 0.3, Color::WHITE);
        let peak = alphas(&p).into_iter().fold(0.0f32, f32::max);
        assert!((peak - 0.8).abs() < 1e-4, "tiny fill peaks at {peak}");
        assert!(
            p.verts
                .iter()
                .filter(|v| v.color[3] > 0.5)
                .all(|v| v.pos[0] >= r.x && v.pos[0] <= r.right()),
            "a mostly-solid vertex sits outside the tiny fill"
        );
        assert!(
            p.verts
                .iter()
                .any(|v| (v.pos[0] - r.center().x).abs() < 1e-4),
            "no vertex on the true centre line"
        );
    }

    #[test]
    fn antialias_band_is_half_a_physical_pixel() {
        // a Retina painter (2 physical px per unit) bands by a quarter unit a side
        let mut p = Painter::with_scale(2.0);
        p.circle(Vec2::ZERO, 10.0, Color::WHITE);
        let reach = p
            .verts
            .iter()
            .map(|v| (v.pos[0] * v.pos[0] + v.pos[1] * v.pos[1]).sqrt())
            .fold(0.0f32, f32::max);
        assert!(reach > 10.2 && reach < 10.3, "outer edge band at {reach}");
    }
}
