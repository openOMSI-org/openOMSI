use super::*;

#[test]
fn retired_renderer_is_dropped_without_resetting_player_preferences() {
    for phone in [false, true] {
        for api in ["auto", "vulkan", "dx12", "gl", "angle"] {
            let old = format!(
                "mx_graphics=1\nMX_GRAPHICS = yes\ngraphics_api={api}\nvolume=0.37\nvideo_memory=1024\nlanguage=PTB\nfuture_preference=keep\n"
            );
            let mut settings = settings_from_text_on(Some(&old), phone);
            assert!(settings.get("mx_graphics").is_none());
            // An older launcher page may still send this key. It cannot restore it.
            settings["mx_graphics"] = json!(true);
            let saved = settings_to_text(&settings, Some(&old));
            assert!(!saved.to_ascii_lowercase().contains("mx_graphics"));
            assert!(saved.contains("future_preference=keep\n"));
            let loaded = settings_from_text_on(Some(&saved), phone);
            assert_eq!(loaded["graphics_api"], api);
            assert_eq!(loaded["volume"], 0.37);
            assert_eq!(loaded["video_memory"], 1024);
            assert_eq!(loaded["language"], "PTB");
            assert_eq!(settings_to_text(&loaded, Some(&saved)), saved);
        }
    }
}

#[test]
fn legacy_dx11_aliases_select_the_single_angle_backend() {
    for alias in ["dx11", "d3d11", "angle"] {
        let old = format!("graphics_api={alias}\nvolume=0.37\n");
        let mut loaded = settings_from_text_on(Some(&old), false);
        assert_eq!(loaded["graphics_api"], "angle");
        // Older launcher pages may still submit either alias directly.
        loaded["graphics_api"] = json!(alias);
        let saved = settings_to_text(&loaded, Some(&old));
        assert!(saved.contains("graphics_api=angle\n"));
        let reloaded = settings_from_text_on(Some(&saved), false);
        assert_eq!(reloaded["graphics_api"], "angle");
        assert_eq!(reloaded["volume"], 0.37);
    }
}
