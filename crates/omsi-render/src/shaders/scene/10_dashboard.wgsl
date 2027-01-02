
// The inside of the bus at the window's size (`Renderer::sharp_dashboard`), and its windows in
// the small picture: `shade_vanilla` with the light worked out at the vertices, as Direct3D did,
// and without what light mode or a cab has not: shadows, rain, snow, dirt, PBR maps.
// false: a material without a night map, a light map or a glow (`cab_code`).
override CAB_LIGHTS: bool = true;

struct DashboardVary {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv_env: vec4<f32>,
    // rgb: the light on it; w: the highlight
    @location(1) light: vec4<f32>,
    // rgb: the material's own light and the saloon lamps'; w: the reflections' light
    @location(2) own: vec4<f32>,
    // xy: `[texcoordtransX/Y]`; zw: the light map's and the night map's strength
    @location(3) @interpolate(flat) slot: vec4<f32>,
    // `[alphascale]`
    @location(4) @interpolate(flat) fade: f32,
};

@vertex
fn vs_dashboard(in: VsIn) -> DashboardVary {
    let e = draw_list[in.inst];
    let pr = inst_params[e * 2u];
    let pr2 = inst_params[e * 2u + 1u];
    var out: DashboardVary;
    if (pr.y < 0.5) {
        out.clip = vec4<f32>(0.0, 0.0, 2.0, 1.0);
        return out;
    }
    let m = model_matrix(e);
    let wp = (m * vec4<f32>(in.pos, 1.0)).xyz;
    let nw = (m * vec4<f32>(in.normal, 0.0)).xyz;
    let n = safe_normal(nw);
    out.clip = scene_clip(e, vec4<f32>(wp, 1.0), nw);
    let map_lit = pr.y > 1.5 && camera.sun_color.w > 0.0 && classic_picture();
    var map_ambient = vec3<f32>(0.0);
    if (map_lit) {
        map_ambient = vehicle_map_light(pr.y) * camera.sun_color.w;
    }
    let no_lamps = map_lit || (material.params.y > 0.2 && material.params.y < 0.3);
    let lamps = point_lights(wp, n, select(1.0, 0.0, no_lamps));
    let high = vertex_specular(wp, n);
    let third = vec3<f32>(1.0 / 3.0);
    let day = camera.sun_color.rgb * camera.sun_dir.w * max(dot(n, camera.sun_dir.xyz), 0.0)
        + camera.sky_color.rgb * (0.5 + 0.5 * n.z);
    out.light = vec4<f32>(material.color.rgb * (day + lamps) + material.ambient.rgb * (camera.ambient.xyz + map_ambient),
        dot(high[0] + high[1], third));
    out.own = vec4<f32>(material.emissive.rgb + material.color.rgb * interior_lamps(wp, n, pr2.z),
        clamp(dot(lamps + map_ambient + camera.sun_color.rgb, third), 0.0, 1.0));
    out.uv_env = vec4<f32>(in.uv + pr.zw, 0.5, 0.5);
    if (material.params2.y > 0.0) {
        out.uv_env = vec4<f32>(out.uv_env.xy, sphere_map_uv(wp, n, camera.cam_pos.xyz));
    }
    out.slot = vec4<f32>(pr.zw, pr2.x, select(clamp(pr2.y, 0.0, 1.0), 1.0, material.extra.w > 1.5));
    out.fade = clamp(pr.x, 0.0, 1.0);
    return out;
}

@fragment
fn fs_dashboard(in: DashboardVary) -> @location(0) vec4<f32> {
    let uv = tex_address(in.uv_env.xy);
    let still = tex_address(in.uv_env.xy - in.slot.xy);
    let mode = select(material.params.x, 0.0, OPAQUE_SCENE);
    var tex = diffuse_border(textureSampleBias(t_diffuse, s_diffuse, uv, camera.lod.x), uv);
    let mask = tex.a;
    if (material.params.z > 0.5) {
        tex.a = select(1.0, sample_transmap(still).a, material.params.w > 0.5);
    }
    if (pbr_set(1u)) {
        tex = vec4<f32>(tex.rgb * material.base_color.rgb, tex.a);
    }
    var night = vec4<f32>(0.0);
    if (CAB_LIGHTS && material.extra.w > 0.5) {
        night = sample_nightmap(still);
        tex.a = night_coverage(tex.a, night.a);
    }
    if (ALPHA_TEST && tex.a < ALPHA_REF) {
        discard;
    }
    tex.a = select(tex.a, 0.0, mode > 2.5 && tex.a < ALPHA_REF);
    let base = srgb_encode(tex.rgb);
    var lit = tex.rgb * material.color.rgb;
    if (material.params.y > 0.5) {
        lit = lit + tex.rgb * material.emissive.rgb;
    } else if ((CAB_LIGHTS && material.params2.x > 0.5) || classic_picture()) {
        var v = clamp(in.light.rgb + in.own.rgb, vec3<f32>(0.0), vec3<f32>(1.0));
        if (CAB_LIGHTS && material.params2.x > 0.5) {
            let lm = srgb_encode(textureSampleBias(t_light, s_diffuse, still, camera.lod.x).rgb) * clamp(in.slot.z, 0.0, 1.0);
            v = v + lm * (vec3<f32>(1.0) - v);
        }
        lit = srgb_decode(min(base * v + in.light.w, vec3<f32>(1.0)));
    } else {
        lit = srgb_decode(base * clamp(in.light.rgb, vec3<f32>(0.0), vec3<f32>(1.0))) + in.light.w + tex.rgb * in.own.rgb;
    }
    lit = lit + night.rgb * in.slot.w;
    if (CAB_LIGHTS && (material.glow.x > 0.0 || material.emission.w > 0.5)) {
        let le = srgb_encode(lit);
        let own = min(own_light(still, tex.rgb, in.slot.z), vec3<f32>(1.0));
        lit = srgb_decode(le + srgb_encode(own) * (vec3<f32>(1.0) - le));
    }
    if (material.params2.y > 0.0) {
        let env = textureSample(t_env, s_ao, in.uv_env.zw).rgb;
        var k = vec3<f32>(reflection_mask(uv, mask) * in.own.w);
        if (!has_transmap_declared() && !has_env_mask()) {
            k = omsi_texture_factor(material.params2.y, camera.ambient.rgb + vec3<f32>(in.own.w));
        }
        lit = srgb_decode(mix(srgb_encode(lit), srgb_encode(env), k * camera.cam_pos.w));
    }
    var a = select(tex.a * material.color.a, 1.0, mode < 0.5) * select(in.fade, 1.0, OPAQUE_SCENE);
    if (mode > 1.5 && min(material.emissive.r, min(material.emissive.g, material.emissive.b)) > 0.99) {
        a = encoded_blend_alpha(lit, a, in.light.rgb);
    }
    return vec4<f32>(lit, a);
}

@fragment
fn fs_dashboard_depth() -> @location(0) vec4<f32> {
    return vec4<f32>(0.0);
}
