//! The window and fullscreen sizes kept in the settings: `resolution=` and the fullscreen 3D
//! picture's size cap.

/// `resolution=` (or `window_size=`) of a settings text, the last one written.
#[rustfmt::skip]
pub fn resolution_of(text: &str) -> Option<(u32, u32)> {
    let v = text.lines().filter_map(|l| l.split_once('=')).filter(|(k, _)| matches!(k.trim().to_ascii_lowercase().as_str(), "resolution" | "window_size")).last()?.1;
    resolution_value(v)
}

/// A `WxH` value as the launcher writes it, None: `auto` or nonsense.
#[rustfmt::skip]
pub(super) fn resolution_value(v: &str) -> Option<(u32, u32)> {
    let (w, h) = omsi_launcher_lib::resolution_text(v).split_once('x').map(|(w, h)| (w.parse().ok(), h.parse().ok()))?;
    Some((w?, h?))
}

impl super::Settings {
    /// The fullscreen 3D picture's size cap: the window size's, or on macOS the player's own
    /// fullscreen resolution when set. None when not fullscreen or spanning three monitors.
    #[rustfmt::skip]
    pub fn fullscreen_scene_cap(&self, spanned: bool, use_saved_size: bool, resolution: Option<(u32, u32)>) -> Option<(u32, u32)> {
        let size = if cfg!(target_os = "macos") { self.fullscreen_resolution.or(resolution) } else { resolution };
        size.filter(|_| self.fullscreen && !spanned && use_saved_size)
    }
}
