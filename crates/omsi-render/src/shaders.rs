//! The WGSL sources that are too long for one file, kept as parts in `shaders/<module>/` and
//! put back together at compile time, byte for byte: `SCENE` is what was `shader.wgsl`, and
//! `ENHANCED` what was `enhanced.wgsl` (comments elsewhere still call them so).
//!
//! The parts are plain cuts between top-level items, joined with nothing in between, so the
//! GPU receives exactly the text it did from the single files. That matters: Apple's Metal
//! compiler (M4) is at its limit with the scene module, and any change to the text it gets,
//! however harmless it looks, has to be tried there. The tests below hold the assembled text
//! to the old files' size and hash; a deliberate edit of a part updates them.

mod sources;

pub(crate) use sources::*;

/// The scene module's own part: the vanilla path, the shadow passes, the rain on the glass
/// (`shader.wgsl`). Joined with the shared parts in `scene_shader_text`.
pub(crate) const SCENE: &str = concat!(
    include_str!("shaders/scene/01_camera.wgsl"),
    include_str!("shaders/scene/02_bindings.wgsl"),
    include_str!("shaders/scene/03_vertex.wgsl"),
    include_str!("shaders/scene/04_shadow_passes.wgsl"),
    include_str!("shaders/scene/05_sun_shadow.wgsl"),
    include_str!("shaders/scene/06_lights.wgsl"),
    include_str!("shaders/scene/07_patterns_weather.wgsl"),
    include_str!("shaders/scene/08_rain_glass.wgsl"),
    include_str!("shaders/scene/09_vanilla.wgsl"),
);

/// The enhanced fragment shader (`enhanced.wgsl`): its lighting model, the lamps, the
/// surface's shading and the puddles' reflections.
pub(crate) const ENHANCED: &str = concat!(
    include_str!("shaders/enhanced/01_brdf_shadow.wgsl"),
    include_str!("shaders/enhanced/02_lamps.wgsl"),
    include_str!("shaders/enhanced/03_surface.wgsl"),
    include_str!("shaders/enhanced/04_shade.wgsl"),
    include_str!("shaders/enhanced/05_puddles.wgsl"),
    include_str!("shaders/enhanced/06_ground.wgsl"),
    include_str!("shaders/enhanced/07_glass.wgsl"),
);

/// The compute pass that skins a human's mesh on the GPU (`render`).
pub(crate) const SKIN: &str = include_str!("shaders/skin.wgsl");

/// The drops of a rain film splatted into their canvas on the GPU.
pub(crate) const DROPS_SPLAT: &str = include_str!("drop_splat.wgsl");

const SCENE_PARTS: [&str; 9] = [
    "shaders/scene/01_camera.wgsl",
    "shaders/scene/02_bindings.wgsl",
    "shaders/scene/03_vertex.wgsl",
    "shaders/scene/04_shadow_passes.wgsl",
    "shaders/scene/05_sun_shadow.wgsl",
    "shaders/scene/06_lights.wgsl",
    "shaders/scene/07_patterns_weather.wgsl",
    "shaders/scene/08_rain_glass.wgsl",
    "shaders/scene/09_vanilla.wgsl",
];
const ENHANCED_PARTS: [&str; 7] = [
    "shaders/enhanced/01_brdf_shadow.wgsl",
    "shaders/enhanced/02_lamps.wgsl",
    "shaders/enhanced/03_surface.wgsl",
    "shaders/enhanced/04_shade.wgsl",
    "shaders/enhanced/05_puddles.wgsl",
    "shaders/enhanced/06_ground.wgsl",
    "shaders/enhanced/07_glass.wgsl",
];

/// A WGSL file as the renderer takes it: the copy compiled in, or with `OMSI_SHADER_HOT`
/// the file as it is now in that folder (`1`: the `src` the game was built from; `path`
/// from there),
/// read once a process, so that a shader can be tried without a rebuild.
pub(crate) fn hot_wgsl(compiled: &'static str, path: &str) -> &'static str {
    hot_concat(compiled, &[path])
}

/// [`hot_wgsl`] of a module joined from parts (`SCENE`, `ENHANCED`).
pub(crate) fn hot_concat(compiled: &'static str, parts: &[&str]) -> &'static str {
    use std::collections::HashMap;
    use std::sync::Mutex;
    static READ: Mutex<Option<HashMap<String, &'static str>>> = Mutex::new(None);
    let Some(dir) = omsi_cfg::flags::OMSI_SHADER_HOT.var() else {
        return compiled;
    };
    let key = parts.join("|");
    let mut read = READ.lock().unwrap_or_else(|e| e.into_inner());
    let read = read.get_or_insert_with(HashMap::new);
    if let Some(text) = read.get(&key) {
        return text;
    }
    let root = match dir {
        "1" => std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        _ => std::path::PathBuf::from(dir),
    };
    let mut text = String::new();
    for part in parts {
        match std::fs::read_to_string(root.join(part)) {
            Ok(t) => text.push_str(&t),
            Err(e) => {
                log::warn!("OMSI_SHADER_HOT: {part}: {e}; the compiled copy is used");
                return compiled;
            }
        }
    }
    let text: &'static str = Box::leak(text.into_boxed_str());
    read.insert(key, text);
    text
}

/// The scene module's part as the renderer takes it (see [`hot_concat`]).
pub(crate) fn scene_part() -> &'static str {
    hot_concat(SCENE, &SCENE_PARTS)
}

/// The enhanced part as the renderer takes it (see [`hot_concat`]).
pub(crate) fn enhanced_part() -> &'static str {
    hot_concat(ENHANCED, &ENHANCED_PARTS)
}

/// FSR 1's passes for a picture of `format`: on an sRGB one they take its texels to gamma
/// and back (`SRGB_TARGET` in `fsr1.wgsl`), on another they read its values as they are.
/// With `raw_input` (`fsr1_raw_input`) they read an sRGB scene's stored values as they are.
pub(crate) fn fsr1_source_for(format: wgpu::TextureFormat, raw_input: bool) -> String {
    let source = hot_wgsl(include_str!("fsr1.wgsl"), "fsr1.wgsl");
    let source = if format.is_srgb() {
        source.to_string()
    } else {
        source.replace(
            "const SRGB_TARGET: bool = true;",
            "const SRGB_TARGET: bool = false;",
        )
    };
    if raw_input && format.is_srgb() {
        source.replace(
            "const RAW_INPUT: bool = false;",
            "const RAW_INPUT: bool = true;",
        )
    } else {
        source
    }
}

/// OMSI_FSR_RAW_INPUT on a device that can read a texture through a view of another format
/// (not OpenGL): FSR 1 reads the scene's sRGB values without decoding them.
pub(crate) fn fsr1_raw_input(format: wgpu::TextureFormat) -> bool {
    format.is_srgb() && !crate::gl_backend() && omsi_cfg::flags::OMSI_FSR_RAW_INPUT.is_set()
}

#[cfg(test)]
mod tests {
    #[test]
    fn skin_shader_parses_and_validates() {
        let module =
            naga::front::wgsl::parse_str(super::SKIN).expect("the skinning WGSL must parse");
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .expect("the skinning WGSL must validate");
    }

    #[test]
    fn classic_encoded_diffuse_elides_roundtrip_within_subpixel_precision() {
        fn encode(c: f32) -> f32 {
            let c = c.max(0.0);
            if c <= 0.0031308 {
                c * 12.92
            } else {
                1.055 * c.powf(1.0 / 2.4) - 0.055
            }
        }
        fn decode(c: f32) -> f32 {
            let c = c.max(0.0);
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        }
        for i in 0..=16384 {
            let diffuse = i as f32 / 4096.0 - 0.5;
            for specular in [0.0, 0.001, 0.02, 0.1, 0.5, 1.0] {
                let previous = decode((encode(decode(diffuse)) + specular).min(1.0));
                let current = decode((diffuse.max(0.0) + specular).min(1.0));
                assert!((previous - current).abs() < 0.000002);
            }
        }
    }

    #[test]
    fn the_dashboard_shader_parses_and_validates() {
        let source =
            super::scene_shader_source(false) + include_str!("shaders/scene/10_dashboard.wgsl");
        let module = naga::front::wgsl::parse_str(&source).expect("it must parse");
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .expect("it must validate");
    }

    #[test]
    fn fsr1_shader_parses_and_validates() {
        // No GPU or OMSI installation required. Run even though FSR is off by default.
        // Both variants: an sRGB window (gamma 2.0 in and out) and one that is not.
        for format in [
            wgpu::TextureFormat::Bgra8UnormSrgb,
            wgpu::TextureFormat::Rgba8Unorm,
        ] {
            let source = super::fsr1_source_for(format, false);
            assert_eq!(
                source.contains("const SRGB_TARGET: bool = true;"),
                format.is_srgb(),
                "{format:?}"
            );
            let module = naga::front::wgsl::parse_str(&source).expect("FSR1 WGSL must parse");
            naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                naga::valid::Capabilities::all(),
            )
            .validate(&module)
            .expect("FSR1 WGSL must validate");
        }
    }

    /// A display's light map lifts it to its own colour (#2051); a roller blind's lamp is
    /// only a surface's light and keeps ADDSMOOTH's day/night factor (#3472). The GPU test
    /// in `light_maps` measures the two; this one runs without an adapter.
    #[test]
    fn a_light_mapped_surface_keeps_addsmooths_day_night_factor() {
        let shader = super::ENHANCED.replace("\r\n", "\n");
        let lightmap = shader
            .split_once(
                "if (material.params2.x > 0.5 && !terrain && !glass && in.params2.x > 0.0) {",
            )
            .expect("the enhanced shader must have a light-map branch")
            .1
            .split_once("    if (material.emissive.w < -1.5) {")
            .expect("the LED panel's light map must keep its own branch")
            .1
            .split("material.glow.x > 0.0")
            .next()
            .unwrap();
        let display = lightmap
            .split_once("} else if (material.emissive.w < -0.5) {")
            .expect("the display's light map must keep its own branch")
            .1
            .split("} else {")
            .next()
            .unwrap();
        let surface = lightmap.split("} else {").last().unwrap();
        assert!(
            display.contains("display_level(tex.rgb) * enh.exposure.y"),
            "a display must keep the full lift: {display}"
        );
        assert!(
            surface.contains("(0.12 + 0.88 * night)"),
            "a surface must keep ADDSMOOTH's factor: {surface}"
        );
        assert!(
            !surface.contains("display_level("),
            "a surface must not get the display's lift: {surface}"
        );
    }

    /// FNV-1a, 64 bits: enough to tell one text from another, and no dependency for it.
    fn fnv1a(text: &str) -> u64 {
        text.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
            (h ^ b as u64).wrapping_mul(0x0100_0000_01b3)
        })
    }

    /// The hot-reload part list and the compiled constant must assemble to the very same
    /// text as the size/hash recorded for `enhanced.wgsl`. A part left out of either list
    /// would compile one shader and hot-load another, and the recorded hash would then say
    /// nothing about what the renderer actually reads.
    #[test]
    fn enhanced_parts_rebuild_the_checksummed_module() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let from_parts: String = super::ENHANCED_PARTS
            .iter()
            .map(|part| {
                std::fs::read_to_string(root.join(part))
                    .unwrap_or_else(|e| panic!("read {part}: {e}"))
            })
            .collect();
        let from_parts = from_parts.replace("\r\n", "\n");
        let compiled = super::ENHANCED.replace("\r\n", "\n");
        assert_eq!(from_parts, compiled, "the part list must assemble ENHANCED");
        assert_eq!(
            (from_parts.len(), fnv1a(&from_parts)),
            (197572, 4820850120262108703)
        );
    }

    /// #3780: a mirror takes its wet film in the unlit branch, which returns before the
    /// lit surface's dirt block. If the wetting ever slips past that return, a mirror out
    /// in the rain keeps its dry picture while its body shines.
    #[test]
    fn mirror_early_return_applies_wet_film_before_it_leaves() {
        let shader = super::ENHANCED.replace("\r\n", "\n");
        let (_, after) = shader
            .split_once("if (!PANE && material.params.y > 0.5) {")
            .expect("the enhanced shader must have an unlit early-return branch");
        let branch = after
            .split_once("    var outside = weather_outside_n(")
            .expect("the unlit branch must end before the lit surface's weather")
            .0;
        assert!(
            branch.contains("if (is_mirror) {"),
            "only a mirror, not every unlit slot, takes the wet film"
        );
        for needle in [
            "enh.dirt_n.x > 0.5",
            "in.params2.w < -500.0",
            "!terrain",
            "(u32(material.params2.w + 0.5) & 32u) == 0u",
            "dirt_wet = 0.0;",
            "road_dirt(in.world, safe_normal(in.normal), false)",
            "vnoise_f(drop_uv, 28.0, vec2<f32>(4.1, 7.3))",
            "vnoise_f(drop_uv, 64.0, vec2<f32>(1.9, 5.7))",
            "smoothstep(0.55, 0.8, beads)",
            "t = t * mix(1.0, mix(0.92, 0.80, sheen), dirt_wet * 0.6);",
        ] {
            assert!(
                branch.contains(needle),
                "the mirror's wet film lost `{needle}`"
            );
        }
        let wet_at = branch.find("dirt_wet = 0.0;").unwrap();
        let sheen_at = branch
            .find("t = t * mix(1.0, mix(0.92, 0.80, sheen), dirt_wet * 0.6);")
            .unwrap();
        let return_at = branch
            .find("return vec4<f32>(c * aer.a + aer.rgb * pre, alpha);")
            .expect("the unlit branch must return early");
        assert!(
            wet_at < sheen_at && sheen_at < return_at,
            "the mirror must be wetted before its early return"
        );
    }

    /// The wet film is for a vehicle's outside, not its panes, the ground, or a slot
    /// marked `[matl_nodirt]`. The lit surface and the mirror's early return use the same
    /// classification before asking `road_dirt` for the water on the surface.
    #[test]
    fn wet_film_classification_excludes_glass_terrain_and_nodirt_slots() {
        let shader = super::ENHANCED.replace("\r\n", "\n");
        let guard = "if (DIRT && enh.dirt_n.x > 0.5 && in.params2.w < -500.0 && !terrain && (u32(material.params2.w + 0.5) & 32u) == 0u) {";
        let hits = shader
            .match_indices(guard)
            .map(|(i, _)| i)
            .collect::<Vec<_>>();
        assert_eq!(
            hits.len(),
            2,
            "the mirror's early return and the lit surface must both gate the wet film"
        );
        let unlit_end = shader
            .find("    var outside = weather_outside_n(")
            .expect("the unlit branch must end before the lit surface's weather");
        let mirror = hits
            .iter()
            .find(|&&i| i < unlit_end)
            .expect("one wet-film guard belongs to the mirror");
        let lit = hits
            .iter()
            .find(|&&i| i > unlit_end)
            .expect("one wet-film guard belongs to the lit surface");
        let mirror = &shader[*mirror..unlit_end];
        assert!(
            mirror.contains("road_dirt(in.world, safe_normal(in.normal), false)"),
            "a mirror's pane is never dirtied as a window"
        );
        assert!(mirror.contains("if (dirt_wet > 0.0) {"));
        let lit = &shader[*lit..];
        let lit_end = lit
            .find("    // specular antialiasing:")
            .expect("the lit dirt block must end before the specular pass");
        let lit = &lit[..lit_end];
        assert!(
            lit.contains("road_dirt(in.world, n, glass)"),
            "the lit surface must pass its glass flag to road_dirt"
        );
        assert!(
            lit.contains("if (dirt_wet > 0.0 && !glass) {"),
            "a pane must not take the exterior wet film"
        );
    }

    /// Regression: road glare has its own lane, not the ground-prepass switch.
    /// Runs without a GPU and protects the Enhanced+ and MSAA/SSAO combinations.
    #[test]
    fn road_glare_uses_dedicated_lod_lane() {
        let shader = super::ENHANCED;
        let setup = include_str!("passes/setup.rs");
        assert!(
            shader.contains("let from_ground = camera.lod.y > 0.5"),
            "lod.y must remain the ground-prepass flag"
        );
        assert!(
            shader.contains("spec = spec * camera.lod.z;"),
            "road glare must use lod.z, never lod.y"
        );
        assert!(
            !shader.contains("spec = spec * camera.lod.y;"),
            "multiplying by the ground flag corrupts road glare"
        );
        // (compared without whitespace: rustfmt may break the call over lines)
        let squeeze = |s: &str| s.split_whitespace().collect::<String>();
        assert!(
            squeeze(setup).contains(&squeeze(
                "lod: [self.fsr_mip_bias(f), 0.0, lighting.road_glare.clamp(0.0, 2.0), lighting.air_temp.clamp(-40.0, 45.0)"
            )),
            "camera uniform must initialize the ground-pass flag to zero and glare in z"
        );
        let render = squeeze(include_str!("render.rs"));
        assert!(
            render.contains(&squeeze(
                "(std::mem::offset_of!(CameraUniform, lod) + 4) as u64, bytemuck::bytes_of(&flag)"
            )),
            "the ground pass must set lod.y alone and keep the glare in lod.z"
        );
    }

    /// OpenGL reserves `gl_`, and a second `gl` in a shader is written `gl_1`: NVIDIA's driver
    /// refused the Enhanced picture for it.
    #[test]
    fn no_shader_has_a_name_opengl_reserves() {
        let mut folders = vec![std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src")];
        let mut read = 0;
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    folders.push(path);
                } else if path.extension().is_some_and(|e| e == "wgsl") {
                    read += 1;
                    let text = std::fs::read_to_string(&path).unwrap();
                    let code = text.lines().map(|l| l.split("//").next().unwrap_or(""));
                    let name = code
                        .flat_map(|l| l.split(|c: char| !c.is_alphanumeric() && c != '_'))
                        .find(|w| *w == "gl" || w.starts_with("gl_"));
                    assert_eq!(name, None, "{}", path.display());
                }
            }
        }
        assert!(read > 40, "{read} shaders read");
    }

    /// The assembled modules are byte for byte the single files they were cut from (sizes
    /// and hashes taken of `shader.wgsl` and `enhanced.wgsl` before the cut, updated for
    /// 0.2.30's capped surface pull and the Vanilla/transparency fixes in both modules,
    /// 0.2.42's night sphere map and lacquer, people lit as bodies, not leaves, the far
    /// map's shadow where no traced one is found, 0.2.51's clear coat that stays sharp on
    /// lacquer, the draw order's depth step of a surface lying on another of its object, and a
    /// livery's tint above the alpha test, the painted lines' pull and the wet paint's water film, and the player's vehicle
    /// standing between other vehicles' lamps and what lies behind it, and clear vehicle
    /// lamps taking coverage from their active night map, and #3019's larger rain caps, and the tracked panes' snow laid out in the film mesh's own
    /// metres, and the lamps' shadow maps by the tile their record names and the saloon's visibility term
    /// with the ground no longer lit by the tile light map, and the street-scale
    /// occlusion, the bounced light and the lightning's light, and the sun's share through the clouds' shadow field, and the cube maps of lamps that shine every way, and the wet roads' and the water's traced reflection), and the textures read with FSR 1's mip bias, `camera.lod`,
    /// and a script's screen never taken for a pane (#2927), and the lamp tiles' taps in loops of fixed bounds,
    /// and the colour/mask-only headset entry point, and a self-lit blended layer's alpha giving
    /// Omsi.exe's encoded mix, and the Direct3D headlight per pixel, its own vehicle excluded,
    /// and the traced sample read once for FXC, the road glare in its own uniform lane,
    /// and the detail grain's octaves left out where faded, and the instance's parameters
    /// handed to the fragments flat (#1488), no lamp glint on a face seen from behind, no sun glint on a face seen from behind (#3359), and an unswitched night map's gain capped (#3362),
    /// depth caps limited to separated target-plane sides; the panes' condensation laid
    /// in the bus's tilted frame (#3958),
    /// and the rain and the snow on the panes shared with the classic pictures, the cabin's
    /// reflection probe gone, the traffic's wet windows and the windows lit in a downpour.
    /// And #4153: the drops on the panes read as drops again, prefiltered under a pixel.
    /// And #2687: the sun lights standing cut-outs such as fences from their facing side.
    /// And the saloon's lamps as line sources, the height maps' parallax, and normal maps
    /// turned the right way (the tangent frame's handedness).
    /// And #4258: the wet panes' blur through a plain sampler, a drop's view kept near it.
    /// And the environment map's reflections through that sampler too (OpenGL: one a texture).
    /// And the experimental traced global illumination (`rt_gi`: `gi_at`, `t_gi`).
    /// And the road dirt for 64 bodies, each in the first box that holds it on its outside.
    /// And #3723: spots and headlight stand-ins come before the lamps a light-mapped road
    /// ignores, so the classic shader can stop at the first of them.
    /// And #3472: a light-mapped surface keeps ADDSMOOTH's night factor, only a display
    /// takes the display's lift.
    /// And the wet panes' blur leaving non-finite reads out, an enhanced drop's view kept
    /// near it as the classic one's (#4258, #4333).
    /// And the road dirt in the classic pictures too, its look following the weather.
    /// And the road dirt wiped off the glass the wipers have swept, its bodies picked by a grid.
    /// And no road dirt deep inside the body on what does not face out of it (#4536).
    /// And the RICH override: a material without PBR data or glass takes the plain shading.
    /// And the DIRT override: the plain shading leaves out the road dirt off a vehicle part.
    /// And both overrides in the enhanced shading too, and the condensation's frame scan
    /// only where it can move the film's front.
    /// And the FILM override: the rain films' pipelines compile nothing but the film.
    /// And without `roof_dry`, which only ever returned 0.
    /// And no rain on the traffic's panes under a snow cover, `glass_water` left out there.
    /// And classic puddle captures leave Enhanced-only textures out.
    /// And empty paint fragments discarded in the classic picture too (`shade_vanilla`).
    /// And the vanilla fragment path back to main's bodies (the layer-4 Vulkan regression).
    /// And a roof hatch's drops moved by the airstream alone, not by their weight (#3490).
    /// And the GLASS and WEATHER_GLASS overrides: no glass code in the opaque pipelines, no
    /// pane rain nor condensation in the dry panes' slot.
    /// And a texture-rain film's texture repeated three times, its drops a third the size (#5018).
    /// And the DRY override: no rain, wet road or snow code in dry weather's pipelines, no
    /// transparency's code on the classic picture's opaque surfaces, its colours encoded once.
    /// And the environment map of the classic and plain pictures behind RICH.
    /// And the LAMPS override: no lamps' code for the Enhanced surfaces none reaches.
    /// And the SNOW override: no snow code in the rain's pipelines.
    /// And puddles that mirror the street, one-material cars' windows as glass.
    /// And the defroster on the classic pictures' snow (#4965).
    /// And no condensation on the instruments' glass behind the windscreen (#4691).
    /// And the saloon lamps taking the material's colour, so an untextured tinted prop
    /// keeps its colour inside the bus instead of washing to white (#484).
    /// And one shadow filter for the sun and the moon, the light summed before the lamps.
    /// And Enhanced's snow leaves out with `SNOW`.
    /// And that filter called before the surface's reflectance is worked out.
    /// And the WET override: no rain in the shading of Enhanced's snow.
    /// And a pane's own directions as two vectors: the matrix stayed zero on Direct3D 12 (#4924).
    /// And the frost lit as the ice it is, no light of its own, the defroster on the snow in
    /// every picture (#4965).
    /// And the classic film keeping its test for the plain ambient occlusion, for Apple's compiler.
    /// And the PANE override: a clear bus pane's own shading.
    /// And the shadow tent read with four filtered comparisons.
    /// And the ambient occlusion read twice, not four times.
    /// And the ground's grain hashed without integer multiplications.
    /// And the PANE override in the Enhanced picture too.
    /// And a low sun's glint kept off dry roads.
    /// And scenery matt whatever its specular power.
    /// And no rain on the saloon of an articulated bus's rear section (#5118).
    /// And no road dirt on the wheels (#5193).
    /// And the paint on a pane lit as the body (#4882).
    /// And a vehicle's lining past its box lit as the cabin (#2361).
    /// And the WET override in the plain picture's snow too (#4964).
    /// And no cabin lamps on the snow on a pane (#4965).
    /// And no rain on what faces out through the bus's box, seen from aboard, nor on the screens
    /// in a rear saloon.
    /// And a road pulled no harder from high above.
    /// And a mirror's glass as bright as the street in it.
    /// And the classic picture's frost white by day.
    /// (with Unix line ends: a Windows checkout may turn the parts' into CRLF, as it did the
    /// single files', and the 0.2.31 release's Windows test failed on that alone)
    /// And the daylight through the saloon's windows, and its lamps' light off the lining.
    /// And no thinning out of a row of bushes or a hedge seen side-on (#4940).
    /// And paint that mirrors as much as the daylight on it lets it.
    /// And the trees' tufts and falling leaves.
    /// And a van's bonnet lit as its outside (#5468).
    /// And the saloon fill kept off exterior panels (#5464).
    /// And the trees' shadows still, unless asked to sway.
    /// And no variable named `gl`, which OpenGL reserves once numbered.
    /// And the tufts leaf by leaf at their own place, from farther off.
    /// And no dark lines from the edges behind a part left out of the depth prepass.
    /// And the close shadow map beside a near one, the atlas no wider than the two.
    /// And no shadow or occlusion code where a renderer never has them.
    /// And no drop worked out under a fuller one.
    #[test]
    fn assembled_shaders_are_the_old_files() {
        let (scene, enhanced) = (
            super::SCENE.replace("\r\n", "\n"),
            super::ENHANCED.replace("\r\n", "\n"),
        );
        assert_eq!((scene.len(), fnv1a(&scene)), (226423, 1057024146316854643));
        assert_eq!(
            (enhanced.len(), fnv1a(&enhanced)),
            (197572, 4820850120262108703)
        );
    }

    #[test]
    fn analytic_ortho_shadow_slope_matches_tangent_basis() {
        use glam::{Mat4, Vec3};
        let mut lvp_list = Vec::new();
        for (sun, span) in [
            (Vec3::new(0.4, -0.6, 0.7).normalize(), 60.0f32),
            (Vec3::new(-0.8, 0.2, 0.55).normalize(), 180.0f32),
            (Vec3::new(0.0, 0.0, 1.0), 30.0f32),
        ] {
            let up = if sun.z.abs() > 0.9 { Vec3::Y } else { Vec3::Z };
            let view = Mat4::look_to_rh(sun * 500.0, -sun, up);
            let proj = Mat4::orthographic_rh(-span, span, -span, span, 1.0, 2200.0);
            lvp_list.push(proj * view);
        }
        for lvp in lvp_list {
            for nx in [-0.7f32, 0.0, 0.5] {
                for ny in [-0.6f32, 0.1, 0.8] {
                    for nz in [0.3f32, 0.9] {
                        let n = Vec3::new(nx, ny, nz).normalize();
                        // Original tangent-basis formula
                        let a = if n.x.abs() > 0.9 { Vec3::Y } else { Vec3::X };
                        let t1 = n.cross(a).normalize();
                        let t2 = n.cross(t1);
                        let p1 = lvp.transform_vector3(t1);
                        let p2 = lvp.transform_vector3(t2);
                        let d1 = Vec3::new(p1.x * 0.5, -p1.y * 0.5, p1.z);
                        let d2 = Vec3::new(p2.x * 0.5, -p2.y * 0.5, p2.z);
                        let det = d1.x * d2.y - d2.x * d1.y;
                        let old = if det.abs() < 1e-12 {
                            glam::Vec2::ZERO
                        } else {
                            (glam::Vec2::new(d1.z * d2.y - d2.z * d1.y, d1.x * d2.z - d2.x * d1.z)
                                / det)
                                .clamp(glam::Vec2::splat(-2.0), glam::Vec2::splat(2.0))
                        };
                        // Analytic orthographic row formula
                        let rx = Vec3::new(lvp.x_axis.x, lvp.y_axis.x, lvp.z_axis.x);
                        let ry = Vec3::new(lvp.x_axis.y, lvp.y_axis.y, lvp.z_axis.y);
                        let rz = Vec3::new(lvp.x_axis.z, lvp.y_axis.z, lvp.z_axis.z);
                        let nz_s = n.dot(rz) / rz.length_squared().max(1e-12);
                        let new = if nz_s.abs() < 1e-6 {
                            glam::Vec2::ZERO
                        } else {
                            let nx_s = n.dot(rx) / rx.length_squared().max(1e-12);
                            let ny_s = n.dot(ry) / ry.length_squared().max(1e-12);
                            (glam::Vec2::new(-2.0 * nx_s, 2.0 * ny_s) / nz_s)
                                .clamp(glam::Vec2::splat(-2.0), glam::Vec2::splat(2.0))
                        };
                        assert!(
                            (old - new).length() < 1e-4,
                            "slope mismatch for n={n:?}: old={old:?} new={new:?}"
                        );
                    }
                }
            }
        }
    }

    /// No struct of the scene shaders holds a matrix of two rows: naga's HLSL writes one into
    /// a struct through a function that takes the struct by value, so on Direct3D 12 it stayed
    /// zero and the drops on the bus's own glass could not be seen (#4924).
    #[test]
    fn no_struct_holds_a_matrix_of_two_rows() {
        for src in [super::SCENE, super::ENHANCED] {
            for body in src.split("struct ").skip(1) {
                let fields = body.split_once('{').map_or("", |b| b.1);
                let fields = fields.split_once('}').map_or("", |f| f.0);
                for column in ["mat2x2", "mat3x2", "mat4x2"] {
                    assert!(!fields.contains(column), "{column} in: struct {body:.60}");
                }
            }
        }
    }
}
