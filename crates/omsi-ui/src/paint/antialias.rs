//! Analytic anti-aliasing for pixel shapes: a one-physical-pixel band across the true
//! edge, full alpha half a pixel inside fading to nothing half a pixel outside, so the
//! edge lands at half coverage wherever it falls between texels. This works at any
//! MSAA count (the game GUI is drawn after the scene with one sample) and at any
//! target size the same vertices are resolved into.
use glam::Vec2;

use super::{Color, Painter, Rect, rounded_outline_n};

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

/// Segments a quarter circle of `rad_px` **physical** pixels needs for its chords to
/// stay within a quarter pixel of the arc (half the edge band's half-width, so the
/// facet error hides inside the band's ramp). Counted in the painter's units, a
/// 12-point corner on a 3x screen got the chords of a 12-pixel one and showed facets.
/// (Ported from #4619.)
fn quarter_segments(rad_px: f32) -> usize {
    if rad_px <= 0.5 {
        return 1;
    }
    let step = 2.0 * (1.0 - 0.25 / rad_px).clamp(-1.0, 1.0).acos();
    ((std::f32::consts::FRAC_PI_2 / step.max(1e-3)).ceil() as usize).clamp(2, 32)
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
        let n = quarter_segments((rad + h) * self.scale.max(0.25));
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
        let n = (4 * quarter_segments((radius + h) * self.scale.max(0.25))).clamp(12, 128);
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

    /// A ring sector: edge bands on both radial edges, fading across the ends too.
    pub(crate) fn arc_aa(&mut self, center: Vec2, r0: f32, r1: f32, a0: f32, a1: f32, c: Color) {
        if r0 < 0.0 || r1 <= r0 || a0 == a1 {
            return;
        }
        let h = self.aa_half();
        let span = a1 - a0;
        let per_quarter = quarter_segments((r1 + h) * self.scale.max(0.25)) as f32;
        let n = (((span.abs() / std::f32::consts::FRAC_PI_2) * per_quarter).ceil() as usize)
            .clamp(6, 256);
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
        let alphas: Vec<f32> = radii
            .iter()
            .map(|&r| profile_alpha(r - r0, wdt, h))
            .collect();
        let rings: Vec<Vec<Vec2>> = radii.iter().map(|&r| ring(r)).collect();
        for k in 0..rings.len() - 1 {
            let (ca, cb) = (scaled(c, alphas[k]), scaled(c, alphas[k + 1]));
            self.band_cols_open(&rings[k], &rings[k + 1], &|_| ca, &|_| cb);
        }
        // fade across the ends, centred on a0/a1: a strip half a pixel of arc wide
        // (about h / r_mid radians) straddling each end, full profile alpha half
        // the strip inside the end and 0 half the strip outside it, so the
        // half-coverage edge lands on the requested angle instead of past it. A
        // full circle's ends meet, and a tiny radius makes the strip angle
        // meaningless, so both keep the plain cut; near-full arcs shrink the
        // strip to fit the gap, short arcs to fit the span.
        let r_mid = (r0 + r1) * 0.5;
        let gap = std::f32::consts::TAU - span.abs();
        let da = if span.abs() >= std::f32::consts::TAU || r_mid <= h || gap <= 0.0 {
            0.0
        } else {
            (h / r_mid).min(gap * 0.5)
        };
        let half = (da * 0.5).min(span.abs() * 0.5);
        if half > 0.0 {
            let dir = span.signum();
            let ends = [
                (a0 + dir * half, a0 - dir * half),
                (a1 - dir * half, a1 + dir * half),
            ];
            for &(a_in, a_ext) in &ends {
                let d_in = Vec2::new(a_in.cos(), a_in.sin());
                let d_ext = Vec2::new(a_ext.cos(), a_ext.sin());
                for k in 0..radii.len() - 1 {
                    let (t0, t1) = (center + d_in * radii[k], center + d_in * radii[k + 1]);
                    let (e0, e1) = (center + d_ext * radii[k], center + d_ext * radii[k + 1]);
                    let (ca, cb) = (scaled(c, alphas[k]), scaled(c, alphas[k + 1]));
                    let f = faded(c);
                    self.tri(t0, e0, e1, ca, f, f);
                    self.tri(t0, e1, t1, ca, f, cb);
                }
            }
        }
    }

    /// A line with round ends: side bands across the shaft and semicircular caps
    /// beyond the end points, meeting at the end planes without overlapping, so
    /// a translucent line is not double-blended where cap meets shaft.
    pub(crate) fn line_aa(&mut self, a: Vec2, b: Vec2, w: f32, c: Color) {
        if w <= 0.0 {
            return;
        }
        if a == b {
            self.circle_aa(a, w * 0.5, c);
            return;
        }
        let h = self.aa_half();
        let d = (b - a).normalize_or_zero();
        let n = Vec2::new(-d.y, d.x);
        let hh = h.min(w * 0.5);
        let mut offs = vec![-w * 0.5 - h, -w * 0.5 + hh];
        if w * 0.5 - hh > offs[1] {
            offs.push(w * 0.5 - hh);
        }
        offs.push(w * 0.5 + h);
        for k in 0..offs.len() - 1 {
            let (ca, cb) = (
                scaled(c, profile_alpha(offs[k] + w * 0.5, w, h)),
                scaled(c, profile_alpha(offs[k + 1] + w * 0.5, w, h)),
            );
            let (a0, b0) = (a + n * offs[k], b + n * offs[k]);
            let (a1, b1) = (a + n * offs[k + 1], b + n * offs[k + 1]);
            self.tri(a0, b0, b1, ca, ca, cb);
            self.tri(a0, b1, a1, ca, cb, cb);
        }
        // caps: semicircles from one shaft side through the outward direction to
        // the other, in radial bands fading like the shaft's sides
        let rad = w * 0.5;
        let seg = 2 * quarter_segments((rad + h) * self.scale.max(0.25));
        let mut radii = vec![(rad - hh).max(0.0)];
        if rad + hh > radii[0] {
            radii.push(rad + hh);
        }
        if rad + h > *radii.last().unwrap() {
            radii.push(rad + h);
        }
        let alpha = |r: f32| (0.5 + (rad - r) / (2.0 * h)).clamp(0.0, 1.0);
        for &(center, out, side) in &[(a, -d, n), (b, d, -n)] {
            let ring = |r: f32| {
                (0..=seg)
                    .map(|k| {
                        let t = std::f32::consts::PI * k as f32 / seg as f32;
                        center + (side * t.cos() + out * t.sin()) * r
                    })
                    .collect::<Vec<_>>()
            };
            let rings: Vec<Vec<Vec2>> = radii.iter().map(|&r| ring(r)).collect();
            if radii[0] > 0.0 {
                let cc = scaled(c, alpha(radii[0]));
                for k in 0..seg {
                    self.tri(center, rings[0][k], rings[0][k + 1], cc, cc, cc);
                }
            }
            for k in 0..rings.len() - 1 {
                let (ca, cb) = (scaled(c, alpha(radii[k])), scaled(c, alpha(radii[k + 1])));
                self.band_cols_open(&rings[k], &rings[k + 1], &|_| ca, &|_| cb);
            }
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
        p.line(Vec2::new(0.0, 0.0), Vec2::new(9.5, 3.5), 0.0, Color::WHITE);
        p.line(Vec2::new(0.0, 0.0), Vec2::new(9.5, 3.5), -2.0, Color::WHITE);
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

    /// A line's shaft fades on both sides and its caps reach half a pixel past
    /// the round ends; a sub-pixel line peaks below full alpha like a thin
    /// border, and a zero-length line is a dot.
    #[test]
    fn line_has_fading_sides_and_caps() {
        let mut p = Painter::new();
        p.line(
            Vec2::new(10.3, 20.7),
            Vec2::new(90.6, 20.7),
            2.0,
            Color::WHITE,
        );
        assert_eq!(p.verts.len() % 3, 0);
        let a = alphas(&p);
        assert!(a.iter().any(|&x| x == 0.0), "no transparent band vertex");
        assert!(a.iter().any(|&x| x == 1.0), "no solid vertex");
        let (min_x, max_x, min_y, max_y) = p.verts.iter().fold(
            (
                f32::INFINITY,
                f32::NEG_INFINITY,
                f32::INFINITY,
                f32::NEG_INFINITY,
            ),
            |(x0, x1, y0, y1), v| {
                (
                    x0.min(v.pos[0]),
                    x1.max(v.pos[0]),
                    y0.min(v.pos[1]),
                    y1.max(v.pos[1]),
                )
            },
        );
        assert!(min_y < 20.7 - 1.4, "top band ends at {min_y}");
        assert!(max_y > 20.7 + 1.4, "bottom band ends at {max_y}");
        assert!(min_x < 10.3 - 1.4, "left cap ends at {min_x}");
        assert!(max_x > 90.6 + 1.4, "right cap ends at {max_x}");

        let mut thin = Painter::new();
        thin.line(Vec2::new(0.0, 0.0), Vec2::new(40.0, 0.0), 0.6, Color::WHITE);
        let peak = alphas(&thin).into_iter().fold(0.0f32, f32::max);
        assert!((peak - 0.8).abs() < 1e-4, "thin line peaks at {peak}");

        let mut dot = Painter::new();
        dot.line(Vec2::new(5.5, 5.5), Vec2::new(5.5, 5.5), 3.0, Color::WHITE);
        assert!(!dot.verts.is_empty(), "zero-length line drew nothing");
    }

    /// Across each end of a partial arc the fade is centred on the requested
    /// angle: fully transparent vertices sit half the strip (a quarter pixel of
    /// arc, ~0.023 rad here) past it, not a full strip outside it, and the strip
    /// stays radial (no closing band).
    #[test]
    fn partial_arc_fades_across_its_ends() {
        let mut p = Painter::new();
        p.arc(Vec2::ZERO, 9.0, 13.0, 0.3, 1.6, Color::WHITE);
        let angle = |v: &Vertex| v.pos[1].atan2(v.pos[0]);
        let faded_past = |v: &Vertex, a: f32| {
            v.color[3] == 0.0 && (angle(v) - a).abs() > 0.02 && (angle(v) - a).abs() < 0.03
        };
        assert!(
            p.verts.iter().any(|v| faded_past(v, 0.3)),
            "no centred faded vertex at the arc's first end"
        );
        assert!(
            p.verts.iter().any(|v| faded_past(v, 1.6)),
            "no centred faded vertex at the arc's last end"
        );
        assert!(
            !p.verts
                .iter()
                .any(|v| v.color[3] == 0.0 && (angle(v) - 0.3).abs() > 0.04 && angle(v) < 0.3),
            "fade reaches a full strip past the arc's first end"
        );
    }

    /// Segment counts follow physical pixels, not painter points: the same corner
    /// on a 3x screen gets more chords, each keeping within a quarter pixel of the
    /// arc (ported from #4619).
    #[test]
    fn dense_screen_gets_rounder_corners() {
        let draw = |scale: f32| {
            let mut p = Painter::with_scale(scale);
            p.rounded(Rect::new(0.0, 0.0, 100.0, 40.0), 12.0, Color::WHITE);
            p
        };
        let (one, three) = (draw(1.0), draw(3.0));
        assert!(three.verts.len() > one.verts.len());
        // the chords of a 36-physical-pixel corner stay within a quarter pixel
        let n = quarter_segments(36.0);
        let sagitta = 36.0 * (1.0 - (std::f32::consts::FRAC_PI_4 / n as f32).cos());
        assert!(sagitta <= 0.25 + 1e-4, "{n} segments: sagitta {sagitta}");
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
