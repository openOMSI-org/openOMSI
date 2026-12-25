//! The touch controls painted into the frame, and the photo mode's button layout.

use super::*;
use omsi_ui::touch_classic as classic;

// CC0 art by looneybits (assets/touch/LICENSE.txt)
const WHEEL_PNG: &[u8] = include_bytes!("../../../../assets/touch/wheel.png");
const GAS_PNG: &[u8] = include_bytes!("../../../../assets/touch/gas.png");
const BRAKE_PNG: &[u8] = include_bytes!("../../../../assets/touch/brake.png");

impl App {
    /// The photo mode's buttons: the camera's own, and its settings in a sheet the button
    /// opens (the driving controls are not shown).
    pub(super) fn touch_photo_layout(&mut self, w: f32, h: f32, pad: f32, u: f32) {
        let Some(ph) = self.photo.as_ref() else {
            return;
        };
        let t = &mut self.input.touch;
        t.u = u;
        t.size = (w, h);
        t.top_gap = None;
        let mut b: Vec<Button> = Vec::new();
        let (open, hide, busy, fast) =
            (ph.touch_panel, ph.hide_ui, ph.render.capture, ph.touch_fast);
        let r = 24.0 * u;
        let step = r * 2.0 + 10.0 * u;
        t.stick_r = 0.0;
        t.info_room = None;
        let (lt, lb) = (pad + r, pad + r);
        if hide {
            layout::dot(&mut b, Btn::PhotoHide, (lt, lb, r), "visibility", true);
        } else {
            layout::dot(&mut b, Btn::PhotoExit, (lt, lb, r), "close", false);
            layout::dot(&mut b, Btn::PhotoPanel, (lt + step, lb, r), "tune", open);
            layout::dot(
                &mut b,
                Btn::PhotoHide,
                (lt + step * 2.0, lb, r),
                "visibility",
                false,
            );
        }
        if !open {
            let sr = 38.0 * u;
            let fr = 26.0 * u;
            let x1 = w - pad - fr;
            if !hide {
                let y0 = h - pad - fr;
                layout::dot(
                    &mut b,
                    Btn::FlyDown,
                    (x1, y0, fr),
                    "keyboard_arrow_down",
                    false,
                );
                layout::dot(
                    &mut b,
                    Btn::FlyUp,
                    (x1, y0 - fr * 2.0 - 12.0 * u, fr),
                    "keyboard_arrow_up",
                    false,
                );
                layout::dot(
                    &mut b,
                    Btn::FlyFaster,
                    (x1, y0 - (fr * 2.0 + 12.0 * u) * 2.0, fr),
                    "speed",
                    fast,
                );
                t.stick_r = 62.0 * u;
                t.stick_c = Vec2::new(pad + t.stick_r + 10.0 * u, h - pad - t.stick_r - 10.0 * u);
            }
            let sx = if hide {
                w - pad - sr
            } else {
                x1 - fr - 14.0 * u - sr
            };
            layout::dot(
                &mut b,
                Btn::PhotoShutter,
                (sx, h - pad - sr, sr),
                "photo_camera",
                busy,
            );
        }
        t.buttons = b;
    }

    /// Paint the controls into `painter` (physical pixels). While nothing they are painted
    /// from changed, the last frame's picture is kept (see `Painted`).
    pub(super) fn touch_paint(&mut self) {
        let speed = self
            .player
            .as_ref()
            .map(|p| p.vehicle.physics.velocity_kmh().abs());
        // (the navigator shows the speed already: one speed on the screen)
        let speed = speed
            .filter(|_| !self.menus.navigator.as_ref().is_some_and(|n| n.enabled))
            .map(|v| crate::units::Units::now().speed_text(v));
        let lock_angle = touch_lock_angle(&self.settings);
        // (the buttons' backgrounds follow the interface's opacity; their icons stay solid)
        let panel_bg = PANEL_BG.alpha(crate::ui::backdrop(self.settings.ui_opacity));
        // (smoked glass: the road and the cab show through every control)
        let glass = PANEL_BG.alpha(crate::ui::backdrop(self.settings.ui_opacity) * 0.3);
        let (w, h) = self.input.touch.size;
        let t = &mut self.input.touch;
        let u = t.u;
        // (the indicators' and hazards' buttons flash with them, about 80 times a minute)
        let flash = (self.started.elapsed().as_secs_f32() * 2.7) as u32 % 2 == 0;
        let now = t.look(lock_angle, panel_bg, speed.clone(), flash);
        if t.kept(&now) {
            return;
        }
        let editing = t.editing();
        let boxes = if editing { t.boxes() } else { Vec::new() };
        let fonts = t.fonts.get_or_insert_with(Fonts::new);
        let pt = &mut t.painter;
        pt.clear();
        t.atlas.begin_frame();
        let generation = t.atlas.generation;
        let atlas = &mut t.atlas;
        // the wheel, the stick and the pedals
        if t.driving && !t.hidden {
            if t.wheel_r <= 0.0 {
            } else if !t.tilt && t.classic[0] {
                let (wheel, turn) = ((t.wheel_c, t.wheel_r), t.steer * lock_angle);
                classic::wheel(pt, wheel, t.steering, turn, (panel_bg, PANEL_ON), u);
            } else if !t.tilt {
                let c = t.wheel_c;
                let r = t.wheel_r;
                // a ghost of a wheel, solid while it is held
                use std::f32::consts::FRAC_PI_2;
                let a0 = t.steer * lock_angle;
                let px = (r * 2.0).round().max(8.0) as u32;
                if let Some(sp) = atlas.picture("touch_wheel", WHEEL_PNG, px, px) {
                    let k = if t.steering { 0.7 } else { 0.16 };
                    pt.sprite_turned(
                        sp,
                        c,
                        Vec2::splat(r * 2.0),
                        a0,
                        Color::rgba(255, 255, 255, k),
                    );
                }
                let top = a0 - FRAC_PI_2;
                pt.arc(c, r * 0.87, r * 0.99, top - 0.05, top + 0.05, PANEL_ON);
            } else {
                pt.text(
                    atlas,
                    fonts,
                    &omsi_ui::tr("TILT"),
                    14.0 * u,
                    Weight::Bold,
                    t.wheel_c,
                    Align::Center,
                    DIM,
                );
            }
            for (r, v, png, name, fill, word) in [
                (
                    t.clutch_r,
                    t.clutch,
                    BRAKE_PNG,
                    "touch_clutch",
                    Color::rgba(90, 150, 230, 0.5),
                    "CLUTCH",
                ),
                (
                    t.brake_r,
                    t.brake,
                    BRAKE_PNG,
                    "touch_brake",
                    Color::rgba(222, 78, 68, 0.5),
                    "BRAKE",
                ),
                (
                    t.throttle_r,
                    t.throttle,
                    GAS_PNG,
                    "touch_gas",
                    Color::rgba(104, 190, 118, 0.5),
                    "GAS",
                ),
            ] {
                if r.w <= 0.0 {
                    continue;
                }
                if t.classic[1] {
                    classic::pedal(pt, atlas, fonts, r, v, word, (panel_bg, fill, DIM), u);
                    continue;
                }
                let size = (r.w.round().max(4.0) as u32, r.h.round().max(4.0) as u32);
                if let Some(sp) = atlas.picture(name, png, size.0, size.1) {
                    pt.sprite(
                        sp,
                        Vec2::new(r.x, r.y),
                        Vec2::new(r.w, r.h),
                        Color::rgba(255, 255, 255, 0.1),
                    );
                }
                if v > 0.0 {
                    let fill_r = Rect::new(r.x, r.bottom() - r.h * v, r.w, r.h * v);
                    pt.rounded(fill_r, 8.0 * u, fill);
                }
            }
            if let Some(s) = speed {
                let at = Vec2::new(w * 0.5, h - 20.0 * u);
                let tw = fonts.width(&s, 17.0 * u, Weight::Bold);
                pt.rounded(
                    Rect::new(
                        at.x - tw * 0.5 - 12.0 * u,
                        at.y - 24.0 * u,
                        tw + 24.0 * u,
                        34.0 * u,
                    ),
                    12.0 * u,
                    glass,
                );
                pt.text(
                    atlas,
                    fonts,
                    &s,
                    17.0 * u,
                    Weight::Bold,
                    at,
                    Align::Center,
                    TEXT,
                );
            }
        }
        if t.stick_r > 0.0 && !t.hidden {
            pt.circle(t.stick_c, t.stick_r, panel_bg);
            pt.arc(
                t.stick_c,
                t.stick_r - 3.0 * u,
                t.stick_r,
                0.0,
                std::f32::consts::TAU,
                Color::rgba(230, 230, 230, 0.35),
            );
            let knob = t.stick_at.map(|(c, d)| c + d).unwrap_or(t.stick_c);
            pt.circle(knob, 24.0 * u, Color::rgba(230, 230, 230, 0.8));
            pt.icon(
                atlas,
                "open_with",
                knob,
                26.0 * u,
                Color::rgba(20, 20, 20, 0.9),
            );
        }
        for (id, r) in &boxes {
            let chosen = t.edit.as_ref().is_some_and(|e| e.selected == Some(*id));
            let (line, c) = if chosen {
                (3.0, PANEL_ON)
            } else {
                (1.5, Color::rgba(255, 255, 255, 0.45))
            };
            pt.rounded_border(r.inset(-4.0 * u), 12.0 * u, line * u, c);
        }
        let title = t
            .edit
            .as_ref()
            .filter(|_| editing)
            .map(|e| e.title.as_str());
        let in_grid = |b: &&Button| !b.round && !matches!(b.btn, Btn::Gear(..));
        let mut grid = ((t.panel || editing) && !t.hidden)
            .then(|| {
                let rects = t.buttons.iter().filter(in_grid).map(|b| b.rect);
                rects.reduce(editor::union)
            })
            .flatten();
        // the buttons
        let hub = t.wheel_r * 0.3;
        for b in t.buttons.iter() {
            // (the editor's lies over the controls)
            if (!editing || in_grid(&b))
                && let Some(grid) = grid.take()
            {
                panel_back(pt, atlas, fonts, grid, title.unwrap_or_default(), u);
            }
            // (the horn is the wheel's hub)
            if horn_is_the_hub(b, t.wheel_c, t.tilt, hub) {
                continue;
            }
            let pressed = now.held.contains(&b.btn);
            let (on_bg, on_fg) = on_colours(b.btn, now.flash, glass);
            let bg = if b.on {
                on_bg
            } else if pressed {
                Color::rgba(90, 94, 100, 0.7)
            } else {
                glass
            };
            let fg = if b.on { on_fg } else { TEXT.alpha(0.8) };
            let edge = Color::rgba(255, 255, 255, 0.09);
            if b.round {
                let rect = if pressed {
                    b.rect.inset(b.rect.w * 0.03)
                } else {
                    b.rect
                };
                let radius = rect.w * 0.3;
                pt.rounded(rect, radius, bg);
                pt.rounded_border(rect, radius, 1.0 * u, edge);
                let c = rect.center();
                pt.icon(atlas, b.icon, c, rect.w * 0.55, fg);
                if !b.label.is_empty() {
                    // (the door's number)
                    let at = Vec2::new(rect.right() - 7.0 * u, rect.bottom() - 7.0 * u);
                    pt.text(
                        atlas,
                        fonts,
                        &b.label,
                        10.0 * u,
                        Weight::Bold,
                        at + Vec2::new(0.0, 3.5 * u),
                        Align::Center,
                        fg,
                    );
                }
            } else {
                pt.rounded(b.rect, 10.0 * u, bg);
                pt.rounded_border(b.rect, 10.0 * u, 1.0 * u, edge);
                if b.icon.is_empty() {
                    pt.text_in(
                        atlas,
                        fonts,
                        &b.label,
                        15.0 * u,
                        Weight::Bold,
                        b.rect,
                        Align::Center,
                        fg,
                    );
                } else {
                    pt.icon(
                        atlas,
                        b.icon,
                        Vec2::new(b.rect.x + 24.0 * u, b.rect.center().y),
                        24.0 * u,
                        fg,
                    );
                    let tr =
                        Rect::new(b.rect.x + 44.0 * u, b.rect.y, b.rect.w - 50.0 * u, b.rect.h);
                    let text = fonts.fit(&omsi_ui::tr(&b.label), 12.5 * u, Weight::Medium, tr.w);
                    pt.text_in(
                        atlas,
                        fonts,
                        &text,
                        12.5 * u,
                        Weight::Medium,
                        tr,
                        Align::Left,
                        fg,
                    );
                }
            }
        }
        if let Some((note, left)) = t.note.clone() {
            let a = left.clamp(0.0, 0.4) / 0.4;
            let s = omsi_ui::tr(&note).to_string();
            let tw = fonts.width(&s, 15.0 * u, Weight::Medium);
            let at = Vec2::new(w * 0.5, h * 0.42);
            pt.rounded(
                Rect::new(
                    at.x - tw * 0.5 - 16.0 * u,
                    at.y - 24.0 * u,
                    tw + 32.0 * u,
                    36.0 * u,
                ),
                12.0 * u,
                Color::rgba(10, 12, 16, 0.8 * a),
            );
            pt.text(
                atlas,
                fonts,
                &s,
                15.0 * u,
                Weight::Medium,
                at,
                Align::Center,
                TEXT.alpha(a),
            );
        }
        t.remember(now, generation);
    }
}

impl Touch {
    /// What the controls are painted from this frame (`Look`).
    pub(super) fn look(
        &self,
        lock_angle: f32,
        panel_bg: Color,
        speed: Option<String>,
        flash: bool,
    ) -> Look {
        let held = self
            .fingers
            .iter()
            .filter_map(|f| match f.role {
                Role::Button(_, b) => Some(b),
                _ => None,
            })
            .collect();
        Look {
            size: (self.size.0, self.size.1, self.u, lock_angle),
            panel_bg,
            speed,
            language: omsi_ui::i18n::language(),
            pedals: [self.steer, self.throttle, self.brake, self.clutch],
            flags: [self.steering, self.tilt, self.panel, self.hidden],
            classic: self.classic,
            edit: self.edit.clone(),
            wheel: (self.wheel_c, self.wheel_r),
            rects: [self.throttle_r, self.brake_r, self.clutch_r],
            stick: (self.stick_c, self.stick_r, self.stick_at),
            held,
            // (a frame of its own only while something flashes)
            flash: flash
                && self.buttons.iter().any(|b| {
                    b.on && matches!(b.btn, Btn::BlinkLeft | Btn::BlinkRight | Btn::Hazard)
                }),
        }
    }

    /// Keep what was just painted from `now`, unless it is to be painted anew next frame: a
    /// note fades out frame by frame, and an atlas that ran full in the middle of the painting
    /// (its `generation` moved on) lost the pictures drawn before and grows at the next.
    fn remember(&mut self, now: Look, generation: u64) {
        if self.note.is_none() && self.atlas.generation == generation {
            self.painted = Some(Painted {
                look: now,
                buttons: self.buttons.clone(),
                len: self.painter.verts.len(),
            });
        }
    }

    /// The controls painted last are kept when `now` is what they were painted from (only
    /// the cursor, painted after them, is taken away); else they are to be painted anew.
    pub(super) fn kept(&mut self, now: &Look) -> bool {
        match &self.painted {
            Some(p) if self.note.is_none() && p.look == *now && p.buttons == self.buttons => {
                self.painter.verts.truncate(p.len);
                true
            }
            _ => {
                self.painted = None;
                false
            }
        }
    }
}

/// What the controls were painted from: the screen, the style, the wheel, the pedals, the
/// stick and the fingers on the buttons. The controls mostly stand still, and painting them
/// anew every frame cost about 0.2 ms (the vehicle's beside the walking ones, #1519); while
/// this and the buttons stay the same, the last frame's picture is drawn again.
#[derive(PartialEq)]
pub(super) struct Look {
    size: (f32, f32, f32, f32),
    panel_bg: Color,
    speed: Option<String>,
    language: String,
    pedals: [f32; 4],
    flags: [bool; 4],
    classic: [bool; 2],
    edit: Option<editor::Edit>,
    wheel: (Vec2, f32),
    rects: [Rect; 3],
    stick: (Vec2, f32, Option<(Vec2, Vec2)>),
    held: Vec<Btn>,
    flash: bool,
}

pub(super) struct Painted {
    pub(super) look: Look,
    pub(super) buttons: Vec<Button>,
    /// The painter's length with the controls (the software cursor is painted after them).
    pub(super) len: usize,
}

/// What lies behind the buttons of a panel (`grid`), with its title over them.
fn panel_back(
    pt: &mut Painter,
    atlas: &mut Atlas,
    fonts: &mut Fonts,
    grid: Rect,
    title: &str,
    u: f32,
) {
    let r = grid.inset(-10.0 * u);
    let head = if title.is_empty() { 0.0 } else { 26.0 * u };
    let all = Rect::new(r.x, r.y - head, r.w, r.h + head);
    pt.rounded(all, 16.0 * u, Color::rgba(10, 12, 16, 0.78));
    if title.is_empty() {
        return;
    }
    let line = Rect::new(grid.x, all.y + 4.0 * u, grid.w, 30.0 * u);
    let (px, bold) = (14.0 * u, Weight::Bold);
    let text = fonts.fit(&omsi_ui::tr(title), px, bold, line.w);
    pt.text_in(atlas, fonts, &text, px, bold, line, Align::Center, TEXT);
}

/// What is on shows in its own colour: the brakes red and amber, the indicators flashing
/// green, the hazards red, the gear engaged white.
fn on_colours(btn: Btn, flash: bool, glass: Color) -> (Color, Color) {
    let dark = Color::rgba(20, 20, 20, 1.0);
    match btn {
        Btn::ParkingBrake => (Color::rgba(214, 58, 48, 0.92), TEXT),
        Btn::StopBrake => (Color::rgba(240, 166, 58, 0.92), dark),
        Btn::BlinkLeft | Btn::BlinkRight if flash => (Color::rgba(62, 186, 96, 0.92), TEXT),
        Btn::BlinkLeft | Btn::BlinkRight => (glass, Color::rgba(98, 214, 124, 1.0)),
        Btn::Hazard if flash => (Color::rgba(214, 58, 48, 0.92), TEXT),
        Btn::Hazard => (glass, Color::rgba(255, 110, 92, 1.0)),
        Btn::Gear(..) => (Color::rgba(240, 240, 240, 0.9), dark),
        _ => (PANEL_ON, dark),
    }
}

/// The horn button is the drawn wheel's hub (painted there by the wheel); with tilt steering
/// there is no wheel and it is a button of its own.
pub(super) fn horn_is_the_hub(b: &super::Button, wheel_c: Vec2, tilt: bool, hub: f32) -> bool {
    b.btn == Btn::Horn && !tilt && b.rect.center().distance(wheel_c) < hub
}
