struct VsOut {
    @builtin(position) @invariant clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) @interpolate(flat) params: vec4<f32>,
    @location(4) @interpolate(flat) params2: vec4<f32>,
    @location(5) spec_sun: vec3<f32>,
    @location(6) spec_sky: vec3<f32>,
    @location(7) env_uv: vec2<f32>,
    @location(8) wipe_uv: vec3<f32>,
    @location(9) spot_diffuse: vec3<f32>,
    @location(10) spot_ambient: vec3<f32>,
    @location(11) local: vec3<f32>,
};
struct SceneInput {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) @interpolate(flat) params: vec4<f32>,
    @location(4) @interpolate(flat) params2: vec4<f32>,
    @location(5) spec_sun: vec3<f32>,
    @location(6) spec_sky: vec3<f32>,
    @location(7) env_uv: vec2<f32>,
    @location(8) wipe_uv: vec3<f32>,
    @location(9) spot_diffuse: vec3<f32>,
    @location(10) spot_ambient: vec3<f32>,
    @location(11) local: vec3<f32>,
};
fn pack_scene_varyings(v: FsIn) -> VsOut {
    return VsOut(v.clip, v.world, v.normal, v.uv, v.params, v.params2, v.spec_sun, v.spec_sky, v.env_uv, v.wipe_uv, v.spot_diffuse, v.spot_ambient, v.local);
}
fn unpack_scene_varyings(v: SceneInput) -> FsIn {
    return FsIn(v.clip, v.world, v.normal, v.uv, v.params, v.params2, v.spec_sun, v.spec_sky, v.env_uv, v.wipe_uv, v.spot_diffuse, v.spot_ambient, v.local);
}

