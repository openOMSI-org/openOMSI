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
