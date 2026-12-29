//! The window's size in the settings text (`resolution=`, `window_size=`), and the picture's.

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

/// The interface's part of the window in a headset: an eye does not see a wide window's sides.
pub(crate) fn headset_viewport(size: (u32, u32)) -> [f32; 4] {
    let (w, h) = (size.0 as f32, size.1 as f32);
    let used = (h * 1.25).floor().min(w);
    [((w - used) * 0.5).floor(), 0.0, used, h]
}

impl super::Settings {
    /// Where the pause menu and the other full pages lie: the main one of several monitors
    /// with the interface on it, otherwise the whole window (also with `hud_safe_area`).
    pub fn shell_area(&self, size: (u32, u32)) -> [f32; 4] {
        if self.triple.enabled {
            self.hud_viewport(size)
        } else {
            [0.0, 0.0, size.0 as f32, size.1 as f32]
        }
    }

    /// HUD coordinates occupy the centre panel with a triple screen, or the whole window
    /// unless `hud_safe_area` asks for a centred 16:9 area on a desktop window. World picking
    /// always keeps the full window's physical coordinates.
    pub fn hud_viewport(&self, size: (u32, u32)) -> [f32; 4] {
        if self.triple.enabled && self.triple_hud_center && !self.vr_requested() && size.0 >= 3 {
            // (the main panel, as the renderer draws it)
            let (x, w) = self.triple.main_panel(size.0);
            [x as f32, 0.0, w as f32, size.1 as f32]
        } else if self.triple.enabled
            || self.vr_requested()
            || crate::platform::MOBILE
            || !self.hud_safe_area
        {
            // (three panels, a headset and a phone place their own interface; never shrink
            // theirs, and leave OMSI 2's edge-to-edge layout alone unless asked)
            [0.0, 0.0, size.0 as f32, size.1 as f32]
        } else {
            let w = (size.1 as f32 * super::HUD_ASPECT)
                .floor()
                .min(size.0 as f32);
            [((size.0 as f32 - w) * 0.5).floor(), 0.0, w, size.1 as f32]
        }
    }

    /// The fullscreen 3D picture's size cap: the window size's, or on macOS the player's own
    /// fullscreen resolution when set. None when not fullscreen or spanning three monitors.
    #[rustfmt::skip]
    pub fn fullscreen_scene_cap(&self, spanned: bool, use_saved_size: bool, resolution: Option<(u32, u32)>) -> Option<(u32, u32)> {
        let size = if cfg!(target_os = "macos") { self.fullscreen_resolution.or(resolution) } else { resolution };
        size.filter(|_| self.fullscreen && !spanned && use_saved_size)
    }

    /// The render scale the picture is drawn at: FSR 1's quality's, or the render scale's (0:
    /// automatic, the frame-rate governor's).
    #[rustfmt::skip]
    pub fn scene_render_scale(&self) -> f32 {
        if self.upscaler != "fsr1" {
            return self.render_scale;
        }
        let preset: f32 = match self.fsr_quality.as_str() {
            "ultra" => 0.77,
            "balanced" => 0.59,
            "performance" => 0.5,
            "custom" => return self.render_scale,
            // (the frame-rate governor picks the size, FSR 1 scales it up)
            "auto" => return 0.0,
            _ => 0.67,
        };
        // (a render scale set below the preset's - by the optimiser, or the safer graphics
        // after a lost device - still caps it)
        if self.render_scale > 0.0 { preset.min(self.render_scale) } else { preset }
    }
}
