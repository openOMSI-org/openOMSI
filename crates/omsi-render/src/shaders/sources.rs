//! The WGSL modules as each device gets them: the parts joined, and rewritten where a
//! backend cannot take them as they are (OpenGL, no storage buffers, phone compilers).

use crate::precip_field::whole_cells;
use crate::*;

/// The scene shader: the vanilla path and the enhanced fragment shader in one module.
///
/// On OpenGL a texture has one sampler (GLSL's combined sampler2D), so there the tile
/// masks are read through `s_diffuse` at a UV clamped half a texel inside the tile, which
/// is what `s_tile`'s clamp to edge gives; reading `t_trans`/`t_night` through both
/// samplers fails the whole module ("Conflicting samplers").
pub(crate) fn scene_shader_source(gl: bool) -> String {
    let source = scene_shader_for(gl, array_path());
    // Phones: one hardware 2x2 compare instead of the 4-gather tent, half the GPU time on an A20 Pro.
    let source = if cfg!(any(target_os = "android", target_os = "ios"))
        || omsi_cfg::flags::OMSI_PHONE_SHADOWS.is_set()
    {
        let s = stub_body(
            &source,
            "fn shadow_tent_near(uv: vec2<f32>, size: f32, origin: vec2<f32>, z: f32, slope: vec2<f32>, widen: f32, bias: f32) -> f32 {",
            "let dims = vec2<f32>(2.0, 1.0) * shadow_map_size();\n    return textureSampleCompareLevel(t_shadow, s_shadow, (origin + uv * size) / dims, z - bias);",
        );
        stub_body(
            &s,
            "fn shadow_tent_far(uv: vec2<f32>, size: f32, z: f32, slope: vec2<f32>, widen: f32, bias: f32) -> f32 {",
            "let dims = vec2<f32>(shadow_map_size(), camera.lamp_atlas.z);\n    return textureSampleCompareLevel(t_shadow_far, s_shadow, uv * size / dims, z - bias);",
        )
    } else {
        source
    };
    if !gl
        && AMD_VULKAN.load(std::sync::atomic::Ordering::Relaxed)
        && omsi_cfg::flags::OMSI_CLASSIC_UNPACKED_VARYINGS.is_set()
    {
        log::info!("renderer: AMD Vulkan classic unpacked varying diagnostic");
        classic_unpacked_varyings(source)
    } else {
        source
    }
}

/// Restore the original full-precision classic interface without packing unrelated
/// values into one location. Keep Enhanced's smaller interface untouched.
pub(crate) fn classic_unpacked_varyings(source: String) -> String {
    let Some(start) = source.find("struct VsOut {") else {
        return source;
    };
    let Some(end) = source[start..].find("struct EnhancedVertexOut {") else {
        return source;
    };
    let mut source = source;
    let unpacked = include_str!("classic_unpacked_varyings.wgsl");
    source.replace_range(start..start + end, unpacked);
    source
}

pub(crate) fn scene_shader_for(gl: bool, path: ArrayPath) -> String {
    let src = arrays_as_textures(&scene_shader_text(gl), path);
    if gl && path.no_storage() {
        compares_without_gather(&src)
    } else {
        src
    }
}

/// Ray tracing off: no frame is a traced one (`camera.clouds.w` 2 or 3), and what only such
/// a frame uses would still cost every pixel its registers.
pub(crate) fn without_traced(src: String) -> String {
    src.replace("camera.clouds.w > 1.5", "false")
        .replace("camera.clouds.w < 1.5", "true")
        .replace("camera.clouds.w > 2.5", "false")
        .replace("camera.clouds.w < 2.5", "true")
}

fn without_tree_fade(src: &str) -> String {
    let src = stub_fn(
        src,
        "fn tree_card_fade(world: vec3<f32>, uv: vec2<f32>) -> f32 {",
        "1.0",
    );
    stub_fn(
        &src,
        "fn tree_crown_normal(local: vec3<f32>, m: mat4x4<f32>, up: vec3<f32>) -> vec3<f32> {",
        "up",
    )
}

fn stub_fn(src: &str, head: &str, value: &str) -> String {
    stub_body(src, head, &format!("return {value};"))
}

/// `head`'s function with `body` for all it does.
fn stub_body(src: &str, head: &str, body: &str) -> String {
    let start = src
        .find(head)
        .unwrap_or_else(|| panic!("scene shader: {head} not found"));
    let close = start
        + src[start..]
            .find("\n}")
            .unwrap_or_else(|| panic!("scene shader: {head} has no end"))
        + 2;
    format!("{}{head}\n    {body}\n}}{}", &src[..start], &src[close..])
}

/// The sun's shadow tent with each gather of four depth comparisons taken as four single
/// ones. OpenGL without storage buffers is GLES 3.0 or GL 3.3 (ANGLE on Direct3D 11 among
/// them), which have no textureGather: the scene pipelines failed to compile there ("no
/// matching overloaded function found") and DirectX 11 drew nothing. Each texel is read at
/// its centre, where the comparison sampler's filter takes that texel alone.
pub(crate) fn compares_without_gather(src: &str) -> String {
    let mut out = src.to_string();
    for t in ["t_shadow", "t_shadow_far"] {
        let at = |x: f32, y: f32| {
            format!(
                "textureSampleCompareLevel({t}, s_shadow, a + vec2<f32>({x:?}, {y:?}) / dims, zr)"
            )
        };
        let gather = format!("textureGatherCompare({t}, s_shadow, a, zr)");
        assert!(out.contains(&gather), "scene shader: {gather} not found");
        // (in the gather's order: (0, 1), (1, 1), (1, 0), (0, 0) of the quad around `a`)
        let four = format!(
            "vec4<f32>({}, {}, {}, {})",
            at(-0.5, 0.5),
            at(0.5, 0.5),
            at(0.5, -0.5),
            at(-0.5, -0.5)
        );
        out = out.replace(&gather, &four);
    }
    out
}

/// The scene module with its arrays read as `path` has them (see `ArrayPath`): each
/// storage array the device cannot read becomes a texture and its `name[i]` a function
/// that loads texel `i`; without storage at all the point lights are textures or none.
pub(crate) fn arrays_as_textures(src: &str, path: ArrayPath) -> String {
    if path == ArrayPath::Storage {
        return src.to_string();
    }
    let w = ARRAY_TEX_WIDTH;
    let mut out = src.to_string();
    let mut swap = |decl: &str, with: String, name: &str, call: &str| {
        assert!(out.contains(decl), "scene shader: {decl} not found");
        out = out.replace(decl, &with);
        out = indexing_as_calls(&out, name, call);
    };
    let load = |name: &str, ty: &str, pick: &str| {
        format!(
            "var {name}_tex: texture_2d<{ty}>;\nfn {name}_at(i: u32) -> {} {{ return textureLoad({name}_tex, vec2<u32>(i % {w}u, i / {w}u), 0){pick}; }}",
            if pick.is_empty() {
                format!("vec4<{ty}>")
            } else {
                ty.to_string()
            }
        )
    };
    swap(
        "var<storage, read> models: array<vec4<f32>>;",
        load("models", "f32", ""),
        "models",
        "models_at",
    );
    swap(
        "var<storage, read> inst_params: array<vec4<f32>>;",
        load("inst_params", "f32", ""),
        "inst_params",
        "inst_params_at",
    );
    swap(
        "var<storage, read> draw_list: array<u32>;",
        load("draw_list", "u32", ".x"),
        "draw_list",
        "draw_list_at",
    );
    if path == ArrayPath::LightTextures {
        let lights = format!(
            "var lights_tex: texture_2d<f32>;\nfn lights_texel(t: u32) -> vec4<f32> {{ return textureLoad(lights_tex, vec2<u32>(t % {w}u, t / {w}u), 0); }}\nfn lights_at(i: u32) -> PointLight {{ return PointLight(lights_texel(i * 4u), lights_texel(i * 4u + 1u), lights_texel(i * 4u + 2u), lights_texel(i * 4u + 3u)); }}"
        );
        swap(
            "var<storage, read> lights: array<PointLight>;",
            lights,
            "lights",
            "lights_at",
        );
        swap(
            "var<storage, read> grid: array<u32>;",
            load("grid", "u32", ".x"),
            "grid",
            "grid_at",
        );
    }
    if path == ArrayPath::NoStorage {
        swap(
            "@group(0) @binding(3) var<storage, read> lights: array<PointLight>;",
            "fn lights_at(i: u32) -> PointLight { return PointLight(vec4<f32>(0.0), vec4<f32>(0.0), vec4<f32>(0.0), vec4<f32>(0.0)); }".to_string(),
            "lights",
            "lights_at",
        );
        swap(
            "@group(0) @binding(4) var<storage, read> grid: array<u32>;",
            "fn grid_at(i: u32) -> u32 { return 0xffffffffu; }".to_string(),
            "grid",
            "grid_at",
        );
    }
    out
}

/// `name[expr]` (the whole word `name`) turned into `call(expr)`.
pub(crate) fn indexing_as_calls(src: &str, name: &str, call: &str) -> String {
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let pat = format!("{name}[");
    let mut out = String::with_capacity(src.len());
    let mut rest = src;
    while let Some(at) = rest.find(&pat) {
        let before = rest[..at].chars().next_back();
        out.push_str(&rest[..at]);
        if before.is_some_and(word) {
            out.push_str(&pat);
            rest = &rest[at + pat.len()..];
            continue;
        }
        // the matching bracket
        let inner = &rest[at + pat.len()..];
        let mut depth = 1;
        let end = inner
            .char_indices()
            .find(|&(_, c)| {
                depth += match c {
                    '[' => 1,
                    ']' => -1,
                    _ => 0,
                };
                depth == 0
            })
            .map(|(i, _)| i)
            .expect("unbalanced brackets in the scene shader");
        out.push_str(call);
        out.push('(');
        out.push_str(&indexing_as_calls(&inner[..end], name, call));
        out.push(')');
        rest = &inner[end + 1..];
    }
    out.push_str(rest);
    out
}

pub(crate) fn backend_forms(
    src: String,
    gl: bool,
    amd_vulkan: bool,
    multisampled_shading: bool,
) -> String {
    let src = if !gl && amd_vulkan {
        src.replace("//VK ", "")
    } else {
        src.replace("//DX ", "")
    };
    if !gl && multisampled_shading {
        src.replace("//MS ", "")
    } else {
        src
    }
}

pub(crate) fn scene_shader_text(gl: bool) -> String {
    scene_shader_forms(
        gl,
        AMD_VULKAN.load(std::sync::atomic::Ordering::Relaxed),
        MULTISAMPLED_SHADING.load(std::sync::atomic::Ordering::Relaxed),
    )
}

pub(crate) fn scene_shader_forms(gl: bool, amd_vulkan: bool, multisampled_shading: bool) -> String {
    scene_shader_forms_with_scene(gl, amd_vulkan, multisampled_shading, shaders::scene_part())
}

/// Keep the optimized packed interface, but expand the common vertex helper on DX12.
/// WARP/DXC A/B readback loses foreground geometry through the struct-returning
/// helper and passes with its identical body in the entry points. Generate both
/// bodies from the one source so the backend workaround cannot drift from it.
fn dx12_vertex_entry_points(original: &str) -> String {
    let original = original.replace("\r\n", "\n");
    let signature = "fn scene_vertex(in: VsIn, classic_lighting: bool) -> FsIn {";
    let start = original
        .find(signature)
        .expect("shared scene vertex helper");
    let end = original[start..]
        .find("\n@vertex\nfn vs_main(")
        .map(|end| start + end)
        .expect("scene vertex entry points");
    let body = original[start + signature.len()..end]
        .trim_end()
        .strip_suffix('}')
        .expect("scene vertex helper body");
    let mut out = format!("{}{}", &original[..start], &original[end..]);
    for (classic, pack) in [
        ("true", "pack_scene_varyings"),
        ("false", "pack_enhanced_varyings"),
    ] {
        let body = body
            .replace("classic_lighting", classic)
            .replace("return out;", &format!("return {pack}(out);"));
        let call = format!("    return {pack}(scene_vertex(in, {classic}));");
        assert_eq!(out.matches(&call).count(), 1, "DX12 vertex entry point");
        out = out.replacen(&call, body.trim_matches('\n'), 1);
    }
    out
}

/// FXC overflows while optimizing the rich classic helper call, even with any
/// individual effect removed. Its identical body in the fragment entry point
/// compiles with every effect enabled. Keep one maintained shading implementation.
fn dx12_classic_fragments(source: &str) -> String {
    let source = source.replace("\r\n", "\n");
    let signature = concat!(
        "fn shade_vanilla(in: FsIn, puddle_weight: ptr<function, f32>, ",
        "eye: vec3<f32>) -> vec4<f32> {"
    );
    let start = source.find(signature).expect("classic shading helper");
    let end = start + source[start..].find("\n}").expect("classic shading body");
    let body = &source[start + signature.len()..end];
    let main = "    return shade_vanilla(in, &unused, camera.cam_pos.xyz);";
    assert_eq!(source.matches(main).count(), 1);
    let mut out = source.replace(
        main,
        &format!(
            "    let eye = camera.cam_pos.xyz;{}",
            body.replace("*puddle_weight", "unused")
        ),
    );
    let weight_declaration = "var weight = 0.0;\n    let c = shade_vanilla";
    assert_eq!(out.matches(weight_declaration).count(), 1);
    out = out.replace(
        weight_declaration,
        "var dx12_puddle_weight = 0.0;\n    let c = shade_vanilla",
    );
    let reflection = "    let c = shade_vanilla(in, &weight, camera.cam_pos.xyz);";
    let start = out.find(reflection).expect("classic reflection call");
    let end = start + out[start..].find("\n}").expect("reflection entry point");
    let tail = out[start + reflection.len()..end].replace("weight", "dx12_puddle_weight");
    let reflected = body.replace("*puddle_weight", "dx12_puddle_weight");
    // The only early return is the rain film, before any of the lighting loops.
    let early = "return glass_film_classic(in, film_water);";
    let final_return = "return vec4<f32>(rgb, a);";
    assert_eq!(reflected.matches("return ").count(), 2);
    assert_eq!(reflected.matches(early).count(), 1);
    assert_eq!(reflected.matches(final_return).count(), 1);
    let reflected = reflected
        .replace(
            early,
            &format!("let c = glass_film_classic(in, film_water);{tail}"),
        )
        .replace(final_return, &format!("let c = vec4<f32>(rgb, a);{tail}"));
    let replacement = format!("    let eye = camera.cam_pos.xyz;{reflected}");
    out.replace_range(start..end, &replacement);
    let capture = "return shade_vanilla(input, &unused_vanilla, eye);";
    assert_eq!(out.matches(capture).count(), 2);
    out.replace(
        capture,
        &format!(
            "let in = input;{}",
            body.replace("*puddle_weight", "unused_vanilla")
        ),
    )
}

pub(crate) fn scene_shader_dx12(path: ArrayPath) -> String {
    let scene = shaders::scene_part();
    let original = include_str!("../shaders/scene/03_vertex.wgsl");
    let direct = dx12_vertex_entry_points(original);
    // An explicitly edited vertex hot override is already an intentional A/B.
    let scene = scene.replacen(original, &direct, 1);
    let source = scene_shader_forms_with_scene(
        false,
        false,
        MULTISAMPLED_SHADING.load(std::sync::atomic::Ordering::Relaxed),
        &scene,
    );
    arrays_as_textures(&dx12_classic_fragments(&source), path)
}

fn scene_shader_forms_with_scene(
    gl: bool,
    amd_vulkan: bool,
    multisampled_shading: bool,
    scene: &str,
) -> String {
    let src = [
        crate::shaders::hot_wgsl(include_str!("../colour.wgsl"), "colour.wgsl"),
        scene,
        if road_snow_supported_on(
            gl,
            omsi_cfg::flags::OMSI_GL_TEXTURE_UNITS.is_set(),
            array_path(),
        ) {
            crate::shaders::hot_wgsl(include_str!("../road_snow.wgsl"), "road_snow.wgsl")
        } else {
            crate::shaders::hot_wgsl(include_str!("../road_snow_off.wgsl"), "road_snow_off.wgsl")
        },
        crate::shaders::hot_wgsl(
            include_str!("../enhanced_common.wgsl"),
            "enhanced_common.wgsl",
        ),
        crate::shaders::hot_wgsl(include_str!("../puddle_common.wgsl"), "puddle_common.wgsl"),
        crate::shaders::hot_wgsl(
            include_str!("../beam_shadow_none.wgsl"),
            "beam_shadow_none.wgsl",
        ),
        crate::shaders::hot_wgsl(include_str!("../lamp_air.wgsl"), "lamp_air.wgsl"),
        shaders::enhanced_part(),
    ]
    .join("\n");
    // Enhanced+: the enhanced pass writes the reflections' surfaces as well (`GBUF_FORMAT`)
    let src = if rt_gbuf() {
        src.replace("//RT ", "")
    } else {
        without_traced(src)
    };
    let src = if crate::lighting::debug_view() > 0.0 {
        src
    } else {
        // (a view of one term keeps every term in a register to the end)
        src.replace("enh.debug.x > 0.5", "false")
            .replace("enh.debug.x <= 0.5", "true")
    };
    let src = if basic_pipelines() {
        lean_scene(src)
    } else {
        src
    };
    // (the traced global illumination's result only where the camera group holds it,
    // `gi_binding`: elsewhere none, and the lookup goes)
    let src = if crate::gi_binding() || gl {
        src
    } else {
        src.replace(
            "gi_at(in.clip.xy, in.world)",
            "vec4<f32>(0.0, 0.0, 0.0, -1.0)",
        )
    };
    let src = backend_forms(src, gl, amd_vulkan, multisampled_shading);
    if !gl {
        return src;
    }
    let clamped = |t: &str, bias: &str| {
        format!(
            "textureSampleBias({t}, s_diffuse, clamp(uv, 0.5 / vec2<f32>(textureDimensions({t})), \
             vec2<f32>(1.0) - 0.5 / vec2<f32>(textureDimensions({t}))), {bias})"
        )
    };
    // No SSAO and no ray tracing on OpenGL (camera.clouds.w stays 0, see `lighter_picture`):
    // their lookups are left out of the module. With them in the scene fragment shader, the
    // D3D compiler under ANGLE (fxc) recursed without end in CProgram::CheckAssertion_Group
    // and the game closed before its first frame (#197).
    let out = without_tree_fade(&src)
        .replace(
            "textureSampleBias(t_trans, s_tile, uv, bias)",
            &clamped("t_trans", "bias"),
        )
        .replace(
            "textureSampleBias(t_night, s_tile, uv, camera.lod.x)",
            &clamped("t_night", "camera.lod.x"),
        )
        .replace("ao = ao_at(in.clip.xy, in.world);", "ao = 1.0;")
        .replace(
            "let ag = ao_gi_at(in.clip.xy, in.world, surface_rt);",
            "let ag = vec4<f32>(1.0, 0.0, 0.0, 0.0);",
        )
        .replace(
            "rt_at(in.clip.xy, in.world)",
            "vec4<f32>(1.0, 0.0, -1.0, 0.0)",
        )
        .replace(
            "gi_at(in.clip.xy, in.world)",
            "vec4<f32>(0.0, 0.0, 0.0, -1.0)",
        );
    debug_assert!(!out.contains("s_tile, uv)") && !out.contains("s_tile, uv, "));
    debug_assert!(
        !out.contains("ao_at(in.")
            && !out.contains("ao_gi_at(in.")
            && !out.contains("rt_at(in.")
            && !out.contains("gi_at(in.")
    );
    out
}

/// The scene shader without the parts 0.2.0 added to every pixel's lighting that a phone's
/// shader compiler gives up on (`basic_pipelines`): the street lamps' shadow maps read in
/// the loop over the lamps, and the sun's soft shadow taken a second and a third time for
/// the moon and a debug view. Adreno 740/830 (Galaxy S23-S25) failed the scene pipelines
/// with these inlined into the enhanced fragment shader, and every frame stopped on an
/// invalid 'omsi' pipeline (#1633, #1663, #1708).
pub(crate) fn lean_scene(src: String) -> String {
    let out = src
        .replace("irr = irr * lamp_shadow_at(li, p, n, thin);", "")
        .replace(
            "seen_light = seen_light + share * lamp_shadow_at(li, p, n, false);",
            "seen_light = seen_light + share;",
        )
        .replace("ms = sun_shadow_soft(in.world, n, thin);", "ms = 1.0;")
        .replace(
            "let sm = sun_shadow_soft(in.world, n, thin);",
            "let sm = 1.0;",
        );
    debug_assert_eq!(out.matches("sun_shadow_soft(in.world").count(), 1);
    debug_assert!(!out.contains("* lamp_shadow_at("));
    // and no drops on the panes, only their film and blur: FXC unrolls the drops' cell
    // loops into each of the shader's glass paths, and Direct3D 11 on WARP spent over two
    // minutes on the scene pipelines (the ANGLE startup check timed out)
    stub_body(
        &out,
        "fn glass_drops(a: ptr<function, DropAcc>, b: PaneBase, p: PaneProj, w: f32, wet: f32, heavy: f32, bank: f32, size: f32, world: vec3<f32>, t: f32, hatch: bool) {",
        "",
    )
}

/// The sky dome (both paths) and the enhanced reflection probe.
pub(crate) fn sky_shader_source() -> String {
    [
        crate::shaders::hot_wgsl(include_str!("../colour.wgsl"), "colour.wgsl"),
        crate::shaders::hot_wgsl(include_str!("../sky.wgsl"), "sky.wgsl"),
        crate::shaders::hot_wgsl(
            include_str!("../enhanced_common.wgsl"),
            "enhanced_common.wgsl",
        ),
        crate::shaders::hot_wgsl(include_str!("../sky_enhanced.wgsl"), "sky_enhanced.wgsl"),
        crate::shaders::hot_wgsl(include_str!("../clouds_ss.wgsl"), "clouds_ss.wgsl"),
    ]
    .join("\n")
}

/// The snowfall (snow.wgsl), with the lamps the enhanced picture lights it by (none
/// without storage buffers).
pub(crate) fn snow_shader_source() -> String {
    let src = precip_shader_source(crate::shaders::hot_wgsl(
        include_str!("../snow.wgsl"),
        "snow.wgsl",
    ));
    if basic_pipelines() {
        lean_snow(src)
    } else {
        src
    }
}

/// The snowfall as the basic set makes it: lit without the loop over the lamps (one more
/// thing a phone's compiler can fail on, see `lean_scene`), by the sky's light from above.
pub(crate) fn lean_snow(src: String) -> String {
    // (no line end in the pattern: a Windows checkout turns the file's into CRLF)
    const LAMPS: &str = "l = (precip_light(in.pos, to_eye, true) + up) * 0.5 * 0.85";
    debug_assert_eq!(src.matches(LAMPS).count(), 1);
    src.replace(LAMPS, "l = (up + up) * 0.5 * 0.85")
}

/// The rainfall (rain.wgsl), as the snowfall.
pub(crate) fn rain_shader_source() -> String {
    let src = precip_shader_source(crate::shaders::hot_wgsl(
        include_str!("../rain.wgsl"),
        "rain.wgsl",
    ));
    if basic_pipelines() {
        lean_rain(src)
    } else {
        src
    }
}

pub(crate) fn lean_rain(src: String) -> String {
    // (no line end in the pattern: a Windows checkout turns the file's into CRLF)
    const LAMPS: &str =
        "l = max(precip_light(in.pos, to_eye, true) - round, vec3<f32>(0.0)) * 1.5 + l;";
    debug_assert_eq!(src.matches(LAMPS).count(), 1);
    src.replace(LAMPS, "")
}

pub(crate) fn roof_as_float(src: String) -> String {
    const DECL: &str = "var roof_map: texture_depth_2d;";
    const LOAD: &str = "return textureLoad(roof_map, t, 0); }";
    debug_assert_eq!(
        (src.matches(DECL).count(), src.matches(LOAD).count()),
        (1, 1)
    );
    src.replace(DECL, "var roof_map: texture_2d<f32>;")
        .replace(LOAD, "return textureLoad(roof_map, t, 0).x; }")
}

pub(crate) fn precip_shader_source(own: &str) -> String {
    let src = [
        crate::shaders::hot_wgsl(include_str!("../precip_common.wgsl"), "precip_common.wgsl"),
        own,
        crate::shaders::hot_wgsl(
            include_str!("../enhanced_common.wgsl"),
            "enhanced_common.wgsl",
        ),
        FOG_LAMP_LIGHTS,
        crate::shaders::hot_wgsl(
            include_str!("../beam_shadow_none.wgsl"),
            "beam_shadow_none.wgsl",
        ),
        crate::shaders::hot_wgsl(include_str!("../lamp_air.wgsl"), "lamp_air.wgsl"),
    ]
    .join("\n");
    let src = if gl_backend() {
        roof_as_float(src)
    } else {
        src
    };
    if array_path().no_storage() {
        let src = src
            .replace("@group(0) @binding(3) var<storage, read> lights: array<PointLight>;", "fn lights_at(i: u32) -> PointLight { return PointLight(vec4<f32>(0.0), vec4<f32>(0.0), vec4<f32>(0.0), vec4<f32>(0.0)); }")
            .replace("@group(0) @binding(4) var<storage, read> grid: array<u32>;", "fn grid_at(i: u32) -> u32 { return 0xffffffffu; }");
        return indexing_as_calls(
            &indexing_as_calls(&src, "lights", "lights_at"),
            "grid",
            "grid_at",
        );
    }
    src
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct SnowUniform {
    pub(crate) wind: [f32; 4],
    pub(crate) fall: [f32; 4],
    /// The roof map's matrix, and x 1 when there is one (`passes::PrecipMap::uniform`).
    pub(crate) roof: [[f32; 4]; 4],
    pub(crate) roof_on: [f32; 4],
    /// Enhanced: where the veil's panels begin, how many, the gusts' strength, the picture's
    /// height (px).
    pub(crate) ext: [f32; 4],
}

/// The snowfall's flakes for a snowfall of strength `s` (0..1): how many each layer of
/// snow.wgsl holds (the near one at the density of a heavy fall, some 190 a cubic metre,
/// scaled down for a lighter one) and their mean diameter (m) - a light fall single
/// crystals of a millimetre, a heavy one aggregates of several.
pub(crate) fn snowfall_flakes(s: f32) -> ([u32; 3], f32) {
    let k = 0.08 + 0.92 * s.clamp(0.0, 1.0);
    (
        [
            (70000.0 * k) as u32,
            (55000.0 * k) as u32,
            (25000.0 * k) as u32,
        ]
        .map(whole_cells),
        0.0006 + 0.0034 * s * s,
    )
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct RainUniform {
    pub(crate) wind: [f32; 4],
    pub(crate) eye: [f32; 4],
    pub(crate) fall: [f32; 4],
    pub(crate) view: [f32; 4],
    pub(crate) roof: [[f32; 4]; 4],
    pub(crate) roof_on: [f32; 4],
    /// Enhanced: where the veil's panels begin, how many, the gusts' strength, the quality.
    pub(crate) ext: [f32; 4],
}

/// The enhanced rain's and snow's far veil (rain.wgsl, snow.wgsl `veil_corner`): twelve
/// panels a ring, one ring on the `rain_quality` setting's low, two above it (a third, at
/// 78 m, cost a tenth of a millisecond of fragments for little to see).
pub(crate) fn veil_panels(quality: u8) -> u32 {
    12 * (quality.min(1) as u32 + 1)
}

/// How many drops each layer of rain.wgsl holds in a rain of strength `r` (0..1) at the
/// rain's quality (0 low, 1 medium, 2 high): the near one some 90 a cubic metre in a
/// downpour - of the drops big enough to see, a few hundred a cubic metre in heavy rain -
/// and a tenth of that in a drizzle.
/// The fourth figure is the splashes where they land (see rain.wgsl `splash`): some forty
/// on each square metre at a time in a downpour, close by.
pub(crate) fn rainfall_drops(r: f32, quality: u8) -> [u32; 4] {
    let k = (0.12 + 0.88 * r.clamp(0.0, 1.0)) * [0.3, 0.6, 1.0][quality.min(2) as usize];
    [
        (90000.0 * k) as u32,
        (110000.0 * k) as u32,
        (60000.0 * k) as u32,
        (25000.0 * k) as u32,
    ]
    .map(whole_cells)
}

/// Enhanced: the lamps' light in the fog over the drawn picture (`fog_lamps.wgsl`; not
/// without storage buffers, where there are no lamps).
pub(crate) fn fog_lamps_shader_source() -> String {
    [
        crate::shaders::hot_wgsl(include_str!("../fog_lamps.wgsl"), "fog_lamps.wgsl"),
        crate::shaders::hot_wgsl(
            include_str!("../enhanced_common.wgsl"),
            "enhanced_common.wgsl",
        ),
        FOG_LAMP_LIGHTS,
        if omsi_cfg::flags::OMSI_NO_BEAM_SHADOWS.is_set() {
            crate::shaders::hot_wgsl(
                include_str!("../beam_shadow_none.wgsl"),
                "beam_shadow_none.wgsl",
            )
        } else {
            crate::shaders::hot_wgsl(include_str!("../beam_shadow.wgsl"), "beam_shadow.wgsl")
        },
        crate::shaders::hot_wgsl(include_str!("../lamp_air.wgsl"), "lamp_air.wgsl"),
    ]
    .join("\n")
}

/// The scene's point lights and their grid as the fog pass reads them (`lamp_air.wgsl`):
/// the scene shader's declarations.
pub(crate) const FOG_LAMP_LIGHTS: &str = "struct PointLight {
    pos: vec4<f32>,
    color: vec4<f32>,
    dir: vec4<f32>,
    extra: vec4<f32>,
};
@group(0) @binding(3) var<storage, read> lights: array<PointLight>;
@group(0) @binding(4) var<storage, read> grid: array<u32>;
const CELL_CAP: u32 = 32u;
";

/// The light coronas (both paths).
pub(crate) fn corona_shader_source() -> String {
    let src = [
        crate::shaders::hot_wgsl(include_str!("../corona.wgsl"), "corona.wgsl"),
        crate::shaders::hot_wgsl(
            include_str!("../enhanced_common.wgsl"),
            "enhanced_common.wgsl",
        ),
        FOG_LAMP_LIGHTS,
        crate::shaders::hot_wgsl(
            include_str!("../beam_shadow_none.wgsl"),
            "beam_shadow_none.wgsl",
        ),
        crate::shaders::hot_wgsl(include_str!("../lamp_air.wgsl"), "lamp_air.wgsl"),
    ]
    .join("\n");
    // (the basic set lights rain by the sky alone: the loop over the lamps is one more
    // thing a phone's compiler can fail on, see `lean_scene`)
    let src = if basic_pipelines() {
        src.replace(
            "let l = precip_light(in.wpos.xyz, to_eye, in.wpos.w > 1.5);",
            "let l = sh_irradiance(vec3<f32>(0.0, 0.0, 1.0)) / PI;",
        )
    } else {
        src
    };
    // (without storage buffers the precipitation has no lamps to be lit by)
    if array_path().no_storage() {
        let src = src
            .replace("@group(0) @binding(3) var<storage, read> lights: array<PointLight>;", "fn lights_at(i: u32) -> PointLight { return PointLight(vec4<f32>(0.0), vec4<f32>(0.0), vec4<f32>(0.0), vec4<f32>(0.0)); }")
            .replace("@group(0) @binding(4) var<storage, read> grid: array<u32>;", "fn grid_at(i: u32) -> u32 { return 0xffffffffu; }");
        return indexing_as_calls(
            &indexing_as_calls(&src, "lights", "lights_at"),
            "grid",
            "grid_at",
        );
    }
    src
}

#[cfg(test)]
mod tree_detail_tests {
    #[test]
    fn classic_unpacked_interface_validates_without_changing_enhanced() {
        let source = super::scene_shader_for(false, crate::ArrayPath::Storage);
        let alternate = super::classic_unpacked_varyings(source.clone());
        assert_ne!(source, alternate);
        let marker = "struct EnhancedVertexOut {";
        let original_tail = source.split_once(marker).unwrap().1;
        let alternate_tail = alternate.split_once(marker).unwrap().1;
        assert_eq!(original_tail, alternate_tail);
        let module = naga::front::wgsl::parse_str(&alternate).expect("classic interface");
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .expect("unpacked classic shader must validate");
    }

    #[test]
    fn opengl_leaves_the_tree_detail_out_with_either_line_end() {
        for src in [
            super::shaders::SCENE.to_string(),
            super::shaders::SCENE.replace('\n', "\r\n"),
        ] {
            let out = super::without_tree_fade(&src);
            assert!(
                !out.contains("cross(dpdx(world), dpdy(world))") && !out.contains("0.65 * crown")
            );
            assert!(out.contains(
                "fn tree_card_fade(world: vec3<f32>, uv: vec2<f32>) -> f32 {\n    return 1.0;\n}"
            ));
            assert!(out.contains("-> vec3<f32> {\n    return up;\n}"));
            assert_eq!(out.matches("fn ").count(), src.matches("fn ").count());
        }
    }
}
