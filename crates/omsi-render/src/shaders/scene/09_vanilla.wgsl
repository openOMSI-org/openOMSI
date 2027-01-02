// Fixed Vanilla sessions specialize this constant before creating the shader module.
// Keep the default for shared renderers and Vanilla+.
const CLASSIC_PBR_ENABLED: bool = true;

@fragment
fn fs_main(packed: SceneInput) -> @location(0) vec4<f32> {
    let in = unpack_scene_varyings(packed);
    var unused = 0.0;
    return shade_vanilla(in, &unused, camera.cam_pos.xyz);
}

// Light mode: roads' and surfaces' blends with one texture read and the sun alone; glass, rain,
// decals, terrain and night-mapped materials keep `shade_vanilla`.
@fragment
fn fs_cheap_blend(packed: SceneInput) -> @location(0) vec4<f32> {
    let in = unpack_scene_varyings(packed);
    if (!(in.params2.w > 0.5 && in.params2.w < 1.5) || material.extra.x > 0.5 || material.extra.w > 0.5) {
        // (not the line dx12_classic_fragments rewrites: light mode is phones only, never DX12)
        var unused = 0.0;
        let shaded = shade_vanilla(in, &unused, camera.cam_pos.xyz);
        return shaded;
    }
    let duv = tex_address(in.uv);
    let tex = diffuse_border(textureSampleBias(t_diffuse, s_diffuse, duv, camera.lod.x + road_mip_bias(in.params2.w, material.extra.x > 0.5)), duv);
    let n = safe_normal(in.normal);
    let light = camera.sun_color.rgb * camera.sun_dir.w * max(dot(n, camera.sun_dir.xyz), 0.0)
        + camera.sky_color.rgb * (0.5 + 0.5 * n.z) + camera.ambient.xyz;
    let lit = tex.rgb * material.color.rgb * clamp(light, vec3<f32>(0.0), vec3<f32>(1.0));
    let f = clamp(1.0 - exp(-fog_distance(in.world) * camera.fog.w), 0.0, 1.0);
    var a = tex.a;
    if (material.params.z > 0.5) {
        a = select(1.0, sample_transmap(tex_address(in.uv - in.params.zw)).a, material.params.w > 0.5);
    }
    a = select(a, 0.0, material.params.x > 2.5 && a < ALPHA_REF) * material.color.a;
    if (material.params.x < 0.5) {
        a = 1.0;
    }
    return vec4<f32>(mix(lit, camera.fog.xyz, f), a);
}

// (the pools' broad noise at the last point asked: Enhanced lays a wet road's film by it)
var<private> puddle_broad: f32;

// Shared with Enhanced and the wheel splash mask: pools spread as the road soaks.
fn road_puddle_coverage(world: vec3<f32>, normal: vec3<f32>, wet: f32) -> f32 {
    puddle_broad = 0.3;
    let level = smoothstep(0.75, 0.95, normal.z);
    // The pools spread from the lowest spots as the road soaks, but they stay pools: a road
    // wet through has standing water on about a fifth of it (PUDDLE_SPREAD in enhanced.wgsl,
    // the same in `omsi-app/src/puddles.rs`) and wet asphalt between.
    let threshold = 1.0 - wet * PUDDLE_SPREAD;
    let dry = threshold - 0.02;
    if (level <= 0.0) {
        return 0.0;
    }
    // (most of a road is left after the first noise: the finer ones cannot lift it to a pool)
    let xy = world_pattern_xy(world);
    let broad = vnoise_f(xy, 0.35, vec2<f32>(17.3, -9.1)) * 0.6;
    puddle_broad = broad;
    if (broad + 0.4 <= dry) {
        return 0.0;
    }
    let pn = broad
        + vnoise_f(xy, 1.6, vec2<f32>(-4.0, 8.0)) * 0.3
        + vnoise_f(xy, 5.0, vec2<f32>(2.7, 11.3)) * 0.1;
    return smoothstep(dry, threshold + 0.02, pn) * level;
}

fn classic_picture() -> bool {
    return CLASSIC || (!DRY && SNOW && camera.sky_color.w > 0.5);
}

@fragment
fn fs_vanilla_reflections(packed: SceneInput) -> EnhancedOut {
    let in = unpack_scene_varyings(packed);
    var weight = 0.0;
    let c = shade_vanilla(in, &weight, camera.cam_pos.xyz);
    let coverage = select(c.a, 0.0, in.params2.w > 1.5);
    var out: EnhancedOut;
    out.color = c;
    out.mask = vec4<f32>(0.0, weight * 0.49, weight, coverage);
    return out;
}

// A vehicle's light from the tile light map at its place (`VehicleLight::code`).
fn vehicle_map_light(code: f32) -> vec3<f32> {
    let c = u32(code) - 2u;
    return vec3<f32>(f32(c & 255u), f32((c >> 8u) & 255u), f32(c >> 16u)) / 255.0 * camera.sun_color.w;
}

fn shade_vanilla(in: FsIn, puddle_weight: ptr<function, f32>, eye: vec3<f32>) -> vec4<f32> {
    // (the pane's water, read once for the uses below)
    var film_water = 1.0;
    if (PANE) {
        film_water = in.params.x;
    } else if (!OPAQUE_SCENE) {
        film_water = window_wetness(in);
    }
    if (!PANE && (FILM || (RICH && GLASS && FILMS && material.emissive.w > 1.5))) {
        // a pane's film of water: drops, not the sliding texture (`glass_film_classic`)
        return glass_film_classic(in, film_water);
    }
    var duv = tex_address(in.uv);
    if (!PANE && material.extra.x > 0.5) {
        // terrain: uv is tile space; the ground texture repeats extra.z times per tile
        duv = in.uv * material.extra.z;
    }
    // buv: uv without [texcoordtransX/Y]; moved up so an empty paint mask discards
    // before the diffuse/detail reads (as Enhanced does).
    let buv = tex_address(in.uv - in.params.zw);
    if (TERRAIN_PAINT && material.params.x > 1.5 && material.params.z > 0.5
        && material.params.w > 0.5 && material.ambient.w <= 1.5) {
        let coverage = smoothstep(0.32, 0.68, sample_transmap(buv).a);
        if (coverage * material.color.a == 0.0) {
            discard;
        }
    }
    // a PBR set's height map (in its ORM map's alpha, `foo_height`): parallax occlusion
    // mapping, as Enhanced has it (`parallax_uv`)
    if (RICH && !PANE && material.pbr.x > 3.5 && material.extra.x < 0.5) {
        duv = parallax_uv(duv, in.world, safe_normal(in.normal), normalize(eye - in.world));
    }
    var tex = diffuse_border(textureSampleBias(t_diffuse, s_diffuse, duv, camera.lod.x + road_mip_bias(in.params2.w, material.extra.x > 0.5)), duv);
    if (!PANE && is_snow_pane()) {
        // (as the enhanced picture lays it, `glass_snow_with`, whose defroster ends at 0.85;
        // the height on the glass by the bus's level frame)
        let fz = clamp((in.world.z - camera.inside_a.z - camera.inside_c.z) / max(camera.inside_b.w, 0.1), -1.0, 1.0);
        tex = glass_snow_with(in, film_water, camera.glass.y * 0.85, fz);
    }
    // (buv above: only the diffuse stage takes the texture transform.)
    if (!PANE && material.extra.x > 0.5 && material.extra.y > 0.0) {
        // the ground texture's detail texture, repeated finer than the texture itself and
        // modulated over it as the original's terrain pass does. The stock detail maps are
        // bright (noise_low averages 242, gras_det 179), so they are meant to be multiplied
        // in plainly: doubling like a grey-centred D3D detail map blows the ground out.
        let det = textureSampleBias(t_light, s_diffuse, in.uv * material.extra.y, camera.lod.x);
        tex = vec4<f32>(clamp(tex.rgb * det.rgb, vec3<f32>(0.0), vec3<f32>(1.0)), tex.a);
    }
    if (material.params.z > 0.5) {
        // [matl_transmap]: alpha comes from a separate map, its alpha channel (a map without one
        // is opaque, as D3D samples it: the WH UK AI cars' paint layer has a black 24-bit
        // `transmap_null.tga`, read as luminance the paint was invisible);
        // for terrain the map is the per-tile surface mask in tile space
        let tm = sample_transmap(buv);
        tex.a = select(1.0, tm.a, material.params.w > 0.5);
        if (!PANE && material.extra.x > 0.5 && material.params.x > 1.5) {
            // A painted ground layer. The brush mask is coarse (0.6-3 m per texel) and
            // binary; the loader smooths it into a soft ramp around a smooth curve
            // (`smooth_paint_mask` in scene.rs). Sharpen only that coverage ramp:
            // diffuse/detail mip colours change with viewing angle, and including
            // their luminance made covered ground fade into lower layers at a slant.
            tex.a = smoothstep(0.32, 0.68, tex.a);
        }
    }
    // One night-map read supplies both coverage and lighting. Keep the tile map
    // in its north-up UVs; vehicle maps use the unscrolled material UVs.
    var night_sample = vec4<f32>(0.0);
    if (!PANE && !SIMPLE && material.extra.w > 0.5) {
        let nuv = select(buv, vec2<f32>(in.uv.x, 1.0 - in.uv.y), material.extra.x > 0.5);
        night_sample = sample_nightmap(nuv);
    }
    if (!PANE) {
        tex.a = night_coverage(tex.a, night_sample.a) * tree_card_fade(in.world, in.uv, in.wipe_uv.x);
        if (detailed_trees() && is_tree_card()) {
            crown_lift = in.wipe_uv.y;
            tex = vec4<f32>(tex.rgb * in.wipe_uv.z, tex.a);
        }
    }
    let mode = select(material.params.x, 0.0, OPAQUE_SCENE);
    // Zero final alpha contributes nothing: skip lighting (as Enhanced). Water
    // (ambient.w > 1.5) and pane films (emissive.w > 0.5) can raise alpha later.
    if (TERRAIN_PAINT && material.ambient.w <= 1.5 && material.emissive.w <= 0.5) {
        var paint_alpha = tex.a * material.color.a;
        if (mode < 0.5) {
            paint_alpha = 1.0;
        }
        if (paint_alpha == 0.0) {
            discard;
        }
    }
    // Mip-filtered alpha is the fraction of the pixel covered by leaves or fence wires.
    // Tighten the transition around the cutout edge before MSAA turns it into sample
    // coverage. The depth prepass leaves these draws out so its binary cutoff cannot hide
    // the scene behind samples that the colour pass leaves open.
    if (ALPHA_TEST && mode > 0.5 && mode < 1.5) {
        if (ALPHA_TO_COVERAGE) {
            let aa = max(fwidth(tex.a) * 0.5, 1.0 / 255.0);
            // (not `ALPHA_REF - aa`: a layer whose clear glass is alpha 128 kept a third of
            // its samples there, a moire of the layer's paint over every window)
            if (tex.a < ALPHA_REF) {
                discard;
            }
            tex.a = smoothstep(ALPHA_REF - aa, ALPHA_REF + aa, tex.a);
        } else if (tex.a < ALPHA_REF) {
            discard;
        }
    }
    // (a blended slot that keeps Omsi.exe's alpha test, `MaterialExtra::alpha_cut`: a
    // livery's clear glass is cut away, its tinted glass blended)
    tex.a = select(tex.a, 0.0, mode > 2.5 && tex.a < ALPHA_REF);
    let geo_n = safe_normal(in.normal);
    // a PBR set beside the diffuse texture and the material's PBR factors (docs/PBR.md): the
    // normal map bends the normal every light below sees, the rest says how it reflects
    let pbr = plain_pbr(in, duv, geo_n);
    let n = pbr.n;
    let ndl = max(dot(n, camera.sun_dir.xyz), 0.0);
    // three lights like the original: direct sun (A), light from above (B), ambient (C)
    let from_above = 0.5 + 0.5 * n.z;
    // (the shadow map's offset by the mesh's own normal: bent by a normal map, the bumps
    // shadowed themselves in a speckle)
    let shadow = sun_shadow(in.world, geo_n, mode > 0.5 && mode < 1.5);
    // screen-space ambient occlusion darkens the indirect light (sky and ambient) in
    // corners, under the bus, between the seats - not the sun, which the shadow map handles
    var ao = 1.0;
    // (not on a blended surface: the AO is the opaque depth's, and a translucent door
    // showed the shade of what stood behind it)
    if (AO && !PANE && camera.clouds.w > 0.5 && mode < 1.5) {
        ao = ao_at(in.clip.xy, in.world);
    }
    // (and the PBR set's own occlusion map, on the same indirect light)
    ao = ao * pbr.ao;
    var diffuse = camera.sun_color.rgb * camera.sun_dir.w * ndl * shadow + (camera.sky_color.rgb * from_above * (0.6 + 0.4 * shadow) + camera.ambient.xyz) * ao;
    var albedo = tex.rgb;
    if (!PANE && pbr_set(1u)) {
        // [matl_basecolor] or a glTF material's base colour factor: the colour the texture
        // is multiplied with (the colour itself where there is none), as Enhanced has it -
        // without it a model whose colour is the factor alone stood white in these pictures
        albedo = albedo * material.base_color.rgb;
    }
    if (!PANE && !SIMPLE && camera.flags.x > 0.5 && (material.extra.x > 0.5 || in.params2.w > 0.5)) {
        // detail texturing (setting): procedural grain on the ground and the roads, fading out with distance
        let dist0 = distance(in.world, camera.cam_pos.xyz);
        let k = clamp(1.0 - (dist0 - 25.0) / 120.0, 0.0, 1.0);
        let nz = detail_noise(world_pattern_xy(in.world), k);
        albedo = albedo * (1.0 + (nz - 0.5) * DETAIL_CONTRAST * k);
    }
    // the road dirt on a vehicle's outside (#1386, the `procedural_dirt` setting,
    // enhanced/03_surface.wgsl `road_dirt_of`, the nearest `DIRT_CLASSIC` bodies): laid over
    // the texture before the light, as in the enhanced picture; it takes the shine off what
    // it covers unless it is wet, and a pane dirtied loses its view through it (not on a
    // `[matl_nodirt]` slot or a road wheel: bits 32 and 128)
    var dirt = vec4<f32>(0.0);
    let dirt_pane = mode > 1.5 && material.emissive.w > 0.5 && material.flags.x < 0.5;
    dirt_wet = 0.0;
    if (DIRT && enh.dirt_n.x > 0.5 && in.params2.w < -500.0 && material.extra.x < 0.5 && (u32(material.params2.w + 0.5) & 160u) == 0u && (PANE || !is_snow_pane())) {
        dirt = road_dirt_of(in.world, n, dirt_pane, DIRT_CLASSIC);
        albedo = mix(albedo, dirt.rgb, dirt.a);
    }
    // (how much of the surface's own highlight and reflection is left)
    let dirt_shine = 1.0 - dirt.a * (1.0 - 0.6 * dirt_wet);
    // The PBR surface (a roughness or metalness map or factor): metal has no diffuse colour,
    // its reflection takes the texture's; what the specular lobe reflects is not left for the
    // diffuse part (`spec_ms`), so nothing sends out more light than falls on it.
    let pbr_lit = RICH && !PANE && pbr.lit > 0.5;
    let f0 = mix(vec3<f32>(0.04), albedo * material.color.rgb, pbr.metal);
    let v_eye = safe_normal(eye - in.world);
    let pbr_nv = clamp(dot(n, v_eye), 1e-4, 1.0);
    // (the derivatives taken here, in the material's uniform branch: `rough_aa`)
    var pbr_rough = pbr.rough;
    if (pbr_lit) {
        pbr_rough = rough_aa(pbr.rough, n);
        albedo = albedo * (1.0 - pbr.metal) * (vec3<f32>(1.0) - spec_ms(f0, pbr_rough, pbr_nv).rgb);
    }
    // ([nomaplighting]: params.y 0.25 - not lit by the map's lamps)
    // (a light-mapped road or plate takes the map's lamps only in Vanilla+: as OMSI 2 shows
    // it, the vanilla picture lights it from the tile light map alone)
    let lm_only = !SIMPLE && light_map_mapped(material.params) && classic_picture();
    // (and a [tree]'s leaf cards, params.y 0.15: OMSI 2 leaves a tree dark even right under
    // a street lamp, where the lamp's 40 m core lit the crown up yellow-green)
    let tree_unlamped = classic_picture() && material.params.y > 0.1 && material.params.y < 0.2;
    // (Omsi.exe lights a vehicle with the light map at its place, as its ambient light: 0x7e628d)
    let map_lit = !SIMPLE && in.params.y > 1.5 && camera.sun_color.w > 0.0 && classic_picture();
    let map_lamps = select(1.0, 0.0, (material.params.y > 0.2 && material.params.y < 0.3) || lm_only || tree_unlamped || map_lit);
    let lamp_light = point_lights(in.world, n, map_lamps);
    // (never on our own body or cabin)
    var spot = array<vec3<f32>, 2>(vec3<f32>(0.0), vec3<f32>(0.0));
    if (!SIMPLE && camera.spot[0].w > 0.0 && !(in.params2.w < -500.0 && near_player_vehicle(in.world) > 0.5)) {
        spot = classic_spot(in.world, n);
    }
    if (map_lit) {
        spot[1] += vehicle_map_light(in.params.y);
    }
    var light = diffuse + lamp_light + spot[0] + spot[1];
    // D3D lights the material's diffuse colour with the sun, the light from above and the
    // lamps, and its ambient colour with the ambient light (C) and the headlight's ambient
    // light. Omsi.exe makes every o3d slot's ambient white (0x7c62f8), so a white sign
    // texture on a green material shows white in the shade, not green.
    let ambient_light = camera.ambient.xyz * ao + spot[1];
    let mat_light = material.color.rgb * (light - ambient_light) + material.ambient.rgb * ambient_light;
    let light_mapped = !PANE && !SIMPLE && material.params2.x > 0.5 && material.extra.x < 0.5;
    // The low-range Vanilla+ target has no exposure/tonemapping. Saturate the
    // diffuse light before modulating the texture, as the classic path does:
    // overlapping lamps must not clip a coloured texture into a white patch.
    // The light is OMSI's - the envir.cfg's sun, sky and ambient and its lamps - and those
    // numbers are what Direct3D multiplies into the gamma-encoded texture: it is laid on the
    // encoded texture here too, as in the classic picture below. Multiplied in linear light,
    // a light L showed as L^(1/2.2): the night's 0.06 as 0.28, every night, dusk and shade
    // in Vanilla+ several times as bright as in OMSI 2 (#300, #1612).
    var lit = vec3<f32>(0.0);
    // (the classic picture's colour stays encoded from the texture to the fog wherever no
    // stage between them works in linear light)
    var encoded = vec3<f32>(0.0);
    var is_encoded = false;
    // The vanilla picture: Omsi.exe's texture stages multiply the gamma-encoded texture by
    // the vertex light (clamped at 1); here the texture is sampled linear and the target
    // encodes again, so multiplied here a light L showed as L^(1/2.2) - a night at 0.06
    // looked like 0.28, a late dusk (#300). So the product is made on the encoded texture
    // and decoded again, with the light map laid on encoded as well. (Through the sRGB curve
    // itself: taken as a power of 2.2, t v^2.2, the curve's linear foot below 0.0031 put a
    // night wall at a quarter of OMSI 2's - a texture of 0.66 under a light of 0.05 came out
    // at 2 of 255 instead of 8.)
    let classic = classic_picture();
    // (the snow on a pane lies outside: lit as a wall of the cabin it hid the road, #4965)
    let lamp_code = select(in.params2.z, 0.0, !PANE && is_snow_pane());
    // (the terrain's night map is its tile light map: light, not a glow - see below)
    let terrain_map = !PANE && !SIMPLE && material.params.y < 0.5
        && material.extra.x > 0.5
        && material.extra.w > 0.5
        && material.extra.w < 1.5;
    let terrain_night = classic && terrain_map;
    if (classic && material.params.y < 0.5) {
        var v = clamp(material.emissive.rgb + mat_light + material.color.rgb * interior_lamps(in.world, n, lamp_code), vec3<f32>(0.0), vec3<f32>(1.0));
        if (light_mapped) {
            let lm = srgb_encode(textureSampleBias(t_light, s_diffuse, buv, camera.lod.x).rgb) * clamp(in.params2.x, 0.0, 1.0);
            v = v + lm * (vec3<f32>(1.0) - v);
        }
        if (terrain_night) {
            // the terrain's tile light map lights the ground as the lamps' own light: added
            // to the vertex light before the texture is multiplied in. Laid over the lit
            // ground instead, as a night map glows, its faint fringe (0.01, linear) put
            // one beige veil over cobbles and grass alike, a whole car park the colour of
            // sand where OMSI 2 shows it dark grey.
            let nm = srgb_encode(night_sample.rgb);
            v = min(v + nm * camera.sun_color.w * clamp(in.params2.y, 0.0, 1.0), vec3<f32>(1.0));
        }
        if (lm_only) {
            // a road, a plate or a [LightMapMapping] object: the same tile light map, the
            // same way as the ground beside it (Omsi.exe lights both from it alone - its
            // `[maplight]`s only bake the map, 0x7903e0). Added after the texture in linear
            // light instead, the pools that lay bright on the verges hardly showed on the
            // asphalt between them: the street lamps lit everything but the road (#847).
            let lm = srgb_encode(light_map_at(in.world));
            v = min(v + lm * camera.sun_color.w, vec3<f32>(1.0));
        }
        encoded = srgb_encode(albedo) * v;
        is_encoded = true;
    } else if (light_mapped) {
        // [matl_lightmap], as Omsi.exe's texture stages have it (0x7fe4d3..0x7fe604): the
        // light map is laid onto the vertex light with D3DTOP_ADDSMOOTH (light + map x (1 -
        // light)) before the texture is multiplied in - a lit saloon glows at night and
        // hardly shows in daylight. The vertex light is D3D's: the material's emissive and
        // its colour times every light - the saloon lamps (`[interiorlight]`, D3D lights
        // too, 0x5fa8f0) among them - clamped at 1. (Added once more after the map, the
        // saloon lamps lit a cabin twice over, flat white where the map was full; and the
        // material's colour took the map down with it.)
        let lm = srgb_encode(textureSampleBias(t_light, s_diffuse, buv, camera.lod.x).rgb) * clamp(in.params2.x, 0.0, 1.0);
        let v = clamp(material.emissive.rgb + mat_light + material.color.rgb * interior_lamps(in.world, n, lamp_code), vec3<f32>(0.0), vec3<f32>(1.0));
        lit = srgb_decode(srgb_encode(albedo) * (v + lm * (vec3<f32>(1.0) - v)));
    } else {
        lit = srgb_decode(srgb_encode(albedo) * clamp(mat_light, vec3<f32>(0.0), vec3<f32>(1.0)));
    }
    // the D3D material's own highlight (specular colour and power of the o3d file or a
    // [matl_allcolor]), lit at the vertices (see `vertex_specular`) and added after the
    // texture as D3D's specular is; the sun's not in its shadow
    // (a PBR surface has its own highlights, below, in place of the vertex specular)
    let specular = select(in.spec_sun * shadow + in.spec_sky, vec3<f32>(0.0), pbr_lit) * dirt_shine;
    if (classic) {
        // D3D adds its vertex specular after the encoded texture stages. Adding
        // it in linear light encoded it again at the target and washed out dusk.
        if (!is_encoded) {
            encoded = srgb_encode(lit);
            is_encoded = true;
        }
        encoded = min(encoded + specular, vec3<f32>(1.0));
        let linear_stage = (!SIMPLE && ((material.extra.w > 0.5 && !terrain_map) || material.glow.x > 0.0 || material.emission.w > 0.5))
            || pbr_lit || (RICH && material.params2.y > 0.0) || dirt.a > 0.0 || camera.shadow.w * material.params2.z > 0.0;
        if (linear_stage || material.params.y > 0.5) {
            lit = srgb_decode(encoded);
            is_encoded = false;
        }
    } else {
        lit = lit + specular;
    }
    if (material.params.y > 0.5) {
        lit = tex.rgb * material.color.rgb;
    }
    if ((!light_mapped && !classic) || material.params.y > 0.5) {
        lit = lit + tex.rgb * material.emissive.rgb;
    }
    // [interiorlight]: the saloon lamps on the meshes and passengers they illuminate (in
    // a light-mapped material's vertex light already, above)
    if (!light_mapped && !classic) {
        // (the material's colour in it, as the classic picture has it: an
        // untextured tinted mesh - a passenger's prop - took the lamps'
        // white whole and washed to white inside the bus)
        lit = lit + tex.rgb * material.color.rgb * interior_lamps(in.world, n, lamp_code);
    }
    // (Vanilla+: the map's lamps light the ground, as they light the roads)
    if (!PANE && !SIMPLE && material.extra.w > 0.5 && !terrain_map) {
        // [matl_nightmap]: self-illumination that fades in with the night
        // terrain: the tile light map in tile space (north at the top row)
        // a [matl_item] night map is switched by its variable (warning lamps, displays):
        // it glows whenever that is on, by day as well; the others fade in with the night
        let night = select(rain_lit_windows(in.local), 1.0, material.extra.w > 1.5);
        lit = lit + night_sample.rgb * night * select(clamp(in.params2.y, 0.0, 1.0), 1.0, material.extra.w > 1.5);
    }
    // [matl_glow] and [matl_emissive] (openOMSI keywords OMSI 2 skips, so the stock look is
    // untouched): the material's own light, laid on as a light map is - added smoothly to
    // the encoded colour, so it shows by day and lights up a dark surface fully by night.
    // Enhanced draws them in HDR, where they bloom; this low-range picture holds them at
    // white. Without them, a mod's lamp or display that has only these stayed dark here.
    var own = vec3<f32>(0.0);
    if (!PANE && !SIMPLE) {
        own = own_light(buv, tex.rgb, in.params2.x);
    }
    if (!is_encoded && any(own > vec3<f32>(0.0))) {
        let le = srgb_encode(lit);
        lit = srgb_decode(le + srgb_encode(min(own, vec3<f32>(1.0))) * (vec3<f32>(1.0) - le));
    }
    if (pbr_lit) {
        // The PBR surface's reflection of the sun, the map's lamps and the sky (or its
        // [matl_envmap] sphere map), added in linear light: GGX, as Enhanced reflects them
        // (`plain_pbr_specular`). It takes the place of the D3D highlight and the environment
        // stage below.
        // (the road dirt takes the shine off it as off the D3D highlight: `dirt_shine`)
        lit = lit + plain_pbr_specular(in, n, geo_n, v_eye, f0, pbr_rough, pbr_nv, shadow, ao, map_lamps) * dirt_shine;
    }
    if (RICH && material.params2.y > 0.0 && !pbr_lit) {
        // [matl_envmap]: sphere map reflection, masked by the diffuse alpha like the original
        let vdir = normalize(in.world - eye);
        var env_uv = in.env_uv;
        if (!PANE && material.bump.y > 0.5) {
            env_uv = env_uv + bump_offset(duv);
        }
        // (through `s_ao`, as `glass_blur` reads this texture: OpenGL takes one sampler
        // for a texture in a shader)
        let env = textureSample(t_env, s_ao, env_uv);
        let diffuse_a = diffuse_border(textureSampleBias(t_diffuse, s_diffuse, duv, camera.lod.x), duv).a;
        if (!PANE && mode < 1.5) {
            // rain: a painted body goes darker and glossier when it is wet, so the bus
            // stands out against a grey street instead of fading into it
            let env_night = select(1.0 - 0.85 * clamp(camera.sun_color.w, 0.0, 1.0), 1.0, classic_picture());
            let env_light = clamp(camera.sun_color.r * camera.sun_dir.w + camera.sky_color.r + camera.ambient.r, 0.05, 1.0) * env_night;
            var wet = 0.0;
            if (!DRY) {
                wet = camera.shadow.w * weather_outside_n(in.world, n, false, in.params2.w);
                if (wet > 0.0 && in.params2.w < -500.0) {
                    wet *= saloon_open(in.world, n, in.params2.w);
                }
            }
            lit = lit * (1.0 - 0.30 * wet);
            // the water film mirrors the (overcast) sky a little, mostly at grazing
            // angles; kept faint - a strong rim read as a white outline round the bus
            let facing = clamp(abs(dot(vdir, n)), 0.0, 1.0);
            let sheen = wet * min(material.params2.y, 1.0) * (0.05 + 0.22 * pow(1.0 - facing, 5.0));
            lit = mix(lit, camera.sky_color.rgb * env_light, sheen);
        }
        // Omsi.exe's environment stage (0x7fd6c4 at 0x7ff626, fixed function), for paint
        // and glass alike: the sphere map's colour as it is, over what the stages before
        // made of the lit texture - D3DTOP_LERP by the texture factor when the material has
        // neither a [matl_transmap] nor a [matl_envmap_mask], D3DTOP_BLENDCURRENTALPHA when
        // it has one - and the alpha left as the stages before made it (ALPHAARG1 CURRENT,
        // SELECTARG1, 0x7ff98a): a clear pane shows its reflection as faintly as it shows
        // itself. (A glass path of our own - a quarter reflection at least, a Fresnel rim
        // and the pane made opaque where it reflected - mirrored the street in every
        // window far more than the original does.) The factor is [matl_envmap]'s times
        // the ambient light plus `g` (the light the vehicle stands in: the lamps of the
        // tile's light map and the sky), each at most 1, packed into a D3DCOLOR without
        // saturation (0x7ff8ed: a factor over 1 spills its bits into the next channel, as
        // there). The alpha it blends by is the mask's, or the diffuse texture's times `g`
        // (0x7feacc, 0x7ff092) - never the diffuse alpha of a material without one of
        // them: taken as a reflection mask, a body whose texture carries an alpha channel
        // for other purposes was mirrored (dark) where that alpha was high.
        // `g` (0x861ca0, set per vehicle at 0x7d8735): the mean of the light the tile's
        // light map throws on it plus the day's light A (weather +0xac = the mean of
        // lightcolor A, 0x75333f - by it the stars fade), at most 1
        var thrown = lamp_light;
        if (map_lit) {
            thrown += vehicle_map_light(in.params.y);
        }
        let g = clamp(dot(thrown, vec3<f32>(1.0 / 3.0)) + dot(camera.sun_color.rgb, vec3<f32>(1.0 / 3.0)), 0.0, 1.0);
        var kk = vec3<f32>(0.0);
        if (has_transmap_declared() || has_env_mask()) {
            let a = select(diffuse_a, textureSampleBias(t_envmask, s_diffuse, duv, camera.lod.x).a, has_env_mask());
            kk = vec3<f32>(a * g);
        } else {
            kk = omsi_texture_factor(material.params2.y, camera.ambient.rgb + vec3<f32>(g));
        }
        // The lerp is made on the encoded values, as the stage makes it, like the texture x
        // light product above: made on linear ones it showed the reflection about twice as
        // bright over a dark surface - since the nights got dark (#300) the instrument glass
        // of the MAN NL/NG (Fenster.tga, factor 0.5, the sky at the sphere map's bottom) lay
        // milky white over the unlit gauges. (Vanilla+ as well: its linear lerp laid the
        // sphere map as a grey sheen over every dark window band and chassis, #780.)
        // The sphere map's colour as it is, as the stage takes it: the night already weakens
        // the reflection through the factor (`kk`, the ambient light and `g`). Darkened once
        // more by that light, as a photograph lit by the night, the reflection went twice
        // and the paint and the windows lost their shine at dusk and by night, which they
        // keep in OMSI (#2284).
        lit = srgb_decode(mix(srgb_encode(lit), srgb_encode(env.rgb), kk * camera.cam_pos.w * dirt_shine));
    }
    if (dirt.a > 0.0 && dirt_wet > 0.0 && !dirt_pane) {
        // wet dirt: a faint sheen of the sky at grazing angles, as on the wet paint
        let vdir = normalize(in.world - eye);
        let facing = clamp(abs(dot(vdir, n)), 0.0, 1.0);
        let env_night = select(1.0 - 0.85 * clamp(camera.sun_color.w, 0.0, 1.0), 1.0, classic);
        let env_light = clamp(camera.sun_color.r * camera.sun_dir.w + camera.sky_color.r + camera.ambient.r, 0.05, 1.0) * env_night;
        let sheen = dirt.a * dirt_wet * (0.03 + 0.25 * pow(1.0 - facing, 5.0)) * smoothstep(-0.35, 0.25, n.z);
        lit = mix(lit, camera.sky_color.rgb * env_light, sheen);
    }
    // wet road: a surface whose texture carries [moisture] darkens under rain and starts
    // to mirror the sky, strongest where you look along it (the Fresnel sheen that makes a
    // wet street read as wet)
    // (walls and the sides of the vehicles take no snow: see `cover` below)
    let takes_snow = n.z > 0.78 || material.extra.x > 0.5 || material.params2.z > 0.0;
    if (!DRY && (WET || takes_snow)) {
        let outside = weather_outside_n(in.world, n, material.extra.x > 0.5, in.params2.w);
        // A painted layer that opted in with `[wet]` (extra.x 1.5) wets only where its
        // brush mask laid down the road; `[moisture]` paint and roads keep the whole film.
        let paint_cover = select(1.0, tex.a, material.extra.x > 1.25 && mode > 1.5);
        let wet = camera.shadow.w * material.params2.z * outside * paint_cover * (1.0 - clamp(camera.ambient.w, 0.0, 1.0));
        if (WET && wet > 0.0) {
            let vdir = normalize(in.world - eye);
            let facing = clamp(-dot(vdir, n), 0.0, 1.0);
            let fresnel = pow(1.0 - facing, 4.0);
            let puddle = road_puddle_coverage(in.world, n, wet);
            let water = 0.02 + 0.98 * pow(1.0 - facing, 5.0);
            let weight = clamp(mix(fresnel * wet * 0.85, water * wet, puddle), 0.0, 0.9);
            let sheen = camera.sky_color.rgb * 0.5 + camera.sun_color.rgb * camera.sun_dir.w * 0.35;
            if (classic) {
                // Vanilla blends encoded weather colours, but asphalt darkening
                // must stay in linear light to avoid turning the road black.
                lit = srgb_decode(mix(srgb_encode(lit * mix(1.0, 0.75, wet)), sheen, weight));
            } else {
                lit = mix(lit * mix(1.0, 0.55, wet), sheen, weight);
            }
            *puddle_weight = weight * puddle;
        }
        if (SNOW) {
            // snow: the ground, the roads and every upward-facing surface whiten under it
            // (not on a shadow blob: whitened, it lit the snow under the bus instead of shading it)
            // (not in vanilla: OMSI 2 shows snow only through the season's WinterSnow textures)
            // (nor on a texture that is the season's snow picture: the map's own WinterSnow
            // textures show the snow as OMSI 2 does, and whitened over, the snowy grass and the
            // grey road went one flat white, the lane markings left standing in it, #879)
            let snow_ok = outside * select(1.0, 0.0, in.params2.w > 1.5 || classic_picture() || material.ambient.w > 0.5);
            // a carriageway (a [moisture] texture that is not the terrain) under snow that builds
            // up: its own cover, the ruts of the lanes and the tyres' tracks (road_snow.wgsl)
            let carriageway = material.extra.x < 0.5 && material.params2.z > 0.0 && road_snow_dynamic();
            var rs = vec3<f32>(0.0);
            if (carriageway && snow_ok > 0.0) {
                rs = road_snow(in.world);
            }
            // a vehicle's part: the snow its own roof has gathered, where that is kept (another
            // player's bus keeps the weather's)
            let vehicle = vehicle_snow_kept(in.params2.w);
            var on_vehicle = 0.0;
            if (vehicle && snow_ok > 0.0) {
                on_vehicle = vehicle_snow(in.params2.w, in.local);
            }
            let snow = select(select(camera.ambient.w, rs.x, carriageway), on_vehicle, vehicle) * snow_ok;
            let caught = snow_catch(mode > 0.5 && mode < 1.5);
            if (snow > 0.0 || rs.y > 0.0) {
                let up = clamp(n.z, 0.0, 1.0);
                let ground = select(0.0, 1.0, material.extra.x > 0.5 || material.params2.z > 0.0);
                // (a road kept clear - "snow on road" off - stays asphalt, #1362; built-up snow
                // brings its own cover)
                let cleared = select(1.0, 1.0 - camera.post.z, !carriageway && material.extra.x < 0.5 && material.params2.z > 0.0);
                // only surfaces that really face up get a cover; a soft threshold keeps the snow
                // off the sides and off the grazing rims that showed as a white outline
                let cover = cleared * snow * clamp(max(ground, smoothstep(0.78, 0.95, up) * 0.8 * caught), 0.0, 1.0);
                // (the lamps and the headlights light the snow; the square stands for the sRGB decode)
                let lamps_srgb = clamp(lamp_light + spot[0] + spot[1], vec3<f32>(0.0), vec3<f32>(1.0));
                let lamps = lamps_srgb * lamps_srgb;
                let light = camera.sun_color.rgb * camera.sun_dir.w * ndl * shadow * 0.6 + camera.sky_color.rgb * 0.7 + camera.ambient.xyz;
                let white = vec3<f32>(0.92, 0.94, 0.98) * (light * ao + lamps);
                // (a vehicle's gathered snow lies thick enough to hide the paint: the ground's
                // dusting lets the texture show through)
                lit = mix(lit, white, min(cover * select(0.55 + 0.35 * tex.a, 1.2, vehicle), 1.0));
                // the slush in the ruts and the tracks: wet, grey, darker than the snow beside it
                lit = mix(lit, lit * 0.6 + white * 0.12, rs.y * snow_ok);
            }
        }
    }
    let dist = distance(in.world, camera.cam_pos.xyz);
    let f = 1.0 - exp(-fog_distance(in.world) * camera.fog.w);
    *puddle_weight *= 1.0 - clamp(f, 0.0, 1.0);
    var rgb = mix(lit, camera.fog.xyz, clamp(f, 0.0, 1.0));
    if (classic) {
        // D3D's fixed-function fog blends the encoded vertex fog colour too.
        // Treating that colour as linear raised a mid-grey fog from 128 to 188.
        if (!is_encoded) {
            encoded = srgb_encode(lit);
        }
        rgb = srgb_decode(mix(encoded, camera.fog.xyz, clamp(f, 0.0, 1.0)));
    }
    if (!DRY && camera.flags.z > 0.0) {
        // Never taken: flags.z (the old enhanced look's aerial perspective) is always 0
        // now - the enhanced path has its own fragment shader (enhanced.wgsl). The branch
        // stays because Metal's fast-math contracts the fog mix above differently without
        // it, and the vanilla picture is to stay what it was to the last code value.
        let vdir = normalize(in.world - camera.cam_pos.xyz);
        let towards_sun = clamp(dot(vdir, camera.sun_dir.xyz), 0.0, 1.0);
        let k = (1.0 - exp(-dist * 0.00045)) * camera.flags.z * (0.55 + 0.45 * clamp(camera.sun_dir.w, 0.0, 1.0));
        let scatter = mix(camera.sky_color.rgb * 1.4 + camera.ambient.rgb * 0.5, camera.sun_color.rgb * camera.sun_dir.w + camera.sky_color.rgb, towards_sun * towards_sun);
        rgb = mix(rgb, scatter, clamp(k * 0.6, 0.0, 0.5));
    }
    // (a NaN anywhere above - a zero-length vector normalised, 0 x infinity - was a black
    // patch on Windows, e.g. an EN92's headlights while off, and invisible on the Mac)
    rgb = finite_or(rgb, finite_or(albedo * material.color.rgb * diffuse, albedo));
    var a = tex.a * material.color.a;
    if (mode < 0.5) {
        a = 1.0;
    }
    if (dirt_pane) {
        a = mix(a, 1.0, dirt.a * 0.85);
    }
    if (PANE || !is_snow_pane()) {
        a = a * clamp(film_water, 0.0, 1.0);
    }
    if (!PANE && mode > 1.5 && min(material.emissive.r, min(material.emissive.g, material.emissive.b)) > 0.99 && material.emissive.w < 1.5) {
        a = encoded_blend_alpha(rgb, a, light);
    }
    if (RICH && GLASS && !PANE && material.emissive.w > 0.5 && material.emissive.w < 1.5) {
        // a pane in the rain without a film of its own (`pane_rain`): the traffic's windows
        let g = pane_rain(in.world, in.local, in.normal);
        if (g.cover > 0.001 || g.veil > 0.001 || g.mist > 0.001) {
            let vn = normalize(camera.cam_pos.xyz - in.world);
            let o = pane_rain_compose(g, rgb, a, vn, rain_env_vanilla(reflect(-vn, g.n)), rain_env_vanilla(vec3<f32>(0.0, 0.0, 0.5)) * 0.9);
            rgb = o.rgb;
            a = o.a;
        }
    }
    return vec4<f32>(rgb, a);
}

// The material's own light in the plain pictures (`[matl_glow]`, `matl_glow_light`, and
// `[matl_emissive]`, `emission_light`), on the scale where 1 is the full colour: the two as
// Enhanced reads them, without its exposure (`slot`: the instance's slot value).
// `[matl_glow]`'s value 6 (x0.25: 1.5, the LED glow's default) and an emission of strength 1
// (a lit display) are full; a luminance in cd/m² is full from a bright screen's 200 cd/m²
// (1 = 10 000 cd/m², `EmissionLight::scale`).
fn own_light(buv: vec2<f32>, base: vec3<f32>, slot: f32) -> vec3<f32> {
    var c = vec3<f32>(0.0);
    if (material.glow.x > 0.0) {
        let gm = textureSampleBias(t_light, s_diffuse, buv, camera.lod.x);
        c = base * dot(gm.rgb, vec3<f32>(0.299, 0.587, 0.114)) * material.glow.x / 1.5;
    }
    if (material.emission.w > 0.5) {
        let bits = u32(material.emission.w + 0.5);
        var col = material.emission.rgb;
        var level = 1.0;
        if ((bits & 8u) != 0u) {
            if ((bits & 16u) != 0u && slot < 0.0) {
                col = blackbody(floor(-slot));
                level = min(fract(-slot) / 0.999, 1.0);
            } else {
                level = clamp(slot, 0.0, 1.0);
            }
        }
        var map = base;
        if ((bits & 2u) != 0u) {
            map = textureSampleBias(t_light, s_diffuse, buv, camera.lod.x).rgb;
        }
        let scale = material.glow.z * select(1.0, 50.0, (bits & 4u) != 0u);
        c = c + col * map * level * scale;
    }
    return c;
}

// What lies under a self-lit layer, for `encoded_blend_alpha`: a surface of this encoded
// brightness lit by the light at the layer (the road's asphalt under the KVB Citaro's
// light cone is 0.44 - 0.49 encoded).
const BLEND_GROUND_ENCODED: f32 = 0.45;

// A self-lit blended layer (emissive white: a light cone laid on the road, a glow) as
// Omsi.exe blends it: Direct3D 9 mixes the gamma-encoded colours, the sRGB target here mixes
// linear ones, and a faint layer came out far brighter - the KVB Citaro's `lichtkegel.o3d`
// (alpha 0.14 on average) a flat beige sheet over the road where OMSI 2 shows a soft pool,
// 120 of 255 against its 85. The target cannot be read, so what is under the layer is taken
// to be ground lit by the light here (`light`, the vertex light the layer would have):
// the alpha is the one that gives Omsi.exe's encoded mix over it, never more than the
// layer's own.
fn encoded_blend_alpha(rgb: vec3<f32>, a: f32, light: vec3<f32>) -> f32 {
    let w = vec3<f32>(0.2126, 0.7152, 0.0722);
    let s = max(rgb, vec3<f32>(0.0));
    if (a <= 0.0) {
        return a;
    }
    let d_enc = clamp(light, vec3<f32>(0.0), vec3<f32>(1.0)) * BLEND_GROUND_ENCODED;
    let d = dot(srgb_decode(d_enc), w);
    let over = dot(srgb_decode(srgb_encode(s) * a + d_enc * (1.0 - a)), w);
    let span = dot(s, w) - d;
    if (span < 1e-4) {
        return a;
    }
    return clamp((over - d) / span, 0.0, a);
}

// The daylight on a surface, as OMSI's numbers have it (encoded).
fn vanilla_daylight() -> vec3<f32> {
    return clamp(camera.sun_color.rgb * camera.sun_dir.w / PI + camera.sky_color.rgb * 0.75 + camera.ambient.rgb, vec3<f32>(0.0), vec3<f32>(1.0));
}

// The rain film on a pane in the classic pictures: the drops, the runners and the blur of the
// wet glass as the enhanced picture draws them (`glass_water`, enhanced/07_glass.wgsl
// `glass_film`), lit by the classic picture's own sky (`rain_env_vanilla`). Without the
// cabin's air there is no condensation behind them.
fn glass_film_classic(in: FsIn, water: f32) -> vec4<f32> {
    let v = camera.cam_pos.xyz - in.world;
    let dist = length(v);
    let vn = v / max(dist, 1e-4);
    let in_cab = inside_vehicle(camera.cam_pos.xyz) * near_player_vehicle(in.world) > 0.5;
    // (frozen, the water is no drops any more)
    let frost = glass_frost_at(in);
    let imp = glass_imperfections_at(in);
    let icy = smoothstep(0.03, 0.25, frost);
    let g = glass_water(in.world, in.local, in.normal, water * (1.0 - icy), camera.post.y, in_cab, roof_hatch());
    if (g.cover <= 0.001 && g.mist <= 0.001 && g.veil <= 0.001 && frost <= 0.001 && imp.x <= 0.001) {
        return vec4<f32>(0.0);
    }
    let has_picture = camera.flags.z < -0.5;
    let dims = vec2<f32>(textureDimensions(t_env));
    let uv0 = in.clip.xy / dims;
    let mist_col = rain_env_vanilla(vec3<f32>(0.0, 0.0, 0.5)) * 0.9;
    // (ice is white: it takes the whole daylight, not the horizon's colour, #4965)
    let day = vanilla_daylight();
    let frost_lit = select(day, srgb_decode(day), camera.sky_color.w > 0.5);
    // the view through the wet glass between the drops, softened by the film of water
    // (ice scatters it more than the water does)
    let veil_lod = log2(max(dims.y * (mix(0.002, 0.006, clamp(g.veil / 0.3, 0.0, 1.0)) + 0.012 * icy), 1.0));
    var behind = mist_col;
    if (has_picture) {
        behind = finite_or(glass_blur(uv0, veil_lod), mist_col);
    }
    // a drop: a small lens, the street small and upside down in it, darker at its rim
    var drop_col = behind;
    var a_drop = 0.0;
    if (g.cover > 0.001) {
        // (bent by the dome, the way out of the drop is looked up where it meets the street a
        // few metres on - not a fixed share of the screen aside, which from the driver's seat
        // landed on the dark dashboard and the pillars and drew every drop as a black speck:
        // the classic pictures keep no depth to tell those from the street)
        let tilt = g.n - g.out * dot(g.n, g.out);
        let thr = normalize(-vn - tilt * 0.9);
        var seen = behind;
        let cp = camera.view_proj * vec4<f32>(in.world + thr * 6.0, 1.0);
        if (has_picture && cp.w > 0.05) {
            let ndc = cp.xy / cp.w;
            var uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
            // (no further across the screen than a few of the drop's own widths: zoomed in,
            // the same six metres spread over many times the pixels and every drop low on
            // the windscreen looked onto the dashboard below it, a black blot, #4258)
            let shift = (uv - uv0) * dims;
            let most = drop_reach(g.size_px, dims.y);
            uv = uv0 + shift * min(1.0, most / max(length(shift), 1e-4)) / dims;
            // (only what lies beyond the glass, where the depth prepass tells it: on the cab's
            // own pillar or dashboard the drop shows what is straight behind it, as the
            // enhanced film does, enhanced/07_glass.wgsl)
            // (`<=`: `without_traced` must leave this test, Apple's compiler crashes on the cut-outs without it)
            if (camera.clouds.w > 0.5 && camera.clouds.w <= 1.5) {
                // (nor for a wiper lying against the glass: the sky beside it filled the drops
                // before the black blade with white specks)
                uv = mix(uv0, uv, min(beyond_glass(uv, in.world), beyond_glass(uv0, in.world)));
            }
            let inside = smoothstep(0.0, 0.06, min(min(uv.x, 1.0 - uv.x), min(uv.y, 1.0 - uv.y)));
            let far = finite_or(glass_blur(clamp(uv, vec2<f32>(0.001), vec2<f32>(0.999)), 0.8 + 1.5 * g.mist), behind);
            seen = mix(behind, far, inside);
        }
        let rim = smoothstep(0.55, 1.0, g.rim);
        let facing = dot(g.out, vn) > 0.0;
        let cosv = clamp(abs(dot(g.n, vn)), 0.0, 1.0);
        let f = select(0.02, 0.02 + 0.98 * pow(1.0 - cosv, 5.0), facing);
        var c = seen * (1.0 - 0.45 * rim) * (1.0 - f) + rain_env_vanilla(reflect(-vn, g.n)) * f;
        if (facing) {
            let r = reflect(-vn, g.n);
            c = c + camera.sun_color.rgb * camera.sun_dir.w * pow(max(dot(r, camera.sun_dir.xyz), 0.0), 900.0) * f * 60.0;
        }
        let detail = smoothstep(0.5, 1.6, g.size_px);
        drop_col = mix(behind * 0.93, c, detail);
        a_drop = g.cover * mix(select(0.15, 0.5, has_picture), 0.95, detail) * (1.0 - smoothstep(5.0, 15.0, dist));
    }
    let a_mist = g.mist * 0.5;
    var a_veil = 0.0;
    if (g.veil > 0.001 && has_picture) {
        a_veil = g.veil * (1.0 - smoothstep(25.0, 60.0, dist));
    }
    if (has_picture) {
        a_veil = max(a_veil, 0.9 * icy);
    }
    let a_under = a_veil + a_mist * (1.0 - a_veil);
    let under = (behind * a_veil + mix(mist_col, behind, 0.9) * a_mist * (1.0 - a_veil)) / max(a_under, 1e-4);
    let a = a_drop + a_under * (1.0 - a_drop);
    if (a <= 1e-4) {
        var out = vec4<f32>(0.0);
        if (frost > 0.001) {
            let f = clamp(frost, 0.0, 1.0);
            out = vec4<f32>(min(glass_frost_color(f, frost_lit), vec3<f32>(1.5)), f);
        }
        if (imp.x > 0.001) {
            out = min(frost_over(out.rgb, out.a, glass_imperfections_color(imp.y, frost_lit), imp.x), vec4<f32>(1.5));
        }
        return out;
    }
    let col = (drop_col * a_drop + under * a_under * (1.0 - a_drop)) / a;
    var out = vec4<f32>(min(col, vec3<f32>(1.5)), a);
    if (frost > 0.001) {
        // Ice lies over the drops: a pale sheet on top, opaque where it closes over the pane.
        let f = clamp(frost, 0.0, 1.0);
        out = min(frost_over(out.rgb, out.a, glass_frost_color(f, frost_lit), f), vec4<f32>(1.5));
    }
    if (imp.x > 0.001) {
        out = min(frost_over(out.rgb, out.a, glass_imperfections_color(imp.y, frost_lit), imp.x), vec4<f32>(1.5));
    }
    return out;
}

// --- PBR in Vanilla+ (Vanilla bypasses this lighting model): a PBR set beside the diffuse texture
// (`foo_nn.png`, `foo_orm.png` and the rest, see omsi_texture::pbr) and the material's PBR
// factors (`[matl_metallic]`, `[matl_roughness]`, ..., `PbrFactors`), read as Enhanced reads
// them (enhanced/04_shade.wgsl). A material with none of them is drawn exactly as before:
// every branch below is the material's own, uniform over the draw.

// The PBR surface at a pixel: `n` the normal bent by the normal map, `rough` the perceptual
// roughness, `metal` the metalness, `ao` the occlusion map's, and `lit` 1 where the material
// says how it reflects (a roughness or metalness map or factor, `pbr_reflective`): only then
// is it lit as a PBR surface; a normal map alone bends the D3D lighting.
struct PlainPbr {
    n: vec3<f32>,
    rough: f32,
    metal: f32,
    ao: f32,
    lit: f32,
};

fn plain_pbr(in: FsIn, duv: vec2<f32>, geo_n: vec3<f32>) -> PlainPbr {
    // (the o3d material's Blinn-Phong power as GGX roughness where the PBR data gives none,
    // as Enhanced guesses it)
    var rough = 0.8;
    if (material.specular.w > 0.0 && dot(material.specular.rgb, vec3<f32>(1.0)) > 0.05) {
        rough = clamp(sqrt(sqrt(2.0 / (material.specular.w + 2.0))), 0.4, 0.9);
    }
    var o = PlainPbr(geo_n, rough, 0.0, 1.0, 0.0);
    // (not the terrain, whose uv is tile space, nor a self-lit [matl_noz]-style surface that
    // takes no light at all)
    if (!RICH || PANE || material.extra.x > 0.5 || material.params.y > 0.5) {
        return o;
    }
    if (pbr_normal_flag() > 0.5) {
        var tn = textureSampleBias(t_pbr_normal, s_diffuse, duv, camera.lod.x).xyz * 2.0 - vec3<f32>(1.0);
        // (an OpenGL-style map, green up: `_gl` in its name)
        if (pbr_normal_flag() > 1.5) {
            tn.y = -tn.y;
        }
        // ([matl_normal_strength]: the map's slopes scaled, 0 flat)
        if (pbr_set(8u)) {
            tn = vec3<f32>(tn.xy * material.pbr_factor.z, tn.z);
        }
        o.n = perturb_normal(geo_n, in.world, duv, tn);
    }
    if (material.pbr.y + material.pbr.z + material.pbr.w > 0.5) {
        let orm = textureSampleBias(t_pbr_orm, s_diffuse, duv, camera.lod.x).rgb;
        if (material.pbr.y > 0.5) {
            o.ao = orm.r;
        }
        if (material.pbr.z > 0.5) {
            o.rough = orm.g;
        }
        if (material.pbr.w > 0.5) {
            o.metal = orm.b;
        }
    }
    // the factors as glTF takes them: with a map the map times the factor, without one the
    // factor itself
    if (material.base_color.w > 1.5) {
        if (pbr_set(16u)) {
            o.ao = mix(1.0, o.ao, material.pbr_factor.w);
        }
        if (pbr_set(4u)) {
            o.rough = select(material.pbr_factor.y, o.rough * material.pbr_factor.y, material.pbr.z > 0.5);
        }
        if (pbr_set(2u)) {
            o.metal = select(material.pbr_factor.x, o.metal * material.pbr_factor.x, material.pbr.w > 0.5);
        }
    }
    o.rough = clamp(o.rough, 0.03, 1.0);
    o.metal = clamp(o.metal, 0.0, 1.0);
    o.lit = select(0.0, 1.0, pbr_reflective());
    return o;
}

// The light the plain pictures' lights reflect specularly off a PBR surface, in linear light.
// Their colours are OMSI's numbers, which Direct3D multiplies into the gamma-encoded texture
// (see `shade_vanilla`): a white surface under a light L shows L encoded, so the light's
// radiance is L decoded. The specular lobe is scaled by pi against the diffuse part's
// `albedo x light` (no 1/pi in OMSI's), so a light reflects as much against the diffuse
// picture beside it as in Enhanced.
fn plain_pbr_specular(in: FsIn, n: vec3<f32>, geo_n: vec3<f32>, v: vec3<f32>, f0: vec3<f32>, rough: f32, nv: f32, shadow: f32, ao: f32, map_k: f32) -> vec3<f32> {
    let classic = camera.sky_color.w > 0.5;
    let a = max(rough * rough, 0.002);
    let ms = spec_ms(f0, rough, nv);
    var s = vec3<f32>(0.0);
    // the sky (or the sphere map) through the split sum, occluded by the AO and by the horizon
    // of a normal map; rougher, the lobe sees more of the sky round the normal
    let r = reflect(-v, n);
    let e_sky = mix(rain_env_vanilla(r), rain_env_vanilla(n), rough * rough);
    var env = select(srgb_decode(e_sky), e_sky, classic);
    if (material.params2.y > 0.0) {
        // The sphere map is a daylight photograph of the surroundings, lit here by the light
        // the surroundings stand in: OMSI's three lights as they fall on faces turned every
        // way (the sun by its strength times 1/pi, the light from above at three quarters,
        // the ambient light). (By OMSI's light A alone, as the environment stage's `g` has
        // it, a polished body mirrored the photograph by night as by day: light A stays well
        // up after dusk. With the light map's lamps as well, the body's own tail and saloon
        // lights lit it up, a glowing bus in the dark; and with the sun as an upward face
        // takes it, the low sun of a summer dusk turned the whole body orange.)
        // (Through `s_ao`, as the environment stage reads this texture: OpenGL takes one
        // sampler for a texture in a shader; and scaled by the [matl_envmap] strength, as
        // Enhanced scales a PBR set's reflection by it.)
        // (decoded, as every light here: OMSI's numbers multiply the encoded texture)
        let sphere = textureSampleBias(t_env, s_ao, in.env_uv, rough * 6.0).rgb * srgb_decode(vanilla_daylight());
        env = mix(env, sphere, clamp(camera.cam_pos.w, 0.0, 1.0)) * min(material.params2.y, 1.0);
    }
    s = s + env * ms.rgb * ao * horizon_occlusion(r, geo_n);
    // the sun, in its shadow
    let l = camera.sun_dir.xyz;
    let nl = dot(n, l);
    if (nl > 0.0 && camera.sun_dir.w > 0.0) {
        let h = safe_normal(l + v);
        let lobe = PI * d_ggx(max(dot(n, h), 0.0), a) * v_smith(nv, nl, a) * nl * ms.w;
        s = s + srgb_decode(camera.sun_color.rgb * camera.sun_dir.w) * shadow * f_schlick(f0, max(dot(l, h), 0.0)) * lobe;
    }
    // the map's lamps and the vehicles' lights
    s = s + plain_lamp_specular(in.world, n, v, f0, a, nv, map_k) * ms.w;
    return finite_or(s, vec3<f32>(0.0));
}

// The highlights of the lights `point_lights` sums at `p` on a PBR surface: the same lights,
// the same fall-off and cones, each reflected by its GGX lobe.
fn plain_lamp_specular(p: vec3<f32>, n: vec3<f32>, v: vec3<f32>, f0: vec3<f32>, a: f32, nv: f32, map_k: f32) -> vec3<f32> {
    var sum = vec3<f32>(0.0);
    let cell = camera.light_grid.z;
    let side = u32(camera.light_grid.w);
    if (cell <= 0.0 || side == 0u) {
        return sum;
    }
    let f = (p.xy - camera.light_grid.xy) / cell;
    let x = i32(floor(f.x));
    let y = i32(floor(f.y));
    if (x < 0 || y < 0 || x >= i32(side) || y >= i32(side)) {
        return sum;
    }
    let base = (u32(y) * side + u32(x)) * CELL_CAP;
    for (var j = 0u; j < CELL_CAP; j = j + 1u) {
        let li = grid[base + j];
        if (li == 0xffffffffu) {
            break;
        }
        let dir = lights[li].dir;
        if (map_k <= 0.0 && dir.w < -1.5 && dir.x <= 0.5) {
            break;
        }
        let at = lights[li].pos;
        let d = at.xyz - p;
        let dist = length(d);
        if (dist >= at.w) {
            continue;
        }
        let ld = d / max(dist, 0.01);
        let nl = dot(n, ld);
        if (nl <= 0.0) {
            continue;
        }
        if (!(dir.w < -1.5 && dir.z < -0.5) && own_vehicle_blocks(p, at.xyz)) {
            continue;
        }
        let l = lights[li];
        var c = vec3<f32>(0.0);
        if (l.dir.w >= -1.5 && l.extra.z != 0.0) {
            // a Direct3D spot of the classic picture (`d3d_spot`): the player's own
            // (`classic_spot`) has no highlight here
            if (l.extra.z < 0.0) {
                continue;
            }
            let range = l.extra.z;
            let att = 1.0 / (0.2 + dist / range + 40.0 * dist * dist / (range * range));
            let rho = dot(-ld, l.dir.xyz);
            let cone = pow(clamp((rho - l.dir.w) / (max(l.extra.x, l.dir.w + 1e-4) - l.dir.w), 0.0, 1.0), 2.0);
            c = l.color.rgb * l.color.w * att * cone * 0.3;
        } else {
            let r0 = l.pos.w * 0.125;
            let att = min(1.0, (r0 * r0) / max(dist * dist, 0.01)) * clamp(1.0 - dist / l.pos.w, 0.0, 1.0) * 3.75;
            var k = select(map_k, 1.0, l.dir.x > 0.5 && l.dir.w < -1.5);
            if (l.dir.w >= -1.5) {
                let cs = dot(-ld, l.dir.xyz);
                k = smoothstep(l.dir.w, max(l.extra.x, l.dir.w + 1e-3), cs);
            }
            c = l.color.rgb * l.color.w * att * k;
        }
        let h = safe_normal(ld + v);
        let lobe = PI * d_ggx(max(dot(n, h), 0.0), a) * v_smith(nv, nl, a) * nl;
        sum = sum + srgb_decode(c) * f_schlick(f0, max(dot(ld, h), 0.0)) * lobe;
    }
    return sum;
}
