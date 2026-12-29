//! Gamepads on Android. winit has the window's input queue and takes a stick for a finger, so
//! the pads' events are taken out of the queue before winit sees them (`queue`). Which devices
//! are pads, and their axes, the Java side says (`set_devices`, `LauncherBridge.pads`).

use crate::auto_setup::PEDAL_REST;
use crate::system_pads::{AT_REST, BUTTONS, Edge, SystemPad};
use std::collections::VecDeque;
use std::sync::Mutex;

const X: i32 = 0;
const Y: i32 = 1;
const Z: i32 = 11;
const RX: i32 = 12;
const RY: i32 = 13;
const RZ: i32 = 14;
const HAT_X: i32 = 15;
const HAT_Y: i32 = 16;
const LTRIGGER: i32 = 17;
const RTRIGGER: i32 = 18;
const GAS: i32 = 22;
const BRAKE: i32 = 23;

const NINTENDO: u16 = 0x057e;

const L2: usize = 6;
const R2: usize = 7;
const UP: usize = 12;

/// The place in `BUTTONS` of an Android key code. BACK is some pads' Select button; 188 to 199
/// are the numbered buttons of a pad without names for them, in the usual order.
fn key_place(code: i32) -> Option<usize> {
    Some(match code {
        96 | 189 => 0,
        97 | 190 => 1,
        99 | 188 => 2,
        100 | 191 => 3,
        102 | 192 => 4,
        103 | 193 => 5,
        104 | 194 => L2,
        105 | 195 => R2,
        106 | 198 => 8,
        107 | 199 => 9,
        108 | 197 => 10,
        109 | 196 | 4 => 11,
        19 => UP,
        22 => UP + 1,
        20 => UP + 2,
        21 => UP + 3,
        _ => return None,
    })
}

/// How a pad's axes are laid out: Android passes on what the driver or its key layout file says.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Layout {
    right: Option<(i32, i32)>,
    /// The trigger axes from 0 to 1 are there.
    triggers: bool,
    /// Without them, the axes from -1 to 1 the triggers come on.
    centred: Option<(i32, i32)>,
}

impl Layout {
    fn of(axes: &[i32], sony: bool) -> Layout {
        let has = |a: i32| axes.contains(&a);
        let triggers = [LTRIGGER, RTRIGGER, GAS, BRAKE].into_iter().any(has);
        let z = (has(Z) && has(RZ)).then_some((Z, RZ));
        let r = (has(RX) && has(RY)).then_some((RX, RY));
        // Linux's drivers have the right stick on Rx and Ry and the triggers on Z and Rz; a
        // Sony pad without its driver has them the other way round.
        let (right, centred) = match (z, r) {
            (Some(z), Some(r)) if !triggers && !sony => (Some(r), Some(z)),
            (Some(z), r) => (Some(z), r.filter(|_| !triggers)),
            (None, r) => (r, None),
        };
        Layout {
            right,
            triggers,
            centred,
        }
    }
}

struct Pad {
    device: i32,
    name: String,
    id: Option<(u16, u16)>,
    layout: Layout,
    axes: [f32; 6],
    /// The buttons held by their keys, and the D-pad's by its hat.
    keys: u16,
    hat: u16,
    down: u16,
    /// The trigger axes that have moved: until then a centred one reads 0, half way, and a
    /// Switch without analog trigger emulation only sends the triggers' keys.
    woken: [bool; 2],
    /// A device with numbered buttons only, which Android calls a joystick: a wheel can be one.
    numbered: bool,
    wheel: bool,
    /// The axes that moved, by bit: until then Android has them at 0.
    known: u8,
}

impl Pad {
    fn tell_wheel(&mut self, value: &impl Fn(i32) -> f32) {
        let raw = [X, Y, Z, RX, RY, RZ].map(value);
        for (k, v) in raw.into_iter().enumerate() {
            // a stick leaves its centre by degrees, a pedal is heard of first near its rest
            let end = if self.layout.centred.is_some() {
                v
            } else {
                v.abs()
            };
            let first = self.known & 1 << k == 0;
            if !self.wheel && first && matches!(k, 2 | 5) && end >= PEDAL_REST {
                log::info!("{} has pedals: it is no gamepad", self.name);
                self.wheel = true;
            }
            self.known |= ((v != 0.0) as u8) << k;
        }
        if self.wheel {
            self.axes = raw;
        }
    }

    fn sticks(&mut self, value: &impl Fn(i32) -> f32) {
        let right = self
            .layout
            .right
            .map_or((0.0, 0.0), |(x, y)| (value(x), -value(y)));
        self.axes[..4].copy_from_slice(&[value(X), -value(Y), right.0, right.1]);
        if self.layout.triggers {
            let full = |a, b| value(a).max(value(b)).clamp(0.0, 1.0) * 2.0 - 1.0;
            self.axes[4] = full(LTRIGGER, BRAKE);
            self.axes[5] = full(RTRIGGER, GAS);
            for (woken, axis) in self.woken.iter_mut().zip(&self.axes[4..]) {
                *woken |= *axis > -1.0;
            }
        } else if let Some((left, right)) = self.layout.centred {
            for (k, axis) in [left, right].into_iter().enumerate() {
                let v = value(axis);
                self.woken[k] |= v != 0.0;
                self.axes[4 + k] = if self.woken[k] { v } else { -1.0 };
            }
        }
    }
}

#[derive(Default)]
struct Pads {
    pads: Vec<Pad>,
    edges: VecDeque<Edge>,
    /// The number of the first of `edges`: each reader keeps its own place in them.
    first: u64,
}

impl Pads {
    fn push(&mut self, edge: Edge) {
        self.edges.push_back(edge);
        if self.edges.len() > 256 {
            self.edges.pop_front();
            self.first += 1;
        }
    }

    /// Tell what changed between the buttons held and those last told.
    fn settle(&mut self, at: usize) {
        let pad = &mut self.pads[at];
        let mut now = pad.keys | pad.hat;
        if !pad.wheel {
            let axes = pad.layout.triggers || pad.layout.centred.is_some();
            let nintendo = pad.id.is_some_and(|(vendor, _)| vendor == NINTENDO);
            for (k, button) in [L2, R2].into_iter().enumerate() {
                let axis = &mut pad.axes[4 + k];
                if !axes || nintendo && !pad.woken[k] {
                    *axis = if now & 1 << button != 0 { 1.0 } else { -1.0 };
                }
                now = now & !(1 << button) | ((*axis > 0.0) as u16) << button;
            }
        }
        let changed = now ^ pad.down;
        pad.down = now;
        let name = pad.name.clone();
        for place in (0..BUTTONS.len()).filter(|p| changed & 1 << p != 0) {
            self.push((name.clone(), place, now & 1 << place != 0));
        }
    }

    fn let_go(&mut self, at: usize) {
        let pad = &mut self.pads[at];
        (pad.keys, pad.hat, pad.axes, pad.woken) = (0, 0, AT_REST, [false; 2]);
        if pad.wheel {
            pad.known = 0;
        }
        self.settle(at);
    }

    /// The pads connected now, one a line: `id vendor product gamepad axis,axis,... name`,
    /// `gamepad` 0 for a device with numbered buttons only.
    fn set_devices(&mut self, list: &str) {
        let mut now: Vec<Pad> = Vec::new();
        for line in list.lines() {
            let mut part = line.splitn(6, '\t');
            let mut num = || part.next().and_then(|p| p.parse::<i32>().ok());
            let (Some(device), Some(vendor), Some(product), Some(gamepad)) =
                (num(), num(), num(), num())
            else {
                continue;
            };
            let axes: Vec<i32> = part
                .next()
                .unwrap_or("")
                .split(',')
                .filter_map(|a| a.parse().ok())
                .collect();
            let model = part.next().unwrap_or("").trim();
            let model = if model.is_empty() { "Gamepad" } else { model };
            let layout = Layout::of(&axes, vendor == 0x054c);
            let id = u16::try_from(vendor)
                .ok()
                .zip(u16::try_from(product).ok())
                .filter(|id| *id != (0, 0));
            if let Some(at) = self
                .pads
                .iter()
                .position(|p| p.device == device && p.layout == layout)
            {
                now.push(self.pads.remove(at));
                continue;
            }
            let mut name = model.to_string();
            let taken = |n: &str, a: &[Pad], b: &[Pad]| {
                a.iter().chain(b).any(|p| p.name == n && p.device != device)
            };
            let mut n = 2;
            while taken(&name, &now, &self.pads) {
                name = format!("{model} {n}");
                n += 1;
            }
            log::info!(
                "gamepad connected: {name} ({vendor:04x}:{product:04x}, axes {axes:?}, {layout:?})"
            );
            now.push(Pad {
                device,
                name,
                id,
                layout,
                axes: AT_REST,
                keys: 0,
                hat: 0,
                down: 0,
                woken: [false; 2],
                numbered: gamepad == 0,
                wheel: gamepad == 0
                    && crate::auto_setup::known_wheel(model, id.unwrap_or_default()),
                known: 0,
            });
        }
        for at in 0..self.pads.len() {
            log::info!("gamepad gone: {}", self.pads[at].name);
            self.let_go(at);
        }
        self.pads = now;
    }

    fn at(&self, device: i32) -> Option<usize> {
        self.pads.iter().position(|p| p.device == device)
    }

    /// A key of `device`; false when it is no pad's button, and winit's.
    fn key(&mut self, device: i32, code: i32, down: bool) -> bool {
        let (Some(at), Some(place)) = (self.at(device), key_place(code)) else {
            return false;
        };
        let bit = 1 << place;
        let keys = &mut self.pads[at].keys;
        *keys = if down { *keys | bit } else { *keys & !bit };
        self.settle(at);
        true
    }

    fn samples(
        &mut self,
        device: i32,
        past: usize,
        value: impl Fn(i32, Option<usize>) -> f32,
    ) -> bool {
        (0..past)
            .map(Some)
            .chain([None])
            .all(|sample| self.motion(device, |axis| value(axis, sample)))
    }

    /// The sticks, triggers and hat of `device` (`value` by axis); false when it is no pad.
    fn motion(&mut self, device: i32, value: impl Fn(i32) -> f32) -> bool {
        let Some(at) = self.at(device) else {
            return false;
        };
        let pad = &mut self.pads[at];
        if pad.numbered {
            pad.tell_wheel(&value);
        }
        if !pad.wheel {
            pad.sticks(&value);
        }
        let (x, y) = (value(HAT_X), value(HAT_Y));
        let held = [y < -0.5, x > 0.5, y > 0.5, x < -0.5];
        pad.hat = held
            .iter()
            .enumerate()
            .fold(0, |h, (k, on)| h | (*on as u16) << (UP + k));
        self.settle(at);
        true
    }
}

static PADS: Mutex<Option<Pads>> = Mutex::new(None);

fn with<T>(f: impl FnOnce(&mut Pads) -> T) -> T {
    let mut pads = PADS.lock().unwrap_or_else(|e| e.into_inner());
    f(pads.get_or_insert_with(Pads::default))
}

pub fn set_devices(list: &str) {
    with(|p| p.set_devices(list));
}

pub fn key(device: i32, code: i32, down: bool) -> bool {
    with(|p| p.key(device, code, down))
}

/// One event of the sticks: its `past` samples (`Some`), which a D-pad tapped within a frame is
/// only in, then the last (`None`).
pub fn motion(device: i32, past: usize, value: impl Fn(i32, Option<usize>) -> f32) -> bool {
    with(|p| p.samples(device, past, value))
}

/// Let go of everything: the window left the front, and the releases go to another one.
pub(crate) fn let_go() {
    with(|p| (0..p.pads.len()).for_each(|at| p.let_go(at)));
}

/// The game's or the launcher's reading of the pads.
pub(crate) struct Reader(u64);

impl Reader {
    pub(crate) fn new() -> Reader {
        Reader(with(|p| p.first + p.edges.len() as u64))
    }

    pub(crate) fn poll(&mut self) -> Vec<Edge> {
        with(|p| {
            let from = self.0.saturating_sub(p.first) as usize;
            self.0 = p.first + p.edges.len() as u64;
            p.edges.iter().skip(from).cloned().collect()
        })
    }

    pub(crate) fn connected(&self) -> Vec<SystemPad> {
        with(|p| {
            p.pads
                .iter()
                .map(|p| SystemPad {
                    name: p.name.clone(),
                    id: p.id,
                    axes: p.axes,
                    known: if p.wheel { p.known } else { !0 },
                    gamepad: !p.wheel,
                })
                .collect()
        })
    }
}

#[cfg(target_os = "android")]
mod queue {
    use std::ffi::{c_char, c_int, c_void};
    use std::sync::OnceLock;

    #[link(name = "android")]
    unsafe extern "C" {
        fn AInputQueue_finishEvent(queue: *mut c_void, event: *mut c_void, handled: c_int);
        fn AInputEvent_getType(event: *const c_void) -> i32;
        fn AInputEvent_getDeviceId(event: *const c_void) -> i32;
        fn AInputEvent_getSource(event: *const c_void) -> i32;
        fn AKeyEvent_getAction(event: *const c_void) -> i32;
        fn AKeyEvent_getKeyCode(event: *const c_void) -> i32;
        fn AMotionEvent_getAxisValue(event: *const c_void, axis: i32, pointer: usize) -> f32;
        fn AMotionEvent_getHistorySize(event: *const c_void) -> usize;
        fn AMotionEvent_getHistoricalAxisValue(
            event: *const c_void,
            axis: i32,
            pointer: usize,
            sample: usize,
        ) -> f32;
    }

    const KEY: i32 = 1;
    const MOTION: i32 = 2;
    const JOYSTICK: i32 = 0x0100_0010;

    type GetEvent = unsafe extern "C" fn(*mut c_void, *mut *mut c_void) -> i32;

    fn system() -> GetEvent {
        static REAL: OnceLock<GetEvent> = OnceLock::new();
        *REAL.get_or_init(|| unsafe {
            let lib = libc::dlopen(c"libandroid.so".as_ptr(), libc::RTLD_NOW);
            let real = libc::dlsym(lib, c"AInputQueue_getEvent".as_ptr() as *const c_char);
            assert!(!real.is_null(), "libandroid.so has no AInputQueue_getEvent");
            std::mem::transmute::<*mut c_void, GetEvent>(real)
        })
    }

    unsafe fn take(event: *const c_void) -> bool {
        unsafe {
            let device = AInputEvent_getDeviceId(event);
            match AInputEvent_getType(event) {
                KEY => super::key(
                    device,
                    AKeyEvent_getKeyCode(event),
                    AKeyEvent_getAction(event) == 0,
                ),
                MOTION if AInputEvent_getSource(event) & JOYSTICK == JOYSTICK => {
                    let past = AMotionEvent_getHistorySize(event);
                    super::motion(device, past, |axis, sample| match sample {
                        Some(k) => AMotionEvent_getHistoricalAxisValue(event, axis, 0, k),
                        None => AMotionEvent_getAxisValue(event, axis, 0),
                    })
                }
                _ => false,
            }
        }
    }

    /// In the place of the system's function of that name for this library's own calls (the
    /// linker takes the one defined here first): the pads' events stay here, all others go on.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn AInputQueue_getEvent(queue: *mut c_void, event: *mut *mut c_void) -> i32 {
        loop {
            let status = unsafe { system()(queue, event) };
            if status < 0 || !unsafe { take(*event) } {
                return status;
            }
            unsafe { AInputQueue_finishEvent(queue, *event, 1) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system_pads::number;
    use gilrs::Button;

    const XBOX: &str = "7\t1118\t2835\t1\t0,1,11,14,22,23,15,16\tXbox Wireless Controller";

    fn pads(list: &str) -> Pads {
        let mut p = Pads::default();
        p.set_devices(list);
        p
    }

    fn told(p: &mut Pads) -> Vec<(Button, bool)> {
        let edges = p.edges.drain(..).map(|e| (BUTTONS[e.1], e.2));
        edges.collect()
    }

    #[test]
    fn the_layouts_android_reports() {
        let bluetooth = Layout::of(&[X, Y, Z, RZ, GAS, BRAKE], false);
        assert_eq!((bluetooth.right, bluetooth.triggers), (Some((Z, RZ)), true));
        let xpad = Layout::of(&[X, Y, Z, RX, RY, RZ, HAT_X, HAT_Y], false);
        assert_eq!((xpad.right, xpad.centred), (Some((RX, RY)), Some((Z, RZ))));
        let sony = Layout::of(&[X, Y, Z, RX, RY, RZ], true);
        assert_eq!((sony.right, sony.centred), (Some((Z, RZ)), Some((RX, RY))));
        let mapped = Layout::of(&[X, Y, RX, RY, LTRIGGER, RTRIGGER], false);
        assert_eq!((mapped.right, mapped.triggers), (Some((RX, RY)), true));
        assert_eq!(
            Layout::of(&[X, Y, Z, RZ], false).right,
            Some((Z, RZ)),
            "a cheap pad whose triggers are buttons"
        );
    }

    #[test]
    fn gas_and_brake_are_the_triggers_and_up_is_positive() {
        let mut p = pads(XBOX);
        assert!(p.motion(7, |a| match a {
            X => -0.5,
            Y | RZ => -1.0,
            GAS => 1.0,
            _ => 0.0,
        }));
        assert_eq!(p.pads[0].axes, [-0.5, 1.0, 0.0, 1.0, -1.0, 1.0]);
        assert_eq!(told(&mut p), [(Button::RightTrigger2, true)]);
    }

    #[test]
    fn a_trigger_on_a_centred_axis_is_not_half_pressed_before_it_moves() {
        let mut p = pads("3\t0\t0\t1\t0,1,11,12,13,14\tPad");
        p.motion(3, |_| 0.0);
        assert_eq!(p.pads[0].axes[4..], [-1.0, -1.0]);
        p.motion(3, |a| if a == RZ { -0.2 } else { 0.0 });
        assert_eq!(p.pads[0].axes[4..], [-1.0, -0.2]);
        p.motion(3, |_| 0.0);
        assert_eq!(p.pads[0].axes[4..], [-1.0, 0.0]);
    }

    #[test]
    fn triggers_that_are_buttons_press_the_pedals_all_the_way() {
        let mut p = pads("3\t0\t0\t1\t0,1,11,14\tPad");
        p.key(3, 105, true);
        p.motion(3, |_| 0.0);
        assert_eq!(p.pads[0].axes[4..], [-1.0, 1.0]);
        p.key(3, 105, false);
        assert_eq!(p.pads[0].axes[5], -1.0);
    }

    #[test]
    fn joy_cons_on_a_switch_drive_with_and_without_analog_triggers() {
        let joy_cons = "5\t1406\t8200\t1\t0,1,17,11,14,18,15,16\tNintendo Switch Combined Joy-Cons";
        let mut p = pads(joy_cons);
        p.motion(5, |a| match a {
            X => -0.5,
            RTRIGGER => 1.0,
            _ => 0.0,
        });
        assert_eq!(p.pads[0].axes, [-0.5, 0.0, 0.0, 0.0, -1.0, 1.0]);
        assert_eq!(told(&mut p), [(Button::RightTrigger2, true)]);

        let mut p = pads(joy_cons);
        p.key(5, 105, true);
        p.motion(5, |a| if a == X { 0.5 } else { 0.0 });
        assert_eq!(p.pads[0].axes, [0.5, 0.0, 0.0, 0.0, -1.0, 1.0]);
        p.key(5, 105, false);
        assert_eq!(p.pads[0].axes[4..], [-1.0, -1.0]);
        assert_eq!(
            told(&mut p),
            [
                (Button::RightTrigger2, true),
                (Button::RightTrigger2, false)
            ]
        );
    }

    #[test]
    fn a_trigger_with_an_axis_and_a_key_follows_its_axis() {
        let sony = "7\t1356\t3302\t1\t0,1,11,12,13,14,15,16\tDualSense Wireless Controller";
        let numbered = "7\t1\t2\t0\t0,1,22,23\tRacing Set";
        for (pad, gas, rest) in [(XBOX, GAS, 0.0), (sony, RY, -1.0), (numbered, GAS, 0.0)] {
            let mut p = pads(pad);
            p.key(7, 105, true);
            assert_eq!(p.pads[0].axes[4..], [-1.0, -1.0], "{pad}");
            p.motion(7, |a| if a == gas { 1.0 } else { 0.0 });
            assert_eq!(p.pads[0].axes[5], 1.0, "{pad}");
            p.motion(7, |a| if a == gas { rest } else { 0.0 });
            assert_eq!(p.pads[0].axes[5], -1.0, "{pad}");
            p.key(7, 105, false);
            let once = [
                (Button::RightTrigger2, true),
                (Button::RightTrigger2, false),
            ];
            assert_eq!(told(&mut p), once, "{pad}");
        }
    }

    #[test]
    fn a_held_trigger_is_let_go_with_the_window() {
        let joy_cons = "7\t1406\t8200\t1\t0,1,17,11,14,18,15,16\tJoy-Cons";
        for (pad, by_key) in [(XBOX, false), (joy_cons, false), (joy_cons, true)] {
            let mut p = pads(pad);
            if by_key {
                p.key(7, 105, true);
            } else {
                p.motion(7, |a| matches!(a, GAS | RTRIGGER) as u8 as f32);
            }
            assert_eq!(p.pads[0].axes[5], 1.0);
            p.let_go(0);
            assert_eq!(p.pads[0].axes, AT_REST);
            assert_eq!(told(&mut p).last(), Some(&(Button::RightTrigger2, false)));
        }
    }

    #[test]
    fn a_dpad_told_as_hat_and_as_keys_is_pressed_once() {
        let mut p = pads(XBOX);
        p.motion(7, |a| if a == HAT_X { -1.0 } else { 0.0 });
        p.key(7, 21, true);
        assert_eq!(told(&mut p), [(Button::DPadLeft, true)]);
        p.motion(7, |_| 0.0);
        assert_eq!(told(&mut p), []);
        p.key(7, 21, false);
        assert_eq!(told(&mut p), [(Button::DPadLeft, false)]);
    }

    #[test]
    fn a_press_shorter_than_a_frame_is_told_whole() {
        let mut p = pads(XBOX);
        p.key(7, 96, true);
        p.key(7, 96, false);
        assert_eq!(
            told(&mut p),
            [(Button::South, true), (Button::South, false)]
        );
    }

    #[test]
    fn a_tap_within_one_event_is_told_whole() {
        let mut p = pads(XBOX);
        let hat = [-1.0, 0.0, 0.0];
        let gas = [0.0, 1.0, 0.0];
        assert!(p.samples(7, 2, |axis, sample| match axis {
            HAT_X => hat[sample.unwrap_or(2)],
            GAS => gas[sample.unwrap_or(2)],
            _ => 0.0,
        }));
        assert_eq!(
            told(&mut p),
            [
                (Button::DPadLeft, true),
                (Button::RightTrigger2, true),
                (Button::DPadLeft, false),
                (Button::RightTrigger2, false),
            ]
        );
        assert_eq!(p.pads[0].axes, AT_REST);
        assert!(!p.samples(1, 2, |_, _| 1.0), "a finger with a history");
    }

    #[test]
    fn a_pad_that_leaves_lets_go_and_comes_back_at_rest() {
        let mut p = pads(XBOX);
        p.key(7, 102, true);
        p.motion(7, |a| if a == GAS || a == X { 1.0 } else { 0.0 });
        told(&mut p);
        p.set_devices("");
        assert_eq!(
            told(&mut p),
            [(Button::LeftTrigger, false), (Button::RightTrigger2, false)]
        );
        assert!(p.pads.is_empty());
        p.set_devices(&XBOX.replacen('7', "9", 1));
        assert_eq!(p.pads[0].name, "Xbox Wireless Controller");
        assert_eq!(p.pads[0].axes, AT_REST);
    }

    #[test]
    fn a_second_pad_arriving_leaves_the_first_as_it_is() {
        let mut p = pads(XBOX);
        p.key(7, 96, true);
        told(&mut p);
        p.set_devices(&format!("{XBOX}\n{}", XBOX.replacen('7', "8", 1)));
        assert_eq!(told(&mut p), []);
        assert_eq!(p.pads[0].keys, 1);
        assert_eq!(p.pads[1].name, "Xbox Wireless Controller 2");
    }

    #[test]
    fn a_wheel_is_listed_and_drives_nothing_by_itself() {
        let g29 = "4\t1133\t49743\t0\t0,1,11,14,15,16\tDriving Force Racing Wheel";
        let p = pads(g29);
        assert!(p.pads[0].wheel, "known by its ids (046d:c24f)");
        // another maker's: the pedals rest at 1, and Android has them at 0 until they move
        let mut p = pads(&g29.replace("1133\t49743", "1\t2").replace("Wheel", "Set"));
        p.motion(4, |a| if a == X { 0.3 } else { 0.0 });
        assert!(!p.pads[0].wheel);
        assert_eq!(p.pads[0].axes[4..], [-1.0, -1.0]);
        p.motion(4, |a| {
            [(X, 0.3), (Z, 0.98)]
                .iter()
                .find(|v| v.0 == a)
                .map_or(0.0, |v| v.1)
        });
        assert!(p.pads[0].wheel);
        assert_eq!(p.pads[0].axes, [0.3, 0.0, 0.98, 0.0, 0.0, 0.0]);
        assert_eq!(p.pads[0].known, 0b101, "the brake has not been heard of");
        p.key(4, 189, true);
        assert_eq!(told(&mut p), [(Button::South, true)], "to be assigned");
        p.let_go(0);
        assert_eq!(p.pads[0].known, 0, "no pedal stays down in the background");
    }

    #[test]
    fn a_pad_with_numbered_buttons_only_is_a_pad() {
        let mut p = pads("4\t121\t6\t0\t0,1,11,14,15,16\tUSB Gamepad");
        // (in its digital mode the D-pad is the left stick, at once at its end)
        p.motion(4, |a| if a == Y { 1.0 } else { 0.0 });
        for z in [0.2, 0.6, 1.0] {
            p.motion(4, |a| if a == Z { z } else { 0.0 });
        }
        assert!(!p.pads[0].wheel);
        assert_eq!(p.pads[0].axes, [0.0, 0.0, 1.0, 0.0, -1.0, -1.0]);
    }

    #[test]
    fn what_is_no_pads_goes_on_to_winit() {
        let mut p = pads(XBOX);
        assert!(!p.key(1, 4, true), "the phone's own back key");
        assert!(!p.key(1, 19, true), "a keyboard's arrow");
        assert!(!p.key(7, 24, true), "a volume key");
        assert!(!p.motion(1, |_| 0.0), "a finger, a mouse, a stylus");
        let mut none = Pads::default();
        assert!(!none.key(7, 96, true));
        assert_eq!(p.edges.len() + none.edges.len(), 0);
    }

    #[test]
    fn the_buttons_have_the_numbers_of_the_other_systems() {
        assert_eq!(number(key_place(97).unwrap()), 1);
        assert_eq!(
            number(key_place(21).unwrap()),
            crate::controllers::HAT_BUTTONS + 3
        );
    }
}
