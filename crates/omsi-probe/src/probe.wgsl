struct Out {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) world: vec3<f32>,
}

@group(0) @binding(0) var tex: texture_2d<f32>;
@group(0) @binding(1) var smp: sampler;
@group(0) @binding(2) var shadow: texture_depth_2d;
@group(0) @binding(3) var smp_shadow: sampler_comparison;

@vertex
fn vs(@builtin(vertex_index) i: u32, @builtin(instance_index) layer: u32) -> Out {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    var out: Out;
    out.pos = vec4<f32>(p * 2.0 - 1.0, 0.5, 1.0);
    out.uv = p * vec2<f32>(3.0, 11.0) + f32(layer) * 0.37;
    out.world = vec3<f32>(p * 40.0, f32(layer) * 0.1);
    return out;
}

@fragment
fn fs(in: Out) -> @location(0) vec4<f32> {
    let base = textureSample(tex, smp, in.uv);
    let detail = textureSample(tex, smp, in.uv * 7.3);
    let n = normalize(textureSample(tex, smp, in.uv * 2.1).xyz * 2.0 - vec3<f32>(1.0, 1.0, 0.2));
    var lit = 0.0;
    for (var i = 0; i < 8; i++) {
        let o = vec2<f32>(f32(i & 3), f32(i >> 2u)) * 0.0011;
        lit += textureSampleCompareLevel(shadow, smp_shadow, fract(in.uv * 0.21) + o, 0.4);
    }
    var light = vec3<f32>(0.2 + lit * 0.1);
    let v = normalize(vec3<f32>(20.0, 20.0, 30.0) - in.world);
    for (var i = 0; i < 10; i++) {
        let at = vec3<f32>(f32(i) * 4.1, f32(i % 3) * 13.0, 4.0 + f32(i % 2));
        let d = at - in.world;
        let l = d / length(d);
        let h = normalize(l + v);
        let k = max(dot(n, l), 0.0) + pow(max(dot(n, h), 0.0), 24.0 + base.a * 40.0);
        light += vec3<f32>(1.0, 0.9, 0.7) * k / (1.0 + dot(d, d) * 0.02);
    }
    let c = base.rgb * mix(vec3<f32>(1.0), detail.rgb * 2.0, 0.4) * light;
    return vec4<f32>(c / (1.0 + c), 0.5);
}
