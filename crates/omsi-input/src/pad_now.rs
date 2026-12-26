//! All connected gamepads as one, for what is not the bus: the menus, the photo mode, and
//! whether the on-screen controls are needed.

use gilrs::Button;
use std::time::Instant;
use winit::keyboard::KeyCode;

#[derive(Default)]
pub struct PadNow {
    /// Left stick x and y, right stick x and y (up positive), left and right trigger (0..1).
    pub axes: [f32; 6],
    /// The buttons that moved since the last frame, in order.
    pub presses: Vec<(Button, bool)>,
    held: Vec<Button>,
    /// A gamepad is connected.
    pub there: bool,
}

impl PadNow {
    pub(crate) fn begin(&mut self) {
        self.axes = [0.0; 6];
        self.presses.clear();
    }

    pub(crate) fn press(&mut self, button: Button, down: bool) {
        self.presses.push((button, down));
        self.held.retain(|b| *b != button);
        if down {
            self.held.push(button);
        }
    }

    pub(crate) fn there(&mut self, there: bool) {
        self.there = there;
        if !there {
            self.held.clear();
        }
    }

    pub fn held(&self, button: Button) -> bool {
        self.held.contains(&button)
    }

    pub fn any_held(&self) -> bool {
        !self.held.is_empty()
    }

    /// Someone has the pad in their hands.
    pub fn used(&self) -> bool {
        self.there && (!self.presses.is_empty() || self.axes.iter().any(|a| a.abs() > 0.4))
    }
}

const HELD: std::time::Duration = std::time::Duration::from_millis(600);

/// The button held down for its second action (`gamepad_profile::held_action`), and since when.
#[derive(Default)]
pub(crate) struct Held(Option<(&'static str, Instant)>);

impl Held {
    /// True when the button was let go before its second action was due.
    pub(crate) fn press(&mut self, button: Button, down: bool, now: Instant) -> bool {
        let Some(action) = crate::gamepad_profile::held_action(button) else {
            return false;
        };
        if down {
            self.0 = Some((action, now));
            return false;
        }
        let tapped = self.0.is_some_and(|(held, _)| held == action);
        if tapped {
            self.0 = None;
        }
        tapped
    }

    /// The action, once, when it has been held long enough.
    pub(crate) fn due(&mut self, now: Instant) -> Option<&'static str> {
        let (action, since) = self.0?;
        (now.saturating_duration_since(since) >= HELD).then(|| {
            self.0 = None;
            action
        })
    }

    pub(crate) fn forget(&mut self) {
        self.0 = None;
    }
}

/// The further of two pads' axes counts.
pub(crate) fn add_axes(all: &mut [f32; 6], pad: [f32; 6]) {
    for (all, one) in all.iter_mut().zip(pad) {
        if one.abs() > all.abs() {
            *all = one;
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuPress {
    Key(KeyCode),
    /// The next page of the menu, or the one before.
    Page(bool),
    /// The button that opened the menu.
    Leave,
}

/// The buttons that answer the trip's report, and those that work the quick menu: while it is
/// open they do nothing else, the others and the sticks go on driving.
pub const REPORT: &[Button] = &[Button::South, Button::East];
pub const QUICK_MENU: &[Button] = &[
    Button::South,
    Button::East,
    Button::DPadUp,
    Button::DPadDown,
    Button::DPadLeft,
    Button::DPadRight,
];

const FIRST_REPEAT: f32 = 0.4;
const REPEAT: f32 = 0.11;

/// A gamepad in the menus: the D-pad and the left stick are the arrow keys (held, they repeat),
/// A is Enter, B is Escape, the shoulder buttons turn the pages.
#[derive(Default)]
pub struct MenuPad {
    open: bool,
    going: Option<(KeyCode, f32)>,
}

impl MenuPad {
    pub fn step(&mut self, pad: &PadNow, open: bool, dt: f32) -> Vec<MenuPress> {
        self.walk(pad, open, dt, false)
    }

    /// The same with only the `QUICK_MENU` buttons.
    pub fn step_driving(&mut self, pad: &PadNow, dt: f32) -> Vec<MenuPress> {
        self.walk(pad, true, dt, true)
    }

    fn walk(&mut self, pad: &PadNow, open: bool, dt: f32, driving: bool) -> Vec<MenuPress> {
        let mut out = Vec::new();
        let way = direction(pad, self.going.map(|g| g.0), driving);
        if !open || !self.open {
            // (the stick that steered as the menu opened does not walk through it)
            self.open = open;
            self.going = way.map(|w| (w, f32::INFINITY));
            return out;
        }
        for (button, down) in &pad.presses {
            if !down || driving && !QUICK_MENU.contains(button) {
                continue;
            }
            out.push(match button {
                Button::South => MenuPress::Key(KeyCode::Enter),
                Button::East => MenuPress::Key(KeyCode::Escape),
                Button::LeftTrigger => MenuPress::Page(false),
                Button::RightTrigger => MenuPress::Page(true),
                Button::Start => MenuPress::Leave,
                b => match arrow(*b) {
                    Some(key) => {
                        self.going = Some((key, FIRST_REPEAT));
                        MenuPress::Key(key)
                    }
                    None => continue,
                },
            });
        }
        self.going = match (way, self.going) {
            (Some(way), Some((key, left))) if way == key => {
                let left = left - dt;
                if left <= 0.0 {
                    out.push(MenuPress::Key(key));
                    Some((key, REPEAT))
                } else {
                    Some((key, left))
                }
            }
            (Some(way), _) => {
                out.push(MenuPress::Key(way));
                Some((way, FIRST_REPEAT))
            }
            (None, _) => None,
        };
        out
    }
}

fn arrow(button: Button) -> Option<KeyCode> {
    Some(match button {
        Button::DPadUp => KeyCode::ArrowUp,
        Button::DPadDown => KeyCode::ArrowDown,
        Button::DPadLeft => KeyCode::ArrowLeft,
        Button::DPadRight => KeyCode::ArrowRight,
        _ => return None,
    })
}

fn direction(pad: &PadNow, going: Option<KeyCode>, driving: bool) -> Option<KeyCode> {
    let key = pad.held.iter().rev().find_map(|b| arrow(*b));
    if key.is_some() || driving {
        return key;
    }
    let [x, y, ..] = pad.axes;
    let key = match (x.abs() > y.abs(), x > 0.0, y > 0.0) {
        (true, true, _) => KeyCode::ArrowRight,
        (true, false, _) => KeyCode::ArrowLeft,
        (false, _, true) => KeyCode::ArrowUp,
        (false, _, false) => KeyCode::ArrowDown,
    };
    let enough = if going == Some(key) { 0.4 } else { 0.6 };
    (x.abs().max(y.abs()) > enough).then_some(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 0.05;

    fn pad(axes: [f32; 2], presses: &[(Button, bool)]) -> PadNow {
        let mut p = PadNow::default();
        p.there(true);
        (p.axes[0], p.axes[1]) = (axes[0], axes[1]);
        presses.iter().for_each(|(b, d)| p.press(*b, *d));
        p
    }

    fn open() -> MenuPad {
        let mut m = MenuPad::default();
        assert!(m.step(&pad([0.0; 2], &[]), true, DT).is_empty());
        m
    }

    #[test]
    fn a_tap_shorter_than_a_frame_moves_one_line() {
        let mut m = open();
        let tap = pad(
            [0.0; 2],
            &[(Button::DPadDown, true), (Button::DPadDown, false)],
        );
        assert_eq!(m.step(&tap, true, DT), [MenuPress::Key(KeyCode::ArrowDown)]);
        for _ in 0..20 {
            assert!(m.step(&pad([0.0; 2], &[]), true, DT).is_empty());
        }
    }

    #[test]
    fn a_held_stick_goes_on_and_a_trembling_one_does_not_double() {
        let mut m = open();
        let up = MenuPress::Key(KeyCode::ArrowUp);
        assert_eq!(m.step(&pad([0.0, 0.7], &[]), true, DT), [up]);
        let more: usize = (0..20)
            .map(|k| {
                let y = if k % 2 == 0 { 0.5 } else { 0.65 };
                m.step(&pad([0.0, y], &[]), true, DT).len()
            })
            .sum();
        assert!((4..=7).contains(&more), "{more} lines in a second");
    }

    #[test]
    fn the_stick_that_steers_does_not_turn_the_page_of_the_menu_it_opened() {
        let mut m = MenuPad::default();
        let steering = pad([1.0, 0.0], &[]);
        m.step(&steering, false, DT);
        for _ in 0..40 {
            assert!(m.step(&steering, true, DT).is_empty());
        }
        m.step(&pad([0.0; 2], &[]), true, DT);
        assert_eq!(
            m.step(&steering, true, DT),
            [MenuPress::Key(KeyCode::ArrowRight)]
        );
    }

    #[test]
    fn the_buttons_of_a_menu() {
        let mut m = open();
        let all = pad(
            [0.0; 2],
            &[
                (Button::South, true),
                (Button::East, true),
                (Button::RightTrigger, true),
                (Button::Start, true),
                (Button::North, true),
            ],
        );
        assert_eq!(
            m.step(&all, true, DT),
            [
                MenuPress::Key(KeyCode::Enter),
                MenuPress::Key(KeyCode::Escape),
                MenuPress::Page(true),
                MenuPress::Leave
            ]
        );
    }

    #[test]
    fn a_button_held_acts_once_more_and_a_short_press_does_not() {
        let (mut h, t) = (Held::default(), Instant::now());
        let later = |ms| t + std::time::Duration::from_millis(ms);
        h.press(Button::North, true, t);
        assert_eq!(h.due(later(300)), None);
        assert_eq!(h.due(later(650)), Some("parking_brake_toggle"));
        assert_eq!(h.due(later(1300)), None);
        h.press(Button::North, true, t);
        h.press(Button::North, false, later(200));
        assert_eq!(h.due(later(900)), None);
        h.press(Button::South, true, t);
        assert_eq!(h.due(later(900)), None);
    }

    #[test]
    fn a_button_let_go_in_time_was_a_tap() {
        let (mut h, t) = (Held::default(), Instant::now());
        let later = |ms| t + std::time::Duration::from_millis(ms);
        h.press(Button::Select, true, t);
        assert!(h.press(Button::Select, false, later(200)));
        h.press(Button::Select, true, t);
        assert_eq!(h.due(later(650)), Some("open_menue"));
        assert!(!h.press(Button::Select, false, later(700)));
        h.press(Button::RightThumb, true, t);
        assert!(!h.press(Button::Select, false, later(100)));
        assert_eq!(h.due(later(650)), Some("kw_scheinwerfer_toggle"));
    }

    #[test]
    fn the_quick_menu_leaves_the_stick_and_the_shoulders_to_the_driving() {
        let mut m = open();
        let presses = [Button::RightTrigger, Button::Start, Button::DPadRight];
        let driving = pad([1.0, 0.0], &presses.map(|b| (b, true)));
        let right = MenuPress::Key(KeyCode::ArrowRight);
        assert_eq!(m.step_driving(&driving, DT), [right]);
        let mut m = open();
        for _ in 0..20 {
            assert!(m.step_driving(&pad([1.0, 0.0], &[]), DT).is_empty());
        }
    }

    #[test]
    fn a_pad_that_left_holds_nothing() {
        let mut p = pad([0.0; 2], &[(Button::DPadUp, true)]);
        assert!(p.used() && p.held(Button::DPadUp));
        p.there(false);
        assert!(!p.used() && !p.held(Button::DPadUp));
    }
}
