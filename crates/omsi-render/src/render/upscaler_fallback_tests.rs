use super::*;

fn upscaled() -> RenderOptions {
    RenderOptions {
        msaa: 1,
        msaa_fallback: 8,
        fxaa: false,
        temporal: Some(Temporal {
            upscaler: TemporalUpscaler::Dlss,
            quality: TemporalQuality::Balanced,
        }),
        ..Default::default()
    }
}

/// The upscaler gone with memory to spare: the player's multisampling, as set.
#[test]
fn without_the_upscaler_the_player_s_msaa_comes_back() {
    let o = Renderer::without_upscaler(upscaled(), false);
    assert_eq!(
        (o.temporal, o.msaa, o.msaa_fallback, o.fxaa),
        (None, 8, 0, false)
    );
}

/// The upscaler gone with the card out of memory: no multisampling (8x took more of the
/// memory that was short), FXAA instead, and the player's MSAA kept for later.
#[test]
fn without_the_upscaler_and_memory_fxaa_and_no_msaa() {
    let o = Renderer::without_upscaler(upscaled(), true);
    assert_eq!(
        (o.temporal, o.msaa, o.msaa_fallback, o.fxaa),
        (None, 1, 8, true)
    );
}
