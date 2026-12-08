//! The window's size in the settings text (`resolution=`, `window_size=`).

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
