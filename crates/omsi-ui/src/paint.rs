//! Shapes as triangles: a list of [`Vertex`] the [`crate::gpu`] pipeline draws.
//!
//! A vertex is a point plus an extrusion: the pipeline moves it by `ext * width`. In
//! pixel space `width.x` is pixels. In world space `width` is (metres, pixels) and the
//! larger of the two at the point's depth is used, so a road keeps its true width near
//! the camera and never thins below a few pixels far away, a marker can be sized in
//! pixels and still stand on its spot - without rebuilding anything when the view zooms.

use glam::{Vec2, Vec3};

use crate::atlas::{Atlas, Sprite};
use crate::text::{Fonts, Weight};

mod ground_budget;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub ext: [f32; 2],
    pub width: [f32; 2],
    pub uv: [f32; 2],
    /// sRGB, straight alpha.
    pub color: [f32; 4],
    /// x: 0 pixels, 1 world (flat), 2 world at its own depth (solid 3D, its height scaled by
    /// the layer's), 3 world shadow (`uv` its offset); y: 1 = multiplied by the texture.
    pub mode: [f32; 2],
}

/// sRGB colour with straight alpha, 0..1.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Color(pub [f32; 4]);

impl Color {
    pub const WHITE: Color = Color([1.0, 1.0, 1.0, 1.0]);
    pub const BLACK: Color = Color([0.0, 0.0, 0.0, 1.0]);
    pub const CLEAR: Color = Color([0.0, 0.0, 0.0, 0.0]);

    /// From `0xRRGGBB`.
    pub const fn hex(rgb: u32) -> Color {
        Color([
            ((rgb >> 16) & 255) as f32 / 255.0,
            ((rgb >> 8) & 255) as f32 / 255.0,
            (rgb & 255) as f32 / 255.0,
            1.0,
        ])
    }
    pub const fn rgba(r: u8, g: u8, b: u8, a: f32) -> Color {
        Color([r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, a])
    }
    pub fn alpha(self, a: f32) -> Color {
        Color([self.0[0], self.0[1], self.0[2], self.0[3] * a])
    }
    pub fn mix(self, o: Color, t: f32) -> Color {
        let m = |a: f32, b: f32| a + (b - a) * t;
        Color([
            m(self.0[0], o.0[0]),
            m(self.0[1], o.0[1]),
            m(self.0[2], o.0[2]),
            m(self.0[3], o.0[3]),
        ])
    }
    pub fn lighten(self, t: f32) -> Color {
        self.mix(Color([1.0, 1.0, 1.0, self.0[3]]), t)
    }
    pub fn darken(self, t: f32) -> Color {
        self.mix(Color([0.0, 0.0, 0.0, self.0[3]]), t)
    }
}

/// Axis-aligned box in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn center(&self) -> Vec2 {
        Vec2::new(self.x + self.w * 0.5, self.y + self.h * 0.5)
    }
    pub fn contains(&self, p: Vec2) -> bool {
        p.x >= self.x && p.y >= self.y && p.x < self.right() && p.y < self.bottom()
    }
    pub fn inset(&self, d: f32) -> Rect {
        Rect::new(
            self.x + d,
            self.y + d,
            (self.w - 2.0 * d).max(0.0),
            (self.h - 2.0 * d).max(0.0),
        )
    }
    pub fn pad(&self, dx: f32, dy: f32) -> Rect {
        Rect::new(
            self.x + dx,
            self.y + dy,
            (self.w - 2.0 * dx).max(0.0),
            (self.h - 2.0 * dy).max(0.0),
        )
    }
    /// Split off the left `w` pixels: (left, rest).
    pub fn cut_left(&self, w: f32) -> (Rect, Rect) {
        (
            Rect::new(self.x, self.y, w, self.h),
            Rect::new(self.x + w, self.y, (self.w - w).max(0.0), self.h),
        )
    }
    pub fn cut_right(&self, w: f32) -> (Rect, Rect) {
        (
            Rect::new(self.right() - w, self.y, w, self.h),
            Rect::new(self.x, self.y, (self.w - w).max(0.0), self.h),
        )
    }
    pub fn cut_top(&self, h: f32) -> (Rect, Rect) {
        (
            Rect::new(self.x, self.y, self.w, h),
            Rect::new(self.x, self.y + h, self.w, (self.h - h).max(0.0)),
        )
    }
    pub fn cut_bottom(&self, h: f32) -> (Rect, Rect) {
        (
            Rect::new(self.x, self.bottom() - h, self.w, h),
            Rect::new(self.x, self.y, self.w, (self.h - h).max(0.0)),
        )
    }
}

/// Horizontal placement of text relative to the point given.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// The outline of a rounded box (clockwise in screen space), `n` points per corner.
pub fn rounded_outline(r: Rect, radius: f32) -> Vec<Vec2> {
    let rad = radius.min(r.w * 0.5).min(r.h * 0.5).max(0.0);
    if rad < 0.5 {
        return vec![
            Vec2::new(r.x, r.y),
            Vec2::new(r.right(), r.y),
            Vec2::new(r.right(), r.bottom()),
            Vec2::new(r.x, r.bottom()),
        ];
    }
    let n = ((rad * 0.6) as usize).clamp(3, 12);
    let corners = [
        (Vec2::new(r.right() - rad, r.y + rad), -90.0f32),
        (Vec2::new(r.right() - rad, r.bottom() - rad), 0.0),
        (Vec2::new(r.x + rad, r.bottom() - rad), 90.0),
        (Vec2::new(r.x + rad, r.y + rad), 180.0),
    ];
    let mut out = Vec::with_capacity(4 * (n + 1));
    for (c, a0) in corners {
        for k in 0..=n {
            let a = (a0 + 90.0 * k as f32 / n as f32).to_radians();
            out.push(c + Vec2::new(a.cos(), a.sin()) * rad);
        }
    }
    out
}

/// Segments a quarter circle of `rad_px` physical pixels needs for its chords to keep within
/// a quarter of a pixel of the arc. (Counted in the painter's units, a 12-point corner on a
/// 3x phone screen got the 7 chords of a 12-pixel one and showed its facets.)
fn quarter_segments(rad_px: f32) -> usize {
    if rad_px <= 0.5 {
        return 1;
    }
    let step = 2.0 * (1.0 - 0.25 / rad_px).clamp(-1.0, 1.0).acos();
    ((std::f32::consts::FRAC_PI_2 / step.max(1e-3)).ceil() as usize).clamp(2, 32)
}

/// The rounded box `r` (corner `radius`) moved out by `d` (in by a negative `d`): every
/// offset of one box has the same corner centres and the same number of points, `n` + 1 a
/// corner, so two of them make a band. Where `d` eats a corner's radius the corner is a
/// point, the inset box's.
fn offset_outline(r: Rect, radius: f32, d: f32, n: usize) -> Vec<Vec2> {
    let rad = radius.min(r.w * 0.5).min(r.h * 0.5).max(0.0);
    let corners = [
        (Vec2::new(r.right() - rad, r.y + rad), -90.0f32),
        (Vec2::new(r.right() - rad, r.bottom() - rad), 0.0),
        (Vec2::new(r.x + rad, r.bottom() - rad), 90.0),
        (Vec2::new(r.x + rad, r.y + rad), 180.0),
    ];
    let mut out = Vec::with_capacity(4 * (n + 1));
    for (c, a0) in corners {
        let reach = rad + d;
        if reach >= 0.0 {
            for k in 0..=n {
                let a = (a0 + 90.0 * k as f32 / n as f32).to_radians();
                out.push(c + Vec2::new(a.cos(), a.sin()) * reach);
            }
        } else {
            // (the corner's diagonal: the box's sides moved in by -d meet there)
            let a = (a0 + 45.0).to_radians();
            let p = c + Vec2::new(a.cos(), a.sin()) * reach * std::f32::consts::SQRT_2;
            out.extend(std::iter::repeat_n(p, n + 1));
        }
    }
    out
}

/// A circle's outline of radius `r` (at least 0), `n` points.
fn circle_outline(center: Vec2, r: f32, n: usize) -> Vec<Vec2> {
    (0..n)
        .map(|k| {
            let a = std::f32::consts::TAU * k as f32 / n as f32;
            center + Vec2::new(a.cos(), a.sin()) * r.max(0.0)
        })
        .collect()
}

pub struct Painter {
    pub verts: Vec<Vertex>,
    /// Physical pixels per unit (a Retina window draws in points at 2): text and icons are
    /// rasterised at this many times their size and snapped to physical pixels.
    pub scale: f32,
    /// Optional per-painter geometry budget; navigation meshes must stay bounded.
    vertex_budget: Option<usize>,
    ground_budget: Option<ground_budget::GroundBudget>,
}

impl Default for Painter {
    fn default() -> Self {
        Painter::new()
    }
}

impl Painter {
    pub fn new() -> Painter {
        Painter {
            verts: Vec::new(),
            scale: 1.0,
            vertex_budget: None,
            ground_budget: None,
        }
    }
    pub fn with_scale(scale: f32) -> Painter {
        Painter {
            scale: scale.max(0.25),
            ..Painter::new()
        }
    }
    /// A bounded painter used by the map builders; general HUD painters remain unlimited.
    pub fn with_vertex_budget(max_vertices: usize) -> Painter {
        Painter {
            vertex_budget: Some(max_vertices),
            ..Painter::new()
        }
    }
    /// Flat map geometry: keep exact triangles while they fit, then coarsen the whole
    /// ground into a bounded grid. Later roads must not disappear behind a full land layer.
    /// Positions are relative to the map anchor, within +/- `reach` metres. Finish with
    /// `finish_ground`, rather than reading `verts` (a reduced ground is held as cells).
    pub fn with_ground_budget(max_vertices: usize, reach: f32, metres_per_pixel: f32) -> Painter {
        Painter {
            ground_budget: Some(ground_budget::GroundBudget::new(
                max_vertices,
                reach,
                metres_per_pixel,
            )),
            ..Painter::new()
        }
    }
    pub fn ground_reduced(&self) -> bool {
        self.ground_budget.as_ref().is_some_and(|b| b.reduced())
    }
    pub fn finish_ground(self) -> Vec<Vertex> {
        match self.ground_budget {
            Some(b) => b.finish(self.verts),
            None => self.verts,
        }
    }
    fn world_vertices<const N: usize>(&mut self, vertices: [Vertex; N]) {
        match self.ground_budget.as_mut() {
            Some(b) => b.push(&mut self.verts, &vertices),
            None => self.verts.extend(vertices),
        }
    }
    pub fn at_vertex_limit(&self) -> bool {
        !self.room_for(3)
    }
    fn room_for(&self, count: usize) -> bool {
        self.vertex_budget
            .is_none_or(|limit| self.verts.len().saturating_add(count) <= limit)
    }
    fn snap(&self, v: f32) -> f32 {
        (v * self.scale).round() / self.scale
    }
    pub fn len(&self) -> u32 {
        self.verts.len() as u32
    }
    pub fn is_empty(&self) -> bool {
        self.verts.is_empty()
    }
    pub fn clear(&mut self) {
        self.verts.clear();
        if let Some(b) = self.ground_budget.as_mut() {
            b.clear();
        }
    }

    fn px(p: Vec2, c: Color) -> Vertex {
        Vertex {
            pos: [p.x, p.y, 0.0],
            color: c.0,
            ..Default::default()
        }
    }

    /// A triangle in pixels with a colour per corner.
    pub fn tri(&mut self, a: Vec2, b: Vec2, c: Vec2, ca: Color, cb: Color, cc: Color) {
        self.verts
            .extend([Self::px(a, ca), Self::px(b, cb), Self::px(c, cc)]);
    }

    /// A convex polygon in pixels.
    pub fn convex(&mut self, pts: &[Vec2], c: Color) {
        for k in 1..pts.len().saturating_sub(1) {
            self.tri(pts[0], pts[k], pts[k + 1], c, c, c);
        }
    }

    pub fn rect(&mut self, r: Rect, c: Color) {
        self.convex(
            &[
                Vec2::new(r.x, r.y),
                Vec2::new(r.right(), r.y),
                Vec2::new(r.right(), r.bottom()),
                Vec2::new(r.x, r.bottom()),
            ],
            c,
        );
    }

    /// A box with a vertical gradient, top to bottom.
    pub fn gradient(&mut self, r: Rect, top: Color, bottom: Color) {
        let (a, b, c, d) = (
            Vec2::new(r.x, r.y),
            Vec2::new(r.right(), r.y),
            Vec2::new(r.right(), r.bottom()),
            Vec2::new(r.x, r.bottom()),
        );
        self.tri(a, b, c, top, top, bottom);
        self.tri(a, c, d, top, bottom, bottom);
    }

    /// A box with a horizontal gradient, left to right.
    pub fn gradient_h(&mut self, r: Rect, left: Color, right: Color) {
        let (a, b, c, d) = (
            Vec2::new(r.x, r.y),
            Vec2::new(r.right(), r.y),
            Vec2::new(r.right(), r.bottom()),
            Vec2::new(r.x, r.bottom()),
        );
        self.tri(a, b, c, left, right, right);
        self.tri(a, c, d, left, right, left);
    }

    /// Half a physical pixel in the painter's units: how far a shape's edge fades out on
    /// either side of it. The game's interface is drawn without multisampling (over the
    /// game's picture, which a multisampled target would clear), so a polygon's edge alone
    /// was a hard staircase - jagged round corners, circles and rings, worst on a phone's
    /// dense screen where the steps of a 3x display were drawn at point size.
    fn feather(&self) -> f32 {
        0.5 / self.scale
    }

    /// A convex shape filled `col` inside `inner`, fading to nothing at `outer` (the same
    /// points moved out by a pixel), fanned from `m`.
    fn fill_feathered(
        &mut self,
        m: Vec2,
        inner: &[Vec2],
        outer: &[Vec2],
        col: impl Fn(Vec2) -> Color,
    ) {
        let n = inner.len().min(outer.len());
        let cm = col(m);
        for k in 0..n {
            let j = (k + 1) % n;
            self.tri(m, inner[k], inner[j], cm, col(inner[k]), col(inner[j]));
        }
        for k in 0..n {
            let j = (k + 1) % n;
            let (ci, cj) = (col(inner[k]), col(inner[j]));
            let (ok, oj) = (col(outer[k]).alpha(0.0), col(outer[j]).alpha(0.0));
            self.tri(inner[k], outer[k], outer[j], ci, ok, oj);
            self.tri(inner[k], outer[j], inner[j], ci, oj, cj);
        }
    }

    /// The points per corner of a rounded box with corners of `rad` units, at this
    /// painter's pixel density.
    fn corner_points(&self, r: Rect, radius: f32) -> usize {
        let rad = radius.min(r.w * 0.5).min(r.h * 0.5).max(0.0);
        quarter_segments((rad + self.feather()) * self.scale)
    }

    pub fn rounded(&mut self, r: Rect, radius: f32, c: Color) {
        self.rounded_with(r, radius, |_| c);
    }

    /// A rounded box shaded from `top` to `bottom`.
    pub fn rounded_gradient(&mut self, r: Rect, radius: f32, top: Color, bottom: Color) {
        let col = |p: Vec2| top.mix(bottom, ((p.y - r.y) / r.h.max(1.0)).clamp(0.0, 1.0));
        self.rounded_with(r, radius, col);
    }

    fn rounded_with(&mut self, r: Rect, radius: f32, col: impl Fn(Vec2) -> Color) {
        let h = self.feather();
        let m = r.center();
        if r.w <= 4.0 * h || r.h <= 4.0 * h {
            // (a hairline: no room for a fade inside it)
            let o = rounded_outline(r, radius);
            for k in 0..o.len() {
                let (a, b) = (o[k], o[(k + 1) % o.len()]);
                self.tri(m, a, b, col(m), col(a), col(b));
            }
            return;
        }
        let n = self.corner_points(r, radius);
        let inner = offset_outline(r, radius, -h, n);
        let outer = offset_outline(r, radius, h, n);
        self.fill_feathered(m, &inner, &outer, col);
    }

    /// The band between two outlines of the same number of points.
    fn band(&mut self, inner: &[Vec2], outer: &[Vec2], ci: Color, co: Color) {
        let n = inner.len().min(outer.len());
        for k in 0..n {
            let j = (k + 1) % n;
            self.tri(inner[k], outer[k], outer[j], ci, co, co);
            self.tri(inner[k], outer[j], inner[j], ci, co, ci);
        }
    }

    /// A rounded frame `t` pixels wide inside `r`, both its edges faded over a pixel. Its
    /// inner edge is the outer one moved in by `t` (the same corner centres), so the frame is
    /// as wide round the corners as along the sides.
    pub fn rounded_border(&mut self, r: Rect, radius: f32, t: f32, c: Color) {
        let h = self.feather();
        let n = self.corner_points(r, radius);
        let at = |d: f32| offset_outline(r, radius, d, n);
        if t >= 2.0 * h {
            let (out0, out1, in1, in0) = (at(h), at(-h), at(h - t), at(-h - t));
            self.band(&out1, &out0, c, c.alpha(0.0));
            self.band(&in1, &out1, c, c);
            self.band(&in0, &in1, c.alpha(0.0), c);
        } else {
            // (thinner than a pixel: a pixel-wide line as strong as the part it covers)
            let k = (t / (2.0 * h)).max(0.0);
            let mid = -t * 0.5;
            let (out0, line, in0) = (at(mid + h), at(mid), at(mid - h));
            self.band(&line, &out0, c.alpha(k), c.alpha(0.0));
            self.band(&in0, &line, c.alpha(0.0), c.alpha(k));
        }
    }

    /// A soft shadow under a rounded box: `c` inside, fading out over `blur` pixels.
    pub fn shadow(&mut self, r: Rect, radius: f32, blur: f32, c: Color) {
        let inner_r = r.inset(blur * 0.5);
        let outer_r = r.inset(-blur * 0.5);
        let rad_i = (radius - blur * 0.5).max(0.0);
        let inner = rounded_outline(inner_r, rad_i.max(blur * 0.25));
        let outer = rounded_outline(outer_r, rad_i.max(blur * 0.25) + blur);
        if inner.len() == outer.len() {
            self.band(&inner, &outer, c, c.alpha(0.0));
            let m = r.center();
            for k in 0..inner.len() {
                self.tri(m, inner[k], inner[(k + 1) % inner.len()], c, c, c);
            }
        } else {
            self.rounded(r, radius, c);
        }
    }

    pub fn circle(&mut self, center: Vec2, radius: f32, c: Color) {
        let h = self.feather();
        let n = (4 * quarter_segments((radius + h) * self.scale)).clamp(12, 128);
        let inner = circle_outline(center, radius - h, n);
        let outer = circle_outline(center, radius + h, n);
        self.fill_feathered(center, &inner, &outer, |_| c);
    }

    /// A ring between `r0` and `r1`, from angle `a0` to `a1` (radians, 0 = right,
    /// clockwise on screen) - a full circle for 0..TAU. Its round edges fade over a pixel.
    pub fn arc(&mut self, center: Vec2, r0: f32, r1: f32, a0: f32, a1: f32, c: Color) {
        let h = self.feather();
        let per_quarter = quarter_segments((r1 + h) * self.scale) as f32;
        let n = (((a1 - a0).abs() / std::f32::consts::FRAC_PI_2 * per_quarter).ceil() as usize)
            .clamp(6, 256);
        // the rings from the inside out, and how strong each is
        let (lo, hi) = (r0.min(r1), r0.max(r1));
        let rings: Vec<(f32, f32)> = if hi - lo >= 2.0 * h {
            vec![(lo - h, 0.0), (lo + h, 1.0), (hi - h, 1.0), (hi + h, 0.0)]
        } else {
            let mid = (lo + hi) * 0.5;
            let k = ((hi - lo) / (2.0 * h)).max(0.0);
            vec![(mid - h, 0.0), (mid, k), (mid + h, 0.0)]
        };
        for k in 0..n {
            let t0 = a0 + (a1 - a0) * k as f32 / n as f32;
            let t1 = a0 + (a1 - a0) * (k + 1) as f32 / n as f32;
            let (d0, d1) = (Vec2::new(t0.cos(), t0.sin()), Vec2::new(t1.cos(), t1.sin()));
            for w in rings.windows(2) {
                let ((ri, ki), (ro, ko)) = (w[0], w[1]);
                let (ri, ro) = (ri.max(0.0), ro.max(0.0));
                let (ci, co) = (c.alpha(ki), c.alpha(ko));
                let (i0, o0, i1, o1) = (
                    center + d0 * ri,
                    center + d0 * ro,
                    center + d1 * ri,
                    center + d1 * ro,
                );
                self.tri(i0, o0, o1, ci, co, co);
                self.tri(i0, o1, i1, ci, co, ci);
            }
        }
    }

    /// A line `w` pixels wide with round ends (one shape, its edge faded over a pixel).
    pub fn line(&mut self, a: Vec2, b: Vec2, w: f32, c: Color) {
        // (no width covers nothing: the fade alone would leave a pixel-wide fringe)
        if w <= 0.0 {
            return;
        }
        let h = self.feather();
        let d = (b - a).try_normalize().unwrap_or(Vec2::X);
        let nrm = Vec2::new(-d.y, d.x);
        let r = w * 0.5;
        let m = quarter_segments((r + h) * self.scale) * 2;
        let outline = |rr: f32| -> Vec<Vec2> {
            let mut pts = Vec::with_capacity(2 * (m + 1));
            for (end, sign) in [(b, 1.0f32), (a, -1.0)] {
                for k in 0..=m {
                    let t = std::f32::consts::PI * k as f32 / m as f32;
                    pts.push(end + (nrm * t.cos() - d * t.sin()) * -sign * rr);
                }
            }
            pts
        };
        let mid = (a + b) * 0.5;
        if w >= 2.0 * h {
            let (inner, outer) = (outline(r - h), outline(r + h));
            self.fill_feathered(mid, &inner, &outer, |_| c);
        } else {
            // (thinner than a pixel: a pixel-wide line as strong as the part it covers, as
            // `rounded_border` draws its hairline, not a full-strength one that adds weight)
            let k = w / (2.0 * h);
            let (inner, outer) = (outline(0.0), outline(h));
            self.fill_feathered(mid, &inner, &outer, |_| c.alpha(k));
        }
    }

    /// A sprite of the atlas with its top left at `at`, tinted `c`.
    pub fn sprite(&mut self, s: Sprite, at: Vec2, size: Vec2, c: Color) {
        let v = |p: Vec2, u: f32, w: f32| Vertex {
            pos: [p.x, p.y, 0.0],
            uv: [u, w],
            color: c.0,
            mode: [0.0, 1.0],
            ..Default::default()
        };
        let (a, b, cc, d) = (
            at,
            at + Vec2::new(size.x, 0.0),
            at + size,
            at + Vec2::new(0.0, size.y),
        );
        self.verts.extend([
            v(a, s.uv[0], s.uv[1]),
            v(b, s.uv[2], s.uv[1]),
            v(cc, s.uv[2], s.uv[3]),
            v(a, s.uv[0], s.uv[1]),
            v(cc, s.uv[2], s.uv[3]),
            v(d, s.uv[0], s.uv[3]),
        ]);
    }

    /// A sprite of the atlas centred on `center`, turned by `angle` (radians, clockwise on
    /// the screen), tinted `c`.
    pub fn sprite_turned(&mut self, s: Sprite, center: Vec2, size: Vec2, angle: f32, c: Color) {
        let (sin, cos) = angle.sin_cos();
        let at = |dx: f32, dy: f32| center + Vec2::new(dx * cos - dy * sin, dx * sin + dy * cos);
        let (hx, hy) = (size.x * 0.5, size.y * 0.5);
        let v = |p: Vec2, u: f32, w: f32| Vertex {
            pos: [p.x, p.y, 0.0],
            uv: [u, w],
            color: c.0,
            mode: [0.0, 1.0],
            ..Default::default()
        };
        let (a, b, cc, d) = (at(-hx, -hy), at(hx, -hy), at(hx, hy), at(-hx, hy));
        self.verts.extend([
            v(a, s.uv[0], s.uv[1]),
            v(b, s.uv[2], s.uv[1]),
            v(cc, s.uv[2], s.uv[3]),
            v(a, s.uv[0], s.uv[1]),
            v(cc, s.uv[2], s.uv[3]),
            v(d, s.uv[0], s.uv[3]),
        ]);
    }

    /// Text on the baseline at `at` (pixels): returns its width.
    #[allow(clippy::too_many_arguments)]
    pub fn text(
        &mut self,
        atlas: &mut Atlas,
        fonts: &Fonts,
        text: &str,
        px: f32,
        weight: Weight,
        at: Vec2,
        align: Align,
        c: Color,
    ) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        self.text_as_is(
            atlas,
            fonts,
            &crate::i18n::tr(text),
            px,
            weight,
            at,
            align,
            c,
        )
    }

    /// [`Painter::text`] of a text that is not the interface's own (a Lua plugin's): drawn as
    /// it is, not looked up in the translations (nor handed to the machine translation).
    #[allow(clippy::too_many_arguments)]
    pub fn text_as_is(
        &mut self,
        atlas: &mut Atlas,
        fonts: &Fonts,
        text: &str,
        px: f32,
        weight: Weight,
        at: Vec2,
        align: Align,
        c: Color,
    ) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        let k = self.scale;
        let s = atlas.text(fonts, text, px * k, weight);
        let pad = crate::text::PAD as f32 / k;
        let w = s.w / k - 2.0 * pad;
        let x = match align {
            Align::Left => at.x,
            Align::Center => at.x - w * 0.5,
            Align::Right => at.x - w,
        } - pad;
        // (whole physical pixels: text sampled between texels goes soft)
        let top = Vec2::new(self.snap(x), self.snap(at.y - s.ascent / k));
        self.sprite(s, top, Vec2::new(s.w / k, s.h / k), c);
        w
    }

    /// Text centred vertically in `r` (capitals centred), aligned as asked, cut with an
    /// ellipsis to fit.
    #[allow(clippy::too_many_arguments)]
    pub fn text_in(
        &mut self,
        atlas: &mut Atlas,
        fonts: &Fonts,
        text: &str,
        px: f32,
        weight: Weight,
        r: Rect,
        align: Align,
        c: Color,
    ) -> f32 {
        let text = crate::i18n::tr(text);
        let t = fonts.fit(&text, px, weight, r.w);
        let base = r.y + r.h * 0.5 + fonts.cap_height(px, weight) * 0.5;
        let x = match align {
            Align::Left => r.x,
            Align::Center => r.x + r.w * 0.5,
            Align::Right => r.right(),
        };
        self.text(atlas, fonts, &t, px, weight, Vec2::new(x, base), align, c)
    }

    /// An icon centred at `center`, `size` pixels.
    pub fn icon(&mut self, atlas: &mut Atlas, name: &str, center: Vec2, size: f32, c: Color) {
        let k = self.scale;
        let px = (size * k).round().max(4.0) as u32;
        if let Some(s) = atlas.icon(name, px) {
            let d = px as f32 / k;
            let at = Vec2::new(self.snap(center.x - d * 0.5), self.snap(center.y - d * 0.5));
            self.sprite(s, at, Vec2::splat(d), c);
        }
    }

    // --- world space -----------------------------------------------------------------

    fn wv(p: Vec3, ext: Vec2, w_m: f32, w_px: f32, c: Color) -> Vertex {
        Vertex {
            pos: p.to_array(),
            ext: ext.to_array(),
            width: [w_m, w_px],
            color: c.0,
            mode: [1.0, 0.0],
            ..Default::default()
        }
    }

    /// A band along `pts` (world), `w_m` metres wide but at least `w_px` pixels, with
    /// round ends when `caps`. Gentle bends are mitred; sharper ones get a round joint (a
    /// clamped mitre left notches in hairpins and turning loops).
    pub fn ribbon(&mut self, pts: &[Vec3], w_m: f32, w_px: f32, c: Color, caps: bool) {
        if !self.room_for(6) {
            return;
        }
        // (points closer than a centimetre make no direction)
        let mut clean: Vec<Vec3> = Vec::with_capacity(pts.len());
        for &q in pts {
            if clean
                .last()
                .map(|l: &Vec3| (q - *l).truncate().length_squared() > 1e-4)
                .unwrap_or(true)
            {
                clean.push(q);
            }
        }
        let pts = &clean[..];
        if pts.len() < 2 {
            return;
        }
        let (hm, hp) = (w_m * 0.5, w_px * 0.5);
        let dir = |a: Vec3, b: Vec3| (b - a).truncate().normalize_or_zero();
        let perp = |d: Vec2| Vec2::new(-d.y, d.x);
        let n = pts.len();
        // per point: the extrusion the segment ending there uses, and the one starting there
        let mut end_n = vec![Vec2::ZERO; n];
        let mut start_n = vec![Vec2::ZERO; n];
        let mut joints = Vec::new();
        for i in 0..n {
            let d0 = if i > 0 {
                dir(pts[i - 1], pts[i])
            } else {
                dir(pts[0], pts[1])
            };
            let d1 = if i + 1 < n {
                dir(pts[i], pts[i + 1])
            } else {
                d0
            };
            let (n0, n1) = (perp(d0), perp(d1));
            let cos = d0.dot(d1);
            if cos > 0.94 {
                // under 20 degrees: a mitre, at most 3 % longer
                let m = (n0 + n1).normalize_or(n1);
                let k = 1.0 / m.dot(n1).max(0.5);
                end_n[i] = m * k;
                start_n[i] = m * k;
            } else {
                end_n[i] = n0;
                start_n[i] = n1;
                joints.push((i, n0, n1));
            }
        }
        for i in 0..n - 1 {
            let (a, b) = (pts[i], pts[i + 1]);
            let (na, nb) = (start_n[i], end_n[i + 1]);
            let (a0, a1) = (Self::wv(a, na, hm, hp, c), Self::wv(a, -na, hm, hp, c));
            let (b0, b1) = (Self::wv(b, nb, hm, hp, c), Self::wv(b, -nb, hm, hp, c));
            if !self.room_for(6) {
                return;
            }
            self.world_vertices([a0, b0, b1, a0, b1, a1]);
        }
        // round joints: a fan on both sides from one segment's edge to the next one's
        for (i, n0, n1) in joints {
            let p = pts[i];
            for (from, to) in [(n0, n1), (-n0, -n1)] {
                let a0 = from.y.atan2(from.x);
                let mut da = to.y.atan2(to.x) - a0;
                if da > std::f32::consts::PI {
                    da -= std::f32::consts::TAU;
                } else if da < -std::f32::consts::PI {
                    da += std::f32::consts::TAU;
                }
                let steps = ((da.abs() / 0.35).ceil() as usize).clamp(1, 12);
                for k in 0..steps {
                    let t0 = a0 + da * k as f32 / steps as f32;
                    let t1 = a0 + da * (k + 1) as f32 / steps as f32;
                    if !self.room_for(3) {
                        return;
                    }
                    self.world_vertices([
                        Self::wv(p, Vec2::ZERO, hm, hp, c),
                        Self::wv(p, Vec2::new(t0.cos(), t0.sin()), hm, hp, c),
                        Self::wv(p, Vec2::new(t1.cos(), t1.sin()), hm, hp, c),
                    ]);
                }
            }
        }
        if caps {
            let first = dir(pts[0], pts[1]);
            let last = dir(pts[n - 2], pts[n - 1]);
            self.cap(pts[0], -first, hm, hp, c);
            self.cap(pts[n - 1], last, hm, hp, c);
        }
    }

    /// Text turned by `angle` (radians, clockwise on screen) about its centre `at`.
    #[allow(clippy::too_many_arguments)]
    pub fn text_rotated(
        &mut self,
        atlas: &mut Atlas,
        fonts: &Fonts,
        text: &str,
        px: f32,
        weight: Weight,
        at: Vec2,
        angle: f32,
        c: Color,
    ) -> Vec2 {
        let text = &*crate::i18n::tr(text);
        if text.is_empty() {
            return Vec2::ZERO;
        }
        let k = self.scale;
        let s = atlas.text(fonts, text, px * k, weight);
        let (w, h) = (s.w / k, s.h / k);
        let (sn, cs) = angle.sin_cos();
        let rot = |v: Vec2| at + Vec2::new(v.x * cs - v.y * sn, v.x * sn + v.y * cs);
        let v = |p: Vec2, u: f32, t: f32| Vertex {
            pos: [p.x, p.y, 0.0],
            uv: [u, t],
            color: c.0,
            mode: [0.0, 1.0],
            ..Default::default()
        };
        let (hw, hh) = (w * 0.5, h * 0.5);
        let (a, b, cc, d) = (
            rot(Vec2::new(-hw, -hh)),
            rot(Vec2::new(hw, -hh)),
            rot(Vec2::new(hw, hh)),
            rot(Vec2::new(-hw, hh)),
        );
        self.verts.extend([
            v(a, s.uv[0], s.uv[1]),
            v(b, s.uv[2], s.uv[1]),
            v(cc, s.uv[2], s.uv[3]),
            v(a, s.uv[0], s.uv[1]),
            v(cc, s.uv[2], s.uv[3]),
            v(d, s.uv[0], s.uv[3]),
        ]);
        Vec2::new(w, h)
    }

    /// A half disc at `p` bulging towards `d`.
    fn cap(&mut self, p: Vec3, d: Vec2, hm: f32, hp: f32, c: Color) {
        if !self.room_for(3) {
            return;
        }
        let n = 5;
        let base = d.y.atan2(d.x) - std::f32::consts::FRAC_PI_2;
        for k in 0..n {
            let a0 = base + std::f32::consts::PI * k as f32 / n as f32;
            let a1 = base + std::f32::consts::PI * (k + 1) as f32 / n as f32;
            if !self.room_for(3) {
                return;
            }
            self.world_vertices([
                Self::wv(p, Vec2::ZERO, hm, hp, c),
                Self::wv(p, Vec2::new(a0.cos(), a0.sin()), hm, hp, c),
                Self::wv(p, Vec2::new(a1.cos(), a1.sin()), hm, hp, c),
            ]);
        }
    }

    /// A disc on the ground: radius `r_m` metres but at least `r_px` pixels.
    pub fn world_disc(&mut self, p: Vec3, r_m: f32, r_px: f32, c: Color) {
        if !self.room_for(3) {
            return;
        }
        let n = 24;
        for k in 0..n {
            let a0 = std::f32::consts::TAU * k as f32 / n as f32;
            let a1 = std::f32::consts::TAU * (k + 1) as f32 / n as f32;
            if !self.room_for(3) {
                return;
            }
            self.world_vertices([
                Self::wv(p, Vec2::ZERO, r_m, r_px, c),
                Self::wv(p, Vec2::new(a0.cos(), a0.sin()), r_m, r_px, c),
                Self::wv(p, Vec2::new(a1.cos(), a1.sin()), r_m, r_px, c),
            ]);
        }
    }

    /// A flat shape standing on `p`: `shape` is its outline (convex, any unit), scaled by
    /// `s_m` metres but at least `s_px` pixels.
    pub fn world_shape(&mut self, p: Vec3, shape: &[Vec2], s_m: f32, s_px: f32, c: Color) {
        if !self.room_for(3) {
            return;
        }
        for k in 1..shape.len().saturating_sub(1) {
            if !self.room_for(3) {
                return;
            }
            self.world_vertices([
                Self::wv(p, shape[0], s_m, s_px, c),
                Self::wv(p, shape[k], s_m, s_px, c),
                Self::wv(p, shape[k + 1], s_m, s_px, c),
            ]);
        }
    }

    /// A triangle in the world at its own depth (a [`crate::Layer::depth`] layer: walls and
    /// roofs), one colour per corner.
    pub fn solid_tri(&mut self, a: Vec3, b: Vec3, c: Vec3, ca: Color, cb: Color, cc: Color) {
        if !self.room_for(3) {
            return;
        }
        let v = |p: Vec3, col: Color| Vertex {
            pos: p.to_array(),
            color: col.0,
            mode: [2.0, 0.0],
            ..Default::default()
        };
        self.world_vertices([v(a, ca), v(b, cb), v(c, cc)]);
    }

    /// A shadow triangle on the ground (see `Vertex::mode`): each corner a point and how far
    /// the shadow moves it (scaled with the layer's `height`).
    pub fn shadow_tri(&mut self, p: [(Vec2, Vec2); 3], col: Color) {
        if !self.room_for(3) {
            return;
        }
        let v = |(q, d): (Vec2, Vec2)| Vertex {
            pos: [q.x, q.y, 0.0],
            uv: d.to_array(),
            color: col.0,
            mode: [3.0, 0.0],
            ..Default::default()
        };
        self.world_vertices([v(p[0]), v(p[1]), v(p[2])]);
    }

    /// A world triangle grown by `w_px` pixels (at least `w_m` metres) all round: drawn
    /// under the same triangles at their own size, a seamless outline of any shape made of
    /// triangles (the casing of the roads' surfaces).
    pub fn grown_tri(&mut self, p: [Vec3; 3], w_m: f32, w_px: f32, c: Color) {
        if !self.room_for(3) {
            return;
        }
        let mut ext = [Vec2::ZERO; 3];
        for i in 0..3 {
            let (a, b, q) = (
                p[i].truncate(),
                p[(i + 1) % 3].truncate(),
                p[(i + 2) % 3].truncate(),
            );
            let (e1, e2) = ((a - b).normalize_or_zero(), (a - q).normalize_or_zero());
            let bis = (e1 + e2).normalize_or_zero();
            // (as far along the bisector as keeps both edges a whole width out; a sliver's
            // sharp corner is held to three widths)
            let s = (1.0 - e1.dot(bis).powi(2)).max(1e-4).sqrt();
            ext[i] = bis * (1.0 / s).min(3.0);
        }
        self.world_vertices(std::array::from_fn::<_, 3, _>(|i| {
            Self::wv(p[i], ext[i], w_m, w_px, c)
        }));
    }

    /// A convex polygon on the ground (world points).
    pub fn world_poly(&mut self, pts: &[Vec3], c: Color) {
        if !self.room_for(3) {
            return;
        }
        for k in 1..pts.len().saturating_sub(1) {
            if !self.room_for(3) {
                return;
            }
            self.world_vertices([
                Self::wv(pts[0], Vec2::ZERO, 0.0, 0.0, c),
                Self::wv(pts[k], Vec2::ZERO, 0.0, 0.0, c),
                Self::wv(pts[k + 1], Vec2::ZERO, 0.0, 0.0, c),
            ]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_world_geometry_never_exceeds_budget() {
        let mut p = Painter::with_vertex_budget(30);
        let c = Color::WHITE;
        let tri = [Vec3::ZERO, Vec3::X, Vec3::Y];
        for _ in 0..100 {
            p.world_poly(&tri, c);
            p.solid_tri(tri[0], tri[1], tri[2], c, c, c);
            p.shadow_tri([(Vec2::ZERO, Vec2::ZERO); 3], c);
            p.ribbon(&tri, 3.0, 3.0, c, true);
        }
        assert!(p.verts.len() <= 30);
        assert_eq!(p.verts.len() % 3, 0);
    }

    #[test]
    fn ordinary_painter_still_has_no_geometry_budget() {
        let mut p = Painter::new();
        let c = Color::WHITE;
        for _ in 0..100 {
            p.world_poly(&[Vec3::ZERO, Vec3::X, Vec3::Y], c);
        }
        assert_eq!(p.verts.len(), 300);
    }

    #[test]
    fn shapes_make_whole_triangles() {
        let mut p = Painter::new();
        p.rounded(Rect::new(0.0, 0.0, 100.0, 40.0), 8.0, Color::WHITE);
        p.shadow(
            Rect::new(0.0, 0.0, 100.0, 40.0),
            8.0,
            12.0,
            Color::BLACK.alpha(0.5),
        );
        p.rounded_border(Rect::new(0.0, 0.0, 100.0, 40.0), 8.0, 1.0, Color::WHITE);
        p.arc(Vec2::ZERO, 10.0, 12.0, 0.0, 3.0, Color::WHITE);
        p.ribbon(
            &[Vec3::ZERO, Vec3::X * 10.0, Vec3::new(10.0, 10.0, 0.0)],
            3.0,
            4.0,
            Color::WHITE,
            true,
        );
        assert_eq!(p.verts.len() % 3, 0);
        // a ribbon's corners are extruded both ways from the centre line
        let r: Vec<&Vertex> = p
            .verts
            .iter()
            .filter(|v| v.mode[0] == 1.0 && v.ext != [0.0, 0.0])
            .collect();
        assert!(r.iter().any(|v| v.ext[1] > 0.5) && r.iter().any(|v| v.ext[1] < -0.5));
    }

    #[test]
    fn rounded_edges_fade_over_one_physical_pixel() {
        // a 3x screen: the fade is a third of a point wide, centred on the edge
        let mut p = Painter::with_scale(3.0);
        let r = Rect::new(10.0, 20.0, 100.0, 40.0);
        p.rounded(r, 12.0, Color::WHITE);
        let h = 0.5 / 3.0;
        let (clear, solid): (Vec<&Vertex>, Vec<&Vertex>) =
            p.verts.iter().partition(|v| v.color[3] == 0.0);
        assert!(!clear.is_empty() && solid.iter().all(|v| v.color[3] == 1.0));
        let max_x = |vs: &[&Vertex]| vs.iter().map(|v| v.pos[0]).fold(f32::MIN, f32::max);
        let min_y = |vs: &[&Vertex]| vs.iter().map(|v| v.pos[1]).fold(f32::MAX, f32::min);
        assert!((max_x(&clear) - (r.right() + h)).abs() < 1e-4);
        assert!((max_x(&solid) - (r.right() - h)).abs() < 1e-4);
        assert!((min_y(&clear) - (r.y - h)).abs() < 1e-4);
        // every faded point is a pixel further out than its solid one, round the corners too
        let c = Vec2::new(r.right() - 12.0, r.y + 12.0);
        for v in &clear {
            let q = Vec2::new(v.pos[0], v.pos[1]);
            if q.x > c.x && q.y < c.y {
                assert!(((q - c).length() - (12.0 + h)).abs() < 1e-3);
            }
        }
        assert_eq!(p.verts.len() % 3, 0);
    }

    #[test]
    fn a_dense_screen_gets_rounder_corners() {
        let r = Rect::new(0.0, 0.0, 100.0, 40.0);
        let mut one = Painter::with_scale(1.0);
        one.rounded(r, 12.0, Color::WHITE);
        let mut three = Painter::with_scale(3.0);
        three.rounded(r, 12.0, Color::WHITE);
        assert!(three.verts.len() > one.verts.len());
        // the chords of a 36-pixel corner keep within a quarter pixel of the arc
        let n = quarter_segments(36.0);
        let sagitta = 36.0 * (1.0 - (std::f32::consts::FRAC_PI_4 / n as f32).cos());
        assert!(sagitta <= 0.25 + 1e-4, "{n} segments: {sagitta}");
    }

    #[test]
    fn a_border_keeps_its_width_and_a_hairline_its_weight() {
        let r = Rect::new(0.0, 0.0, 100.0, 40.0);
        let mut p = Painter::with_scale(2.0);
        p.rounded_border(r, 8.0, 1.0, Color::WHITE);
        // a point wide at 2x: two pixels, solid between the fades
        assert!(p.verts.iter().any(|v| v.color[3] == 1.0));
        assert!(
            p.verts
                .iter()
                .all(|v| v.pos[0] >= -0.25 - 1e-4 && v.pos[0] <= 100.25 + 1e-4)
        );
        let inner_most = p
            .verts
            .iter()
            .filter(|v| (v.pos[1] - 20.0).abs() <= 12.0 + 1e-4 && v.pos[0] < 50.0)
            .map(|v| v.pos[0])
            .fold(f32::MIN, f32::max);
        assert!((inner_most - 1.25).abs() < 1e-4, "{inner_most}");
        // half a pixel wide: a pixel's line at half strength
        let mut thin = Painter::with_scale(1.0);
        thin.rounded_border(r, 8.0, 0.5, Color::WHITE);
        let strongest = thin.verts.iter().map(|v| v.color[3]).fold(0.0, f32::max);
        assert!((strongest - 0.5).abs() < 1e-4);
    }

    #[test]
    fn circles_and_lines_fade_at_their_edge() {
        let mut p = Painter::with_scale(2.0);
        p.circle(Vec2::new(50.0, 50.0), 10.0, Color::WHITE);
        let far = p
            .verts
            .iter()
            .map(|v| (Vec2::new(v.pos[0], v.pos[1]) - Vec2::splat(50.0)).length())
            .fold(0.0, f32::max);
        assert!((far - 10.25).abs() < 1e-3);
        let mut l = Painter::with_scale(1.0);
        l.line(Vec2::ZERO, Vec2::new(10.0, 0.0), 4.0, Color::WHITE);
        assert!(l.verts.iter().any(|v| v.color[3] == 0.0));
        let reach = l.verts.iter().map(|v| v.pos[0]).fold(f32::MIN, f32::max);
        assert!((reach - 12.5).abs() < 1e-3);
        assert_eq!(l.verts.len() % 3, 0);
    }

    #[test]
    fn a_line_without_width_draws_nothing() {
        for scale in [1.0, 2.0, 3.0] {
            let mut p = Painter::with_scale(scale);
            p.line(Vec2::ZERO, Vec2::new(10.0, 0.0), 0.0, Color::WHITE);
            p.line(Vec2::ZERO, Vec2::new(10.0, 5.0), -1.0, Color::WHITE);
            assert!(p.verts.is_empty(), "{scale}x");
        }
    }

    #[test]
    fn a_subpixel_line_scales_its_coverage() {
        let strongest = |p: &Painter| p.verts.iter().map(|v| v.color[3]).fold(0.0, f32::max);
        let reach = |p: &Painter| p.verts.iter().map(|v| v.pos[1].abs()).fold(0.0, f32::max);
        // half a pixel wide: a pixel's line at half strength, no wider than that pixel
        let mut half = Painter::with_scale(1.0);
        half.line(Vec2::ZERO, Vec2::new(10.0, 0.0), 0.5, Color::WHITE);
        assert!((strongest(&half) - 0.5).abs() < 1e-4);
        assert!((reach(&half) - 0.5).abs() < 1e-4);
        // a quarter pixel on a 2x screen (0.125 points): a quarter strength
        let mut quarter = Painter::with_scale(2.0);
        quarter.line(
            Vec2::ZERO,
            Vec2::new(10.0, 0.0),
            0.125,
            Color::WHITE.alpha(0.8),
        );
        assert!((strongest(&quarter) - 0.2).abs() < 1e-4);
        assert!((reach(&quarter) - 0.25).abs() < 1e-4);
        assert_eq!(quarter.verts.len() % 3, 0);
        // thinner lines are weaker, and a full pixel is solid again
        let mut tenth = Painter::with_scale(1.0);
        tenth.line(Vec2::ZERO, Vec2::new(10.0, 0.0), 0.1, Color::WHITE);
        assert!(strongest(&tenth) < strongest(&half));
        let mut pixel = Painter::with_scale(1.0);
        pixel.line(Vec2::ZERO, Vec2::new(10.0, 0.0), 1.0, Color::WHITE);
        assert_eq!(strongest(&pixel), 1.0);
    }

    #[test]
    fn rects_split() {
        let r = Rect::new(10.0, 10.0, 100.0, 50.0);
        let (l, rest) = r.cut_left(30.0);
        assert_eq!((l.w, rest.x, rest.w), (30.0, 40.0, 70.0));
        assert!(r.contains(Vec2::new(50.0, 30.0)) && !r.contains(Vec2::new(5.0, 30.0)));
    }
}
