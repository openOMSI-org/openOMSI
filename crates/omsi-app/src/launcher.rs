//! The launcher's side in this program. The launchers are other programs or other front ends:
//! the desktop launcher (`launcher/`, a Tauri window beside this program, see `launcher_link`),
//! the launcher page in a web view on Android (`android_launcher`) and the Swift launcher on
//! Apple's systems (`apple_bridge`). What they ask of the game is here: the helper service the
//! desktop launcher runs (`openomsi --launcher-service`: the bus preview drawn with the game's
//! own scene in `showroom`, the city map, the controllers), and the program's side of the
//! launcher's model (`AppHost`): the interface's language, machine translation and the city map
//! read the way the navigator reads it.

pub(crate) mod driver_guard;
mod key_actions;
mod pads;
pub(crate) mod placing;
mod service;
pub(crate) mod showroom;
pub(crate) mod studio;
#[cfg_attr(
    not(any(target_os = "android", target_os = "macos", target_os = "ios")),
    allow(unused_imports)
)]
pub(crate) use service::InProcess;
pub(crate) use service::run as run_service;

#[cfg_attr(
    not(any(target_os = "android", target_os = "ios")),
    allow(unused_imports)
)]
pub(crate) use omsi_launcher_model::crash_of;
#[cfg_attr(
    not(any(target_os = "macos", target_os = "ios")),
    allow(unused_imports)
)]
pub(crate) use omsi_launcher_model::mapview;
#[allow(unused_imports)]
pub(crate) use omsi_launcher_model::state;

use omsi_launcher_model::host::{CityMap, Host, MapRoad};
use std::path::{Path, PathBuf};

/// The program's side of the launcher's model, for every model made from here on. Whatever
/// makes a launcher `state::State` (another front end bridging to it) or reads a map through
/// `mapview` calls this first: the state sets the interface language and machine translation
/// through it.
pub(crate) fn install() {
    omsi_launcher_model::host::set(Box::new(AppHost));
}

/// Keep the player's shading, anti-aliasing, render scale and texture options. A bus on
/// a floor needs only a small shadow map, with no ambient occlusion or ray tracing.
/// Plain graphics still omit the enhanced resources on every backend.
pub(crate) fn showroom_options(settings: &crate::settings::Settings) -> omsi_render::RenderOptions {
    let enhanced = showroom_enhanced(settings);
    let render_scale = if settings.render_scale > 0.0 {
        settings.render_scale.min(1.0)
    } else {
        1.0
    };
    omsi_render::RenderOptions {
        msaa: settings.msaa.clamp(1, 4),
        ssao: false,
        shadow_size: settings.shadow_size.min(
            if cfg!(any(target_os = "android", target_os = "ios")) {
                512
            } else {
                1024
            },
        ),
        render_scale,
        preview_only: !enhanced,
        no_enhanced: !enhanced,
        studio: true,
        classic_only: settings.classic() && !enhanced,
        // (the studio is dry and clear)
        puddle_reflections: false,
        volumetric_fog: false,
        ray_tracing: false,
        fsr1: false,
        temporal: None,
        ..settings.render_options()
    }
}

pub(crate) fn showroom_enhanced(settings: &crate::settings::Settings) -> bool {
    crate::startup::SessionSettings::for_showroom(settings).enhanced
        && !cfg!(any(target_os = "android", target_os = "ios"))
}

struct AppHost;

impl Host for AppHost {
    fn ui_language(&self, code: &str) {
        crate::ui_language(code);
    }
    fn mt_enable(&self, on: bool) {
        crate::mt::enable(on);
    }
    fn mt_protect(&self, texts: &mut dyn Iterator<Item = &str>) {
        crate::mt::protect(texts);
    }
    fn tr(&self, text: &str) -> String {
        omsi_ui::tr(text).into_owned()
    }
    #[cfg(target_os = "android")]
    fn previous_run_crash(&self) -> Option<(String, String)> {
        crate::android::previous_run_crash()
    }
    #[cfg(target_os = "ios")]
    fn previous_run_crash(&self) -> Option<(String, String)> {
        crate::ios::previous_run_crash()
    }
    fn city_map(&self, root: &Path, tiles: &[(i32, i32, PathBuf)], chrono: &[PathBuf]) -> CityMap {
        let crate::scene::NavigationMap {
            lanes,
            road_surfaces,
            places,
            signs: _,
            names: _,
            left_hand: _,
        } = crate::scene::navigation_map_of(root, tiles, chrono);
        let (roads, net) = crate::navigator::city_roads(lanes, &road_surfaces);
        CityMap {
            roads: roads
                .into_iter()
                .map(|r| MapRoad {
                    points: r.points,
                    width: r.width,
                    main: r.main,
                })
                .collect(),
            net,
            places: places.into_iter().collect(),
        }
    }
    fn map_layers(
        &self,
        root: &Path,
        map_dir: &Path,
        tiles: &[(i32, i32, PathBuf)],
        chrono: &[PathBuf],
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Option<omsi_map::layers::Layers> {
        let publisher_mounts = omsi_cfg::publisher::validate_map(map_dir)
            .map_err(|error| log::warn!("map layers publisher dependencies: {error}"))
            .ok()?;
        let global = omsi_map::GlobalCfg::load(&map_dir.join("global.cfg")).ok()?;
        omsi_map::configure_grid_aside(&global);
        let grid = omsi_map::grid_changes();
        if !omsi_map::grid_is_of(&global) {
            return None;
        }
        // (as the navigator reads them: on every core, a big map's first reading held the computer up)
        let layers = crate::scene::threads::background_pool().install(|| {
            crate::scene::mapgen::cached_until(
                root,
                map_dir,
                &publisher_mounts,
                &global.ground_textures,
                tiles,
                chrono,
                stop,
            )
        })?;
        (omsi_map::grid_changes() == grid).then_some(layers)
    }
    fn city_map_colors(&self) -> [[f32; 4]; 4] {
        use crate::navigator::{ROAD, ROAD_CASING, ROAD_MAIN, ROUTE};
        [ROAD_CASING.0, ROAD.0, ROAD_MAIN.0, ROUTE.0]
    }
    fn simplify(&self, pts: &[glam::Vec3], tol: f32) -> Vec<glam::Vec3> {
        crate::navigator::simplify(pts, tol)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn showroom_keeps_player_quality_without_the_expensive_passes() {
        for graphics in ["vanilla", "vanilla_plus", "enhanced", "enhanced_plus"] {
            let settings = crate::settings::Settings::from_text(&format!(
                "graphics={graphics}\nmsaa=1\nrender_scale=0.75\nshadow_size=2048\nanisotropy=2\nreflections=0\n"
            ));
            let options = super::showroom_options(&settings);
            assert_eq!(options.msaa, 1);
            assert_eq!(options.render_scale, 0.75);
            assert_eq!(options.anisotropy, 2);
            assert_eq!(options.reflections, settings.reflections > 0.0);
            assert_eq!(options.shadow_size, 1024);
            assert_eq!(options.preview_only, !super::showroom_enhanced(&settings));
            assert_eq!(options.no_enhanced, !super::showroom_enhanced(&settings));
            assert!(options.studio && !options.ssao && !options.ray_tracing);
            assert!(!options.puddle_reflections && !options.volumetric_fog);
        }
    }

    #[test]
    fn the_preview_follows_the_quality_preset() {
        let options = |preset: &str| {
            let (_, p) = omsi_launcher_lib::graphics_presets()
                .into_iter()
                .find(|(name, _)| *name == preset)
                .unwrap();
            let mut s = omsi_launcher_lib::settings_from_text(None);
            for (k, v) in p.as_object().unwrap() {
                s[k] = v.clone();
            }
            super::showroom_options(&crate::settings::Settings::from_text(
                &omsi_launcher_lib::settings_to_text(&s, None),
            ))
        };
        let low = options("Low");
        assert_eq!((low.msaa, low.render_scale, low.anisotropy), (1, 0.75, 2));
        let medium = options("Medium");
        assert_eq!((medium.msaa, medium.render_scale), (2, 1.0));
        let ultra = options("Ultra");
        assert_eq!(
            (
                ultra.msaa,
                ultra.render_scale,
                ultra.shadow_size,
                ultra.ssao
            ),
            (4, 1.0, 1024, false)
        );
    }

    #[test]
    fn only_drawing_settings_make_the_preview_anew() {
        let quality =
            |text: &str| super::showroom::Quality::of(&crate::settings::Settings::from_text(text));
        let base = quality("graphics=vanilla_plus\nmsaa=2\nvolume=0.5\ndetail_textures=1\n");
        let louder = quality("graphics=vanilla_plus\nmsaa=2\nvolume=NaN\ndetail_textures=1\n");
        assert!(base.options == louder.options && base.light == louder.light);
        let plain = quality("graphics=vanilla_plus\nmsaa=2\nvolume=0.5\ndetail_textures=0\n");
        assert!(base.options == plain.options && base.light != plain.light);
        let classic = quality("graphics=vanilla\nmsaa=2\nvolume=0.5\ndetail_textures=1\n");
        // (each picture has the studio's shaders made for it)
        assert!(base.options != classic.options);
        let sharper = quality("graphics=vanilla_plus\nmsaa=4\nvolume=0.5\ndetail_textures=1\n");
        assert!(base.options != sharper.options);
    }

    /// What the launcher's settings page saves is what the game reads (the launcher's own
    /// checks are its page's; the game's reading of the file is here).
    #[test]
    fn the_game_reads_what_the_settings_page_saves() {
        let mut s = omsi_launcher_lib::settings_from_text(None);
        s["cloud_quality"] = json!("low");
        s["mouse_smooth"] = json!(false);
        s["mouse_keep_cursor"] = json!(true);
        let saved = omsi_launcher_lib::settings_to_text(&s, None);
        let game = crate::settings::Settings::from_text(&saved);
        assert_eq!(game.cloud_quality, "low");
        assert!(!game.mouse_smooth);
        assert!(game.mouse_keep_cursor);
        assert!(!crate::settings::Settings::from_text("mouse_hold=1\n").mouse_keep_cursor);
        assert!(crate::settings::Settings::from_text("").mouse_smooth);
    }

    #[test]
    fn a_phone_launcher_starts_from_the_games_phone_defaults() {
        let launcher = omsi_launcher_lib::settings_from_text_on(None, true);
        let game = crate::settings::Settings::from_text(&omsi_launcher_lib::settings_to_text(
            &launcher, None,
        ));
        let d = crate::settings::Settings::phone();
        assert_eq!(
            (
                game.msaa,
                game.anisotropy,
                game.ssao,
                game.shadow_size,
                game.mirror_size,
                game.max_fps
            ),
            (
                d.msaa,
                d.anisotropy,
                d.ssao,
                d.shadow_size,
                d.mirror_size,
                d.max_fps
            )
        );
        assert_eq!(
            (
                game.max_obj_dist,
                game.pax_density,
                &game.navigator_corner,
                &game.mirror_refresh,
                game.detail_textures
            ),
            (
                d.max_obj_dist,
                d.pax_density,
                &d.navigator_corner,
                &d.mirror_refresh,
                d.detail_textures
            )
        );
        assert_eq!(
            (
                game.shadows,
                game.detail_textures,
                game.reflections,
                &game.graphics
            ),
            (d.shadows, d.detail_textures, d.reflections, &d.graphics)
        );
    }
}
