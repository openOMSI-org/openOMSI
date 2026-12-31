use std::path::Path;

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

pub fn load() -> WindowSize {
    load_from(&path())
}

pub fn save(window: &tauri::Window) {
    // (Windows reports a minimised window as 0x0 and not maximised)
    if crate::selftest() || window.is_minimized().unwrap_or(true) {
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
    if now == before && path.exists() {
        return;
    }
    let written = serde_json::to_vec_pretty(&now)
        .map_err(std::io::Error::from)
        .and_then(|bytes| omsi_cfg::write_whole(&path, &bytes));
    if let Err(e) = written {
        omsi_launcher_lib::log_to_file(&format!("the window's size could not be kept: {e}"));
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
