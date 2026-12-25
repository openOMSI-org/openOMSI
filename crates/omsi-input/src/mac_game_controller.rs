//! The gamepads of an iPhone or an iPad (nothing else reads one there), and Xbox-type
//! controllers on macOS. There Apple's own driver takes the whole USB device over
//! (`ioreg`: `"UsbExclusiveOwner" = "XboxUSBDevice"`) and leaves only a pass-through HID
//! device whose report sits entirely on a vendor-defined usage page - gilrs, and the raw
//! HID elements `mac_hid` reads, find no axis or button on it at all. The GameController
//! framework has Apple's own knowledge of that report, and is the only way to read it.
//! DualSense and DualShock controllers already read fine through gilrs (`controllers.rs`'s
//! `same_hid_device`), so only the Xbox product category is read here, to not create a
//! second, conflicting device for a pad already working.
//!
//! The sticks' and triggers' `value()` read back a plausible number polled cold, straight
//! off the extended gamepad - but a different, wrong one on every poll, the pad sitting
//! untouched (a hardware or IOKit-adjacent timing quirk of this profile, not of ours -
//! `isPressed()` reads buttons fine the same way). The one working path is each element's
//! own `valueChangedHandler` (see `register_axis_handlers`): the values it hands over are
//! the real, current ones. So the handler is the only place axes are ever read; everywhere
//! else reads a cache it fills in.

use crate::system_pads::{AT_REST, BUTTONS, Edge, SystemPad};
use objc2::rc::Retained;
use objc2::runtime::Bool;
use objc2_game_controller::{
    GCController, GCControllerButtonInput, GCControllerDirectionPad, GCDevice, GCExtendedGamepad,
    GCProductCategoryXboxOne,
};
use std::ptr::NonNull;
use std::sync::{Arc, Mutex};

type Changes = Arc<Mutex<Vec<(usize, bool)>>>;

/// Every button tells its own changes, by its place in `system_pads::BUTTONS`: polled once a
/// frame, a press shorter than the frame was lost.
fn register_button_handlers(pad: &GCExtendedGamepad, changes: &Changes) {
    let buttons = unsafe {
        let dpad = pad.dpad();
        [
            Some(pad.buttonA()),
            Some(pad.buttonB()),
            Some(pad.buttonX()),
            Some(pad.buttonY()),
            Some(pad.leftShoulder()),
            Some(pad.rightShoulder()),
            Some(pad.leftTrigger()),
            Some(pad.rightTrigger()),
            pad.leftThumbstickButton(),
            pad.rightThumbstickButton(),
            Some(pad.buttonMenu()),
            pad.buttonOptions(),
            Some(dpad.up()),
            Some(dpad.right()),
            Some(dpad.down()),
            Some(dpad.left()),
        ]
    };
    for (place, button) in buttons.into_iter().enumerate() {
        let Some(button) = button else { continue };
        let changes = changes.clone();
        let handler = block2::RcBlock::new(
            move |_button: NonNull<GCControllerButtonInput>, _v: f32, pressed: Bool| {
                if let Ok(mut changes) = changes.lock() {
                    changes.push((place, pressed.as_bool()));
                }
            },
        );
        unsafe { button.setPressedChangedHandler(block2::RcBlock::as_ptr(&handler)) };
    }
}

/// The sticks (0: left X, 1: left Y, 2: right X, 3: right Y) and triggers (4, 5), on -1..1
/// as every other device's axes are, in the generic axis assignment (Launcher → Controls).
/// Only meaningful called from within the profile's `valueChangedHandler` - see the module
/// doc comment.
fn read_axes(pad: &GCExtendedGamepad) -> [f32; 6] {
    unsafe {
        let (left, right) = (pad.leftThumbstick(), pad.rightThumbstick());
        [
            left.xAxis().value(),
            left.yAxis().value(),
            right.xAxis().value(),
            right.yAxis().value(),
            pad.leftTrigger().value() * 2.0 - 1.0,
            pad.rightTrigger().value() * 2.0 - 1.0,
        ]
    }
}

/// A handler on the whole profile only fires once for every element that changed together
/// in one report - a stick's x and y, say - but not more often than that: this pad's stick,
/// watched that way, read choppier than a DualSense's (a continuous HID poll, not a
/// handler). Each stick and trigger gets its own handler instead, firing on its own change
/// alone, which is what Apple hands to it anyway.
fn register_axis_handlers(gamepad: &GCExtendedGamepad, axes: &Arc<Mutex<[f32; 6]>>) {
    unsafe {
        let left = gamepad.leftThumbstick();
        let store = axes.clone();
        let handler = block2::RcBlock::new(
            move |_pad: NonNull<GCControllerDirectionPad>, x: f32, y: f32| {
                if let Ok(mut store) = store.lock() {
                    store[0] = x;
                    store[1] = y;
                }
            },
        );
        left.setValueChangedHandler(block2::RcBlock::as_ptr(&handler));

        let right = gamepad.rightThumbstick();
        let store = axes.clone();
        let handler = block2::RcBlock::new(
            move |_pad: NonNull<GCControllerDirectionPad>, x: f32, y: f32| {
                if let Ok(mut store) = store.lock() {
                    store[2] = x;
                    store[3] = y;
                }
            },
        );
        right.setValueChangedHandler(block2::RcBlock::as_ptr(&handler));

        let left_trigger = gamepad.leftTrigger();
        let store = axes.clone();
        let handler = block2::RcBlock::new(
            move |_button: NonNull<GCControllerButtonInput>, v: f32, _pressed: Bool| {
                if let Ok(mut store) = store.lock() {
                    store[4] = v * 2.0 - 1.0;
                }
            },
        );
        left_trigger.setValueChangedHandler(block2::RcBlock::as_ptr(&handler));

        let right_trigger = gamepad.rightTrigger();
        let store = axes.clone();
        let handler = block2::RcBlock::new(
            move |_button: NonNull<GCControllerButtonInput>, v: f32, _pressed: Bool| {
                if let Ok(mut store) = store.lock() {
                    store[5] = v * 2.0 - 1.0;
                }
            },
        );
        right_trigger.setValueChangedHandler(block2::RcBlock::as_ptr(&handler));
    }
}

struct Pad {
    controller: Retained<GCController>,
    /// Kept alive: the handlers are on this very object.
    _gamepad: Retained<GCExtendedGamepad>,
    name: String,
    /// The buttons held, as last told.
    down: u16,
    changes: Changes,
    /// Filled in by the profile's `valueChangedHandler` (see `read_axes`), not read here.
    axes: Arc<Mutex<[f32; 6]>>,
}

impl Pad {
    fn new(
        controller: Retained<GCController>,
        gamepad: Retained<GCExtendedGamepad>,
        name: String,
    ) -> Pad {
        let axes = Arc::new(Mutex::new(read_axes(&gamepad)));
        register_axis_handlers(&gamepad, &axes);
        let changes = Changes::default();
        register_button_handlers(&gamepad, &changes);
        Pad {
            controller,
            _gamepad: gamepad,
            name,
            down: 0,
            changes,
            axes,
        }
    }
}

#[cfg(target_os = "macos")]
pub fn monitor_background(on: bool) {
    use objc2::ClassType;
    if GCController::class()
        .metaclass()
        .responds_to(objc2::sel!(setShouldMonitorBackgroundEvents:))
    {
        unsafe { GCController::setShouldMonitorBackgroundEvents(on) };
    }
}

pub struct GcPads {
    pads: Vec<Pad>,
    /// The releases of the pads that left.
    left: Vec<Edge>,
    last_scan: Option<std::time::Instant>,
}

// (the controllers are only touched from the thread that polls the controllers; the
// handler's own `Arc<Mutex<_>>` is Send + Sync on its own)
unsafe impl Send for GcPads {}

impl GcPads {
    pub fn new() -> GcPads {
        GcPads {
            pads: Vec::new(),
            left: Vec::new(),
            last_scan: None,
        }
    }

    /// A controller of the framework's own whose values `set` gives.
    #[cfg(test)]
    pub fn snapshot(set: impl Fn(&GCExtendedGamepad)) -> GcPads {
        let controller = unsafe { GCController::controllerWithExtendedGamepad() };
        let gamepad = unsafe { controller.extendedGamepad() }.unwrap();
        set(&gamepad);
        GcPads {
            pads: vec![Pad::new(controller, gamepad, "Xbox Controller".into())],
            left: Vec::new(),
            last_scan: Some(std::time::Instant::now()),
        }
    }

    /// Find the controllers again when the set of them changed (checked every two
    /// seconds, as `mac_hid` does).
    fn scan(&mut self) {
        if self
            .last_scan
            .is_some_and(|t| t.elapsed().as_secs_f32() < 2.0)
        {
            return;
        }
        self.last_scan = Some(std::time::Instant::now());
        let controllers = unsafe { GCController::controllers() };
        let mut pads = Vec::new();
        for controller in controllers.iter() {
            let category = unsafe { controller.productCategory() };
            let xbox = unsafe { GCProductCategoryXboxOne }.is_some_and(|c| *category == *c);
            let read = xbox || cfg!(target_os = "ios");
            // a controller already known keeps its exact pad, handlers and all: asking
            // the controller for its extended gamepad again, every rescan, handed back a
            // different object each time, and the handlers (registered on the first one)
            // stopped being told about it after a couple of seconds - read as the stick
            // turning jittery, not as it going quiet
            if let Some(i) = self.pads.iter().position(|p| *p.controller == *controller) {
                pads.push(self.pads.remove(i));
                continue;
            }
            log::info!(
                "GameController framework: {category} ({})",
                if read { "read here" } else { "left to gilrs" }
            );
            if !read {
                continue;
            }
            let Some(gamepad) = (unsafe { controller.extendedGamepad() }) else {
                continue;
            };
            let model = if xbox {
                "Xbox Controller".to_string()
            } else {
                category.to_string()
            };
            let taken = |n: &str| pads.iter().chain(&self.pads).any(|p: &Pad| p.name == n);
            let name = std::iter::once(model.clone())
                .chain((2..).map(|n| format!("{model} {n}")))
                .find(|n| !taken(n))
                .unwrap_or(model);
            pads.push(Pad::new(controller, gamepad, name));
        }
        for pad in std::mem::replace(&mut self.pads, pads) {
            log::info!("gamepad gone: {}", pad.name);
            let held = (0..BUTTONS.len()).filter(|k| pad.down & 1 << k != 0);
            self.left.extend(held.map(|k| (pad.name.clone(), k, false)));
        }
    }

    /// The buttons pressed (true) and let go since the last call.
    pub fn poll(&mut self) -> Vec<Edge> {
        self.scan();
        let mut out = std::mem::take(&mut self.left);
        for pad in &mut self.pads {
            let changes = pad.changes.lock().map(|mut c| std::mem::take(&mut *c));
            for (place, down) in changes.unwrap_or_default() {
                let bit = 1 << place;
                pad.down = if down {
                    pad.down | bit
                } else {
                    pad.down & !bit
                };
                out.push((pad.name.clone(), place, down));
            }
        }
        out
    }

    /// Every controller's name and axes, as the `valueChangedHandler` last filled them in.
    pub fn connected(&self) -> Vec<SystemPad> {
        self.pads
            .iter()
            .map(|p| SystemPad {
                name: p.name.clone(),
                id: None,
                axes: p.axes.lock().map_or(AT_REST, |a| *a),
                known: !0,
                gamepad: true,
            })
            .collect()
    }

    /// Let go of everything: what is let go of while the app is away may never be told.
    #[cfg(any(target_os = "ios", test))]
    pub fn let_go(&mut self) {
        for pad in &mut self.pads {
            if let (Ok(mut axes), Ok(mut changes)) = (pad.axes.lock(), pad.changes.lock()) {
                *axes = AT_REST;
                changes.clear();
            }
            let held = (0..BUTTONS.len()).filter(|k| pad.down & 1 << k != 0);
            self.left.extend(held.map(|k| (pad.name.clone(), k, false)));
            pad.down = 0;
        }
    }
}
