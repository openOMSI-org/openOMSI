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
    let n = ((rad * 0.6) as usize).clamp(3, 12);
    rounded_outline_with_segments(r, radius, n)
}

fn rounded_outline_with_segments(r: Rect, radius: f32, n: usize) -> Vec<Vec2> {
    let rad = radius.min(r.w * 0.5).min(r.h * 0.5).max(0.0);
    if rad < 0.5 {
        return vec![
            Vec2::new(r.x, r.y),
            Vec2::new(r.right(), r.y),
            Vec2::new(r.right(), r.bottom()),
            Vec2::new(r.x, r.bottom()),
        ];
    }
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

    pub fn rounded(&mut self, r: Rect, radius: f32, c: Color) {
        let o = rounded_outline(r, radius);
        let m = r.center();
        for k in 0..o.len() {
            self.tri(m, o[k], o[(k + 1) % o.len()], c, c, c);
        }
    }

    /// A rounded box shaded from `top` to `bottom`.
    pub fn rounded_gradient(&mut self, r: Rect, radius: f32, top: Color, bottom: Color) {
        let o = rounded_outline(r, radius);
        let m = r.center();
        let col = |p: Vec2| top.mix(bottom, ((p.y - r.y) / r.h.max(1.0)).clamp(0.0, 1.0));
        for k in 0..o.len() {
            let (a, b) = (o[k], o[(k + 1) % o.len()]);
            self.tri(m, a, b, col(m), col(a), col(b));
        }
    }

    /// A rounded frame `t` pixels wide inside `r`.
    fn band(&mut self, inner: &[Vec2], outer: &[Vec2], ci: Color, co: Color) {
        let n = inner.len().min(outer.len());
        for k in 0..n {
            let j = (k + 1) % n;
            self.tri(inner[k], outer[k], outer[j], ci, co, co);
            self.tri(inner[k], outer[j], inner[j], ci, co, ci);
        }
    }

    pub fn rounded_border(&mut self, r: Rect, radius: f32, t: f32, c: Color) {
        if r.w <= 0.0 || r.h <= 0.0 || t <= 0.0 {
            return;
        }
        let half = Vec2::new(r.w, r.h) * 0.5;
        let rad = radius.min(half.x).min(half.y).max(0.0);
        let segments = (((std::f32::consts::PI / 4.0) / (1.0 - 0.5 / rad.max(1.0)).acos()).ceil()
            as usize)
            .clamp(4, 64);
        let sagitta = (rad + 2.0) * (1.0 - (std::f32::consts::PI / (4.0 * segments as f32)).cos());
        let pad = 1.0 + sagitta;
        let outer = Self::rounded_border_outline(r.inset(-pad), rad + pad, segments);
        let inner_rect = r.inset(t + pad);
        let center = r.center();
        let vertex = |pos: Vec2| Vertex {
            pos: [pos.x, pos.y, 0.0],
            ext: [rad, t],
            width: half.to_array(),
            uv: (pos - center).to_array(),
            color: c.0,
            mode: [4.0, 0.0],
        };
        let outer: Vec<_> = outer.into_iter().map(vertex).collect();
        if inner_rect.w <= 0.0 || inner_rect.h <= 0.0 {
            for i in 0..outer.len() {
                let j = (i + 1) % outer.len();
                self.verts.extend([vertex(center), outer[i], outer[j]]);
            }
            return;
        }
        let inner = Self::rounded_border_outline(inner_rect, (rad - t - pad).max(0.0), segments);
        for i in 0..outer.len() {
            let j = (i + 1) % outer.len();
            let (oi, oj, ii, ij) = (outer[i], outer[j], vertex(inner[i]), vertex(inner[j]));
            self.verts.extend([ii, oi, oj, ii, oj, ij]);
        }
    }

    /// Sample a rounded rectangle with a stable vertex count for an annular border mesh.
    fn rounded_border_outline(r: Rect, radius: f32, segments: usize) -> Vec<Vec2> {
        let rad = radius.min(r.w * 0.5).min(r.h * 0.5).max(0.0);
        let corners = [
            (Vec2::new(r.right() - rad, r.y + rad), -90.0f32),
            (Vec2::new(r.right() - rad, r.bottom() - rad), 0.0),
            (Vec2::new(r.x + rad, r.bottom() - rad), 90.0),
            (Vec2::new(r.x + rad, r.y + rad), 180.0),
        ];
        let mut out = Vec::with_capacity(4 * (segments + 1));
        for (center, start) in corners {
            for k in 0..=segments {
                let angle = (start + 90.0 * k as f32 / segments as f32).to_radians();
                out.push(center + Vec2::new(angle.cos(), angle.sin()) * rad);
            }
        }
        out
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
        let n = ((radius * 0.9) as usize).clamp(12, 72);
        for k in 0..n {
            let a0 = std::f32::consts::TAU * k as f32 / n as f32;
            let a1 = std::f32::consts::TAU * (k + 1) as f32 / n as f32;
            self.tri(
                center,
                center + Vec2::new(a0.cos(), a0.sin()) * radius,
                center + Vec2::new(a1.cos(), a1.sin()) * radius,
                c,
                c,
                c,
            );
        }
    }

    /// A ring between `r0` and `r1`, from angle `a0` to `a1` (radians, 0 = right,
    /// clockwise on screen) - a full circle for 0..TAU.
    pub fn arc(&mut self, center: Vec2, r0: f32, r1: f32, a0: f32, a1: f32, c: Color) {
        let n = (((a1 - a0).abs() * r1 * 0.35) as usize).clamp(6, 96);
        for k in 0..n {
            let t0 = a0 + (a1 - a0) * k as f32 / n as f32;
            let t1 = a0 + (a1 - a0) * (k + 1) as f32 / n as f32;
            let (d0, d1) = (Vec2::new(t0.cos(), t0.sin()), Vec2::new(t1.cos(), t1.sin()));
            let (i0, o0, i1, o1) = (
                center + d0 * r0,
                center + d0 * r1,
                center + d1 * r0,
                center + d1 * r1,
            );
            self.tri(i0, o0, o1, c, c, c);
            self.tri(i0, o1, i1, c, c, c);
        }
    }

    /// A line `w` pixels wide with round ends.
    pub fn line(&mut self, a: Vec2, b: Vec2, w: f32, c: Color) {
        let d = (b - a).normalize_or_zero();
        let n = Vec2::new(-d.y, d.x) * w * 0.5;
        self.convex(&[a + n, b + n, b - n, a - n], c);
        self.circle(a, w * 0.5, c);
        self.circle(b, w * 0.5, c);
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
    fn rects_split() {
        let r = Rect::new(10.0, 10.0, 100.0, 50.0);
        let (l, rest) = r.cut_left(30.0);
        assert_eq!((l.w, rest.x, rest.w), (30.0, 40.0, 70.0));
        assert!(r.contains(Vec2::new(50.0, 30.0)) && !r.contains(Vec2::new(5.0, 30.0)));
    }

    #[test]
    fn rounded_border_uses_perimeter_bounded_analytic_geometry() {
        let mut p = Painter::new();
        let rect = Rect::new(10.0, 20.0, 180.0, 64.0);
        p.rounded_border(rect, 10.0, 1.0, Color::WHITE);
        assert!(p.verts.len() > 6 && p.verts.len() < 1_000);
        assert!(p.verts.iter().all(|vertex| vertex.mode[0] == 4.0));
        let covered_area: f32 = p
            .verts
            .chunks_exact(3)
            .map(|triangle| {
                let a = Vec2::new(triangle[0].pos[0], triangle[0].pos[1]);
                let b = Vec2::new(triangle[1].pos[0], triangle[1].pos[1]);
                let c = Vec2::new(triangle[2].pos[0], triangle[2].pos[1]);
                (b - a).perp_dot(c - a).abs() * 0.5
            })
            .sum();
        assert!(covered_area < rect.w * rect.h * 0.5);
    }
}
