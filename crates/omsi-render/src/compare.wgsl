fn smooth_compare(t: texture_depth_2d, s: sampler_comparison, uv: vec2<f32>, z: f32) -> f32 {
    let size = vec2<f32>(textureDimensions(t));
    let p = uv * size - vec2<f32>(0.5);
    let f = fract(p);
    let lit = textureGatherCompare(t, s, (floor(p) + vec2<f32>(1.0)) / size, z);
    return mix(mix(lit.w, lit.z, f.x), mix(lit.x, lit.y, f.x), f.y);
}
