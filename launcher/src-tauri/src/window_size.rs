use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};
use tauri::LogicalSize;

const MIN: LogicalSize<f64> = LogicalSize::new(960.0, 620.0);
const ASSISTANT: LogicalSize<f64> = LogicalSize::new(830.0, 650.0);

const SYSTEM_FRAME: bool = cfg!(target_os = "macos");
// (GTK applies a change of it later: a window maximised right after it stayed out of place)
const ASSISTANT_RESIZABLE: bool = cfg!(target_os = "linux");

static IN_ASSISTANT: AtomicBool = AtomicBool::new(false);
static SEEN: LazyLock<Mutex<Seen>> = LazyLock::new(|| Mutex::new(Seen::only(load_from(&path()))));

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct WindowSize {
    pub width: u32,
    pub height: u32,
    pub maximized: bool,
}

impl Default for WindowSize {
    fn default() -> Self {
        Self {
            width: 1280,
            height: 800,
            maximized: true,
        }
    }
}

/// The last two sizes of the window while it did not fill the screen, and whether it fills it.
#[derive(Clone, Copy)]
struct Seen {
    last: (u32, u32),
    earlier: (u32, u32),
    filled: bool,
    stale: Option<((u32, u32), Instant)>,
}

impl Seen {
    fn only(size: WindowSize) -> Self {
        let last = (size.width, size.height);
        Self {
            last,
            earlier: last,
            filled: size.maximized,
            stale: None,
        }
    }

    fn see(&mut self, size: (u32, u32), filled: bool, at: Instant) {
        let stale = self
            .stale
            .is_some_and(|(old, until)| at < until && (size.0 == old.0 || size.1 == old.1));
        if stale {
            return;
        }
        self.filled = filled;
        if filled && size == self.last {
            self.last = self.earlier;
        } else if !filled && size != self.last {
            self.earlier = std::mem::replace(&mut self.last, size);
        }
    }

    /// `now` is none while the window is minimised.
    fn to_keep(self, now: Option<((u32, u32), bool)>) -> WindowSize {
        let (now, filled) =
            now.unwrap_or((if self.filled { (0, 0) } else { self.last }, self.filled));
        let (width, height) = match filled {
            false => now,
            // (Linux can report the filled size before it calls the window maximised)
            true if self.last == now => self.earlier,
            true => self.last,
        };
        WindowSize {
            width,
            height,
            maximized: filled,
        }
    }
}

fn path() -> std::path::PathBuf {
    omsi_launcher_lib::data_dir().join("launcher-window.json")
}

fn load_from(path: &Path) -> WindowSize {
    omsi_launcher_lib::read_json(path).unwrap_or_default()
}

fn store(size: WindowSize) {
    let written = serde_json::to_vec_pretty(&size)
        .map_err(std::io::Error::from)
        .and_then(|bytes| omsi_cfg::write_whole(&path(), &bytes));
    if let Err(e) = written {
        omsi_launcher_lib::log_to_file(&format!("the window's size could not be kept: {e}"));
    }
}

fn assistant_is_next() -> bool {
    let setup = omsi_launcher_lib::auto_setup::status();
    !crate::selftest() && !path().exists() && setup["new_player"] == true && setup["done"] != true
}

pub fn shape<'a, R: tauri::Runtime, M: tauri::Manager<R>>(
    builder: tauri::WebviewWindowBuilder<'a, R, M>,
) -> tauri::WebviewWindowBuilder<'a, R, M> {
    let assistant = assistant_is_next();
    IN_ASSISTANT.store(assistant, Ordering::Relaxed);
    if assistant {
        return builder
            .inner_size(ASSISTANT.width, ASSISTANT.height)
            .resizable(ASSISTANT_RESIZABLE)
            .decorations(false);
    }
    let size = load_from(&path());
    builder
        .inner_size(size.width.into(), size.height.into())
        .min_inner_size(MIN.width, MIN.height)
        .decorations(SYSTEM_FRAME)
        .maximized(size.maximized && !crate::selftest())
}

pub fn set_assistant(window: &tauri::WebviewWindow, on: bool) -> tauri::Result<()> {
    if crate::selftest() || IN_ASSISTANT.load(Ordering::Relaxed) == on {
        return Ok(());
    }
    if on {
        save(&window.as_ref().window());
    }
    IN_ASSISTANT.store(on, Ordering::Relaxed);
    if on {
        window.set_fullscreen(false)?;
        window.unmaximize()?;
        window.set_min_size(None::<LogicalSize<f64>>)?;
        window.set_resizable(ASSISTANT_RESIZABLE)?;
        window.set_decorations(false)?;
        window.set_size(ASSISTANT)?;
        return window.center();
    }
    let size = load_from(&path());
    let assistant = logical_size(&window.as_ref().window());
    window.set_decorations(SYSTEM_FRAME)?;
    window.set_resizable(true)?;
    window.set_min_size(Some(MIN))?;
    window.set_size(LogicalSize::new(size.width, size.height))?;
    window.center()?;
    if size.maximized {
        window.maximize()?;
    }
    // (Linux still reports the assistant's size for a moment)
    *SEEN.lock().unwrap() = Seen {
        stale: assistant.map(|old| (old, Instant::now() + Duration::from_secs(2))),
        ..Seen::only(size)
    };
    store(size);
    Ok(())
}

/// The page draws the window's buttons: without a page the system's title bar has to close it.
pub fn page_missing(window: &tauri::WebviewWindow) {
    if !crate::PAGE_READY.load(Ordering::Relaxed) {
        let _ = window.set_decorations(true);
    }
}

pub fn page_drawn(window: &tauri::WebviewWindow) {
    let _ = window.set_decorations(SYSTEM_FRAME && !IN_ASSISTANT.load(Ordering::Relaxed));
}

pub fn watch_page(window: tauri::WebviewWindow) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(10));
        page_missing(&window);
    });
}

fn logical_size(window: &tauri::Window) -> Option<(u32, u32)> {
    let size = window.inner_size().ok()?;
    let size = size.to_logical::<u32>(window.scale_factor().ok()?);
    Some((size.width, size.height))
}

/// Whether the window has the launcher's own size, minimised or not.
fn is_launcher(window: &tauri::Window) -> bool {
    !crate::selftest()
        && !IN_ASSISTANT.load(Ordering::Relaxed)
        && window.is_visible().unwrap_or(false)
}

/// The size now and whether it fills the screen; none while the window is minimised.
fn look(window: &tauri::Window) -> Option<((u32, u32), bool)> {
    // (Windows reports a minimised window as 0x0 and not maximised)
    if window.is_minimized().unwrap_or(true) {
        return None;
    }
    let filled = window.is_maximized().unwrap_or(false) || window.is_fullscreen().unwrap_or(false);
    Some((logical_size(window)?, filled))
}

pub fn resized(window: &tauri::Window) {
    if !is_launcher(window) {
        return;
    }
    if let Some((size, filled)) = look(window) {
        SEEN.lock().unwrap().see(size, filled, Instant::now());
    }
}

pub fn save(window: &tauri::Window) {
    if !is_launcher(window) {
        return;
    }
    let now = look(window);
    let now = SEEN.lock().unwrap().to_keep(now);
    let path = path();
    if now != load_from(&path) || !path.exists() {
        store(now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_start_and_a_damaged_file_fill_the_screen() {
        let dir = std::env::temp_dir().join(format!("omsi_window_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("launcher-window.json");
        assert!(load_from(&file).maximized);
        std::fs::write(&file, "{\"width\":-5").unwrap();
        assert_eq!(load_from(&file), WindowSize::default());
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn kept(seen: Seen, now: Option<((u32, u32), bool)>) -> (u32, u32, bool) {
        let w = seen.to_keep(now);
        (w.width, w.height, w.maximized)
    }

    #[test]
    fn a_maximised_window_keeps_the_size_it_goes_back_to() {
        let filled = Some(((2560, 1400), true));
        let now = Instant::now();
        let mut seen = Seen::only(WindowSize::default());
        assert_eq!(kept(seen, filled), (1280, 800, true));
        seen.see((1499, 900), false, now);
        seen.see((1500, 900), false, now);
        assert_eq!(kept(seen, Some(((1500, 900), false))), (1500, 900, false));
        assert_eq!(kept(seen, filled), (1500, 900, true));
        // the filled size came first, twice, and "maximised" after it
        seen.see((2560, 1400), false, now);
        seen.see((2560, 1400), false, now);
        assert_eq!(kept(seen, filled), (1500, 900, true));
    }

    #[test]
    fn a_minimised_window_is_kept_as_it_was_before() {
        let now = Instant::now();
        let mut seen = Seen::only(WindowSize::default());
        seen.see((1500, 900), false, now);
        assert_eq!(kept(seen, None), (1500, 900, false));
        seen.see((2560, 1400), true, now);
        assert_eq!(kept(seen, None), (1500, 900, true));
        seen.see((2560, 1400), false, now);
        seen.see((2560, 1400), true, now);
        assert_eq!(kept(seen, None), (1500, 900, true));
    }

    #[test]
    fn a_size_chosen_right_after_the_assistant_counts_but_its_own_does_not() {
        let now = Instant::now();
        let filled = Some(((2560, 1400), true));
        let mut seen = Seen {
            stale: Some(((830, 650), now + Duration::from_secs(2))),
            ..Seen::only(WindowSize::default())
        };
        seen.see((830, 650), false, now);
        seen.see((960, 650), false, now);
        assert_eq!(kept(seen, filled), (1280, 800, true));
        seen.see((1100, 700), false, now);
        assert_eq!(kept(seen, filled), (1100, 700, true));
        seen.see((1200, 650), false, now + Duration::from_secs(3));
        assert_eq!(kept(seen, filled), (1200, 650, true));
    }
}
