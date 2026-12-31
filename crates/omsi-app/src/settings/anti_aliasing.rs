//! What smooths the edges of the picture over several frames: an upscaler, or TAA.
use super::Settings;

impl Settings {
    /// What draws the picture from jittered frames: the upscaler, else our own anti-aliasing.
    /// (Apart from `temporal_upscaling`, as TAA needs no DLL, no graphics API of its own and has
    /// no quality to choose. FSR 1 goes first: it wants a picture drawn smaller.)
    pub fn temporal(&self) -> Option<omsi_render::Temporal> {
        self.temporal_in(self.graphics == "enhanced")
    }

    /// ... in a session of Enhanced graphics or of another mode: TAA belongs to Enhanced, the
    /// Vanilla modes take FXAA for it.
    pub fn temporal_in(&self, enhanced: bool) -> Option<omsi_render::Temporal> {
        let taa = enhanced
            && self.post_aa == "taa"
            && self.upscaler != "fsr1"
            && !crate::platform::MOBILE
            && !self.vr_requested()
            && !self.triple.enabled
            && !omsi_launcher_lib::anti_aliasing::api_without_taa(&self.graphics_api);
        self.temporal_upscaling()
            .or(taa.then_some(omsi_render::Temporal::TAA))
    }

    /// FXAA in the place of TAA, for the safe graphics settings.
    pub(super) fn leave_taa(&mut self) {
        if self.post_aa == "taa" {
            self.post_aa = "fxaa".into();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taa_runs_where_no_upscaler_does() {
        let of = |text: &str| Settings::from_text(&format!("graphics=enhanced\n{text}"));
        let temporal = |text: &str| of(text).render_options().temporal;
        let taa = Some(omsi_render::Temporal::TAA);
        assert_eq!(temporal(""), None);
        // (always at the window's size, whatever the upscalers' quality says)
        assert_eq!(temporal("post_aa=taa\nupscale_quality=performance\n"), taa);
        // (the upscaler's DLLs are not beside the test)
        assert_eq!(temporal("post_aa=taa\nupscaler=dlss\n"), taa);
        assert_eq!(temporal("post_aa=taa\nupscaler=fsr1\n"), None);
        assert_eq!(temporal("post_aa=taa\ntriple_screen=1\n"), None);
        if !cfg!(target_os = "macos") {
            for api in ["gl", "angle"] {
                let o = of(&format!("post_aa=taa\nmsaa=4\ngraphics_api={api}\n")).render_options();
                assert_eq!((o.temporal, o.msaa), (None, 4), "{api}");
            }
        }
        // (the Vanilla modes take FXAA for it, whatever the settings say of the session's mode)
        for mode in ["vanilla", "vanilla_plus"] {
            let plain = Settings::from_text(&format!("graphics={mode}\npost_aa=taa\n"));
            let o = plain.render_options();
            assert_eq!((o.temporal, o.fxaa), (None, true), "{mode}");
            let asked = crate::startup::SessionSettings {
                enhanced: true,
                ..Default::default()
            };
            assert_eq!(asked.render_options(&plain).temporal, taa);
        }
        let vanilla = crate::startup::SessionSettings::default();
        assert_eq!(vanilla.render_options(&of("post_aa=taa\n")).temporal, None);
        // (it asks for no graphics API and no generated frames)
        let mut s = of("post_aa=taa\nframe_generation=fsr3\n");
        assert_eq!(s.temporal_upscaling(), None);
        assert_eq!(s.frame_generation_kind(), None);
        s.apply_safe_gpu(1);
        assert_eq!((s.post_aa.as_str(), s.temporal()), ("fxaa", None));
    }
}
