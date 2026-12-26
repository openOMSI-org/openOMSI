//! openOMSI's input devices: game controllers (gilrs, DirectInput on Windows, evdev on Linux,
//! the HID and GameController frameworks on macOS), their mappings (`gamectrler.cfg`),
//! force feedback, head tracking (TrackIR / FreeTrack), the keyboard's scan codes and the
//! names of the cockpit's controls. Nothing here knows the game's `App` or the renderer:
//! the application reads these devices each frame and applies what they say.

pub mod actions;
#[cfg(any(target_os = "android", test))]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub mod android_pads;
pub mod auto_setup;
pub mod auto_shift;
pub mod background;
pub mod controllers;
pub mod describe;
pub mod diagnostics;
pub mod ffb_calibration;
pub mod gamepad_profile;
pub mod head_filter;
pub mod headtrack;
pub mod hpattern;
pub mod keys;
pub mod launcher_pads;
pub mod pad_now;
pub mod pedal;
pub mod shortcuts;
pub mod steer_curve;
pub mod stock_keys;
pub mod tobii;
pub mod touch_hud;

#[cfg(windows)]
mod dinput;
#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
mod evdev_buttons;
#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
mod evdev_ff;
#[cfg(any(target_os = "macos", target_os = "ios"))]
mod mac_game_controller;
#[cfg(target_os = "macos")]
mod mac_hid;
#[cfg(any(target_os = "macos", target_os = "ios", target_os = "android", test))]
mod system_pads;
#[cfg(windows)]
mod xinput;
