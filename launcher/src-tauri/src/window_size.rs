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
static SEEN: LazyLock<Mutex<Seen>> =
    LazyLock::new(|| Mutex::new(Seen::only(load_from(&path()), Instant::now())));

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

/// The last two sizes of the window while it did not fill the screen.
#[derive(Clone, Copy)]
struct Seen {
    last: (u32, u32),
    earlier: (u32, u32),
    from: Instant,
}

impl Seen {
    fn only(size: WindowSize, from: Instant) -> Self {
        let last = (size.width, size.height);
        Self {
            last,
            earlier: last,
            from,
        }
    }

    fn see(&mut self, size: (u32, u32), at: Instant) {
        if at >= self.from && size != self.last {
            self.earlier = std::mem::replace(&mut self.last, size);
        }
    }

    fn to_keep(self, now: (u32, u32), filled: bool) -> WindowSize {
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
    window.set_decorations(SYSTEM_FRAME)?;
    window.set_resizable(true)?;
    window.set_min_size(Some(MIN))?;
    window.set_size(LogicalSize::new(size.width, size.height))?;
    window.center()?;
    if size.maximized {
        window.maximize()?;
    }
    // (Linux still reports the assistant's size for a moment)
    *SEEN.lock().unwrap() = Seen::only(size, Instant::now() + Duration::from_secs(2));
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

/// The launcher's own size now and whether it fills the screen; none while it says nothing.
fn look(window: &tauri::Window) -> Option<((u32, u32), bool)> {
    // (Windows reports a minimised window as 0x0 and not maximised)
    if crate::selftest()
        || IN_ASSISTANT.load(Ordering::Relaxed)
        || window.is_minimized().unwrap_or(true)
        || !window.is_visible().unwrap_or(false)
    {
        return None;
    }
    let size = window.inner_size().ok()?;
    let size = size.to_logical::<u32>(window.scale_factor().ok()?);
    let filled = window.is_maximized().unwrap_or(false) || window.is_fullscreen().unwrap_or(false);
    Some(((size.width, size.height), filled))
}

pub fn resized(window: &tauri::Window) {
    if let Some((size, false)) = look(window) {
        SEEN.lock().unwrap().see(size, Instant::now());
    }
}

pub fn save(window: &tauri::Window) {
    let Some((size, filled)) = look(window) else {
        return;
    };
    let now = SEEN.lock().unwrap().to_keep(size, filled);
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

    #[test]
    fn a_maximised_window_keeps_the_size_it_goes_back_to() {
        let kept = |w: WindowSize| (w.width, w.height, w.maximized);
        let start = Instant::now();
        let mut seen = Seen::only(WindowSize::default(), start + Duration::from_secs(2));
        seen.see((830, 650), start);
        assert_eq!(kept(seen.to_keep((2560, 1400), true)), (1280, 800, true));
        let later = start + Duration::from_secs(3);
        seen.see((1499, 900), later);
        seen.see((1500, 900), later);
        assert_eq!(kept(seen.to_keep((1500, 900), false)), (1500, 900, false));
        assert_eq!(kept(seen.to_keep((2560, 1400), true)), (1500, 900, true));
        // the filled size came first, twice, and "maximised" after it
        seen.see((2560, 1400), later);
        seen.see((2560, 1400), later);
        assert_eq!(kept(seen.to_keep((2560, 1400), true)), (1500, 900, true));
    }
}
