// The shadows in a lamp's beam (the fog pass: its camera uniform has the lamp shadow tiles and
// the far shadow map's texture, see `fog_lamps.wgsl`). The other shaders that share
// `lamp_air.wgsl` take `beam_shadow_none.wgsl`'s: no map to look up, the beam goes on.

// Which of the lamp shadow tiles (under the far shadow map, see `lamp_shadow_at` in the
// scene's lamps) belongs to lamp `li`: its record names it in `pos.w` (a multiple of 32 of the
// marks below zero, `light_marks`), or 0xffffffff for a lamp with none.
fn beam_tile(li: u32, l: PointLight) -> u32 {
    let tile = floor(max(-l.pos.w, 0.0) / 32.0);
    return select(0xffffffffu, u32(tile - 0.5), tile > 0.5);
}

// How much of a beam reaches a point of the air, in tile `k` of its lamp's map: 0 where a
// pole, a car or a wall stands between the lamp and the point, so that the fog shows the
// shadow in its beam as it shows the sun's in a shaft. A tap of the hardware's filtered
// compare; off the tile, or without a map, the beam goes on.
fn beam_proj(k: u32, x: vec4<f32>) -> vec4<f32> {
    return camera.lamp_view_proj[k] * x;
}

fn beam_reaches_clip(k: u32, q: vec4<f32>) -> f32 {
    if (k >= 44u || q.w <= 0.0) {
        return 1.0;
    }
    let ndc = q.xyz / q.w;
    if (abs(ndc.x) >= 1.0 || abs(ndc.y) >= 1.0 || ndc.z >= 1.0 || ndc.z <= 0.0) {
        return 1.0;
    }
    let shadow_w = 1.0 / camera.shadow.y;
    let inv_dims = vec2<f32>(camera.shadow.y, 1.0 / camera.lamp_atlas.z);
    let tile = camera.lamp_atlas.x;
    let cols = u32(camera.lamp_atlas.y);
    let tuv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    let tx = clamp(tuv * tile, vec2<f32>(1.5), vec2<f32>(tile - 1.5));
    let at = (vec2<f32>(f32(k % cols) * tile, shadow_w + f32(k / cols) * tile) + tx) * inv_dims;
    // (a little more off the occluder than a surface takes: the air has no surface to
    // acne, and the lamp's own housing must not shade its beam)
    return textureSampleCompareLevel(t_shadow_far, s_shadow, at, ndc.z - 0.0002);
}

fn beam_reaches(k: u32, x: vec3<f32>) -> f32 {
    if (k >= 44u) {
        return 1.0;
    }
    return beam_reaches_clip(k, camera.lamp_view_proj[k] * vec4<f32>(x, 1.0));
}
