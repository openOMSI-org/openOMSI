//! The settings of the simple view, by their key in `settings.cfg`.

/// The launcher has the same list (`ESSENTIAL` in `settings-layout.js`).
pub const ESSENTIAL: &str = "drive_keys mouse_sens auto_clutch auto_shift wheel_range wheel_lock ff_enabled pad_type touch_door_mode touch_camera_mode seat_y seat_z look_sens head_movement steer_look hands_in_cab mirror_hud driver_character head_tracking head_tracking_source triple_screen triple_layout vr vr_scale volume vol_own_bus vol_ai vol_passengers vol_announce vol_radio ambient audio_headphones voice_enabled voice_mode voice_input_device boarding exact_fare pax_density ai_unsched_factor maintenance autosave collision_vehicles collision_objects realistic_damage use_real_time use_real_date metar_sync language units time_format colour_vision ui_scale info_bar navigator notes chat show_fps update_check developer_mode";

/// The simple Graphics page (`SIMPLE_GRAPHICS` in `settings-layout.js`).
const GRAPHICS: &str = "preset graphics fullscreen fullscreen_resolution resolution vsync max_fps brightness upscaler upscale_quality fsr_quality view_distance";

/// Rows of the game's menu that are named otherwise than their setting, or have none.
const GAME_ROWS: [&str; 18] = [
    "level shadows",
    "autosetup",
    "optimise",
    "optimise_restore",
    "mouse",
    "ff",
    "fov",
    "seat 1",
    "seat 2",
    "head",
    "headtrack",
    "coll_vehicles",
    "coll_objects",
    "ui_theme",
    "fps",
    "notes_page",
    "devtools",
    "reset",
];

type Row = (String, String);

/// Whether the row that does `action` is one of the simple view.
pub fn is_essential(action: &str, adjust: &str) -> bool {
    let id = action.strip_prefix("sel ").unwrap_or(action);
    let id = id.strip_suffix(adjust).unwrap_or(id);
    let keys = ESSENTIAL.split(' ').chain(GRAPHICS.split(' '));
    keys.chain(GAME_ROWS).any(|key| key == id)
}

/// The essential rows of a page, with the headings that still have some.
pub fn keep(rows: Vec<Row>, heading: &str, adjust: &str) -> Vec<Row> {
    let mut out: Vec<Row> = Vec::new();
    let bare = |out: &[Row]| out.last().is_some_and(|row| row.1 == heading);
    for row in rows {
        if row.1 == heading {
            if bare(&out) {
                out.pop();
            }
        } else if !is_essential(&row.1, adjust) {
            continue;
        }
        out.push(row);
    }
    if bare(&out) {
        out.pop();
    }
    out
}

/// Every page (title, whether the simple view has all of it, rows) as one list to search, each
/// row once. With `advanced`, that word marks the headings of what the simple view leaves out.
pub fn searched(
    pages: impl IntoIterator<Item = (String, bool, Vec<Row>)>,
    heading: &str,
    adjust: &str,
    advanced: Option<&str>,
) -> Vec<Row> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for (title, whole, rows) in pages {
        let (simple, rest): (Vec<Row>, Vec<Row>) = rows
            .into_iter()
            .filter(|row| row.1 != heading && seen.insert(row.1.clone()))
            .partition(|row| whole || advanced.is_none() || is_essential(&row.1, adjust));
        let marked = format!("{title} · {}", advanced.unwrap_or_default());
        for (title, rows) in [(title, simple), (marked, rest)] {
            if !rows.is_empty() {
                out.push((title, heading.to_string()));
                out.extend(rows);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(actions: &[&str]) -> Vec<Row> {
        let row = |action: &&str| (action.to_string(), action.to_string());
        actions.iter().map(row).collect()
    }

    fn actions(rows: &[Row]) -> Vec<&str> {
        rows.iter().map(|row| row.1.as_str()).collect()
    }

    #[test]
    fn the_launcher_has_the_same_essential_settings() {
        let layout = include_str!("../../../launcher/ui/js/pages/settings-layout.js");
        assert!(layout.contains(&format!("'{ESSENTIAL}'")));
        let (_, graphics) = layout.split_once("SIMPLE_GRAPHICS = [").unwrap();
        let (graphics, _) = graphics.split_once("].map").unwrap();
        let keys = graphics
            .lines()
            .filter_map(|block| block.split('\'').nth(3))
            .flat_map(|keys| keys.split(' '))
            .map(|key| key.trim_start_matches('@').replace(':', " "))
            .filter(|key| key != "nvidia_dlss_install" && key != "level shadows");
        assert!(keys.eq(GRAPHICS.split(' ')));
    }

    #[test]
    fn the_simple_view_keeps_no_heading_without_rows() {
        let page = rows(&[
            "#",
            "nav_3d",
            "#",
            "sel boarding",
            "pax_sway",
            "#",
            "seat 1 ±",
            "#",
            "nav_ai",
        ]);
        let kept = keep(page, "#", " ±");
        assert_eq!(actions(&kept), ["#", "sel boarding", "#", "seat 1 ±"]);
    }

    #[test]
    fn a_search_has_every_row_once_and_marks_the_advanced_ones() {
        let pages = || {
            [
                ("Graphics".to_string(), true, rows(&["#", "sel msaa"])),
                ("More".to_string(), false, rows(&["sel msaa", "ssao"])),
                ("Sound".to_string(), false, rows(&["doppler", "volume"])),
            ]
        };
        let all = searched(pages(), "#", " ±", Some("Advanced"));
        assert_eq!(
            actions(&all),
            ["#", "sel msaa", "#", "ssao", "#", "volume", "#", "doppler"]
        );
        let titles: Vec<_> = all.iter().filter(|r| r.1 == "#").map(|r| &r.0).collect();
        assert_eq!(
            titles,
            ["Graphics", "More · Advanced", "Sound", "Sound · Advanced"]
        );
        let all = searched(pages(), "#", " ±", None);
        assert!(all.iter().all(|row| !row.0.contains('·')));
    }
}
