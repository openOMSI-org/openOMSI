use super::Settings;

#[test]
fn old_renderer_settings_keep_the_players_other_preferences() {
    for api in ["auto", "vulkan", "dx12", "gl", "angle"] {
        let old = format!(
            "mx_graphics=1\ngraphics_api={api}\nvolume=0.37\nvideo_memory=1024\nlanguage=PTB\n"
        );
        let game = Settings::from_text(&old);
        assert_eq!(game.graphics_api, api);
        assert_eq!(game.volume, 0.37);
        assert_eq!(game.video_memory, 1024);
        assert_eq!(game.language, "PTB");
        let saved = game.to_text();
        assert!(!saved.contains("mx_graphics"));
        assert_eq!(Settings::from_text(&saved), game);
        let launcher = omsi_launcher_lib::settings_from_text(Some(&old));
        let launcher_saved = omsi_launcher_lib::settings_to_text(&launcher, Some(&old));
        assert_eq!(Settings::from_text(&launcher_saved).graphics_api, api);
        assert!(!launcher_saved.contains("mx_graphics"));
    }
    let old = Settings::from_text("mx_graphics=1\nupscaler=xess\nframe_generation=xess\n");
    assert_eq!(old.upscaler, "default");
    assert_eq!(old.frame_generation, "off");
}
