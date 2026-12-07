//! The bus radio in the game's options. The radio itself is `omsi_soundscape::radio`.

pub(crate) use omsi_soundscape::radio::*;

/// The options' rows of the radio's effects (the Sound tab), with their percentages.
pub(crate) fn option_rows(
    app: &crate::App,
    pct: &dyn Fn(f32) -> String,
) -> [Option<(String, String)>; 5] {
    use crate::game_lists::{slider_row, switch_row};
    [
        switch_row(
            app,
            "milezero",
            "MileZero integration",
            "The MileZero radio over the navigator: what plays, a play button (paused until you press it), song requests; the stream quality follows your connection",
        ),
        slider_row(
            app,
            "milezero_volume",
            "MileZero volume",
            "How loud the MileZero stream plays",
            pct,
        )
        .filter(|_| app.settings.milezero),
        slider_row(
            app,
            "radio_speaker",
            "Radio: small speaker",
            "The bus radio through a small dashboard speaker: no deep bass, no bright treble",
            pct,
        ),
        slider_row(
            app,
            "radio_hiss",
            "Radio: FM hiss",
            "The hiss and crackle of a weak FM signal",
            pct,
        ),
        slider_row(
            app,
            "radio_dropouts",
            "Radio: signal dropouts",
            "Now and then the signal is lost for a moment",
            pct,
        ),
    ]
}

/// The MileZero volume from the options' slider (0..1, to the hundredth), and the setting
/// line it is kept as.
pub(crate) fn set_milezero_volume(
    s: &mut crate::settings::Settings,
    v: f32,
) -> (&'static str, String) {
    s.milezero_volume = ((v * 100.0).round() / 100.0).clamp(0.0, 1.0);
    ("milezero_volume", s.milezero_volume.to_string())
}
