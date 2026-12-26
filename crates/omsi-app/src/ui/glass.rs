//! The thin glass look of the panels over the picture (`hud_style`).

use super::*;
use crate::perf_overlay::{Sample, graph_scale};

const EDGE: f32 = 14.0;
const TIMER_ICON: f32 = 16.0;
/// The delay's stopwatch and the gap after it.
const TIMER: f32 = 19.0;
const SPARK_EVERY: f32 = 0.1;
const SPARK_FRAMES: usize = 120;

/// The settings `hud_style` (glass or classic), `info_bar_detail` (the bar's second row) and
/// [`PLACE_KEYS`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HudLook {
    pub glass: bool,
    pub detailed: bool,
    pub places: [arrange::Place; 3],
}

impl Default for HudLook {
    fn default() -> Self {
        Self {
            glass: true,
            detailed: true,
            places: [None; 3],
        }
    }
}

impl HudLook {
    pub fn read(&mut self, key: &str, value: &str) {
        if let Some(k) = PLACE_KEYS.iter().position(|p| *p == key) {
            self.places[k] = arrange::read_place(value);
            return;
        }
        match key {
            "hud_style" => self.glass = !value.eq_ignore_ascii_case("classic"),
            _ => self.detailed = !value.eq_ignore_ascii_case("simple"),
        }
    }

    /// The glass look, which the touch controls do not have: they are laid out round the
    /// classic one.
    pub fn thin(&self) -> bool {
        self.glass && !crate::platform::touch_controls()
    }

    pub fn shown_places(&self, vr: bool) -> [arrange::Place; 3] {
        if vr || crate::platform::touch_controls() {
            [None; 3]
        } else {
            self.places
        }
    }
}

impl std::fmt::Display for HudLook {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let style = if self.glass { "glass" } else { "classic" };
        let detail = if self.detailed { "detailed" } else { "simple" };
        write!(f, "hud_style={style}\ninfo_bar_detail={detail}\n")?;
        let places = PLACE_KEYS.iter().zip(self.places);
        places
            .into_iter()
            .try_for_each(|(key, at)| writeln!(f, "{key}={}", place_text(at)))
    }
}

#[derive(Default)]
pub(super) struct Motion {
    moving: bool,
    calm: f32,
    fold: f32,
}

impl Motion {
    pub(super) fn step(&mut self, speed: f32, stop_distance: Option<f64>, dt: f32) {
        self.moving = speed > if self.moving { 3.0 } else { 12.0 };
        let near = stop_distance.is_some_and(|d| d < 150.0);
        let ease = |v: f32, on: bool| (v + (if on { dt } else { -dt }) / 0.4).clamp(0.0, 1.0);
        self.calm = ease(self.calm, self.moving);
        self.fold = ease(self.fold, self.moving && !near);
    }

    // (in sixteenths, as the texts fade: each step is a texture)
    fn opacity(&self) -> f32 {
        1.0 - (self.calm * 4.0).round() / 16.0
    }

    fn rows(&self, most: usize) -> usize {
        let most = most.max(1);
        1 + ((most - 1) as f32 * (1.0 - self.fold)).round() as usize
    }
}

#[derive(Default)]
pub(super) struct Spark {
    tex: Option<(TextureId, u32, u32)>,
    since: f32,
}

fn spark_pixels(
    frames: &std::collections::VecDeque<Sample>,
    w: u32,
    h: u32,
    rgb: [u8; 3],
) -> Vec<u8> {
    let mut rgba = [rgb[0], rgb[1], rgb[2], 0].repeat((w * h) as usize);
    let top = graph_scale(frames);
    let last: Vec<f32> = frames
        .iter()
        .rev()
        .take(SPARK_FRAMES)
        .map(|f| f.total)
        .collect();
    let at = |x: u32| {
        let back = ((w - 1 - x) as usize * SPARK_FRAMES) / w as usize;
        last.get(back)
            .map(|t| (h as f32 - 1.5) * (1.0 - (t / top).min(1.0)) + 0.75)
    };
    for x in 0..w {
        let Some(y) = at(x) else { continue };
        let before = x.checked_sub(1).and_then(at).unwrap_or(y);
        let (from, to) = (y.min(before) - 0.6, y.max(before) + 0.6);
        for row in 0..h {
            let cover = (to.min(row as f32 + 1.0) - from.max(row as f32)).clamp(0.0, 1.0);
            rgba[((row * w + x) * 4 + 3) as usize] = (cover * 200.0) as u8;
        }
    }
    rgba
}

struct Cell {
    sign: Option<Label>,
    limit: Option<TextureId>,
    timer: Option<TextureId>,
    text: Label,
    w: f32,
}

impl Ui {
    #[allow(clippy::too_many_arguments)]
    fn glass_text(
        &mut self,
        r: &Renderer,
        scene: &mut Scene,
        text: &str,
        px: u32,
        color: [u8; 4],
        x: f32,
        cy: f32,
        right: bool,
    ) -> f32 {
        let k = self.motion.opacity();
        let l = self.text.label_op(r, scene, text, px, hud::text(color), k);
        put(scene, &l, if right { x - l.w as f32 } else { x }, cy);
        l.w as f32
    }

    fn line_sign(&mut self, r: &Renderer, scene: &mut Scene, sign: &Label, x: f32, cy: f32, s: f32) {
        let k = self.motion.opacity();
        let w = sign_width(sign, s);
        let plate = [x, cy - 10.0 * s, x + w, cy + 10.0 * s];
        let color = hud::tint(hud::LINE, (255.0 * k) as u8);
        self.text.rounded(r, scene, plate, 4.0 * s, color);
        put(scene, sign, x + (w - sign.w as f32) * 0.5, cy);
    }

    fn timer(&mut self, r: &Renderer, scene: &mut Scene, c: [u8; 4], s: f32) -> Option<TextureId> {
        let c = hud::tint(c, (255.0 * self.motion.opacity()) as u8);
        self.text
            .icon(r, scene, "timer", (TIMER_ICON * s).round() as u32, c)
    }

    // (as wide whatever its digits, so that nothing moves with the seconds)
    fn still_width(&self, text: &str, px: u32) -> f32 {
        let zeros = text.replace(|c: char| c.is_ascii_digit(), "0");
        self.text.width_bold(&zeros, (px & !BOLD) as f32).ceil()
    }

    fn glass_plate(&mut self, r: &Renderer, scene: &mut Scene, rect: [f32; 4], s: f32) {
        let k = self.text.backdrop * self.motion.opacity();
        self.hud_card(r, scene, rect, hud::RADIUS * s, k, s);
    }

    pub(super) fn draw_glass_bar(
        &mut self,
        r: &Renderer,
        scene: &mut Scene,
        f: &Frame,
        info: &InfoBar,
        s: f32,
        size: f32,
    ) {
        let k = self.motion.opacity();
        let big = (14.0 * s).round() as u32;
        let small = (11.5 * s).round() as u32;
        let (gap, wide_gap, pad) = (12.0 * s, 16.0 * s, 14.0 * s);
        let mut cells = Vec::new();
        for item in &info.primary {
            let (text, px, color) = match item.style {
                InfoItemStyle::Route => {
                    let room = (320.0 * s).min(f.width * 0.3);
                    let end = clip_to(&self.text, &item.value, big as f32, room);
                    (end, big, self.hud.ink)
                }
                InfoItemStyle::Status => (
                    omsi_ui::tr(item.label).into_owned(),
                    big | BOLD,
                    self.hud.thin_delay(60.0),
                ),
                InfoItemStyle::Delay => {
                    let late = information_bar::delay_seconds(&item.value);
                    (item.value.clone(), big | BOLD, self.hud.thin_delay(late))
                }
                InfoItemStyle::SpeedLimit => (
                    item.value.clone(),
                    (10.5 * s).round() as u32 | BOLD,
                    [15, 15, 15, 255],
                ),
                _ => (item.value.clone(), big | BOLD, self.hud.ink),
            };
            let text = self
                .text
                .label_op(r, scene, &text, px, hud::text(color), k);
            let sign = item.badge.as_deref().map(|line| {
                let px = (12.5 * s).round() as u32 | BOLD;
                self.text
                    .label_op(r, scene, line, px, [255, 255, 255, 0], k)
            });
            let limit = (item.style == InfoItemStyle::SpeedLimit)
                .then(|| {
                    let px = (22.0 * s).round() as u32;
                    self.text.color_icon(r, scene, "speed_limit_sign", px)
                })
                .flatten();
            let timer = (item.style == InfoItemStyle::Delay)
                .then(|| self.timer(r, scene, color, s))
                .flatten();
            let w = match (&sign, limit) {
                (Some(sign), _) => sign_width(sign, s) + 8.0 * s + text.w as f32,
                (_, Some(_)) => 22.0 * s,
                _ if matches!(item.style, InfoItemStyle::Clock | InfoItemStyle::Delay) => {
                    let room = self.still_width(&item.value, big);
                    room.max(text.w as f32) + timer.map_or(0.0, |_| TIMER * s)
                }
                _ => text.w as f32,
            };
            cells.push(Cell {
                sign,
                limit,
                timer,
                text,
                w,
            });
        }
        let room = f.width - 24.0 * s - pad * 2.0;
        let mut details = Vec::new();
        let mut details_w = 0.0;
        for item in &info.secondary {
            let color = hud::text(self.hud.dim);
            let l = self.text.label_op(r, scene, &item.value, small, color, k);
            let next = details_w + if details.is_empty() { 0.0 } else { wide_gap } + l.w as f32;
            if next > room {
                break;
            }
            details_w = next;
            details.push(l);
        }
        let row_w = cells.iter().map(|c| c.w).sum::<f32>()
            + gap * cells.len().saturating_sub(1) as f32;
        let step = 8.0 * s;
        let w = ((row_w.max(details_w) + pad * 2.0) / step).ceil() * step;
        let h = (34.0 + if details.is_empty() { 0.0 } else { 18.0 }) * s;
        let own = (((f.width - w) * 0.5).max(0.0).round(), (EDGE * s).round());
        let (x, y) = Self::placed(f, 0, own, (w, h));
        let rect = [x, y, x + w, y + h];
        self.glass_plate(r, scene, rect, s);
        let cy = y + 17.0 * s;
        let mut at = x + (w - row_w) * 0.5;
        for c in &cells {
            if let Some(sign) = &c.sign {
                self.line_sign(r, scene, sign, at, cy, s);
            }
            if let Some(tex) = c.limit {
                let y0 = cy - 11.0 * s;
                scene
                    .overlays
                    .push((tex, [at, y0, at + 22.0 * s, y0 + 22.0 * s]));
                put(scene, &c.text, at + (c.w - c.text.w as f32) * 0.5, cy);
            } else if let Some(tex) = c.timer {
                put_timer(scene, tex, at, cy, s);
                put(scene, &c.text, at + TIMER * s, cy);
            } else if c.sign.is_none() {
                put(scene, &c.text, at, cy);
            } else {
                put(scene, &c.text, at + c.w - c.text.w as f32, cy);
            }
            at += c.w + gap;
        }
        let mut at = x + (w - details_w) * 0.5;
        for l in &details {
            put(scene, l, at, y + 39.0 * s);
            at += l.w as f32 + wide_gap;
        }
        self.info_rect = Some(rect);
        self.hud_grip(r, scene, 0, rect, size, f, s);
    }

    pub(super) fn draw_glass_perf(
        &mut self,
        r: &Renderer,
        scene: &mut Scene,
        f: &Frame,
        s0: f32,
        dt: f32,
    ) {
        self.perf_bottom = None;
        self.perf.free_graph(r, scene);
        let perf = f.perf.filter(|o| !o.frames.is_empty());
        if perf.is_none() {
            if let Some((tex, ..)) = self.spark.tex.take() {
                r.free_texture(scene, tex);
            }
        }
        let Some(head) = f.fps.as_deref().or(perf.map(|o| o.readout.head.as_str())) else {
            return;
        };
        let size = if perf.is_some() {
            self.shown_size(2, f.sizes[2])
        } else {
            1.0
        };
        let s = s0 * size;
        let alpha = (255.0 * self.motion.opacity()) as u8;
        let (big, small) = (
            (14.0 * s).round() as u32 | BOLD,
            (11.5 * s).round() as u32,
        );
        let (count, unit) = head.split_once(' ').unwrap_or((head, ""));
        let (ink, dim) = (
            hud::tint(self.hud.ink, alpha),
            hud::tint(self.hud.dim, alpha),
        );
        let count = self.perf_text(r, scene, 0, count, big, ink);
        let unit = self.perf_text(r, scene, 1, unit, small, dim);
        let spark = perf.map(|o| self.spark_texture(r, scene, &o.frames, s, dt));
        let brief = perf
            .filter(|_| self.motion.calm < 0.5)
            .map_or(&[][..], |o| &o.readout.brief);
        let lines: Vec<_> = brief
            .iter()
            .enumerate()
            .map(|(i, t)| self.perf_text(r, scene, 2 + i, t, small, dim))
            .collect();
        let spark_w = spark.map_or(0.0, |(_, w, _)| w as f32 + 10.0 * s);
        let row_w = spark_w + count.w + 2.0 * s + unit.w;
        let inner = lines.iter().map(|l| l.w).fold(row_w, f32::max);
        let step = 8.0 * s;
        let w = ((inner + 20.0 * s) / step).ceil() * step;
        let h = (28.0 + 17.0 * lines.len() as f32 + if lines.is_empty() { 0.0 } else { 4.0 }) * s;
        let own = (f.width - EDGE * s0 - w).round();
        let own = (own, self.below_info(own, own + w, EDGE * s0, s0).round());
        let (x0, y0) = Self::placed(f, 2, own, (w, h));
        let x1 = x0 + w;
        let rect = [x0, y0, x1, y0 + h];
        self.glass_plate(r, scene, rect, s);
        let cy = y0 + 14.0 * s;
        let mut x = x1 - 10.0 * s - row_w;
        if let Some((tex, w, h)) = spark {
            let (px, py) = (x.round(), (cy - h as f32 * 0.5).round());
            scene
                .overlays
                .push((tex, [px, py, px + w as f32, py + h as f32]));
        }
        x += spark_w;
        count.put(scene, x, cy);
        unit.put(scene, x + count.w + 2.0 * s, cy + s);
        for (i, l) in lines.iter().enumerate() {
            let cy = y0 + (36.0 + 17.0 * i as f32) * s;
            l.put(scene, x1 - 10.0 * s - l.w, cy);
        }
        self.perf_bottom = f.places[2].is_none().then_some(y0 + h);
        if perf.is_some() {
            self.hud_grip(r, scene, 2, rect, size, f, s);
        } else {
            self.grips[2] = Some((rect, 0.0, 1.0));
        }
    }

    fn spark_texture(
        &mut self,
        r: &Renderer,
        scene: &mut Scene,
        frames: &std::collections::VecDeque<Sample>,
        s: f32,
        dt: f32,
    ) -> (TextureId, u32, u32) {
        let (w, h) = ((96.0 * s).round() as u32, (14.0 * s).round().max(6.0) as u32);
        self.spark.since += dt;
        let kept = self.spark.tex.filter(|t| (t.1, t.2) == (w, h));
        if let Some(t) = kept.filter(|_| self.spark.since < SPARK_EVERY) {
            return t;
        }
        self.spark.since = 0.0;
        let [red, green, blue, _] = self.hud.ink;
        let image = omsi_texture::Image {
            width: w,
            height: h,
            rgba: spark_pixels(frames, w, h, [red, green, blue]),
            has_alpha: true,
        };
        if let Some(t) = kept {
            r.update_texture(scene, t.0, &image);
            return t;
        }
        if let Some((old, ..)) = self.spark.tex.take() {
            r.free_texture(scene, old);
        }
        let t = (r.add_texture(scene, &image, false), w, h);
        self.spark.tex = Some(t);
        t
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_glass_stops(
        &mut self,
        r: &Renderer,
        scene: &mut Scene,
        f: &Frame,
        t: &TimetableView,
        top: f32,
        beside: f32,
        s0: f32,
    ) {
        if t.rows.is_empty() {
            return;
        }
        let size = self.shown_size(1, f.sizes[1]);
        let s = s0 * size;
        let k = self.motion.opacity();
        let next = t.rows.iter().position(|row| row.state == 1);
        let next = next.unwrap_or(t.rows.len() - 1);
        let ahead = &t.rows[next..];
        let fit = (f.height * 0.6 / (25.0 * s)) as usize;
        let shown = self.motion.rows(ahead.len().min(6).min(fit));
        let open = self.motion.fold < 0.5;
        let after = t.next.as_ref().filter(|_| open && shown == ahead.len());
        // (the line, the terminus and the delay are the information bar's while it is there)
        let head = open && self.info_rect.is_none();
        let head_h = if head { 30.0 * s } else { 0.0 };
        let w = (272.0 * s).min(f.width * 0.42).round();
        let own = (f.width - w - EDGE * s0 - beside).max(EDGE * s0).round();
        let own = (own, self.below_info(own, own + w, top, s0).round());
        let rows = shown - 1 + after.is_some() as usize;
        let h = (16.0 * s + head_h + 30.0 * s + 25.0 * s * rows as f32).round();
        let (x, y) = Self::placed(f, 1, own, (w, h));
        let rect = [x, y, x + w, y + h];
        self.glass_plate(r, scene, rect, s);
        let (x0, x1) = (x + 13.0 * s, x + w - 13.0 * s);
        let px = (13.0 * s).round() as u32;
        if head {
            let cy = y + 8.0 * s + 14.0 * s;
            let mut at = x0;
            if !t.line.is_empty() {
                let bold = (12.5 * s).round() as u32 | BOLD;
                let sign = self
                    .text
                    .label_op(r, scene, &t.line, bold, [255, 255, 255, 0], k);
                self.line_sign(r, scene, &sign, at, cy, s);
                at += sign_width(&sign, s) + 8.0 * s;
            }
            let color = self.hud.thin_delay(t.delay as f32);
            let sign = if t.delay < 0.0 { "-" } else { "+" };
            let late = t.delay.abs() as i64;
            let delay = format!("{sign}{}:{:02}", late / 60, late % 60);
            let mut dw = self.still_width(&delay, px | BOLD);
            self.glass_text(r, scene, &delay, px | BOLD, color, x1 - dw, cy, false);
            if let Some(tex) = self.timer(r, scene, color, s) {
                dw += TIMER * s;
                put_timer(scene, tex, x1 - dw, cy, s);
            }
            let end = clip_to(&self.text, &t.terminus, px as f32, x1 - dw - 10.0 * s - at);
            self.glass_text(r, scene, &end, px, self.hud.dim, at, cy, false);
        }
        let first = y + 8.0 * s + head_h + 15.0 * s;
        let row_y = |i: usize| match i {
            0 => first,
            _ => first + (27.5 + 25.0 * (i - 1) as f32) * s,
        };
        let dot_x = x0 + 5.5 * s;
        if shown > 1 {
            let line = hud::tint(self.hud.ink, (90.0 * k) as u8);
            let line = self.text.solid(r, scene, line);
            let half = (0.75 * s).max(0.5);
            scene
                .overlays
                .push((line, [dot_x - half, first, dot_x + half, row_y(shown - 1)]));
        }
        let name_x = x0 + 20.0 * s;
        let late = t.delay > 59.0;
        for (i, row) in ahead.iter().take(shown).enumerate() {
            let cy = row_y(i);
            let planned = if row.dep.is_empty() {
                &row.arr
            } else {
                &row.dep
            };
            let expected = late && !row.expected.is_empty();
            let time = if expected { &row.expected } else { planned };
            let ink = if i == 0 { self.hud.ink } else { self.hud.dim };
            let color = if expected {
                self.hud.thin_delay(t.delay as f32)
            } else {
                ink
            };
            let px = if i == 0 {
                (15.0 * s).round() as u32 | BOLD
            } else {
                px
            };
            self.dot(r, scene, dot_x, cy, if i == 0 { 5.5 * s } else { 3.5 * s }, ink);
            if i == 0 {
                self.dot(r, scene, dot_x, cy, 3.5 * s, self.hud.accent);
            }
            let tw = self.glass_text(r, scene, time, px, color, x1, cy, true);
            let room = x1 - tw - 8.0 * s - name_x;
            let mut name = clip_to(&self.text, &row.name, (px & !BOLD) as f32, room);
            if i == 0 && self.text.width_bold(&name, (px & !BOLD) as f32) > room {
                name = clip_to(&self.text, &row.name, (px & !BOLD) as f32, room * 0.93);
            }
            self.glass_text(r, scene, &name, px, ink, name_x, cy, false);
        }
        if let Some((what, when)) = after {
            let cy = row_y(shown);
            let muted = self.hud.muted;
            let tw = self.glass_text(r, scene, when, px, muted, x1, cy, true);
            let room = x1 - tw - 8.0 * s - name_x;
            let what = clip_to(&self.text, &format!("› {what}"), px as f32, room);
            self.glass_text(r, scene, &what, px, muted, name_x, cy, false);
        }
        self.hud_grip(r, scene, 1, rect, size, f, s);
    }

    fn dot(&mut self, r: &Renderer, scene: &mut Scene, x: f32, y: f32, radius: f32, c: [u8; 4]) {
        let n = (radius * 2.0).round().max(3.0) as u32;
        let c = hud::tint(c, (255.0 * self.motion.opacity()) as u8);
        let tex = self
            .text
            .cached(r, scene, ("\u{0}dot", n, c), (n, n), || dot_pixels(n, c));
        let (x, y) = ((x - n as f32 * 0.5).round(), (y - n as f32 * 0.5).round());
        scene
            .overlays
            .push((tex, [x, y, x + n as f32, y + n as f32]));
    }
}

fn put_timer(scene: &mut Scene, tex: TextureId, x: f32, cy: f32, s: f32) {
    let n = (TIMER_ICON * s).round();
    let (x, y) = (x.round(), (cy - n * 0.5).round());
    scene.overlays.push((tex, [x, y, x + n, y + n]));
}

fn dot_pixels(n: u32, c: [u8; 4]) -> Vec<u8> {
    let half = n as f32 * 0.5;
    (0..n * n)
        .flat_map(|i| {
            let (x, y) = ((i % n) as f32 + 0.5 - half, (i / n) as f32 + 0.5 - half);
            let cover = (half - x.hypot(y) + 0.5).clamp(0.0, 1.0);
            [c[0], c[1], c[2], (c[3] as f32 * cover) as u8]
        })
        .collect()
}

fn sign_width(sign: &Label, s: f32) -> f32 {
    (sign.w as f32 + 10.0 * s).max(26.0 * s).round()
}

fn put(scene: &mut Scene, l: &Label, x: f32, cy: f32) {
    let (x, y) = (x.round(), (cy - l.h as f32 * 0.5).round());
    scene
        .overlays
        .push((l.tex, [x, y, x + l.w as f32, y + l.h as f32]));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_look_is_kept_between_sessions() {
        use crate::settings::Settings;
        let new = Settings::default().hud_look;
        assert!(new.glass && new.detailed);
        let chosen = Settings::from_text("hud_style=classic\ninfo_bar_detail=simple\n");
        let again = Settings::from_text(&chosen.to_text()).hud_look;
        assert!(!again.glass && !again.detailed);
    }

    #[test]
    fn the_stops_close_on_the_road_and_open_near_the_next_one() {
        let mut m = Motion::default();
        assert_eq!((m.rows(6), m.opacity()), (6, 1.0));
        m.step(8.0, None, 1.0);
        assert_eq!(m.rows(6), 6, "still pulling away");
        m.step(40.0, Some(600.0), 1.0);
        assert_eq!((m.rows(6), m.opacity()), (1, 0.75));
        m.step(8.0, Some(400.0), 1.0);
        assert_eq!(m.rows(6), 1, "slow traffic is still the road");
        m.step(40.0, Some(100.0), 1.0);
        assert_eq!((m.rows(6), m.opacity()), (6, 0.75));
        m.step(0.0, None, 1.0);
        assert_eq!((m.rows(6), m.opacity()), (6, 1.0));
        assert_eq!(m.rows(0), 1);
    }

    #[test]
    fn the_curve_rises_with_a_slow_frame() {
        let frame = |total| Sample {
            total,
            parts: [0.0; 8],
        };
        let mut frames: std::collections::VecDeque<_> =
            (0..SPARK_FRAMES).map(|_| frame(0.01)).collect();
        frames.push_back(frame(0.033));
        let px = spark_pixels(&frames, 96, 14, [255; 3]);
        let alpha = |x: usize, y: usize| px[(y * 96 + x) * 4 + 3];
        assert!(alpha(95, 1) > 0 && alpha(10, 1) == 0);
        assert!((8..12).any(|y| alpha(10, y) > 100));
    }
}
