struct Vertex {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
}

@group(0) @binding(0) var picture: texture_2d<f32>;
@group(0) @binding(1) var picture_sampler: sampler;

@vertex fn vs(@builtin(vertex_index) index: u32) -> Vertex {
    let uv = vec2f(f32((index << 1u) & 2u), f32(index & 2u));
    return Vertex(vec4f(uv * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0), 0.0, 1.0), uv);
}

@fragment fn fs_linear(input: Vertex) -> @location(0) vec4f {
    return textureSample(picture, picture_sampler, input.uv);
}

@fragment fn fs_srgb(input: Vertex) -> @location(0) vec4f {
    let c = textureSample(picture, picture_sampler, input.uv);
    let linear = select(c.rgb / 12.92, pow((c.rgb + 0.055) / 1.055, vec3f(2.4)), c.rgb > vec3f(0.04045));
    return vec4f(linear, c.a);
}
