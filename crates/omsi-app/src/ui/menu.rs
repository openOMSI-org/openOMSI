//! The game menu and its lists, drawn with the launcher's look.

use super::*;

mod preview;
mod settings;

// ---------------------------------------------------------------------------------------
// the game menu and its lists: flat near-black greys and one amber accent, as the launcher

/// openOMSI's colour `c`, or the palette's in force (Light, a theme pack: `themes`) in its
/// place - for the inks as for the fills, so a text and what it is drawn on share one look.
fn own(c: [u8; 4], themed: impl Fn(omsi_ui::theme::Palette) -> omsi_ui::Color) -> [u8; 4] {
    let p = omsi_ui::theme::th();
    if p == omsi_ui::theme::Palette::OPENOMSI {
        c
    } else {
        omsi_ui::theme::rgba8(themed(p))
    }
}

/// How long a fade of the menu takes (a line lit, a switch turned over): a short moment.
pub(super) const FADE_SECS: f32 = 0.15;
pub(super) const BAR_SECS: f32 = 0.19;

// (the launcher's values, see `launcher/theme.rs`: neutral greys, no tint)
pub(super) fn panel() -> [u8; 4] {
    own([22, 22, 22, 255], |p| p.panel)
}
pub(super) fn panel_alt() -> [u8; 4] {
    own([31, 31, 31, 255], |p| p.field)
}
pub(super) fn border() -> [u8; 4] {
    own([255, 255, 255, 15], |p| p.edge)
}
pub(super) fn accent() -> [u8; 4] {
    own([232, 160, 48, 255], |p| p.accent)
}
pub(super) fn accent_soft() -> [u8; 4] {
    fade(self::accent(), 34.0 / 255.0)
}
pub(super) fn danger() -> [u8; 4] {
    own([222, 78, 68, 255], |p| p.danger)
}
/// A line under the mouse, and the line chosen: the launcher's `HOVER` and `SELECTED`, as
/// solid greys. (They were white at 6 % and 9 %, which the overlays blend in linear light:
/// on the 22-grey card that came out 73 and 92, twice as light as the launcher's 38 and 44.)
pub(super) fn lit() -> [u8; 4] {
    own([38, 38, 38, 255], |p| p.hover)
}
pub(super) fn selected() -> [u8; 4] {
    own([44, 44, 44, 255], |p| p.selected)
}
/// "End the session" under the mouse: the danger colour at 14 % on the card, solid.
pub(super) fn lit_danger() -> [u8; 4] {
    own([50, 30, 28, 255], |p| p.panel.mix(p.danger, 0.14))
}
/// A stepper's or a button's field: the launcher's `FIELD`.
pub(super) fn chip_fill() -> [u8; 4] {
    own([31, 31, 31, 255], |p| p.field)
}
/// A switch's track when off, a slider's empty track, their knob (the launcher's; a theme's
/// tracks are its text a little over its panel, as openOMSI's greys are on its own).
pub(super) fn track_off() -> [u8; 4] {
    own([62, 62, 62, 255], |p| p.panel.mix(p.text, 0.19))
}
pub(super) fn slider_track() -> [u8; 4] {
    own([58, 58, 58, 255], |p| p.panel.mix(p.text, 0.17))
}
pub(super) const KNOB: [u8; 4] = [240, 240, 240, 255];
/// A scroll bar's thumb, idle and with the mouse over its list (the launcher's white at
/// 10 % and 35 %; no track, no accent).
pub(super) fn thumb() -> [u8; 4] {
    own([255, 255, 255, 26], |p| p.text.alpha(0.10))
}
pub(super) fn thumb_hot() -> [u8; 4] {
    own([255, 255, 255, 90], |p| p.text.alpha(0.35))
}
/// The small capitals over a title (the launcher's section headings: 11 px, bold, dim).
pub(super) fn dim() -> [u8; 4] {
    txt(own([142, 142, 142, 0], |p| p.text_dim))
}
/// The accent's fill under the mouse, and the ink on it (the launcher's primary button).
pub(super) fn accent_hot() -> [u8; 4] {
    own([246, 182, 84, 255], |p| p.accent_hover)
}
pub(super) fn on_accent() -> [u8; 4] {
    txt(own([18, 14, 8, 0], |p| p.accent_ink))
}
/// Text colours (alpha 0: no outline on the flat panel).
pub(super) fn white() -> [u8; 4] {
    txt(own([236, 236, 236, 0], |p| p.text))
}
pub(super) fn soft() -> [u8; 4] {
    txt(own([200, 200, 200, 0], |p| p.text_soft))
}
pub(super) fn muted() -> [u8; 4] {
    txt(own([142, 142, 142, 0], |p| p.text_dim))
}
/// The accent as a text: lighter on a dark panel, darker on a light one.
pub(super) fn amber() -> [u8; 4] {
    txt(own([255, 200, 110, 0], |p| {
        if bright(p.panel) {
            p.accent.darken(0.2)
        } else {
            p.accent.lighten(0.35)
        }
    }))
}

/// Whether `c` is a light colour (the panel of a light look).
fn bright(c: omsi_ui::Color) -> bool {
    c.0[0] + c.0[1] + c.0[2] > 1.5
}

/// The ink of a greyed-out line and its small hint.
pub(super) fn off_ink() -> [u8; 4] {
    txt(own([96, 96, 96, 0], |p| p.text_faint))
}
pub(super) fn off_hint() -> [u8; 4] {
    self::off_ink()
}

/// The card's radius, a line's, and the inset of lines from the card's edge and of their
/// text from the line's edge (all times the scale).
pub(super) const CARD_R: f32 = 8.0;
pub(super) const ROW_R: f32 = 6.0;
pub(super) const PAD: f32 = 12.0;
pub(super) const TEXT_IN: f32 = 16.0;

/// `v` (0 to 1) in eighths.
pub(super) fn quant(v: f32) -> f32 {
    (v.clamp(0.0, 1.0) * 8.0).round() / 8.0
}

/// The colour `t` (0 to 1) of the way from `a` to `b`.
pub(super) fn mix(a: [u8; 4], b: [u8; 4], t: f32) -> [u8; 4] {
    let t = t.clamp(0.0, 1.0);
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    [m(a[0], b[0]), m(a[1], b[1]), m(a[2], b[2]), m(a[3], b[3])]
}

/// `c` with its opacity times `k` (0 to 1).
pub(super) fn fade(c: [u8; 4], k: f32) -> [u8; 4] {
    [
        c[0],
        c[1],
        c[2],
        (c[3] as f32 * k.clamp(0.0, 1.0)).round() as u8,
    ]
}

/// `c` as a text colour (no outline).
pub(super) fn txt(c: [u8; 4]) -> [u8; 4] {
    [c[0], c[1], c[2], 0]
}

/// The game menu's size: the screen's scale times the interface size (`Frame::ui_scale`, the
/// "Interface size" setting and the growth with tall windows, as the rest of the HUD has it),
/// held where the settings window (880 x 600 as designed) would no longer fit the window -
/// but never below the screen's scale alone, the size it always had.
pub(super) fn menu_scale(f: &Frame) -> f32 {
    menu_scale_for(f.scale, f.ui_scale, f.width, f.height, f.vr)
}

pub(super) fn menu_scale_for(scale: f32, ui_scale: f32, width: f32, height: f32, vr: bool) -> f32 {
    let base = scale.max(0.5);
    if vr {
        return base;
    }
    let fit = (width / (880.0 + 24.0)).min(height * 0.94 / 600.0);
    (base * ui_scale.max(0.5)).min(fit.max(base))
}

/// A list line `"<code>  <name>"` (a number, maybe padded in front, two spaces, a name): its
/// code and name.
pub(super) fn code_and_name(label: &str) -> Option<(&str, &str)> {
    let (code, name) = label.trim_start().split_once("  ")?;
    (!code.is_empty() && code.chars().all(|c| c.is_ascii_digit()) && !name.trim().is_empty())
        .then(|| (code, name.trim()))
}

/// The cursor is in `rect`.
pub(super) fn over_rect(c: (f32, f32), rect: [f32; 4]) -> bool {
    c.0 >= rect[0] && c.0 <= rect[2] && c.1 >= rect[1] && c.1 <= rect[3]
}

/// `text` clipped to `width` pixels in the bold weight (with "...").
pub(super) fn clip_bold(tc: &TextCache, text: &str, px: f32, width: f32) -> String {
    let text = &*omsi_ui::tr(text);
    if tc.width_bold(text, px) <= width {
        return text.to_string();
    }
    let mut out: String = text.chars().collect();
    while !out.is_empty() && tc.width_bold(&format!("{out}..."), px) > width {
        out.pop();
    }
    format!("{}...", out.trim_end())
}

/// The distance of the point (`px`, `py`) from the rounded rectangle at (`x0`, `y0`) of
/// `w` x `h` with corners of `rad`: negative inside.
pub(super) fn rr_dist(px: f32, py: f32, x0: f32, y0: f32, w: f32, h: f32, rad: f32) -> f32 {
    let (cx, cy) = (x0 + w * 0.5, y0 + h * 0.5);
    let qx = (px - cx).abs() - (w * 0.5 - rad);
    let qy = (py - cy).abs() - (h * 0.5 - rad);
    (qx.max(0.0) * qx.max(0.0) + qy.max(0.0) * qy.max(0.0)).sqrt() + qx.max(qy).min(0.0) - rad
}

/// A line that opens another list ends in dots: the text without them, and whether it did.
pub(super) fn strip_more(label: &str) -> (&str, bool) {
    match label
        .strip_suffix("...")
        .or_else(|| label.strip_suffix('…'))
    {
        Some(t) => (t.trim_end(), true),
        None => (label, false),
    }
}

impl Ui {
    /// `text` at `x`, its middle on `cy`; returns its width.
    pub(super) fn put(
        &mut self,
        r: &Renderer,
        scene: &mut Scene,
        text: &str,
        px: u32,
        color: [u8; 4],
        x: f32,
        cy: f32,
    ) -> f32 {
        let l = self.text.label(r, scene, text, px, color);
        let y = cy - l.h as f32 * 0.5;
        scene
            .overlays
            .push((l.tex, [x, y, x + l.w as f32, y + l.h as f32]));
        l.w as f32
    }

    /// The value that eases to `target` (a part of the menu changing its colour or place):
    /// each frame it goes `speed` per second of the way (exponentially). One value per `key`;
    /// the first time it is asked for it is there already.
    pub(super) fn ease(&mut self, key: (u8, &str, usize), target: f32, speed: f32) -> f32 {
        // (`speed`: the share of the whole way it goes in a second: it takes 1 / speed seconds)
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        key.hash(&mut h);
        let dt = self.anim_dt;
        let v = self.anim.entry(h.finish()).or_insert(target);
        let step = speed * dt;
        if (target - *v).abs() <= step {
            *v = target;
        } else if target > *v {
            *v += step;
        } else {
            *v -= step;
        }
        *v
    }

    /// `ease`, in eighths: a colour or a light that fades is a texture made once per step
    /// (a plate or a text of that colour), so a fade goes in a few steps, not in hundreds.
    pub(super) fn easeq(&mut self, key: (u8, &str, usize), target: f32, speed: f32) -> f32 {
        quant(self.ease(key, target, speed))
    }

    /// `text` ending at `right`, its middle on `cy`; returns its width.
    pub(super) fn put_right(
        &mut self,
        r: &Renderer,
        scene: &mut Scene,
        text: &str,
        px: u32,
        color: [u8; 4],
        right: f32,
        cy: f32,
    ) -> f32 {
        let l = self.text.label(r, scene, text, px, color);
        let y = cy - l.h as f32 * 0.5;
        scene
            .overlays
            .push((l.tex, [right - l.w as f32, y, right, y + l.h as f32]));
        l.w as f32
    }

    /// A scroll bar's thumb in `track` for `shown` of `n` lines from `first`, as the
    /// launcher's: no track, a thin white bar that lightens while the mouse is over its list
    /// (`hot`), at least 28 px long. Returns the rect drawn.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn thumb(
        &mut self,
        r: &Renderer,
        scene: &mut Scene,
        track: [f32; 4],
        first: usize,
        shown: usize,
        n: usize,
        hot: bool,
        s: f32,
    ) -> [f32; 4] {
        let th = track[3] - track[1];
        let n = n.max(1) as f32;
        let len = (th * shown as f32 / n).max((28.0 * s).min(th));
        let t0 =
            track[1] + (th - len) * (first as f32 / (n - shown as f32).max(1.0)).clamp(0.0, 1.0);
        let thumb = [track[0], t0, track[2], t0 + len];
        let a = self.easeq(
            (16, "thumb", track[0] as usize),
            if hot { 1.0 } else { 0.0 },
            1.0 / FADE_SECS,
        );
        self.text.rounded(
            r,
            scene,
            thumb,
            2.0 * s,
            mix(self::thumb(), self::thumb_hot(), a),
        );
        thumb
    }

    /// The accent bar at the left edge of a line, growing from its middle as `k` goes 0 to 1.
    pub(super) fn accent_bar(
        &mut self,
        r: &Renderer,
        scene: &mut Scene,
        rect: [f32; 4],
        k: f32,
        danger: bool,
        s: f32,
    ) {
        let full = (rect[3] - rect[1] - 20.0 * s).max(10.0 * s);
        let bh = full * (0.4 + 0.6 * k);
        let by = (rect[1] + rect[3]) * 0.5 - bh * 0.5;
        self.text.rounded(
            r,
            scene,
            [rect[0], by, rect[0] + 2.0 * s, by + bh],
            1.0 * s,
            fade(
                if danger {
                    self::danger()
                } else {
                    self::accent()
                },
                k,
            ),
        );
    }

    /// The header of the card at (`x`, `y`) of `w` wide: what the list is of, small and in
    /// capitals, the title large under it, a hairline under both. Its text starts where the
    /// text of the lines does. Returns the middle of the header.
    pub(super) fn menu_header(
        &mut self,
        r: &Renderer,
        scene: &mut Scene,
        x: f32,
        y: f32,
        w: f32,
        header_h: f32,
        title: &str,
        sub: &str,
        s: f32,
    ) -> f32 {
        let left = x + (PAD + TEXT_IN) * s;
        // (the game's name in the accent; the list names above are in capitals)
        // (as the launcher's section headings: small bold capitals, dim; the title bold)
        let eyebrow = if sub.is_empty() {
            "OPENOMSI".to_string()
        } else {
            sub.to_uppercase()
        };
        let room = w - (PAD + TEXT_IN) * 2.0 * s;
        let eyebrow = clip_bold(&self.text, &eyebrow, 11.0 * s, room);
        let e = self
            .text
            .label(r, scene, &eyebrow, (11.0 * s) as u32 | BOLD, self::dim());
        let title = clip_bold(&self.text, title, 22.0 * s, room);
        let t = self
            .text
            .label(r, scene, &title, (22.0 * s) as u32 | BOLD, self::white());
        let band = header_h - 6.0 * s;
        let top = y + (band - (e.h as f32 + t.h as f32 - 2.0 * s)) * 0.5;
        scene
            .overlays
            .push((e.tex, [left, top, left + e.w as f32, top + e.h as f32]));
        let ty = top + e.h as f32 - 2.0 * s;
        scene
            .overlays
            .push((t.tex, [left, ty, left + t.w as f32, ty + t.h as f32]));
        y + band * 0.5
    }

    /// A pill (`cap`: a key cap) of `fill` with `text` in it, ending at `right`; returns
    /// its left edge.
    pub(super) fn chip(
        &mut self,
        r: &Renderer,
        scene: &mut Scene,
        text: &str,
        px: u32,
        color: [u8; 4],
        fill: [u8; 4],
        cap: bool,
        right: f32,
        cy: f32,
        s: f32,
    ) -> f32 {
        let l = self.text.label(r, scene, text, px, color);
        let (cw, ch) = (l.w as f32 + 18.0 * s, l.h as f32 + 6.0 * s);
        let x0 = right - cw;
        if cap {
            // (a key cap: a fine light edge round it)
            self.text.rounded(
                r,
                scene,
                [
                    x0 - 1.0,
                    cy - ch * 0.5 - 1.0,
                    right + 1.0,
                    cy + ch * 0.5 + 1.0,
                ],
                5.0 * s,
                own([96, 96, 96, 255], |p| p.text_faint),
            );
        }
        self.text.rounded(
            r,
            scene,
            [x0, cy - ch * 0.5, right, cy + ch * 0.5],
            if cap { 4.0 * s } else { ROW_R * s },
            fill,
        );
        let (tx, ty) = (x0 + 9.0 * s, cy - l.h as f32 * 0.5);
        scene
            .overlays
            .push((l.tex, [tx, ty, tx + l.w as f32, ty + l.h as f32]));
        x0
    }

    /// The game menu and its lists (options, lines, tours ...): a card in the middle of a
    /// dimmed picture. Options are settings lines with switches and values; lines and tours
    /// are bigger lines with the timetable of the chosen one beside them.
    /// The graphics popup over the menu card (the headset's interface), registering `popup_rects`.
    pub(super) fn draw_graphics_popup(&mut self, r: &Renderer, scene: &mut Scene, f: &Frame) {
        let Some(apply) = f.graphics_popup else {
            return;
        };
        let s = menu_scale(f);
        let w = (480.0 * s).min((f.width - 24.0 * s).max(200.0 * s));
        let h = 120.0 * s;
        let x = ((f.width - w) * 0.5).round();
        let y = ((f.height - h) * 0.5).round();
        let dim = self.text.plate(r, scene, 6);
        scene.overlays.push((dim, [0.0, 0.0, f.width, f.height]));
        self.text.shadow(
            r,
            scene,
            [x, y, x + w, y + h],
            CARD_R * s,
            28.0 * s,
            10.0 * s,
            110,
        );
        self.text.rounded(
            r,
            scene,
            [x - 1.0, y - 1.0, x + w + 1.0, y + h + 1.0],
            (CARD_R + 1.0) * s,
            self::border(),
        );
        self.text
            .rounded(r, scene, [x, y, x + w, y + h], CARD_R * s, self::panel());
        let title = self.text.label(
            r,
            scene,
            &omsi_ui::tr("Apply graphics changes?"),
            (17.0 * s) as u32 | BOLD,
            self::white(),
        );
        scene.overlays.push((
            title.tex,
            [
                x + 18.0 * s,
                y + 18.0 * s,
                x + 18.0 * s + title.w as f32,
                y + 18.0 * s + title.h as f32,
            ],
        ));
        let by = y + 60.0 * s;
        let bh = 42.0 * s;
        let bw = (w - 48.0 * s) / 3.0;
        self.popup_rects.clear();
        for (i, (label, choice)) in [
            ("Back", None),
            ("Cancel changes", Some(false)),
            ("Apply now", Some(true)),
        ]
        .into_iter()
        .enumerate()
        {
            let rect = [
                x + 18.0 * s + (bw + 6.0 * s) * i as f32,
                by,
                x + 18.0 * s + (bw + 6.0 * s) * i as f32 + bw,
                by + bh,
            ];
            let chosen = choice == Some(apply);
            let hot = over_rect(f.cursor, rect);
            let fill = match (choice, chosen) {
                (Some(true), true) => self::accent(),
                (Some(true), false) if hot => self::accent_hot(),
                (Some(false), true) => self::danger(),
                _ if hot => self::lit(),
                _ => self::chip_fill(),
            };
            let ink = match (choice, chosen, hot) {
                (Some(true), true, _) | (Some(true), _, true) => self::on_accent(),
                _ => self::white(),
            };
            self.text.rounded(r, scene, rect, ROW_R * s, fill);
            let l = self
                .text
                .label(r, scene, &omsi_ui::tr(label), (14.0 * s) as u32 | BOLD, ink);
            let tx = rect[0] + (bw - l.w as f32) * 0.5;
            let ty = by + (bh - l.h as f32) * 0.5;
            scene
                .overlays
                .push((l.tex, [tx, ty, tx + l.w as f32, ty + l.h as f32]));
            self.popup_rects.push((rect, choice));
        }
    }

    pub(super) fn draw_menu(&mut self, r: &Renderer, scene: &mut Scene, f: &Frame) {
        self.popup_rects.clear();
        self.menu_rects.clear();
        self.menu_ctl.clear();
        self.menu_side.clear();
        self.menu_pane.clear();
        self.menu_pane_start = 0;
        self.menu_pane_go = None;
        self.menu_pane_box = None;
        self.menu_pane_scroll = None;
        self.menu_time.clear();
        self.menu_scroll_thumb = None;
        self.menu_scroll_track = None;
        self.dd_rects.clear();
        self.dd_scroll = None;
        let overlay_start = scene.overlays.len();
        let Some((sel, items)) = f.menu else {
            self.menu_overlay_range = overlay_start..overlay_start;
            self.anim.clear();
            return;
        };
        // a settings window has its own layout
        if f.menu_kind == MenuKind::Options && f.menu_tabs.is_some() {
            self.draw_settings(r, scene, f, sel, items);
            self.menu_overlay_range = overlay_start..scene.overlays.len();
            return;
        }
        // the pause menu itself: the launcher's rail (not in a headset, whose menu is a card)
        if f.menu_kind == MenuKind::Game && f.menu_head.is_none() && !f.vr {
            self.draw_game_menu(r, scene, f, sel, items);
            self.menu_overlay_range = overlay_start..scene.overlays.len();
            return;
        }
        let s = menu_scale(f);
        let kind = f.menu_kind;
        // the picture dimmed behind the menu (the first overlay: the headset's menu takes it
        // for the backdrop)
        let dim = self.text.plate(r, scene, 6);
        let sep = self.text.plate(r, scene, 9);
        scene.overlays.push((dim, [0.0, 0.0, f.width, f.height]));
        // key hints only where there is a keyboard
        let keys = !f.vr && !crate::platform::touch_controls();
        // the timetable beside the list, where the window is wide enough
        // VR uses the same timetable pane and hit rectangles as the desktop:
        // hiding it also removes trip-time selection and the start-trip button.
        let preview = f.menu_preview.as_ref().filter(|_| f.width >= 760.0 * s);
        let timetable_kind = matches!(kind, MenuKind::Lines | MenuKind::Tours);
        let pane_w = if preview.is_some() {
            (if timetable_kind { 320.0 } else { 340.0 }) * s
        } else {
            0.0
        };
        let want = if timetable_kind { 360.0 * s } else { 380.0 * s };
        let w = (want + pane_w).min(f.width - 24.0 * s).max(200.0 * s);
        let list_w = w - pane_w;
        let header_h = 72.0 * s;
        let pad = PAD * s;
        let tin = TEXT_IN * s;
        // as many lines as fit at a readable height; a longer menu scrolls (the wheel, the
        // arrow keys), the chosen line kept in view
        // (lines and tours: a card of one fixed height, a share of the screen's)
        // "Back" of lines, tours and the other lists stands alone under the list (not a line of
        // it: no scrolling down to it), and their card keeps one size
        let back_txt = omsi_ui::tr("Back").into_owned();
        let back_footer = (timetable_kind || kind == MenuKind::List)
            && items
                .last()
                .is_some_and(|&(id, l)| id == "back" && l == back_txt.as_str());
        let nl = items.len() - back_footer as usize;
        let foot_h = if back_footer { 48.0 * s } else { 0.0 };
        let fixed_h =
            matches!(kind, MenuKind::Lines | MenuKind::Tours | MenuKind::List).then(|| {
                if f.vr {
                    f.height * 0.60
                } else {
                    (520.0 * s).min(f.height * 0.94)
                }
            });
        let room = match fixed_h {
            Some(fh) => fh - header_h - pad - foot_h,
            None => f.height * (if f.vr { 0.60 } else { 0.92 }) - header_h - pad - 8.0 * s,
        };
        let base = match (f.vr, kind) {
            (true, _) => 40.0,
            (_, MenuKind::Lines) => 44.0,
            (_, MenuKind::Tours) => 40.0,
            _ => 42.0,
        } * s;
        let row_h = base.min(room / nl.max(1) as f32).max(34.0 * s);
        let rows = ((room / row_h).floor() as usize).clamp(1, nl.max(1));
        let sel_l = sel.min(nl.saturating_sub(1));
        let start = match (nl > rows, f.menu_top) {
            (false, _) => 0,
            (true, Some(top)) => (top.max(0.0).round() as usize).min(nl - rows),
            (true, None) => sel_l.saturating_sub(rows / 2).min(nl - rows),
        };
        self.menu_start = start;
        self.menu_rows = rows;
        self.menu_row_h = row_h;
        let px = (((if timetable_kind { 14.0 } else { 16.0 }) * s).min(row_h * 0.45)) as u32;
        let mut h = header_h + row_h * rows as f32 + pad + foot_h;
        if let Some(fh) = fixed_h {
            // (lines and tours: one size, whatever the list holds, like the settings window)
            h = fh;
        } else if preview.is_some() {
            h = h.max((420.0 * s).min(f.height * 0.92));
        }
        let x = ((f.width - w) * 0.5).round();
        let y = ((f.height - h) * 0.5).round();
        let list_r = x + list_w;
        let radius = CARD_R * s;
        // the card: a soft shadow, a 1 px hairline round it, the flat panel
        self.text.shadow(
            r,
            scene,
            [x, y, x + w, y + h],
            radius,
            28.0 * s,
            10.0 * s,
            110,
        );
        self.text.rounded(
            r,
            scene,
            [x - 1.0, y - 1.0, x + w + 1.0, y + h + 1.0],
            radius + 1.0,
            self::border(),
        );
        self.text
            .rounded(r, scene, [x, y, x + w, y + h], radius, self::panel());
        // the header: what the list is of (or the game's name), and the title
        let (title, sub): (String, String) = match f.menu_head.as_ref() {
            Some((t, u)) => (t.clone(), u.clone()),
            None => {
                let t = if f.paused { "Paused" } else { "Menu" };
                (t.to_string(), String::new())
            }
        };
        self.menu_header(r, scene, x, y, w, header_h, &title, &sub, s);
        // the scroll bar: where the lines shown lie in the whole menu
        let scrolls = nl > rows;
        if scrolls {
            let top = y + header_h;
            let track = [
                list_r - 12.0 * s,
                top,
                list_r - 8.0 * s,
                top + row_h * rows as f32 - 4.0 * s,
            ];
            self.menu_scroll_track = Some(track);
            let hot = over_rect(f.cursor, [x, y, list_r, y + h]);
            let thumb = self.thumb(r, scene, track, start, rows, nl, hot, s);
            // (a wider grip than the drawn thumb: three pixels are hard to hit)
            self.menu_scroll_thumb =
                Some([thumb[0] - 6.0 * s, thumb[1], thumb[2] + 6.0 * s, thumb[3]]);
        }
        // (the line under the mouse is the one lit; the keyboard's choice only while the
        // mouse is off the lines - both lit at once read as two choices)
        let over = |rect: [f32; 4]| {
            f.cursor.0 >= rect[0]
                && f.cursor.0 <= rect[2]
                && f.cursor.1 >= rect[1]
                && f.cursor.1 <= rect[3]
        };
        // (the whole list: in the gaps between the lines the keyboard's choice, the top line,
        // lit up for a moment as the mouse went down the list)
        let any_hovered = over([x, y, list_r, y + h]);
        let right = list_r - if scrolls { 20.0 * s } else { pad };
        self.draw_menu_rows(
            r, scene, f, sep, kind, sel, items, nl, start, rows, x, y, h, header_h, row_h, right,
            pad, tin, px, list_r, keys, s, &back_txt,
        );
        if back_footer {
            // ("Back" pinned to the bottom of the list: the rects of the lines
            // out of view are empty ones, so that a rect stays at the index of its line)
            let bk = items.len() - 1;
            let fr = [x + pad, y + h - pad - 36.0 * s, right, y + h - pad];
            let lit = over(fr) || (sel == bk && f.menu_kbd && !any_hovered);
            let glow = self.easeq(
                (7, "back", bk),
                if lit { 1.0 } else { 0.0 },
                1.0 / FADE_SECS,
            );
            self.text.rounded(
                r,
                scene,
                fr,
                ROW_R * s,
                fade(self::lit(), 0.55 + 0.45 * glow),
            );
            if glow > 0.0 {
                self.accent_bar(r, scene, fr, glow, false, s);
            }
            let (text, _) = strip_more(back_txt.as_str());
            self.put(
                r,
                scene,
                &format!("‹  {text}"),
                px,
                mix(self::soft(), self::white(), glow),
                fr[0] + tin,
                (fr[1] + fr[3]) * 0.5,
            );
            while self.menu_rects.len() < bk - start {
                self.menu_rects.push([-1.0e9; 4]);
            }
            self.menu_rects.push(fr);
        }
        // the timetable of the chosen line or tour, beside the list
        if let Some(p) = preview {
            self.draw_menu_preview(r, scene, f, p, sep, [x, y, w, h], list_r, header_h, s);
        }
        self.menu_overlay_range = overlay_start..scene.overlays.len();
    }

    /// The menu's lines, lit and labelled: a timetable line on its sign, a list's codes
    /// in a column, a tour by its number, the rest plain - a line that opens a list gets
    /// its arrow, "Resume" the key for it.
    #[allow(clippy::too_many_arguments)]
    fn draw_menu_rows(
        &mut self,
        r: &Renderer,
        scene: &mut Scene,
        f: &Frame,
        sep: TextureId,
        kind: MenuKind,
        sel: usize,
        items: &[(&str, &str)],
        nl: usize,
        start: usize,
        rows: usize,
        x: f32,
        y: f32,
        h: f32,
        header_h: f32,
        row_h: f32,
        right: f32,
        pad: f32,
        tin: f32,
        px: u32,
        list_r: f32,
        keys: bool,
        s: f32,
        back_txt: &str,
    ) {
        let over = |rect: [f32; 4]| {
            f.cursor.0 >= rect[0]
                && f.cursor.0 <= rect[2]
                && f.cursor.1 >= rect[1]
                && f.cursor.1 <= rect[3]
        };
        let any_hovered = over([x, y, list_r, y + h]);
        let line_pre = format!("{} ", omsi_ui::tr("Line"));
        let tour_pre = format!("{} ", omsi_ui::tr("Tour"));
        // (all line signs as wide as the widest, so that the texts after them line up)
        let mut sign_w = 48.0 * s;
        if kind == MenuKind::Lines {
            for &(_, label) in items.iter() {
                if let Some(n) = label
                    .strip_prefix(line_pre.as_str())
                    .and_then(|rest| rest.rsplit_once("  ("))
                    .map(|(n, _)| n)
                {
                    sign_w = sign_w.max(self.text.width(n, 15.0 * s) + 22.0 * s);
                }
            }
        }
        // (a list of codes and names - the destinations, `"{code:>3}  {name}"` - in two
        // columns: the codes right-aligned in one as wide as the widest, the names after it.
        // Padded with spaces, the proportional font left them ragged.)
        let mut code_w = 0.0f32;
        if kind == MenuKind::List {
            for &(_, label) in items[..nl].iter() {
                if let Some((c, _)) = code_and_name(label) {
                    code_w = code_w.max(self.text.width(c, px as f32));
                }
            }
        }
        for (k, &(id, label)) in items[..nl].iter().enumerate().skip(start).take(rows) {
            let ry = y + header_h + row_h * (k - start) as f32;
            let gap = 4.0 * s;
            let rect = [x + pad, ry, right, ry + row_h - gap];
            // (a greyed-out line is never lit: not by the mouse, not by the keyboard)
            let off = kind == MenuKind::Game && f.menu_disabled.contains(&id);
            let lit = !off && (over(rect) || (k == sel && f.menu_kbd && !any_hovered));
            let danger = id == "quit";
            let is_back = id == "back" && label == back_txt;
            // a thin line between the groups: the everyday lines apart from the rarer ones
            // (none in the other lists: "Back" there stands apart under them, without a line)
            let apart = k > start
                && match kind {
                    MenuKind::Game => matches!(id, "save" | "admin" | "quit"),
                    MenuKind::Lines => id == "free",
                    _ => false,
                };
            if apart {
                let sy = (ry - 2.0 * s).round();
                scene
                    .overlays
                    .push((sep, [x + pad + tin, sy, right - tin, sy + 1.0]));
            }
            // (the light of the line eases in and out)
            let glow = self.easeq((7, id, k), if lit { 1.0 } else { 0.0 }, 1.0 / FADE_SECS);
            // (the tour chosen stays marked, whatever the mouse is over)
            let active = kind == MenuKind::Tours && k == sel && !is_back;
            let a_act = self.easeq((14, id, k), if active { 1.0 } else { 0.0 }, 1.0 / FADE_SECS);
            let bar = self.easeq(
                (8, id, k),
                if lit || active { 1.0 } else { 0.0 },
                1.0 / BAR_SECS,
            );
            if a_act > 0.0 {
                self.text
                    .rounded(r, scene, rect, ROW_R * s, fade(self::selected(), a_act));
            }
            if glow > 0.0 {
                self.text.rounded(
                    r,
                    scene,
                    rect,
                    ROW_R * s,
                    fade(
                        if danger {
                            self::lit_danger()
                        } else {
                            self::lit()
                        },
                        glow,
                    ),
                );
            }
            if bar > 0.0 {
                // the accent bar at the left edge of the lit line, growing from its middle
                self.accent_bar(r, scene, rect, bar, danger, s);
            }
            let ink = if off {
                self::off_ink()
            } else {
                if danger {
                    mix(
                        txt(own([232, 138, 128, 0], |p| p.danger)),
                        txt(own([255, 176, 166, 0], |p| p.danger_2)),
                        glow,
                    )
                } else {
                    mix(self::soft(), self::white(), glow.max(a_act))
                }
            };
            let cy = (rect[1] + rect[3]) * 0.5;
            let lx = rect[0] + tin;
            let rx = rect[2] - tin;
            let mut done = false;
            match kind {
                // a line of the timetable: its number on a solid sign, like a line sign on a bus
                MenuKind::Lines => {
                    let parsed = label
                        .strip_prefix(line_pre.as_str())
                        .and_then(|rest| rest.rsplit_once("  ("))
                        .map(|(n, t)| (n, t.trim_end_matches(')')));
                    if let Some((name, info)) = parsed {
                        let bl =
                            self.text
                                .label(r, scene, name, (15.0 * s) as u32, self::on_accent());
                        let (bw, bh) = (sign_w, 28.0 * s);
                        let bx = lx;
                        let sign = mix(
                            mix(self::accent(), [150, 104, 30, 255], 0.30),
                            self::accent_hot(),
                            glow,
                        );
                        self.text.rounded(
                            r,
                            scene,
                            [bx, cy - bh * 0.5, bx + bw, cy + bh * 0.5],
                            7.0 * s,
                            sign,
                        );
                        let (lx0, ly0) = (bx + (bw - bl.w as f32) * 0.5, cy - bl.h as f32 * 0.5);
                        scene
                            .overlays
                            .push((bl.tex, [lx0, ly0, lx0 + bl.w as f32, ly0 + bl.h as f32]));
                        let tx = bx + bw + 14.0 * s;
                        let d = 22.0 * s;
                        self.text.rounded(
                            r,
                            scene,
                            [rx - d, cy - d * 0.5, rx, cy + d * 0.5],
                            d * 0.5,
                            fade(self::accent(), 0.10 + 0.30 * glow),
                        );
                        let aw = self.text.width("›", (px + 2) as f32);
                        self.put(
                            r,
                            scene,
                            "›",
                            px + 2,
                            mix(self::muted(), self::accent_hot(), glow),
                            rx - d * 0.5 - aw * 0.5,
                            cy - 1.0 * s,
                        );
                        let info = clip_to(&self.text, info, px as f32, rx - d - 12.0 * s - tx);
                        self.put(r, scene, &info, px, ink, tx, cy);
                        done = true;
                    }
                }
                MenuKind::List if code_w > 0.0 => {
                    if let Some((code, name)) = code_and_name(label) {
                        self.put_right(
                            r,
                            scene,
                            code,
                            px,
                            mix(self::muted(), self::accent_hot(), glow),
                            lx + code_w,
                            cy,
                        );
                        let nx = lx + code_w + 12.0 * s;
                        let name = clip_to(&self.text, name, px as f32, rx - nx);
                        self.put(r, scene, &name, px, ink, nx, cy);
                        done = true;
                    }
                }
                // a tour: its name (the time is chosen beside the list)
                MenuKind::Tours => {
                    if let Some(rest) = label.strip_prefix(tour_pre.as_str()) {
                        let num = rest.split_once("  ").map(|(n, _)| n).unwrap_or(rest).trim();
                        let name =
                            clip_to(&self.text, &format!("{tour_pre}{num}"), px as f32, rx - lx);
                        self.put(r, scene, &name, px, ink, lx, cy);
                        done = true;
                    }
                }
                _ => {}
            }
            if !done {
                let (text, more) = strip_more(label);
                let mut avail = rx - lx;
                if is_back {
                    let plain = matches!(kind, MenuKind::Lines | MenuKind::Tours);
                    if plain {
                        self.text
                            .rounded(r, scene, rect, ROW_R * s, fade(self::lit(), 0.55));
                    }
                    let idle = if plain { self::soft() } else { self::muted() };
                    self.put(
                        r,
                        scene,
                        &format!("‹  {text}"),
                        px,
                        if lit { self::white() } else { idle },
                        lx,
                        cy,
                    );
                } else {
                    if off {
                        // (why the line cannot be chosen)
                        let cw = self.put_right(
                            r,
                            scene,
                            "No active route",
                            (12.0 * s) as u32,
                            self::off_hint(),
                            rx,
                            cy,
                        );
                        avail -= cw + 10.0 * s;
                    }
                    if more {
                        // (the line opens another list)
                        let cw = self.put_right(
                            r,
                            scene,
                            "›",
                            px + 6,
                            if lit { self::white() } else { self::muted() },
                            rx,
                            cy,
                        );
                        avail -= cw + 10.0 * s;
                    } else if id == "resume" && keys {
                        // ("Resume" shows the key that does the same)
                        let left = self.chip(
                            r,
                            scene,
                            "Esc",
                            (12.0 * s) as u32,
                            self::white(),
                            own([52, 52, 52, 255], |p| p.surface_3),
                            true,
                            rx,
                            cy,
                            s,
                        );
                        avail = left - 10.0 * s - lx;
                    }
                    let text = clip_to(&self.text, text, px as f32, avail);
                    self.put(r, scene, &text, px, ink, lx, cy);
                }
            }
            self.menu_rects.push(rect);
        }
    }
}

/// The launcher's rail and its separator line (`launcher/theme.rs` `RAIL`, `EDGE`).
pub(super) fn rail() -> [u8; 4] {
    own([18, 18, 18, 255], |p| p.rail)
}
pub(super) fn edge() -> [u8; 4] {
    own([255, 255, 255, 15], |p| p.edge)
}

/// The Material icon of a line of the game menu (the launcher's icon set).
pub(super) fn game_menu_icon(id: &str) -> &'static str {
    match id {
        "resume" => "play_arrow",
        "tobus" => "directions_bus",
        "options" => "settings",
        "controls" => "sports_esports",
        "camera" => "videocam",
        "vehicle" => "airport_shuttle",
        "world" => "partly_cloudy_day",
        "map" => "map",
        "streets" => "search",
        "duty" => "departure_board",
        "skipstop" => "near_me",
        "endduty" => "sports_score",
        "save" => "save",
        "saveslot" => "add",
        "load" => "history",
        "shot" => "photo_camera",
        "admin" => "key",
        "quit" => "logout",
        _ => "chevron_right",
    }
}

impl Ui {
    /// The pause menu as the launcher's rail: a full-height panel on the left over the
    /// dimmed picture - the game's name and version on top, "Resume" as the launcher's
    /// amber primary button, the other lines as its pages (an icon, the name, the chosen one
    /// on a lighter grey with the accent bar), "End the session" in the danger colour at the
    /// end. A menu longer than the screen scrolls, as the card did.
    pub(super) fn draw_game_menu(
        &mut self,
        r: &Renderer,
        scene: &mut Scene,
        f: &Frame,
        sel: usize,
        items: &[(&str, &str)],
    ) {
        let s = menu_scale(f);
        let dim = self.text.plate(r, scene, 6);
        scene.overlays.push((dim, [0.0, 0.0, f.width, f.height]));
        let keys = !crate::platform::touch_controls();
        // (a phone draws to its edges, round the camera's hole in the screen: on the rail's
        // side in one of the two landscape turns - its contents keep clear of it)
        let cut = if crate::platform::MOBILE || omsi_cfg::flags::OMSI_MOBILE.is_set() {
            18.0 * s
        } else {
            0.0
        };
        let rail_w = (264.0 * s + cut).min(f.width * 0.86).round();
        // the rail: flat, a hairline at its edge, a soft shadow over the picture
        self.text.shadow(
            r,
            scene,
            [-40.0 * s, -40.0 * s, rail_w, f.height + 40.0 * s],
            0.0,
            30.0 * s,
            0.0,
            120,
        );
        self.text
            .rounded(r, scene, [0.0, 0.0, rail_w, f.height], 0.0, self::rail());
        self.text.rounded(
            r,
            scene,
            [rail_w - 1.0, 0.0, rail_w, f.height],
            0.0,
            self::edge(),
        );
        // the game's name and version, as at the top of the launcher's rail
        let bx = 24.0 * s + cut;
        let name_w = self.put(
            r,
            scene,
            "openOMSI",
            (20.0 * s) as u32 | BOLD,
            self::white(),
            bx,
            34.0 * s,
        );
        self.put(
            r,
            scene,
            crate::startup::VERSION,
            (12.0 * s) as u32,
            self::muted(),
            bx,
            54.0 * s,
        );
        // what state the game is in, a small amber tag beside the name
        let tag = if f.paused { "PAUSED" } else { "MENU" };
        let tl = self
            .text
            .label(r, scene, tag, (10.0 * s) as u32 | BOLD, txt(self::accent()));
        let (tw, th) = (tl.w as f32 + 12.0 * s, tl.h as f32 + 4.0 * s);
        let tx = (bx + name_w + 10.0 * s).min(rail_w - tw - 12.0 * s);
        let ty = 34.0 * s - th * 0.5;
        self.text.rounded(
            r,
            scene,
            [tx, ty, tx + tw, ty + th],
            4.0 * s,
            self::accent_soft(),
        );
        scene.overlays.push((
            tl.tex,
            [
                tx + 6.0 * s,
                ty + 2.0 * s,
                tx + 6.0 * s + tl.w as f32,
                ty + 2.0 * s + tl.h as f32,
            ],
        ));
        // the lines: as many as fit at the launcher's 42 px pitch (down to 32), the rest
        // scrolled to
        let n = items.len();
        let top = 80.0 * s;
        let foot = if keys { 40.0 * s } else { 12.0 * s };
        let room = (f.height - top - foot).max(32.0 * s);
        let pitch = (42.0 * s).min(room / n.max(1) as f32).max(32.0 * s);
        let rows = ((room / pitch).floor() as usize).clamp(1, n.max(1));
        let start = match (n > rows, f.menu_top) {
            (false, _) => 0,
            (true, Some(t)) => (t.max(0.0).round() as usize).min(n - rows),
            (true, None) => sel
                .min(n.saturating_sub(1))
                .saturating_sub(rows / 2)
                .min(n - rows),
        };
        self.menu_start = start;
        self.menu_rows = rows;
        self.menu_row_h = pitch;
        let scrolls = n > rows;
        let x0 = 12.0 * s + cut;
        let x1 = rail_w - if scrolls { 20.0 * s } else { 12.0 * s };
        if scrolls {
            let track = [
                rail_w - 10.0 * s,
                top,
                rail_w - 6.0 * s,
                top + pitch * rows as f32 - 4.0 * s,
            ];
            self.menu_scroll_track = Some(track);
            let hot = over_rect(f.cursor, [0.0, 0.0, rail_w, f.height]);
            let thumb = self.thumb(r, scene, track, start, rows, n, hot, s);
            self.menu_scroll_thumb =
                Some([thumb[0] - 6.0 * s, thumb[1], thumb[2] + 6.0 * s, thumb[3]]);
        }
        let any_hovered = over_rect(f.cursor, [0.0, top, rail_w, top + pitch * rows as f32]);
        let px = (13.5 * s).round() as u32;
        let icon_px = (18.0 * s).round() as u32;
        for (k, &(id, label)) in items.iter().enumerate().skip(start).take(rows) {
            let ry = top + pitch * (k - start) as f32;
            let rect = [x0, ry, x1, ry + pitch - 4.0 * s];
            let off = f.menu_disabled.contains(&id);
            let hov = !off && over_rect(f.cursor, rect);
            let chosen = !off && k == sel && f.menu_kbd && !any_hovered;
            let lit = hov || chosen;
            let danger = id == "quit";
            let primary = id == "resume";
            // a hairline between the groups: the everyday lines, saving, the way out
            if k > start && matches!(id, "save" | "admin" | "quit") {
                let sy = (ry - 2.0 * s).round();
                self.text.rounded(
                    r,
                    scene,
                    [x0 + 8.0 * s, sy, x1 - 8.0 * s, sy + 1.0],
                    0.0,
                    self::edge(),
                );
            }
            let glow = self.easeq((7, id, k), if lit { 1.0 } else { 0.0 }, 1.0 / FADE_SECS);
            let cy = (rect[1] + rect[3]) * 0.5;
            let (ink, icon_ink) = if primary {
                // the launcher's primary button: amber, dark bold text, lighter under the mouse
                self.text.rounded(
                    r,
                    scene,
                    rect,
                    6.0 * s,
                    mix(self::accent(), self::accent_hot(), glow),
                );
                ([18, 14, 8, 0], [18, 14, 8, 255])
            } else {
                if glow > 0.0 {
                    let fill = if danger {
                        self::lit_danger()
                    } else if chosen {
                        self::selected()
                    } else {
                        self::lit()
                    };
                    self.text.rounded(r, scene, rect, 6.0 * s, fade(fill, glow));
                    self.accent_bar(r, scene, rect, glow, danger, s);
                }
                let c = if off {
                    self::off_ink()
                } else if danger {
                    mix(
                        txt(own([222, 110, 100, 0], |p| p.danger)),
                        txt(own([255, 176, 166, 0], |p| p.danger_2)),
                        glow,
                    )
                } else {
                    mix(self::muted(), self::white(), glow)
                };
                (c, [c[0], c[1], c[2], 255])
            };
            if let Some(t) = self
                .text
                .icon(r, scene, game_menu_icon(id), icon_px, icon_ink)
            {
                let (ix, iy) = (
                    (rect[0] + 20.0 * s - icon_px as f32 * 0.5).round(),
                    (cy - icon_px as f32 * 0.5).round(),
                );
                scene
                    .overlays
                    .push((t, [ix, iy, ix + icon_px as f32, iy + icon_px as f32]));
            }
            let (text, more) = strip_more(label);
            let lx = rect[0] + 40.0 * s;
            let mut right = rect[2] - 12.0 * s;
            if more {
                if let Some(t) = self.text.icon(
                    r,
                    scene,
                    "chevron_right",
                    icon_px,
                    fade(icon_ink, if off { 1.0 } else { 0.55 + 0.45 * glow }),
                ) {
                    let (ix, iy) = (
                        (right - icon_px as f32 + 4.0 * s).round(),
                        (cy - icon_px as f32 * 0.5).round(),
                    );
                    scene
                        .overlays
                        .push((t, [ix, iy, ix + icon_px as f32, iy + icon_px as f32]));
                }
                right -= icon_px as f32;
            } else if primary && keys {
                // ("Resume" shows the key that does the same)
                let left = self.chip(
                    r,
                    scene,
                    "Esc",
                    (11.0 * s) as u32,
                    [18, 14, 8, 0],
                    [255, 214, 150, 255],
                    false,
                    right + 4.0 * s,
                    cy,
                    s,
                );
                right = left - 6.0 * s;
            } else if off {
                let cw = self.put_right(
                    r,
                    scene,
                    "No active route",
                    (11.0 * s) as u32,
                    self::off_hint(),
                    right,
                    cy,
                );
                right -= cw + 8.0 * s;
            }
            let size = if primary {
                (14.0 * s).round() as u32 | BOLD
            } else {
                px
            };
            let text = clip_to(&self.text, text, (size & !BOLD) as f32, right - lx);
            self.put(r, scene, &text, size, ink, lx, cy);
            self.menu_rects.push(rect);
        }
        // the keys, quietly at the bottom, where there is a keyboard
        if keys {
            let hint = omsi_ui::tr("Esc resumes  |  P pauses").into_owned();
            let hint = clip_to(&self.text, &hint, 11.0 * s, rail_w - bx * 2.0);
            self.put(
                r,
                scene,
                &hint,
                (11.0 * s) as u32,
                self::off_ink(),
                bx,
                f.height - 20.0 * s,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use omsi_ui::theme::{Palette, with_palette};

    /// How far apart two colours are in brightness (0 to 255).
    fn apart(a: [u8; 4], b: [u8; 4]) -> i32 {
        let l = |c: [u8; 4]| (c[0] as i32 + c[1] as i32 + c[2] as i32) / 3;
        (l(a) - l(b)).abs()
    }

    /// openOMSI's own look is drawn with the colours it always had.
    #[test]
    fn the_own_look_keeps_its_colours() {
        with_palette(Palette::OPENOMSI, || {
            assert_eq!(self::white(), [236, 236, 236, 0]);
            assert_eq!(self::selected(), [44, 44, 44, 255]);
            assert_eq!(self::rail(), [18, 18, 18, 255]);
            assert_eq!(self::amber(), [255, 200, 110, 0]);
        });
    }

    /// In Light, and in a theme over it that keeps its panels, the title, the lines and the
    /// chosen line stand out from what they are drawn on (they were near-white on near-white).
    #[test]
    fn the_inks_stand_out_in_the_light_look() {
        let mut pack = Palette::LIGHT;
        pack.accent = omsi_ui::Color::rgba(40, 120, 200, 1.0);
        for p in [Palette::LIGHT, pack] {
            with_palette(p, || {
                for ground in [
                    self::panel(),
                    self::panel_alt(),
                    self::rail(),
                    self::lit(),
                    self::selected(),
                ] {
                    assert!(apart(self::white(), ground) > 150, "title on {ground:?}");
                    assert!(apart(self::soft(), ground) > 100, "line on {ground:?}");
                    assert!(apart(self::muted(), ground) > 70, "hint on {ground:?}");
                }
                assert!(apart(self::amber(), self::panel()) > 70);
                assert!(apart(self::off_ink(), self::panel()) > 50);
                assert_ne!(self::selected(), self::panel());
                assert_ne!(self::lit(), self::panel());
            });
        }
    }
}
