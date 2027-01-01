//! The short graphics page of the launcher and the game: one level for each thing seen, which
//! sets the single settings behind it. Every quality preset is one of these levels throughout.

use serde_json::{Map, Value, json};

pub struct GraphicsLevel {
    pub id: &'static str,
    pub label: &'static str,
    pub help: &'static str,
    pub steps: Vec<(&'static str, Value)>,
    /// Values that stand for a step's own too: a phone's defaults, and what *Set up my game* sets.
    pub also: Value,
}

/// The levels that mean something in this graphics mode (`graphics` of the settings).
pub fn graphics_levels(mode: &str) -> Vec<GraphicsLevel> {
    let mode = crate::graphics_mode(mode);
    let enhanced = mode == "enhanced" || mode == "enhanced_plus";
    let shadows = |size: u32, distance: &str| json!({"shadows": true, "shadow_size": size, "shadow_distance": distance});
    let lighting = |lamps: &str, street: &str, sky: bool| json!({"light_shadows": lamps, "street_light": street, "cloud_shadows": sky, "light_glow": sky});
    let scenery = |size: f64, distance: &str, all: bool| json!({"min_obj_size": size, "max_obj_dist": distance, "object_complexity": if all { 3 } else { 1 }});
    let textures = |anisotropy: u32, detail: bool| match mode {
        "vanilla" => json!({"anisotropy": anisotropy}),
        _ => json!({"anisotropy": anisotropy, "detail_textures": detail}),
    };
    let mirrors = |size: u32, refresh: &str, quality: &str| match enhanced {
        true => json!({"mirror_size": size, "mirror_refresh": refresh, "mirror_quality": quality}),
        false => json!({"mirror_size": size, "mirror_refresh": refresh}),
    };
    let mut levels = vec![
        GraphicsLevel {
            id: "shadows",
            label: "Sun shadows",
            help: "How sharp the sun's shadows are and how far away they are still drawn",
            also: json!({}),
            steps: vec![
                ("Off", json!({"shadows": false})),
                ("Low", shadows(1024, "normal")),
                ("Medium", shadows(2048, "normal")),
                ("High", shadows(4096, "normal")),
                ("Very high", shadows(4096, "far")),
            ],
        },
        GraphicsLevel {
            id: "lighting",
            label: "Lighting",
            help: "Shadows of lamps and clouds, light thrown back by walls and roads, and the glow of lights",
            also: json!({}),
            steps: vec![
                ("Low", lighting("off", "off", false)),
                ("Medium", lighting("street", "off", false)),
                ("High", lighting("street", "auto", true)),
                ("Very high", lighting("all", "on", true)),
            ],
        },
        GraphicsLevel {
            id: "textures",
            label: "Textures",
            help: "How sharp roads and walls look, close up and far away",
            also: json!({"anisotropy": [4, 8]}),
            steps: vec![
                ("Low", textures(2, false)),
                ("Medium", textures(8, true)),
                ("High", textures(16, true)),
            ],
        },
        GraphicsLevel {
            id: "trees",
            label: "Trees",
            help: "High: full crowns of leaves that move in the wind. Low: flat pictures, as in OMSI 2",
            also: json!({}),
            steps: vec![
                (
                    "Low",
                    json!({"detailed_trees": false, "windy_trees": false}),
                ),
                ("High", json!({"detailed_trees": true, "windy_trees": true})),
            ],
        },
        GraphicsLevel {
            id: "scenery",
            label: "Scenery detail",
            help: "How many small and distant objects of the map are drawn. Small decorations follow at the next start of the game",
            also: json!({"max_obj_dist": ["auto", "900"]}),
            steps: vec![
                ("Low", scenery(0.03, "300", false)),
                ("Medium", scenery(0.013, "auto", true)),
                ("High", scenery(0.01, "auto", true)),
                ("Very high", scenery(0.005, "1500", true)),
            ],
        },
        GraphicsLevel {
            id: "mirrors",
            label: "Mirrors",
            help: "How sharp the picture in the mirrors is and how often it is drawn",
            also: json!({"mirror_refresh": ["eco", "full"]}),
            steps: vec![
                ("Off", json!({"mirror_size": 0})),
                ("Low", mirrors(128, "eco", "standard")),
                ("Medium", mirrors(256, "full", "standard")),
                ("High", mirrors(512, "full", "standard")),
                ("Very high", mirrors(512, "full", "enhanced")),
            ],
        },
    ];
    if !enhanced {
        levels.retain(|l| l.id != "lighting");
        levels
            .iter_mut()
            .filter(|l| l.id == "mirrors")
            .for_each(|l| l.steps.truncate(4));
    }
    levels
}

impl GraphicsLevel {
    /// The level the settings stand for; none when they were set one by one.
    pub fn at(&self, settings: &Value) -> Option<usize> {
        let close = |k: &str, have| {
            let list = self.also.get(k).and_then(Value::as_array);
            list.is_some_and(|list| list.iter().any(|v| same(have, v)))
        };
        let find = |loose: bool| {
            self.steps.iter().position(|(_, step)| {
                values(step).is_some_and(|o| {
                    o.iter().all(|(k, v)| {
                        let have = settings.get(k);
                        same(have, v) || (loose && close(k, have))
                    })
                })
            })
        };
        find(false).or_else(|| find(true))
    }
}

fn values(step: &Value) -> Option<&Map<String, Value>> {
    step.as_object()
}

/// (a number may be kept as its text)
fn same(have: Option<&Value>, want: &Value) -> bool {
    let number = |v: &Value| v.as_f64().or_else(|| v.as_str()?.parse().ok());
    have.is_some_and(|have| {
        have == want
            || matches!((number(have), number(want)), (Some(a), Some(b)) if (a - b).abs() < 1e-4)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        GRAPHICS_PROFILE_KEYS, apply_graphics_profile, graphics_presets, settings_from_text,
        settings_from_text_on,
    };

    fn names(settings: &Value) -> Vec<(&'static str, Option<&'static str>)> {
        let mode = settings["graphics"].as_str().unwrap();
        graphics_levels(mode)
            .iter()
            .map(|l| (l.id, l.at(settings).map(|i| l.steps[i].0)))
            .collect()
    }

    #[test]
    fn a_new_installation_and_every_preset_stand_on_a_level() {
        for phone in [false, true] {
            let fresh = settings_from_text_on(None, phone);
            for (id, level) in names(&fresh) {
                assert!(level.is_some(), "a new installation, phone {phone}: {id}");
            }
            for (name, preset) in graphics_presets() {
                let mut settings = fresh.clone();
                apply_graphics_profile(&preset, &mut settings);
                for (id, level) in names(&settings) {
                    assert!(level.is_some(), "{name}, phone {phone}: {id}");
                }
            }
        }
    }

    #[test]
    fn each_level_is_recognised_after_it_is_set_and_saved() {
        for mode in ["vanilla", "vanilla_plus", "enhanced"] {
            for (n, level) in graphics_levels(mode).iter().enumerate() {
                for (i, (name, step)) in level.steps.iter().enumerate() {
                    let mut settings = settings_from_text(Some(&format!("graphics={mode}\n")));
                    for (key, value) in values(step).unwrap() {
                        assert!(GRAPHICS_PROFILE_KEYS.contains(&key.as_str()), "{key}");
                        settings[key] = value.clone();
                    }
                    let text = crate::settings_to_text(&settings, None);
                    let settings = settings_from_text(Some(&text));
                    assert_eq!(
                        graphics_levels(mode)[n].at(&settings),
                        Some(i),
                        "{mode} {} {name}",
                        level.id
                    );
                }
            }
        }
    }

    #[test]
    fn settings_made_one_by_one_are_no_level() {
        let mut settings = settings_from_text(None);
        settings["mirror_size"] = json!(1024);
        let mode = settings["graphics"].as_str().unwrap().to_string();
        let mirrors = graphics_levels(&mode)
            .into_iter()
            .find(|l| l.id == "mirrors")
            .unwrap();
        assert_eq!(mirrors.at(&settings), None);
    }

    #[test]
    fn light_is_a_choice_only_where_it_is_drawn() {
        let has = |mode| graphics_levels(mode).iter().any(|l| l.id == "lighting");
        assert!(has("enhanced") && !has("vanilla") && !has("vanilla_plus"));
    }
}
