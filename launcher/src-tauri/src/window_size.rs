use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::LogicalSize;

const MIN: LogicalSize<f64> = LogicalSize::new(960.0, 620.0);
const ASSISTANT: LogicalSize<f64> = LogicalSize::new(830.0, 650.0);

const SYSTEM_FRAME: bool = cfg!(target_os = "macos");
// (GTK applies a change of it later: a window maximised right after it stayed out of place)
const ASSISTANT_RESIZABLE: bool = cfg!(target_os = "linux");

static IN_ASSISTANT: AtomicBool = AtomicBool::new(false);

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

impl WindowSize {
    fn after(self, maximized: bool, width: u32, height: u32) -> Self {
        if maximized {
            Self { maximized, ..self }
        } else {
            Self {
                width,
                height,
                maximized,
            }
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
        std::thread::sleep(std::time::Duration::from_secs(10));
        page_missing(&window);
    });
}

pub fn save(window: &tauri::Window) {
    // (Windows reports a minimised window as 0x0 and not maximised)
    if crate::selftest()
        || IN_ASSISTANT.load(Ordering::Relaxed)
        || window.is_minimized().unwrap_or(true)
        || !window.is_visible().unwrap_or(false)
    {
        return;
    }
    let (Ok(size), Ok(scale)) = (window.inner_size(), window.scale_factor()) else {
        return;
    };
    let size = size.to_logical::<u32>(scale);
    let filled = window.is_maximized().unwrap_or(false) || window.is_fullscreen().unwrap_or(false);
    let path = path();
    let before = load_from(&path);
    let now = before.after(filled, size.width, size.height);
    if now != before || !path.exists() {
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
        let sized = WindowSize::default().after(false, 1500, 900);
        assert_eq!((sized.width, sized.height), (1500, 900));
        assert!(!sized.maximized);
        let filled = sized.after(true, 2560, 1400);
        assert_eq!((filled.width, filled.height), (1500, 900));
        assert!(filled.maximized);
    }
}
