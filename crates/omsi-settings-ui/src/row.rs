//! One row of a settings window: its name (and description) and the control that changes it.

use crate::{Row, parse_row, phone};
use glam::Vec2;
use omsi_ui::kit::{ButtonKind, Ui, id_of};
use omsi_ui::paint::Align;
use omsi_ui::theme::*;
use omsi_ui::{Rect, Weight};
use std::borrow::Cow;

/// What a click on a row asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Choose,
    /// A slider this far along, a stepper's left (0) or right (1) half.
    Control(f32),
    Date(String),
}

const PAD: f32 = 9.0;
const NAME: f32 = 13.5;
const DESC: f32 = 12.0;
const CONTROL_H: f32 = 38.0;

/// A row on a phone: nothing is cut short, as there is no mouse to show the rest under. The
/// texts take the lines they need, and in a narrow column the control goes below them.
struct Phone {
    name_w: f32,
    control_w: f32,
    text_h: f32,
    below: bool,
}

impl Phone {
    fn of(ui: &Ui, row: &Row, w: f32) -> Phone {
        let below = w < 380.0 && matches!(row.kind, "v" | "c" | "d" | "o" | "E");
        let (name_w, control_w) = match row.kind {
            "s" => (w - 84.0, 60.0),
            "i" => (w * 0.4 - 16.0, w * 0.6),
            _ if below => (w - 16.0, w - 16.0),
            "v" | "c" | "d" | "o" | "E" => (w * 0.5 - 28.0, w * 0.5),
            _ => (w * 0.6 - 28.0, w * 0.4),
        };
        let high = |text: &str, px, weight| match text {
            "" => 0.0,
            _ => ui.paragraph_height(text, name_w, px, weight),
        };
        let desc_h = high(row.desc, DESC, Weight::Regular);
        let text_h =
            high(row.name, NAME, Weight::Medium) + if desc_h > 0.0 { desc_h + 2.0 } else { 0.0 };
        Phone {
            name_w,
            control_w,
            text_h,
            below,
        }
    }

    fn height(&self) -> f32 {
        if self.below {
            PAD * 2.0 + self.text_h + 4.0 + CONTROL_H
        } else {
            (PAD * 2.0 + self.text_h).max(CONTROL_H + 6.0)
        }
    }

    fn control(&self, r: Rect) -> Rect {
        let y = if self.below {
            r.bottom() - 6.0 - CONTROL_H
        } else {
            r.center().y - CONTROL_H * 0.5
        };
        let x = r.right() - 8.0 - self.control_w;
        Rect::new(x, y, self.control_w, CONTROL_H)
    }
}

/// How high the row `label` is in a phone's column of width `w`.
pub fn phone_height(ui: &Ui, label: &str, w: f32) -> f32 {
    Phone::of(ui, &parse_row(label), w).height()
}

/// The row in `r`: its name on the left, its control on the right as the launcher draws it.
#[allow(clippy::too_many_arguments)]
pub fn draw(
    ui: &mut Ui,
    k: usize,
    label: &str,
    r: Rect,
    kbd: bool,
    dd_open: bool,
    dd_anchor: &mut Option<Rect>,
) -> Option<Act> {
    let row = parse_row(label);
    let id = id_of(&format!("pause-row-{k}-{}", row.name));
    let hov = ui.hover(r);
    let t = ui.anim(id ^ 0x51, if hov || kbd { 1.0 } else { 0.0 }, 0.06);
    if t > 0.01 {
        // (half a step lighter than the panel: the fields in the row stay apart from it)
        ui.p()
            .rounded(r, 6.0, th().surface.mix(th().surface_2, 0.5).alpha(t));
    }
    if kbd {
        ui.p()
            .rounded(Rect::new(r.x, r.y + 8.0, 2.0, r.h - 16.0), 1.0, th().accent);
    }
    let lx = r.x + 8.0;
    let small = phone(ui.size, ui.input.touch);
    let p = Phone::of(ui, &row, r.w);
    let (ctl, name_w) = if small {
        (p.control(r), p.name_w)
    } else {
        let ctl_w = (r.w * 0.5).min(300.0);
        let ctl = Rect::new(r.right() - 8.0 - ctl_w, r.center().y - 17.0, ctl_w, 34.0);
        let name_w = match row.kind {
            "s" | "i" => r.w - 80.0,
            _ => ctl.x - lx - 12.0,
        };
        (ctl, name_w)
    };
    let name: Cow<'_, str> = omsi_ui::tr(row.name);
    let desc: Cow<'_, str> = omsi_ui::tr(row.desc);
    let ink = th().text_soft.mix(th().text, t);
    if small {
        let y = if p.below {
            r.y + PAD
        } else {
            r.center().y - p.text_h * 0.5
        };
        let at = Vec2::new(lx, y);
        let h = ui.paragraph_as_is(&name, at, name_w, NAME, Weight::Medium, ink);
        if !desc.is_empty() {
            let at = at + Vec2::new(0.0, h + 2.0);
            ui.paragraph_as_is(&desc, at, name_w, DESC, Weight::Regular, th().text_dim);
        }
    } else if row.desc.is_empty() {
        ui.text_in(
            name.as_ref(),
            Rect::new(lx, r.y, name_w, r.h),
            13.0,
            Weight::Regular,
            ink,
            Align::Left,
        );
    } else {
        ui.text_in(
            name.as_ref(),
            Rect::new(lx, r.y + 6.0, name_w, 20.0),
            13.0,
            Weight::Medium,
            ink,
            Align::Left,
        );
        ui.text_in(
            desc.as_ref(),
            Rect::new(lx, r.y + 25.0, name_w, 17.0),
            11.5,
            Weight::Regular,
            th().text_dim,
            Align::Left,
        );
        // (cut short by a narrow column: the whole of it under the mouse)
        if ui.width(desc.as_ref(), 11.5, Weight::Regular) > name_w {
            ui.tooltip(Rect::new(lx, r.y, name_w, r.h), desc.as_ref());
        }
    }
    match row.kind {
        // a switch: the whole row flips it, as the launcher's
        "s" => {
            let mut on = row.value == "on";
            let sw = Rect::new(r.right() - 8.0 - 60.0, r.y, 60.0, r.h);
            let flipped = ui.toggle(&format!("pause-sw-{k}-{}", row.name), sw, &mut on, "");
            let (_, _, clicked) = ui.interact(id, Rect::new(r.x, r.y, r.w - 68.0, r.h));
            (flipped || clicked).then_some(Act::Choose)
        }
        // a slider, the row's value text beside it
        "v" => {
            let mut f = row.frac.unwrap_or(0.0).clamp(0.0, 1.0);
            let value = row.value.to_string();
            let changed = ui.slider_without_wheel(
                &format!("pause-sl-{k}-{}", row.name),
                ctl,
                &mut f,
                0.0,
                1.0,
                0.0,
                "",
                &|_| value.clone(),
            );
            changed.then_some(Act::Control(f))
        }
        // A calendar field commits only after a day is selected.
        "d" => {
            let mut date = row.value.to_string();
            ui.date_field(&format!("pause-date-{k}-{}", row.name), ctl, &mut date)
                .then_some(Act::Date(date))
        }
        // a stepper: the value between the two arrows of a field
        "c" => {
            ui.p().rounded(ctl, 6.0, th().surface_2);
            ui.text_in(
                row.value,
                ctl.pad(36.0, 0.0),
                13.0,
                Weight::Regular,
                th().ink,
                Align::Center,
            );
            let left = Rect::new(ctl.x, ctl.y, 34.0, ctl.h);
            let right = Rect::new(ctl.right() - 34.0, ctl.y, 34.0, ctl.h);
            let mut out = None;
            for (half, icon, fx) in [(left, "chevron_left", 0.0), (right, "chevron_right", 1.0)] {
                let (h, _, clicked) = ui.interact(id_of(&format!("pause-st-{k}-{icon}")), half);
                if h {
                    ui.p().rounded(half.inset(3.0), 5.0, th().surface_3);
                }
                ui.icon(
                    icon,
                    half.center(),
                    18.0,
                    if h { th().accent } else { th().text_dim },
                );
                if clicked {
                    out = Some(Act::Control(fx));
                }
            }
            out
        }
        // opens a list or a drop-down: the launcher's select, closed
        "o" => {
            let (h, _, clicked) = ui.interact(id, r);
            let a = ui.anim(id ^ 0x77, if h || dd_open { 1.0 } else { 0.0 }, 0.08);
            // (open: a step lighter, as under the mouse; no ring round it)
            ui.p()
                .rounded(ctl, 6.0, th().surface_2.mix(th().surface_3, a));
            // (without a value it opens a list of its own: a way on, not a drop-down)
            let text = if row.value.is_empty() {
                omsi_ui::tr("Change").into_owned()
            } else {
                row.value.to_string()
            };
            ui.text_in(
                &text,
                Rect::new(ctl.x + 12.0, ctl.y, ctl.w - 40.0, ctl.h),
                13.0,
                Weight::Regular,
                if row.value.is_empty() {
                    th().text_soft.mix(th().text, a)
                } else {
                    th().text
                },
                Align::Left,
            );
            let icon = match (row.value.is_empty(), dd_open) {
                (true, _) => "chevron_right",
                (false, true) => "expand_less",
                (false, false) => "expand_more",
            };
            ui.icon(
                icon,
                Vec2::new(ctl.right() - 18.0, ctl.center().y),
                18.0,
                if row.value.is_empty() {
                    th().text_dim.mix(th().accent, a)
                } else {
                    th().text_dim
                },
            );
            if dd_open {
                *dd_anchor = Some(ctl);
            }
            clicked.then_some(Act::Choose)
        }
        // information only
        "i" => {
            ui.text_in(
                row.value,
                Rect::new(r.x + r.w * 0.4, r.y, r.w * 0.6 - 8.0, r.h),
                13.0,
                Weight::Medium,
                th().text,
                Align::Right,
            );
            None
        }
        // a value being typed
        "E" => {
            ui.p().rounded(ctl, 6.0, th().surface_3);
            let caret = if (ui.time * 2.0) as i64 % 2 == 0 {
                "|"
            } else {
                ""
            };
            ui.text_in(
                &format!("{}{caret}", row.value),
                Rect::new(ctl.x + 12.0, ctl.y, ctl.w - 24.0, ctl.h),
                13.0,
                Weight::Medium,
                th().text,
                Align::Left,
            );
            None
        }
        // a button with its text as the value
        _ => {
            let text = if row.value.is_empty() {
                omsi_ui::tr("Open").into_owned()
            } else {
                row.value.to_string()
            };
            let bw = (ui.width(&text, 13.0, Weight::Medium) + 36.0)
                .max(96.0)
                .min(ctl.w);
            let b = Rect::new(r.right() - 8.0 - bw, ctl.y, bw, ctl.h);
            let pressed = ui.button(
                &format!("pause-bt-{k}-{}", row.name),
                b,
                &text,
                None,
                ButtonKind::Normal,
            );
            let (_, _, clicked) = ui.interact(id, Rect::new(r.x, r.y, b.x - r.x - 6.0, r.h));
            (pressed || clicked).then_some(Act::Choose)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LONG: &str = "How far the driver sees, in the cab and from the outside, at any time";

    fn row(kind: char) -> String {
        format!("View distance\u{1f}{kind}\u{1f}500 m\u{1f}{LONG}\u{1f}0.5")
    }

    #[test]
    fn a_phone_row_has_room_for_its_whole_text_and_its_control() {
        let ui = Ui::new();
        for w in [260.0, 330.0, 460.0] {
            for kind in ['s', 'v', 'c', 'd', 'o', 'E', 'a', 'i'] {
                let label = row(kind);
                let p = Phone::of(&ui, &parse_row(&label), w);
                let r = Rect::new(0.0, 0.0, w, phone_height(&ui, &label, w));
                let c = p.control(r);
                assert!(PAD + p.text_h <= r.h, "{kind} at {w}");
                assert!(c.y >= 0.0 && c.bottom() <= r.h, "{kind} at {w}");
                let clear = if p.below {
                    c.y >= PAD + p.text_h
                } else {
                    kind == 'i' || c.x >= 8.0 + p.name_w
                };
                assert!(clear, "{kind} at {w}: the control lies on the text");
            }
        }
    }

    #[test]
    fn only_a_narrow_column_puts_the_slider_under_its_name() {
        let ui = Ui::new();
        let below = |w| Phone::of(&ui, &parse_row(&row('v')), w).below;
        assert!(below(280.0) && !below(420.0));
        assert!(phone_height(&ui, &row('v'), 280.0) > phone_height(&ui, "Name\u{1f}v", 280.0));
    }
}
