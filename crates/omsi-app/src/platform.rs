//! What differs between a computer and a phone, in one place.
//!
//! A phone or a tablet runs the launcher and the game in one process (see `android.rs`,
//! `ios.rs`): ending a session goes back to the launcher instead of ending the program,
//! and the game is driven by fingers (see `touch.rs`).

use std::sync::atomic::{AtomicBool, Ordering};
use winit::event_loop::ActiveEventLoop;

/// Built for a phone or a tablet (Android, iPhone, iPad).
pub const MOBILE: bool = cfg!(any(target_os = "android", target_os = "ios"));

/// The session asked to end (a phone: back to the launcher, the program runs on).
static LEAVE: AtomicBool = AtomicBool::new(false);

/// End the session: the program on a computer, back to the launcher on a phone.
pub(crate) fn exit(event_loop: &ActiveEventLoop) {
    if MOBILE {
        LEAVE.store(true, Ordering::Relaxed);
    } else {
        event_loop.exit();
    }
}

/// Whether the session asked to end since the last call.
#[allow(dead_code)]
pub(crate) fn take_leave() -> bool {
    LEAVE.swap(false, Ordering::Relaxed)
}

/// The on-screen controls: always on a phone; `OMSI_TOUCH=1` shows them on a computer
/// (driven by `touch` commands of `OMSI_INPUT`, or the mouse as a finger).
pub(crate) fn touch_controls() -> bool {
    MOBILE || omsi_cfg::flags::OMSI_TOUCH.is_set()
}

/// The phone's tilt as a steering wheel's turn (-1 left .. 1 right), when the tilt sensor
/// is on and there is one.
pub(crate) fn tilt_steering() -> Option<f32> {
    #[cfg(target_os = "android")]
    {
        crate::android::tilt()
    }
    #[cfg(target_os = "ios")]
    {
        crate::apple::tilt()
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        None
    }
}

/// Switch the tilt sensor on or off (it costs battery while on).
pub(crate) fn set_tilt(on: bool) {
    #[cfg(target_os = "android")]
    crate::android::set_tilt(on);
    #[cfg(target_os = "ios")]
    crate::apple::set_tilt(on);
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let _ = on;
}

pub(crate) fn text_input(window: Option<&winit::window::Window>, on: bool) {
    if let Some(w) = window {
        w.set_ime_allowed(on);
    }
    #[cfg(target_os = "android")]
    crate::android::soft_keyboard(on);
    #[cfg(test)]
    TEXT_INPUT_ON.with(|t| t.set(on));
}

pub(crate) fn phone_keyboard(window: Option<&winit::window::Window>, on: bool) {
    #[cfg(test)]
    PHONE_KEYBOARD_ON.with(|t| t.set(on));
    if MOBILE {
        text_input(window, on);
    }
}

#[cfg(test)]
thread_local! {
    pub(crate) static TEXT_INPUT_ON: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    pub(crate) static PHONE_KEYBOARD_ON: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Ask the system for the microphone now (Android's runtime permission; the other systems ask
/// when the microphone is first opened, which the voice engine does for a moment).
pub(crate) fn request_microphone() {
    #[cfg(target_os = "android")]
    crate::android::request_microphone();
}

/// A short buzz of the phone (a button that did something the eye may miss).
pub(crate) fn buzz(ms: u32) {
    #[cfg(target_os = "android")]
    crate::android::vibrate(ms);
    #[cfg(target_os = "ios")]
    crate::apple::buzz(ms);
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let _ = ms;
}

/// Show a saved file in the system's file browser, selected (Finder, Explorer; the folder
/// on Linux). Nothing on a phone: its photos are in the gallery (`to_gallery`).
pub(crate) fn reveal(path: &std::path::Path) {
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open")
        .arg("-R")
        .arg(path)
        .spawn();
    #[cfg(target_os = "windows")]
    let _ = std::process::Command::new("explorer")
        .arg(format!("/select,{}", path.display()))
        .spawn();
    #[cfg(all(
        unix,
        not(target_os = "macos"),
        not(target_os = "android"),
        not(target_os = "ios")
    ))]
    let _ = std::process::Command::new("xdg-open")
        .arg(path.parent().unwrap_or(path))
        .spawn();
    #[cfg(any(target_os = "android", target_os = "ios"))]
    let _ = path;
}

/// A picture just saved shown in the phone's gallery at once (the media scanner would find
/// it only some time later). Nothing on a computer.
pub(crate) fn to_gallery(path: &std::path::Path) {
    #[cfg(target_os = "android")]
    crate::android::scan_media(path);
    #[cfg(not(target_os = "android"))]
    let _ = path;
}

/// What of the window's edges the system covers, in pixels (left, top, right, bottom): an
/// iPhone's island and rounded corners, an Android phone's camera cut-out (its window reaches
/// under it, see `OmsiActivity`); nothing elsewhere.
pub(crate) fn safe_insets() -> (f32, f32, f32, f32) {
    #[cfg(target_os = "ios")]
    {
        crate::apple::safe_insets()
    }
    #[cfg(target_os = "android")]
    {
        crate::android::safe_insets()
    }
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    {
        (0.0, 0.0, 0.0, 0.0)
    }
}

pub(crate) fn surface_size(window: &winit::window::Window) -> winit::dpi::PhysicalSize<u32> {
    #[cfg(target_os = "ios")]
    {
        window.outer_size()
    }
    #[cfg(not(target_os = "ios"))]
    {
        window.inner_size()
    }
}
