fn shade_enhanced(in: FsIn, puddle_weight: ptr<function, vec2<f32>>, night_glow: ptr<function, f32>, capture: bool, eye: vec3<f32>) -> vec4<f32> {
    *night_glow = 0.0;
    // (the pane's water, read once for the uses below)
    let film_water = window_wetness(in);
    if (!PANE && (FILM || (RICH && material.emissive.w > 1.5))) {
        // a pane's film of water: drops laid out on the glass, each a lens that mirrors the
        // sky probe and shows the street upside down through itself, and the haze of the wet
        // glass between them (07_glass.wgsl `glass_film`)
        return glass_film(in, film_water);
    }
    // --- the surface's texture and alpha, exactly as the vanilla pass reads them
    let terrain = !PANE && material.extra.x > 0.5;
    var duv = tex_address(in.uv);
    if (terrain) {
        duv = in.uv * material.extra.z;
    }
    // a height map (in the PBR set's ORM alpha, `foo_height`): parallax occlusion mapping
    if (RICH && !PANE && material.pbr.x > 3.5 && !terrain) {
        duv = parallax_uv(duv, in.world, safe_normal(in.normal), normalize(eye - in.world));
    }
    // (without the [texcoordtransX/Y] offset: the transmap, night map and light map stay
    // in place, see fs_main)
    let buv = tex_address(in.uv - in.params.zw);
    let led = !PANE && material.emissive.w < -1.5;
    var msk_lod = 0.0;
    if (led && material.params.z > 0.5 && material.params.w > 0.5) {
        msk_lod = led_lod(buv, vec2<f32>(textureDimensions(t_trans)));
    }
    var trans_alpha = 1.0;
    if (material.params.z > 0.5 && material.params.w > 0.5) {
        if (led && enh.led.y < msk_lod) {
            trans_alpha = textureSampleLevel(t_trans, s_diffuse, buv, enh.led.y).a;
        } else {
            trans_alpha = sample_transmap(buv).a;
        }
    }
    // Empty paint also needs no tiled diffuse or detail samples. Its brush mask
    // replaces diffuse alpha, so coverage can be checked before those reads.
    if (TERRAIN_PAINT && material.params.x > 1.5 && material.params.z > 0.5
        && material.params.w > 0.5 && enh.debug.x <= 0.5 && material.ambient.w <= 1.5) {
        let coverage = smoothstep(0.32, 0.68, trans_alpha);
        if (coverage * material.color.a * in.params.x == 0.0) {
            discard;
        }
    }
    // An LED panel is sampled at the level its screen footprint asks for, held at
    // `enh.led.y` (`Led mip strength`): its dots keep their gaps much further out than the
    // full chain allows, and the shimmer is a fraction of a full-resolution sample's. The
    // levels are worked out here and not inside the branch: derivatives are undefined in
    // non-uniform control flow, and which of the two samples runs is per draw. When the
    // setting does not bite, the plain (anisotropic) sample of the hardware is the better
    // one and stays.
    var led_pic = false;
    if (led) {
        led_pic = enh.led.y < led_lod(duv, vec2<f32>(textureDimensions(t_diffuse)));
    }
    // The painted ground's albedo comes from the picture `fs_ground` laid (the base's and its
    // layers', the frame's `camera.lod.y`): the terrain's base is lit once for all of them.
    // (A condition of the draw alone, so the texture reads below stay in uniform control flow;
    // `Renderer::plan_ground` has seen to it that every draw this holds for is in that picture.)
    let from_ground = camera.lod.y > 0.5 && terrain && !TERRAIN_PAINT && !capture && material.params.x < 0.5 && material.params.z < 0.5;
    var tex = vec4<f32>(1.0);
    if (from_ground) {
        tex = vec4<f32>(textureLoad(t_ao, vec2<i32>(in.clip.xy), 0).rgb, 1.0);
    } else {
        if (led_pic) {
            tex = diffuse_border(textureSampleLevel(t_diffuse, s_diffuse, duv, enh.led.y), duv);
        } else if (!PANE && is_snow_pane()) {
            tex = glass_snow(in, film_water);
            // (clear glass, most of a wiped windscreen: nothing to light)
            if (tex.a <= 0.0) {
                return vec4<f32>(0.0);
            }
        } else {
            tex = diffuse_border(textureSampleBias(t_diffuse, s_diffuse, duv, camera.lod.x + road_mip_bias(in.params2.w, terrain)), duv);
        }
    }
    // The terrain's bump is generated from this sample before the detail multiply; reusing it
    // keeps the option to two extra diffuse reads instead of three.
    var base_relief = 0.0;
    if (terrain && camera.ground.x > 0.5 && !from_ground && !TERRAIN_PAINT && material.bump.y < 0.5 && !(RICH && pbr_normal_flag() > 0.5)) {
        base_relief = relief_luma(tex.rgb);
    }
    let diffuse_a = tex.a;
    if (terrain && !from_ground && material.extra.y > 0.0) {
        let det = textureSampleBias(t_light, s_diffuse, in.uv * material.extra.y, camera.lod.x);
        tex = vec4<f32>(clamp(tex.rgb * det.rgb, vec3<f32>(0.0), vec3<f32>(1.0)), tex.a);
    }
    if (material.params.z > 0.5) {
        // (an LED panel's `\S:n` mask is taken the same way: the dots stay dots when the
        // panel is small, without the full-resolution shimmer)
        tex.a = trans_alpha;
        if (terrain && material.params.x > 1.5) {
            // Coverage belongs to the brush mask, not the angle-dependent diffuse mip.
            tex.a = smoothstep(0.32, 0.68, tex.a);
        }
    }
    // One night-map read supplies both coverage and lighting. Keep the tile map
    // in its north-up UVs; vehicle maps use the unscrolled material UVs.
    var night_sample = vec4<f32>(0.0);
    if (!PANE && material.extra.w > 0.5) {
        let nuv = select(buv, vec2<f32>(in.uv.x, 1.0 - in.uv.y), terrain);
        night_sample = sample_nightmap(nuv);
    }
    tex.a = night_coverage(tex.a, night_sample.a) * tree_card_fade(in.world, in.uv, in.wipe_uv.x);
    if (detailed_trees() && is_tree_card()) {
        crown_lift = in.wipe_uv.y;
        tex = vec4<f32>(tex.rgb * in.wipe_uv.z, tex.a);
    }
    let mode = select(material.params.x, 0.0, OPAQUE_SCENE);
    // Keep the filtered fractional coverage, but tighten its transition around the cutout
    // edge before MSAA turns it into sample coverage. The MSAA depth prepass skips these
    // draws so uncovered samples keep the depth and colour of the scene behind them.
    if ((ALPHA_TEST || capture) && mode > 0.5 && mode < 1.5) {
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
    var alpha = tex.a * material.color.a;
    if (mode < 0.5) {
        alpha = 1.0;
    }
    if (PANE || !is_snow_pane()) {
        alpha = alpha * clamp(film_water, 0.0, 1.0);
    }
    // Sparse brush masks still cover the whole tile mesh. Empty pixels contribute
    // neither colour nor reflection coverage, so avoid lighting them. Keep fractional
    // edges, debug views, and water (whose Fresnel can raise zero alpha) unchanged.
    if (TERRAIN_PAINT && alpha == 0.0 && enh.debug.x <= 0.5 && material.ambient.w <= 1.5) {
        discard;
    }
    let pre = enh.exposure.x;
    let to_cam = eye - in.world;
    let dist = length(to_cam);
    let v = to_cam / max(dist, 1e-4);
    let h_cam = camera.cam_pos.z - enh.fog.z;
    let h_pt = in.world.z - enh.fog.z;
    // (no fog inside the cab: only the part of the way outside the bus is misty)
    // (the lamps' light in the fog is added over the whole picture afterwards: fog_lamps.wgsl)
    let aer = select(
        vec4<f32>(0.0, 0.0, 0.0, 1.0),
        air(-v, fog_distance_d(in.world, dist), h_cam, h_pt),
        enh.fog.x > 0.0 || enh.fog.w > 0.0,
    );
    if (!PANE && in.params2.w > 1.5) {
        // A vehicle's shadow blob is no surface: it is the sky light the body keeps off the
        // road, a layer that only darkens what lies under it (as OMSI blends it). Shaded as
        // a black surface it took the sky, the wet road's sheen and the lamps on top and
        // hardly darkened anything. The air in front of it stays (the road's own fog, under
        // the blob, is darkened with it as in the original).
        return vec4<f32>(aer.rgb * pre, alpha * aer.a);
    }
    // the rain's drops on a vehicle out in the weather - its paint and its outside mirrors
    // (`vehicle_drops`), worked out once here for both, within some 25 m (30 for a mirror)
    let is_mirror = material.params.y > 0.5 && material.params.y < 0.95;
    var drop_dw: mat2x3<f32>;
    var drop_duv: mat2x2<f32>;
    var drops = VehicleDrops(vec3<f32>(0.0), vec3<f32>(0.0), 0.0, 0.0);
    // Derivatives must precede the per-fragment distance and coverage tests.
    // The weather switch and material classification are uniform for a draw.
    if (DIRT && !PANE && !ALPHA_TEST && !DRY && WET && camera.shadow.w > 0.0) {
        drop_dw = mat2x3<f32>(dpdx(in.world), dpdy(in.world));
        let drop_dl = mat2x3<f32>(dpdx(in.local), dpdy(in.local));
        if (is_mirror) {
            drop_duv = mat2x2<f32>(dpdx(duv), dpdy(duv));
        }
        if (dist < 30.0 && (is_mirror || in.params2.w < -500.0)) {
            let dn = safe_normal(in.normal);
            var wet_v = clamp(camera.shadow.w * 1.3, 0.0, 1.0) * weather_outside_n(in.world, dn, false, in.params2.w)
                * (1.0 - clamp(enh.weather.y, 0.0, 1.0));
            if (wet_v > 0.01) {
                wet_v *= saloon_open(in.world, dn, in.params2.w);
            }
            if (wet_v > 0.01) {
                drops = vehicle_drops(in.world, in.local, dn, wet_v, camera.post.y, drop_dw, drop_dl);
            }
        }
    }
    if (!PANE && material.params.y > 0.5) {
        // unlit (mirror glass, script and text textures): shown at their own brightness,
        // under the tone curve's knee (`display_level`), and `exposure.y` undoes the
        // metering (see ExposureLog in lib.rs)
        var t = tex.rgb * material.color.rgb;
        // a mirror out in the rain: the drops on its glass bend its picture (`mirror_bend`),
        // and the exterior wet film dims/beads across the mirror surface (#3780)
        if (is_mirror) {
            if (drops.cover > 0.0) {
                let bent = textureSampleGrad(t_diffuse, s_diffuse, mirror_bend(duv, drop_duv, drop_dw, drops), drop_duv[0], drop_duv[1]).rgb * material.color.rgb;
                t = mix(t, bent * (1.0 - 0.45 * drops.rim), drops.cover);
            }
            if (DIRT && enh.dirt_n.x > 0.5 && in.params2.w < -500.0 && !terrain && (u32(material.params2.w + 0.5) & 32u) == 0u) {
                dirt_wet = 0.0;
                let _dirt = road_dirt(in.world, safe_normal(in.normal), false);
                if (dirt_wet > 0.0) {
                    let drop_uv = vec2<f32>(in.world.x + in.world.y * 0.7, in.world.z + in.world.y * 0.3);
                    let beads = vnoise_f(drop_uv, 28.0, vec2<f32>(4.1, 7.3)) * 0.6
                        + vnoise_f(drop_uv, 64.0, vec2<f32>(1.9, 5.7)) * 0.4;
                    let sheen = smoothstep(0.55, 0.8, beads);
                    t = t * mix(1.0, mix(0.92, 0.80, sheen), dirt_wet * 0.6);
                }
            }
        }
        // A mirror (params.y 0.9) is no display: its picture is the street drawn a moment
        // ago, and shows as bright as the street does (`mirror_level`).
        // (no [matl_glow] here: an unlit slot is drawn at its own brightness already, and
        // reading the light map's slot in this branch failed Metal's shader compiler)
        var c = vec3<f32>(0.0);
        if (is_mirror) {
            // (the material's grey left out, its tint kept)
            c = mirror_level(t / max(max(material.color.r, max(material.color.g, material.color.b)), 0.01));
        } else {
            c = display_level(t) * display_dim(enh.exposure.y);
        }
        return vec4<f32>(c * aer.a + aer.rgb * pre, alpha);
    }
    let base_normal = safe_normal(in.normal);
    var outside = weather_outside_n(in.world, base_normal, terrain, in.params2.w);
    // where the rain reaches: out in the weather (no roof mask: no texture unit left for one,
    // see `camera_layout_entries`), nor aboard the player's bus
    var rain_reach = outside;
    // (a vehicle's parts out in the rain alone: asked for every wet pixel of the street it cost
    // a small graphics chip 2 % of its frames)
    if (!DRY && WET && in.params2.w < -500.0 && outside > 0.0) {
        rain_reach *= saloon_open(in.world, base_normal, in.params2.w);
    }
    // the normal as the content gives it: never turned towards the viewer (Direct3D does
    // not either, and OMSI's foliage points every leaf's normal up so the whole crown is lit
    // evenly - turned round, the crown went dark above the horizon line)
    var n = base_normal;
    // the map's water (`MaterialExtra::water`): small waves running over it ripple its
    // normal - fading with the distance, where they would only flicker - so that what it
    // mirrors breaks up as on a lake instead of standing in it as in a pane of glass (#841)
    let is_water = !PANE && material.ambient.w > 1.5;
    if (is_water) {
        n = normalize(n + vec3<f32>(water_ripple(world_pattern_xy(in.world), camera.post.y) * clamp(1.0 - dist / 250.0, 0.2, 1.0), 0.0));
    }
    // Leaves and fences transmit light. A terrain road-cut mask only removes ground:
    // its remaining pixels must shade like the uncut ground on terrain-mapped splines.
    // (people's cut-out hair and clothes are bodies: material flag 8)
    let thin = !PANE && !terrain && mode > 0.5 && mode < 1.5 && (u32(material.params2.w + 0.5) & 8u) == 0u;
    let has_env = material.params2.y > 0.0;
    // A blended transmap body is a masked paint surface, not glass. Traffic cars often
    // use this material layout for their body; depth-disabled blends remain glass.
    // Window assets are not consistent about carrying an envmap.  The reliable signal
    // is an explicitly named window, or a depth-disabled blended layer with env/transmap
    // data that identifies a pane rather than a dirt/text overlay. This keeps bus
    // panes on the reflection/transmission path after the material-depth repair.
    // Painted terrain also blends a transmap without writing depth. It is never glass:
    // Fresnel opacity on its empty mask pixels darkens every lower layer at grazing angles.
    // A script's screen is never a pane, though it is laid out as one - blended, not writing
    // depth, its letters a `\S:n` transparency map: the EMT Citaro's Krueger matrix
    // (Mallorca) was taken for glass, which gives no light of its own, and its letters stayed
    // grey at night while its light map lit them in Vanilla+ (#2927).
    let glass = PANE || (GLASS && RICH && !terrain && mode > 1.5 && (material.bump.z > 0.5 || material.emissive.w > 0.5) &&
        (has_env || material.params.z > 0.5 || material.emissive.w > 0.5) && material.flags.x < 0.5);
    // An envmap on opaque vehicle paint is legacy material data, not a request to make
    // the whole body behave like glass. Keep the diffuse/sun response, but use the
    // ordinary rough dielectric path for the body.
    // Foliage and other alpha-tested assets are diffuse silhouettes, not polished surfaces.
    // Letting the generic probe term reflect them creates white sparkles at grazing angles;
    // the photographed envmap is reserved for materials that explicitly request it.
    // (opaque materials reflect as well - chrome handrails, bumpers and wheel trims are
    // opaque with a sphere map, and left out they showed no reflection at all in the
    // enhanced picture, #266 - but through the clear-coat path below: metal only where a
    // mask of its own says so)
    // (not the water: its sphere map is OMSI's stand-in for the sky it mirrors, which the
    // probe holds itself - drawn as paint's photo, it lay on the water as green specks)
    // (a body painted through a [matl_transmap] too - most mod buses' and cars' paint,
    // the W123's: its alpha is the transmap's, the envmap's mask the texture's own, as in
    // the vanilla picture; left out, their paint showed no reflection at all while their
    // windows did)
    let reflective_env = has_env && !thin && !is_water;
    // see-through glass is seen from either side: from inside the bus its normal points
    // away (the vanilla pass takes the angle either way round too); taken as it is, the
    // grazing Fresnel turned the whole windscreen into a milky mirror
    var geo_n = n;
    if (glass && dot(n, v) < 0.0) {
        n = -n;
        geo_n = n;
    }
    var face_n = n;
    var face_v = 0.0;
    var face_w = 1.0;
    if (reflective_env && !glass && !terrain) {
        let c = cross(dpdx(in.world), dpdy(in.world));
        if (dot(c, c) > 1e-14) {
            let face = normalize(c) * select(-1.0, 1.0, dot(c, v) >= 0.0);
            face_n = face;
            face_v = dot(face, v);
            face_w = smoothstep(0.5, 0.9, dot(n, face));
        }
    }
    if (!PANE && reflective_env && material.bump.y > 0.5) {
        // [matl_bumpmap]: the height map's slope bends the normal (tangent frame from the
        // screen-space derivatives of position and texture coordinate)
        let slope = bump_offset(duv);
        let dp1 = dpdx(in.world);
        let dp2 = dpdy(in.world);
        let du1 = dpdx(duv);
        let du2 = dpdy(duv);
        let dp2p = cross(dp2, n);
        let dp1p = cross(n, dp1);
        let t = dp2p * du1.x + dp1p * du2.x;
        let b = dp2p * du1.y + dp1p * du2.y;
        let inv = inverseSqrt(max(max(dot(t, t), dot(b, b)), 1e-12));
        n = normalize(n - (t * inv * slope.x + b * inv * slope.y) * 0.6);
    }
    var albedo = select(tex.rgb * material.color.rgb, tex.rgb, from_ground);
    // OMSI materials have separate diffuse and ambient colours. Some interiors have
    // black diffuse but white ambient: using diffuse for both made them pitch black.
    // Keep the direct response, and weather both colours with the same surface effects.
    // A slot without a texture (ambient.w -1) takes its diffuse colour for both: Omsi.exe's
    // white ambient of every o3d slot under a strong sky turned a coloured model white (#1737).
    var ambient_albedo = select(tex.rgb * material.ambient.rgb, albedo, material.ambient.w < -0.5 || from_ground);
    // [matl_basecolor] (openOMSI, `PbrFactors`): the texture's colour times the factor, as
    // glTF's base colour factor - the whole colour of a slot without a texture
    if (RICH && !PANE && pbr_set(1u) && !from_ground) {
        albedo = albedo * material.base_color.rgb;
        ambient_albedo = ambient_albedo * material.base_color.rgb;
    }
    var detail_factor = 1.0;
    if (!PANE && camera.flags.x > 0.5 && (terrain || in.params2.w > 0.5)) {
        let k = clamp(1.0 - (dist - 25.0) / 120.0, 0.0, 1.0);
        let pattern_xy = world_pattern_xy(in.world);
        detail_factor = 1.0 + (detail_noise(pattern_xy, k) - 0.5) * DETAIL_CONTRAST * k;
        albedo = albedo * detail_factor;
        ambient_albedo = ambient_albedo * detail_factor;
    }
    // --- the material in physical terms
    var refl = 0.0;
    if (reflective_env) {
        // (with a mask of its own or a [matl_transmap] the share is the mask's alone, as
        // Omsi.exe's stage takes it - the factor counts only where there is none)
        let by_mask = material.params.z > 0.5 || (u32(material.params2.w + 0.5) & 1u) != 0u;
        refl = clamp(select(min(material.params2.y, 1.0), 1.0, by_mask) * reflection_mask(duv, diffuse_a), 0.0, 1.0);
    }
    // A car whose body and windows are one blended material (every stock car): where its
    // transmap lets the street through, it is glass and not paint.
    var window = 0.0;
    if (reflective_env && !glass && !terrain && mode > 1.5) {
        window = 1.0 - smoothstep(0.6, 0.95, alpha);
    }
    var metal = 0.0;
    var f0 = vec3<f32>(0.04);
    var rough = 0.8;
    let probe_only = camera.clouds.w < 1.5;
    if (terrain) {
        rough = 0.92;
        f0 = vec3<f32>(0.03);
    } else if (glass) {
        // OMSI's window materials are deliberately very transparent. Raise the base
        // dielectric reflection slightly so the outside scene remains readable through
        // the pane instead of leaving a flat pale surface at normal incidence.
        rough = 0.04;
        // the pane's [matl_envmap] factor says how much it mirrors (its alpha is its
        // transparency, never a mask): from glass's own 4 % up to 12 % for a factor of 1
        // (0.4 on the Scania's panes). Up to 26 % as before, every window of every bus
        // was a mirror - far more than the original's panes reflect (issue #176).
        // ... measured against the vanilla picture: Omsi.exe lays the sphere map over the
        // pane by its factor and the pane shows that as faintly as it shows itself - the
        // share it mirrors is the pane's alpha times the factor (0.25 .. 0.5 on the stock
        // windows), at every angle, with no Fresnel term. Taken as the reflectance
        // averaged over the angles (Schlick's mean, f0 + (1 - f0) / 21, as for the paint),
        // the pane mirrors as much as there and rises towards grazing as glass does; 4 to
        // 12 % at the normal, and three quarters of that, left the windows showing the
        // saloon where the vanilla picture shows the street.
        // Keep material reflectance independent of the user reflection slider.
        let share = clamp(alpha * min(material.params2.y, 1.0), 0.0, 1.0);
        f0 = vec3<f32>(clamp((share - 1.0 / 21.0) * 21.0 / 20.0, 0.04, select(0.9, 0.12, probe_only)));
    } else if (reflective_env) {
        // Paint reflects its few per cent through a smooth clear coat; much more than a few
        // per cent is polished metal - but only where the model says so with a mask of its
        // own ([matl_envmap_mask]). Nearly every car body carries `[matl_envmap] â€¦ 1` with
        // no mask, which OMSI takes as "reflect the sphere map fully" and not as chrome:
        // read as metalness it made a Golf's bonnet a mirror, in which the envmap photo's
        // trees stood as contour lines across the paint at close range.
        //
        // The paint itself is a clear coat: a lacquer of refractive index 1.5 (4 % at normal
        // incidence, Fresnel's 100 % at grazing) polished smooth, which mirrors the street
        // as sharply as the windows do. How much of the sphere map OMSI lays over a
        // material says how glossy it is: the stock bodies carry 1 or 10, the cabin's
        // panels, frames and plastic trim 0.05 .. 0.2 - satin, a blurred sheen; the mask
        // (the texture's alpha) says where. (Roughness
        // 0.22 for every body, against the photo's contour lines on a car's bonnet, left
        // the paint matte beside its sharp windows.)
        let masked = (u32(material.params2.w + 0.5) & 1u) != 0u;
        let metal_ok = (u32(material.params2.w + 0.5) & 4u) != 0u;
        // Omsi.exe weighs the share by the light the vehicle stands in (`g`, the vanilla
        // picture's environment stage): at night it lays no sphere map on, and the lamps light
        // the paint. The share in full made a body with an alpha near 1 a mirror of the dark,
        // black beside its own wheels. (By the daylight alone: the probe is as dark as the
        // night under a lamp too, where the original's photo lights up with it.)
        let day = clamp(dot(camera.sun_color.rgb, vec3<f32>(1.0 / 3.0)), 0.0, 1.0);
        // (a part under a [matl_transmap] is paint, whose alpha says how much it mirrors: a
        // body's flat side panel passes for a trim, see `metal_ok`, and was chrome by day)
        let authored = masked || material.params.z > 0.5;
        metal = select(0.0, smoothstep(0.3, 0.85, refl) * min(day * 2.0, 1.0), masked || (metal_ok && !authored));
        // The coat is as smooth as lets it mirror, averaged over the angles, the share
        // Omsi.exe lays over it: a polished 4 % coat mirrors 8.7 % on average (Fresnel's
        // rise at grazing), a rough one less (2.5 % at 0.8, its grazing light scattered and
        // shadowed by its own roughness). So a share of 8.7 % and more is smooth lacquer, the
        // stock bodies' few per cent - the MAN NL's 15 of 255 - a satin one (taken as rough
        // up to a share of a half they came out matte, #2067; smooth from 4 %, a body meant
        // to mirror barely shone like glass against the light, #2474), and where the mask
        // says nothing reflects - a tyre or a seal - the rough rubber or plastic it is.
        // Between those and chrome, the share says how much the paint mirrors, not how
        // sharply: Omsi.exe lays a soft sphere map over it, a blurred sheen of the sky. Taken
        // as polished glass from 8.7 % on (0.2.42), the many mod bodies whose texture alpha
        // holds a tenth to a half mirrored the grey sky like chrome - silver buses and AI
        // cars that glowed (#2563, #2301). Only a share near the whole is a sharp mirror.
        let coat_rough = max(clamp(0.06 + (0.087 - refl) * 11.9, 0.06, 0.8), mix(0.3, 0.06, smoothstep(0.5, 0.95, refl)));
        // Where the model says how much it mirrors - a [matl_envmap_mask], or the texture's
        // alpha under a [matl_transmap] (most mod bodies) - Omsi.exe lays the sphere map
        // over the paint by that share at every angle (shader.wgsl's environment stage):
        // OMSI has no Fresnel term, so the share is the reflectance averaged over the angles
        // the surface is seen at. A Fresnel reflectance with that average (Schlick's, whose
        // hemispherical mean is f0 + (1 - f0) / 21) mirrors as much as the vanilla picture
        // and rises towards grazing as a real coat does. (A plain 4 % coat left those
        // bodies far fainter than in the vanilla picture.) A body with neither keeps the
        // lacquer's 4 %: there Omsi.exe's lerp by the factor alone made every Golf a mirror.
        let coat = select(0.04, clamp((refl * day - 1.0 / 21.0) * 21.0 / 20.0, 0.04, 0.95), authored);
        f0 = mix(vec3<f32>(coat), mix(albedo, vec3<f32>(1.0), 0.4) * refl, metal);
        rough = mix(coat_rough, 0.14, metal);
        if (window > 0.0) {
            // (a pane's two faces mirror 8 % of the light, whatever share of it the blend keeps)
            f0 = mix(f0, vec3<f32>(0.08 / max(alpha, 0.16)), window);
            rough = mix(rough, 0.04, window);
            metal = metal * (1.0 - window);
        }
    } else if (!thin && material.specular.w > 0.0 && dot(material.specular.rgb, vec3<f32>(1.0)) > 0.05
        && (u32(material.params2.w + 0.5) & 64u) == 0u) {
        // the o3d material's Blinn-Phong power as GGX roughness
        rough = clamp(sqrt(sqrt(2.0 / (material.specular.w + 2.0))), 0.4, 0.9);
    } else if (thin) {
        rough = 0.7;
    }
    if (is_water) {
        // water: a dielectric of 2 % at normal incidence, nearly a mirror where it is seen
        // flat, smooth but for its waves
        f0 = vec3<f32>(0.02);
        rough = 0.06;
        metal = 0.0;
    }
    // --- a PBR set beside the diffuse texture (`foo_n.png`, `foo_r` / `_m` / `_ao` or
    // `foo_orm`: see omsi_texture::pbr): the normal map bends the normal, the packed map
    // gives the occlusion, roughness and metalness in place of the guesses above
    var pbr_ao = 1.0;
    if (RICH && !PANE && pbr_normal_flag() > 0.5 && (!terrain || (camera.ground.x > 0.5 && !from_ground))) {
        var tn = textureSampleBias(t_pbr_normal, s_diffuse, duv, camera.lod.x).xyz * 2.0 - vec3<f32>(1.0);
        // (an OpenGL-style map, green up: `_gl` in its name)
        if (pbr_normal_flag() > 1.5) {
            tn.y = -tn.y;
        }
        // ([matl_normal_strength]: the map's slopes scaled, 0 flat)
        if (pbr_set(8u)) {
            tn = vec3<f32>(tn.xy * material.pbr_factor.z, tn.z);
        }
        n = perturb_normal(n, in.world, duv, tn);
    } else if (terrain && camera.ground.x > 0.5 && !from_ground && !TERRAIN_PAINT && material.bump.y < 0.5) {
        // No normal map beside the terrain's texture: read its fine relief out of the texture
        // itself. One texel along each axis of the tiled picture is enough - the asset's own
        // detail, not the larger shape of the road. A supplied map always takes precedence.
        // The painted base (`from_ground`) is skipped: its albedo is a composite of layers.
        let texel = 1.0 / vec2<f32>(textureDimensions(t_diffuse));
        let h = base_relief;
        let hx = relief_luma(textureSampleBias(t_diffuse, s_diffuse, duv + vec2<f32>(texel.x, 0.0), camera.lod.x).rgb);
        let hy = relief_luma(textureSampleBias(t_diffuse, s_diffuse, duv + vec2<f32>(0.0, texel.y), camera.lod.x).rgb);
        n = image_normal(n, in.world, duv, h, hx, hy, 2.5);
    }
    if (RICH && !PANE && material.pbr.y + material.pbr.z + material.pbr.w > 0.5 && !terrain) {
        let orm = textureSampleBias(t_pbr_orm, s_diffuse, duv, camera.lod.x).rgb;
        if (material.pbr.y > 0.5) {
            pbr_ao = orm.r;
        }
        if (material.pbr.z > 0.5) {
            rough = clamp(orm.g, 0.03, 1.0);
        }
        if (material.pbr.w > 0.5) {
            metal = orm.b;
            f0 = mix(vec3<f32>(0.04), albedo, metal);
        }
    }
    // The PBR factors (openOMSI `[matl_metallic]`, `[matl_roughness]`,
    // `[matl_occlusion_strength]`; `PbrFactors`), as glTF takes them: with a map the map
    // times the factor, without one the factor itself, in place of the guesses above.
    if (RICH && !PANE && material.base_color.w > 1.5 && !terrain) {
        if (pbr_set(16u)) {
            pbr_ao = mix(1.0, pbr_ao, material.pbr_factor.w);
        }
        if (pbr_set(4u)) {
            rough = clamp(select(material.pbr_factor.y, rough * material.pbr_factor.y, material.pbr.z > 0.5), 0.03, 1.0);
        }
        if (pbr_set(2u)) {
            metal = clamp(select(material.pbr_factor.x, metal * material.pbr_factor.x, material.pbr.w > 0.5), 0.0, 1.0);
            f0 = mix(vec3<f32>(0.04), albedo, metal);
        }
    }
    // rain: roads with [moisture] turn dark and smooth, everything outside a little glossier
    // (not under snow: a snowy road took the rain's gloss and the snow on it shone like
    // plastic in every headlight)
    let dry_snow = 1.0 - clamp(enh.weather.y, 0.0, 1.0);
    // A painted layer that opted in with `[wet]` (extra.x 1.5) wets only where its
    // brush mask laid down the road; `[moisture]` paint keeps its former whole film.
    let paint_cover = select(1.0, tex.a, material.extra.x > 1.25 && mode > 1.5);
    let wet_soaked = select(camera.shadow.w * material.params2.z * paint_cover * rain_reach * dry_snow, 0.0, PANE || DRY || !WET);
    // (the lanes' wheel tracks: water stands in them, and they dry first - `rut_water`)
    var ruts = vec2<f32>(0.0);
    if (wet_soaked > 0.0 && !terrain && distance(in.world.xy, camera.cam_pos.xy) < 90.0) {
        // (by the road's wetness as the weather has it, as the spray takes it - `rut_water` in
        // omsi-scene's puddles.rs - not scaled by the surface's [moisture]: a road that takes
        // in less water still has the water standing in its ruts in a downpour)
        ruts = rut_water(in.world, lane_ruts(in.world.xy), camera.shadow.w * rain_reach * dry_snow);
    }
    let wet_road = select(wet_soaked * (1.0 - 0.6 * ruts.y), 0.0, DRY || !WET);
    let wet_any = select(camera.shadow.w * rain_reach * select(0.35, 0.0, glass) * dry_snow, 0.0, PANE || DRY || !WET);
    var puddle = 0.0;
    if (wet_road > 0.0) {
        albedo = albedo * mix(1.0, 0.5, wet_road);
        ambient_albedo = ambient_albedo * mix(1.0, 0.5, wet_road);
        rough = mix(rough, 0.12, wet_road);
        f0 = mix(f0, vec3<f32>(0.02), wet_road);
        // Puddles: standing water pools in low, flat spots rather than spreading evenly
        // over the whole carriageway the way the sheen above does. A world-space mask at a
        // frequency of its own (unrelated to the road's detail noise, so the two do not
        // look tied together) picks out patches that grow with the wetness and vanish again
        // as the road dries; a puddle goes glass-flat and mirrors what is above it. While it
        // is actually raining rather than merely wet, and never while it is snow settling
        // instead (`enh.weather.z` is fed by any precipitation, `.y` singles snow back out),
        // concentric rings cross a puddle where drops land, fading as they widen - the other
        // half of the wheel splashes in `puddles.rs`.
        let pattern_xy = world_pattern_xy(in.world);
        // (the pools: see `road_puddle_coverage`, shared with the classic picture)
        puddle = max(road_puddle_coverage(in.world, n, wet_soaked), ruts.x * smoothstep(0.75, 0.95, n.z));
        if (puddle > 0.001) {
            // A drop is a few millimetres across and its ring dies away within a hand's
            // breadth, so the shared ripple grid is 12.5 cm wide and a ring grows
            // to RIPPLE_MAX of a cell, about 5 cm: at 2 m cells with rings a metre and a half
            // across, every drop looked like a puddle of its own. Cells run at their own pace
            // and only some of them carry a drop at a time, so the surface reads as many small
            // impacts rather than one pulsing pattern.
            let raining = enh.weather.z * (1.0 - enh.weather.y);
            // (faded out where the pixel is wider than half a ring's wave: past a few
            // metres they only made the water shimmer)
            let ripple_fp = max(length(dpdx(in.world)), length(dpdy(in.world)));
            let ripple = puddle_ripple_seen(pattern_xy, camera.post.y, raining, puddle, ripple_fp);
            // Standing water hides most of the fine asphalt grain. Keep dry and damp
            // asphalt's detail, but let the reflected image read across a filled pool.
            albedo = albedo * (1.0 - 0.35 * puddle) / mix(1.0, detail_factor, puddle * 0.8);
            ambient_albedo = ambient_albedo * (1.0 - 0.35 * puddle) / mix(1.0, detail_factor, puddle * 0.8);
            rough = clamp(mix(rough, 0.03, puddle) - ripple.z * 0.12, 0.02, 1.0);
            f0 = mix(f0, vec3<f32>(enh.debug.y), puddle);
            n = normalize(mix(n, geo_n, puddle) + vec3<f32>(ripple.xy, 0.0));
        }
    } else if (wet_any > 0.0) {
        // a vehicle's body: the drops its paint beads the rain into and the ones that run
        // down it (`vehicle_drops`, worked out above), faded out from 15 to 25 m
        if (drops.cover > 0.0 && !is_mirror && !glass && !thin) {
            let k = drops.cover * (1.0 - smoothstep(15.0, 25.0, dist));
            n = normalize(mix(n, drops.n, k));
            rough = mix(rough, 0.02, k);
        }
        // (a body's paint wears a film of water as smooth as glass: the street and the sky
        // mirror in a wet bus as sharply as in its windows)
        // (Lagarde's wet surfaces: the water stands on what faces up and runs off a wall,
        // so a wall only darkens where a ledge or a step goes glossy)
        let up = smoothstep(0.1, 0.9, geo_n.z);
        // (the rougher, the more porous - soil, plaster, unglazed stone - and the more water
        // it takes in; a smooth, sealed surface keeps its colour under the film)
        let porous = smoothstep(0.25, 0.7, rough);
        if (!terrain) {
            rough = mix(rough, select(mix(rough * 0.75, min(rough, 0.2), up), min(rough, 0.04), reflective_env), select(wet_any, min(wet_any * 2.6, 1.0), reflective_env));
        }
        // Soaked by the rain, a porous surface - soil, a paving stone, plaster, bark -
        // turns darker and deeper in colour: the light that enters the water film and is
        // scattered back by the surface under it is partly reflected down again at the
        // film's top (total internal reflection), and meets the surface once more, which
        // absorbs a share of it each time (Lekner and Dorf, "Why some things are darker
        // when wet", Applied Optics 1988). Painted metal, glass and leaves shed the water.
        let soak = camera.shadow.w * rain_reach * dry_snow * select(0.75, 1.0, terrain) * mix(0.3, 1.0, porous)
            * mix(0.45, 1.0, clamp(n.z, 0.0, 1.0)) * select(1.0, 0.0, reflective_env || glass || is_water || thin || metal > 0.5);
        albedo = mix(albedo, wet_albedo(albedo), soak);
        ambient_albedo = mix(ambient_albedo, wet_albedo(ambient_albedo), soak);
    }
    // snow lies on what faces up
    // (not on a shadow blob: whitened, it lit the snow under the bus instead of shading it)
    // (nor on a texture that is the season's snow picture, which shows the map's own snow
    // as OMSI 2 does: see the vanilla shader, #879)
    let snow_ok = outside * select(1.0, 0.0, in.params2.w > 1.5 || material.ambient.w > 0.5);
    // a carriageway under snow that builds up: its own cover, ruts and tracks (road_snow.wgsl)
    let carriageway = !DRY && SNOW && !terrain && material.params2.z > 0.0 && road_snow_dynamic();
    var rs = vec3<f32>(0.0);
    if (carriageway && snow_ok > 0.0) {
        rs = road_snow(in.world);
    }
    // a vehicle's part: the snow its own roof has gathered, where that is kept (another
    // player's bus keeps the weather's)
    let vehicle = !DRY && SNOW && vehicle_snow_kept(in.params2.w);
    var on_vehicle = 0.0;
    if (vehicle && snow_ok > 0.0) {
        on_vehicle = vehicle_snow(in.params2.w, in.local);
    }
    let snow = select(select(select(enh.weather.y, rs.x, carriageway), on_vehicle, vehicle) * snow_ok, 0.0, DRY || !SNOW);
    if (rs.y > 0.0) {
        // the slush in the ruts and the tracks: wet and grey, darker than the snow, glossy
        let slush = rs.y * snow_ok;
        albedo = mix(albedo, albedo * 0.55 + vec3<f32>(0.08), slush);
        ambient_albedo = mix(ambient_albedo, ambient_albedo * 0.55 + vec3<f32>(0.08), slush);
        rough = mix(rough, 0.35, slush);
    }
    if (snow > 0.0) {
        let up = clamp(n.z, 0.0, 1.0);
        let ground = select(0.0, 1.0, terrain || material.params2.z > 0.0);
        // (a road kept clear - "snow on road" off - stays asphalt: whitened, it turned the
        // roads white exactly when the weather says they are cleared, #1362; built-up snow
        // brings its own cover)
        let cleared = select(1.0, 0.0, !carriageway && camera.post.z > 0.5 && !terrain && material.params2.z > 0.0);
        // (a vehicle's gathered snow lies thick enough to hide the paint)
        let cover = min(cleared * snow * clamp(max(ground, smoothstep(0.78, 0.95, up) * 0.8), 0.0, 1.0) * select(0.55 + 0.35 * tex.a, 1.2, vehicle), 1.0);
        albedo = mix(albedo, vec3<f32>(0.82, 0.84, 0.88), cover);
        ambient_albedo = mix(ambient_albedo, vec3<f32>(0.82, 0.84, 0.88), cover);
        // fresh snow is all but matte: it scatters the light and shows no highlight
        rough = mix(rough, 0.95, cover);
        f0 = mix(f0, vec3<f32>(0.02), cover);
        metal = metal * (1.0 - cover);
    }
    // the road dirt on a vehicle's outside (#1386, `road_dirt`): over the paint and the glass,
    // matt where dry, glossy while wet; a pane dirtied loses its view through it
    // (not on a slot marked `[matl_nodirt]`: material.params2.w's bit 32)
    if (DIRT && enh.dirt_n.x > 0.5 && in.params2.w < -500.0 && !terrain && (u32(material.params2.w + 0.5) & 32u) == 0u) {
        dirt_wet = 0.0;
        var dirt = vec4<f32>(0.0);
        // (none in the cabin, which a door leaf with its normals inside out passes for)
        if (glass || outside > 0.0 || dot(n, v) < -0.15) {
            dirt = road_dirt(in.world, n, glass);
        }
        if (dirt.a > 0.0 && (u32(material.params2.w + 0.5) & 128u) == 0u && (PANE || !is_snow_pane())) {
            albedo = mix(albedo, dirt.rgb, dirt.a);
            ambient_albedo = mix(ambient_albedo, dirt.rgb, dirt.a);
            rough = mix(rough, clamp(dirt_rough, 0.2, 1.0), dirt.a);
            f0 = mix(f0, vec3<f32>(0.03), dirt.a);
            metal = metal * (1.0 - dirt.a);
            if (glass) {
                alpha = mix(alpha, 1.0, dirt.a * 0.85);
            } else {
                outside = 1.0;
            }
        }
        // Wet rain film and droplet beading over all exterior non-glass vehicle surfaces
        // (paint, metal, mirrors, wheel rims; #3780).
        if (dirt_wet > 0.0 && !glass) {
            let drop_uv = vec2<f32>(in.world.x + in.world.y * 0.7, in.world.z + in.world.y * 0.3);
            let beads = vnoise_f(drop_uv, 28.0, vec2<f32>(4.1, 7.3)) * 0.6
                + vnoise_f(drop_uv, 64.0, vec2<f32>(1.9, 5.7)) * 0.4;
            let wet_sheen = dirt_wet * smoothstep(-0.35, 0.25, n.z);
            let wet_rough = mix(0.18, 0.06, smoothstep(0.55, 0.8, beads));
            albedo = albedo * mix(1.0, 0.88, wet_sheen * (1.0 - metal) * 0.5);
            ambient_albedo = ambient_albedo * mix(1.0, 0.88, wet_sheen * (1.0 - metal) * 0.5);
            rough = mix(rough, min(rough, wet_rough), wet_sheen * 0.85);
        }
    }
    // specular antialiasing: where the normal turns quickly across a pixel (a low-poly
    // bonnet close up, a curved body far away) the surface cannot reflect sharper than that
    // spread, or the interpolated normals show as bands in a mirror-like finish
    if (DAYLIGHT || LAMPS) {
        if (reflective_env && !glass) {
            let dndx = dpdx(n);
            let dndy = dpdy(n);
            let spread = min((dot(dndx, dndx) + dot(dndy, dndy)) * 2.0, 0.4);
            rough = sqrt(min(rough * rough + spread, 1.0));
        } else if (!thin && !glass) {
            rough = rough_aa(rough, n);
        }
    }
    // --- the sun and the moon: their shadow filter runs first, while few values are kept over it
    let s = camera.sun_dir.xyz;
    let nl = dot(n, s);
    let beam = sun_beam_share();
    var cloud = 1.0;
    if (enh.lights.w > 0.0 && ((max(enh.sun.r, enh.sun.g) > 1e-5 && (nl > 0.0 || thin)) || beam < 0.999)) {
        cloud = cloud_shadow_ratio(in.world);
    }
    var direct = vec3<f32>(0.0);
    let sunlit = DAYLIGHT && enh.lights.w > 0.0 && max(enh.sun.r, enh.sun.g) > 1e-5 && (nl > 0.0 || thin);
    let em = enh.moon_light.rgb;
    let nlm = dot(n, enh.moon.xyz);
    let moonlit = max(em.r, em.g) > 1e-9 && (nlm > 0.0 || thin);
    // (the maps are drawn along the sun or along the moon: one filter for both)
    var soft = 1.0;
    if (DAYLIGHT && ((sunlit && !(glass && nl > 0.0)) || (moonlit && enh.moon_light.w > 0.5))) {
        if (PANE) {
            soft = sun_shadow_hard(in.world, n);
        } else {
            soft = sun_shadow_soft(in.world, n, thin);
        }
    }
    // Apply the user control once to probe, local bounce and traced reflections.
    let env_share = select(1.0, camera.cam_pos.w, reflective_env || glass);
    var sf: Surface;
    // Translucent panes transmit light through their alpha blend. Lighting their full tint
    // as diffuse paint adds a grey veil, especially where a bus models both faces of the
    // glass. Fade the diffuse response with opacity so solid markings retain their colour.
    var diffuse_share = (1.0 - metal) * select(1.0, alpha, glass);
    if (window > 0.0) {
        diffuse_share = diffuse_share * mix(1.0, alpha, window);
    }
    sf.albedo = albedo * diffuse_share;
    ambient_albedo = ambient_albedo * diffuse_share;
    sf.f0 = f0;
    sf.rough = rough;
    let nv = clamp(mix(face_v, dot(n, v), face_w), 1e-4, 1.0);
    // the specular reflectance over the hemisphere, its multiple scattering included: one
    // minus it is the share the diffuse part gets, so a surface never sends out more than falls
    // on it (and a rough metal is not darker than its colour)
    var dfg = vec2<f32>(0.0);
    var spec_e = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    if (!thin) {
        dfg = dfg_ab(rough, nv);
        spec_e = spec_ms_ab(f0, dfg);
    }
    sf.kd = vec3<f32>(1.0) - spec_e.rgb;
    sf.comp = spec_e.w;
    // (how wide a patch of the surface the pixel covers, m: see `relief_masking`)
    var relief_dx = vec3<f32>(0.0);
    var relief_dy = vec3<f32>(0.0);
    if (DAYLIGHT && !glass && !reflective_env && !is_water && !thin) {
        relief_dx = dpdx(in.world);
        relief_dy = dpdy(in.world);
    }
    // The same depth-aware traced sample feeds the sun, AO and the debug view. Repeating
    // rt_at here and inside ao_gi_at overflowed the optimizer's stack in the DX12 FXC
    // fallback (used when dxcompiler.dll cannot be loaded); DXC compiles either form.
    // Read it once after the early material returns, with the same taps and their order,
    // so that the fallback can compile fs_enhanced too.
    let surface_rt = rt_at(in.clip.xy, in.world);
    // --- the sun
    if (sunlit) {
        var shadow = 0.0;
        // (Enhanced+ without a traced shadow for the surface: the far map's as well, below -
        // one call of it for both cases: two, each inlined, made the scene shader too big for
        // Apple's M4 compiler, whose service crashed on every scene pipeline)
        var far = false;
        if (glass && nl > 0.0) {
            // a pane lets nearly all of it through: the sun on it is its glint, for which one
            // compare says enough (the soft filter over a cab's windscreen, doors and side
            // windows was a millisecond of the frame)
            shadow = sun_shadow_hard(in.world, n);
            far = RT_ON && camera.clouds.w > 1.5;
        } else if (!PANE && (nl > 0.0 || thin)) {
            // Enhanced+: the traced shadow where there is one for this surface
            // (whose cut-out leaves and fences the shadow map holds alone: see `render_inner`)
            let traced = surface_rt;
            shadow = soft;
            if (RT_ON && traced.w > 0.5 && traced.z >= 0.0) {
                shadow = shadow * traced.z;
            } else {
                far = RT_ON && camera.clouds.w > 1.5 && traced.w < 0.5;
            }
        }
        if (RT_ON && far) {
            shadow = shadow * sun_shadow_far(in.world, n);
        }
        // (only the beam casts the shadow: what the clouds scatter of it is the sky's, below)
        let e_sun = enh.sun.rgb * (shadow * cloud * beam);
        if (thin) {
            // foliage: a crown of leaves facing every way, whose normals OMSI points up
            // only to light it evenly - lit by the sun from any side (the shadow map
            // darkens its far side), a little through the leaves as well. A crown is
            // hundreds of leaves at every angle: on average about half of the sun falls on
            // them square on, whatever the sun's height (with the up-pointing normals alone a
            // low sun left every tree dull and dark while the walls beside it glowed). Seen
            // against the sun a leaf glows with what comes through it - yellow-green, the
            // light having passed the leaf's colour twice.
            let through = pow(clamp(dot(-v, s), 0.0, 1.0), 3.0);
            let leaf = sf.albedo / PI;
            // (a tree's normals point out of its crown: its far side keeps what the leaves pass on)
            let tree = is_tree_crown();
            let facing = select(0.42 + 0.3 * max(nl, 0.0) + 0.08 * max(-nl, 0.0), 0.14 + 0.58 * pow(0.5 + 0.5 * nl, 1.5), tree);
            let crown_light = leaf * facing
                + leaf * min(sf.albedo * 2.2, vec3<f32>(1.0)) * through * 0.45;
            // A cut-out whose normal lies level is no crown: a fence, a bridge's railing,
            // mapped once per side with the normals turned round. Its normal says which way
            // it faces and the sun lights that side alone, as Omsi.exe's N.L does - lit from
            // every side, the side turned away from the sun glowed in it (#2687).
            direct = e_sun * mix(leaf * max(nl, 0.0), crown_light, crown_share(n));
            if (tree) {
                // (what the leaves on the sun's side let through, tinted by them)
                direct = direct + enh.sun.rgb * ((1.0 - shadow) * cloud * beam * select(0.08, 0.2, is_tree_card())) * leaf
                    * (sf.albedo / max(max(sf.albedo.r, max(sf.albedo.g, sf.albedo.b)), 1e-3));
            }
        } else if (nl > 0.0) {
            // the sun is a disc, not a point: no highlight sharper than it
            let a = max(rough * rough, 0.012);
            let h = normalize(s + v);
            var spec = d_ggx(max(dot(n, h), 0.0), a) * v_smith(nv, nl, a) * f_schlick(f0, dot(v, h));
            // (a rough, unpolished surface's own relief hides its glint from a low sun: see
            // `relief_masking`; glass, paint, chrome, water and a wet film keep theirs)
            if (!glass && !reflective_env && !is_water && metal < 0.5) {
                let relief_footprint = length(relief_dx) + length(relief_dy);
                spec = spec * relief_masking(nl, nv, rough, relief_footprint);
            }
            // Optional road glare: only the specular sun highlight on terrain or roads.
            // Diffuse sunlight, wet reflections and vehicle paint remain unchanged.
            if ((terrain || material.params2.z > 0.0) && !is_water) {
                spec = spec * camera.lod.z;
            }
            spec = select(spec, vec3<f32>(0.0), dot(geo_n, v) < 0.0 && !is_water);
            direct = e_sun * nl * (sf.albedo / PI * sf.kd + spec * sf.comp);
        }
    }
    // --- the moon: by night a directional light as the sun is, with its shadow when the
    // maps are drawn along it
    if (moonlit) {
        let ms = select(1.0, soft, DAYLIGHT && enh.moon_light.w > 0.5);
        let leaf = sf.albedo / PI;
        if (thin) {
            direct = direct + em * ms * leaf * mix(max(nlm, 0.0), 0.42 + 0.3 * max(nlm, 0.0), crown_share(n));
        } else {
            direct = direct + em * ms * nlm * leaf;
        }
    }
    // --- sky and ground
    var ao = 1.0;
    let screen_ao = camera.clouds.w > 0.5 && !capture;
    var bounce = vec3<f32>(0.0);
    if (screen_ao) {
//VK         if (!glass && mode <= 1.5) {
//VK             let ag = ao_and_bounce_at_z(in.clip.xy, 1.0 / max(in.clip.w, 1e-6), surface_rt);
//VK             ao = ag.x;
//VK             bounce = ag.yzw;
//VK         }
//DX         let ag = ao_gi_at(in.clip.xy, in.world, surface_rt);
//DX         ao = ag.x;
//DX         bounce = ag.yzw;
    }
    // AO is generated from the opaque depth buffer.  A transparent bus pane therefore
    // samples the seats/dashboard behind it and makes their dark outlines crawl across the
    // glass as the camera moves.  The pane has its own transmission/reflection path; it must
    // not inherit occlusion belonging to geometry on the far side of the window.
    // (nor any other blended surface: a van's translucent door showed the shade of what
    // stood behind it)
    if (glass || mode > 1.5) {
        ao = 1.0;
    }
    ao = ao * pbr_ao;
    let fr = f_schlick(f0, nv);
    // inside the player's vehicle the light comes in through the windows and off the
    // cabin's own walls: less of it, and neither as blue nor as directional as the sky's
    var in_cab = 1.0 - outside;
    // (`in_cab` takes in the seats and bonnets of every vehicle, the windows are the player's)
    let cab_p = fn_box_local(in.world);
    let own_cab = in_cab > 0.5 && camera.inside_c.w > 0.5
        && all(abs(cab_p) < camera.inside_b.yzw + vec3<f32>(0.3, 0.3, 0.6));
    // an articulated bus's rear section: a saloon like the front one
    // (a call of its own below: one call with the box picked here cost a rigid bus 2 ms a frame)
    var rear_cab = false;
    if (camera.inside2_c.w > 0.5) {
        rear_cab = !own_cab && rear_section_open(in.world, n, in.params2.w) < 0.5;
        if (rear_cab) {
            in_cab = 1.0;
        }
    }
    // The cab's light is dim already, in the player's by its windows (`window_light`), elsewhere
    // evenly; the screen-space occlusion in full on top of it went black in the hollow under the
    // windscreen - the steering wheel and the dashboard stood dark beside a brightly lit cash
    // desk. Inside the cab it is taken at a part of its strength.
    ao = mix(ao, 1.0 - (1.0 - ao) * select(0.35, 0.6, own_cab || rear_cab), in_cab);
    let avg_e = enh.fog_color.rgb * (PI / 0.9);
    let cab_e = vec3<f32>(dot(avg_e, vec3<f32>(0.2126, 0.7152, 0.0722))) * vec3<f32>(1.0, 0.98, 0.95);
    // (the sun the clouds scatter: shadowless, a light of the sky's kind)
    var sky_e = vec3<f32>(0.0);
    var in_e = vec3<f32>(0.0);
    if (own_cab) {
        in_e = cab_e * CAB_BOUNCE + window_light(cab_p, n, camera.inside_a.w, camera.inside_b);
    } else if (rear_cab) {
        let d = in.world - camera.inside2_a.xyz;
        let sh = camera.inside2_a.w;
        let ch = camera.inside2_b.x;
        let p = vec3<f32>(d.x * ch - d.y * sh, d.x * sh + d.y * ch, d.z) - camera.inside2_c.xyz;
        in_e = cab_e * CAB_BOUNCE + window_light(p, n, sh, camera.inside2_b);
    } else {
        sky_e = sh_irradiance(n);
        if (DAYLIGHT && beam < 0.999 && enh.lights.w > 0.0) {
            sky_e = sky_e + sun_scattered(n, enh.sun.rgb * cloud * (1.0 - beam));
        }
        in_e = mix(sky_e, cab_e * CAB_AMBIENT, 0.6 * in_cab);
    }
    var ao_b = vec3<f32>(1.0);
    if (ao < 0.9999) {
        ao_b = ao_bounce(ao, ambient_albedo);
    }
    var e_amb = in_e * ao_b
        + flash_irradiance(n) * ao * (1.0 - 0.7 * in_cab);
    // Experimental (`rt_gi`, camera.clouds.w 3): the traced global illumination in place of
    // the guesses above. The sky lights the point as far as its rays saw it (within 40 m, not
    // only the occlusion's two: under a bridge, in a narrow street), and the light the
    // surfaces round it send back - the sun, the sky, the lamps and the unlit glow on them,
    // one bounce - takes the place of the multi-bounce fit's brightening. Inside the cab the
    // even cabin light keeps a smaller share: the rays bring in what the windows let in.
    var gi = vec4<f32>(0.0, 0.0, 0.0, -1.0);
    if (RT_ON && screen_ao && camera.clouds.w > 2.5 && !(glass || mode > 1.5)) {
        gi = gi_at(in.clip.xy, in.world);
        if (gi.a >= 0.0) {
            if (own_cab || rear_cab) {
                sky_e = sh_irradiance(n);
                if (DAYLIGHT && beam < 0.999 && enh.lights.w > 0.0) {
                    sky_e = sky_e + sun_scattered(n, enh.sun.rgb * cloud * (1.0 - beam));
                }
            }
            // Modulate bounced irradiance by its L1 SH dominant direction so normal maps and
            // smooth vertex normals catch directional bounce light while keeping flat surfaces exact.
            let dir_k = select(1.0, clamp((0.5 + 0.5 * dot(gi_dir_val.xyz, n)) / max(gi_dir_val.w, 0.25), 0.25, 2.0), gi_dir_val.w > 0.0);
            let sky_occ = min(ao, gi.a * pbr_ao);
            e_amb = mix(sky_e * sky_occ, cab_e * CAB_AMBIENT * ao, GI_CAB_SHARE * in_cab)
                + gi.rgb * dir_k * pbr_ao + flash_irradiance(n) * ao * (1.0 - 0.7 * in_cab);
        }
    }
    e_amb = e_amb + bounce * mix(1.0, ao, 0.5) * (1.0 - in_cab);
    var ambient = e_amb * ambient_albedo / PI * (vec3<f32>(1.0) - spec_e.rgb * env_share);
    // --- reflections: the sky probe, as sharp as the surface is smooth
    let near_body = near_player_vehicle(in.world);
    let near_own_cab = near_body * inside_vehicle(camera.cam_pos.xyz);
    let cab_view = max(in_cab, near_own_cab);
    let own_pane = select(0.0, near_own_cab, glass);
    let wet_only = !(reflective_env || glass || is_water || (RICH && !PANE && pbr_reflective() && !terrain));
    let refl_rough = select(rough, max(rough, mix(0.2, 0.16, puddle)), wet_only);
    let wet_share = select(1.0, mix(0.6, 1.0, puddle), wet_only);
    let reflects = !thin;
    // Player-bus glass viewed from inside the cab zeroes its reflection in `glass_reflection`,
    // so skip the probe fetch, horizon occlusion, and reflection math unless debugging.
    let compute_refl = reflects && (DEBUG_ENHANCED || !(glass && own_pane > 0.5));
    let env_dx = dpdx(in.env_uv);
    let env_dy = dpdy(in.env_uv);
    var open = 0.0;
    var horizon = 1.0;
    var spec_occ = 1.0;
    var refl_f = vec3<f32>(0.0);
    var reflection = vec3<f32>(0.0);
    if (compute_refl) {
        var refl_n = n;
        var bend_n = geo_n;
        if (reflective_env && !glass && !terrain && face_w < 0.9999) {
            refl_n = normalize(mix(face_n, n, face_w));
            bend_n = normalize(mix(face_n, geo_n, face_w));
        }
        var r = reflect(-v, refl_n);
        horizon = horizon_occlusion(r, bend_n);
        // a reflection pointing into the surface would show the probe's ground: bend it up
        let below = dot(r, bend_n);
        if (below < 0.0) {
            r = normalize(r - bend_n * below * 1.02);
        }
        let lod = refl_rough * (enh.lights.x - 1.0);
        var env = vec3<f32>(0.0);
        if (refl_rough >= 0.88 && metal < 0.05) {
            env = sh_irradiance(r) / PI;
        } else {
            env = textureSampleLevel(t_probe, s_lin, to_cube(r), lod).rgb * enh.fog_color.w;
        }
        // the probe holds only the sky: in a street the low sky is hidden behind houses and
        // trees, which reflect about as much light as a quarter-white wall (without this every
        // surface wore a milky sheen of the bright horizon, strongest against a low sun)
        let surround = enh.fog_color.rgb * (0.25 / 0.9);
        open = smoothstep(-0.05, 0.35, r.z);
        env = mix(surround, env, mix(open, 1.0, select(0.25, 0.5, reflective_env && !((glass || window > 0.5) && probe_only))));
        // the cabin reflects the cabin, not the sky - and so does the bus's own glass seen
        // from the driver's seat.
        // A pane is the boundary between the cabin and the outside. Mixing the cabin
        // irradiance into its reflection made every windscreen look like a pale grey sheet
        // from the driver's seat; the interior is already behind the alpha-blended pane.
        let cabin_reflection = select(0.85, 0.0, glass);
        env = mix(env, cab_e * 0.35 / PI, cabin_reflection * cab_view);
        if (reflective_env) {
            var bump_uv = vec2<f32>(0.0);
            if (!PANE && material.bump.y > 0.5) {
                bump_uv = bump_offset(duv);
            }
            let band = 1.0 - smoothstep(0.25, 0.7, abs(r.z));
            // Only a smooth surface mirrors the photo; a satin one a quarter of its contrast.
            // (A car's bonnet is a handful of triangles: the photo's mip level by its footprint
            // below keeps its trees from turning into contour lines across it close up.)
            let sharpness = 1.0 - smoothstep(0.05, 0.25, rough);
            // ... and only as far as the reflection is of the outside at all: the driver's own
            // windscreen reflects the cab, and the photo's trees drawn over that stood as
            // contour lines across everything seen through it (a car's bonnet close up)
            let outside_env = 1.0 - cab_view;
            // ... and not in a fog: there is nothing sharp out there to mirror. The photo's
            // trees stood as flat grey silhouettes on every pane in fog, in front of the real
            // (fogged) trees behind the glass - outlines of trees that are not there
            let clear_air = exp(-enh.fog.x * 150.0);
            let photo_w = band * mix(0.25, 1.0, sharpness) * outside_env * clear_air * enh.debug.z;
            if (photo_w > 1e-4) {
                var env_uv = in.env_uv;
                if (glass) {
                    let az = atan2(r.y, r.x);
                    env_uv = vec2<f32>(0.5 + 0.3 * sin(az), 0.5 + 0.45 * clamp(r.z, -1.0, 1.0));
                }
                env_uv = env_uv + bump_uv;
                // (with the mip level its footprint needs on top of the blur: a fixed level showed
                // the photo's trees as contour lines across a car's curved bonnet close up, and
                // paint takes it as blurred as the vanilla path does)
                let env_scale = exp2(max(rough * 16.0, select(2.0, 0.0, glass)));
                let photo = textureSampleGrad(t_env, s_ao, env_uv, env_dx * env_scale, env_dy * env_scale).rgb;
                let photo_avg = textureSampleLevel(t_env, s_ao, vec2<f32>(0.5, 0.5), 12.0).rgb;
                let lum_avg = max(dot(photo_avg, vec3<f32>(0.2126, 0.7152, 0.0722)), 0.02);
                let ratio = clamp(photo / lum_avg, vec3<f32>(0.12), vec3<f32>(select(3.5, 1.0, (glass || window > 0.5) && probe_only)));
                env = env * mix(vec3<f32>(1.0), ratio, photo_w);
            }
        }
        // what the SSAO darkens, it also keeps reflections out of
        if (ao < 1.0) {
            spec_occ = clamp(pow(nv + ao, exp2(-16.0 * rough - 1.0)) - 1.0 + ao, 0.0, 1.0);
        }
        refl_f = spec_e.rgb * spec_occ * horizon * select(1.0, mix(1.0, wet_share, wet_road), wet_only);
        if (RT_ON && gi.a >= 0.0) {
            refl_f = refl_f * mix(1.0, clamp(gi.a, 0.0, 1.0), smoothstep(0.15, 0.5, refl_rough));
        }
        if (glass) {
            refl_f = refl_f * (1.0 - 0.85 * own_pane);
        }
        refl_f = refl_f * env_share;
        reflection = env * refl_f;
    } else if (!reflects) {
        // (what reflects nothing keeps the light the Fresnel term took off its ambient above -
        // at a grazing angle that term is near 1, and the far road and ground went dark with
        // no reflection in its place, #374)
        ambient = e_amb * ambient_albedo / PI;
    }
    // (a PBR set's roughness or metalness map says how it reflects: the probe, as for an envmap)
    let pbr_reflects = RICH && !PANE && pbr_reflective() && !terrain;
    // Enhanced+: traced instead (rough surfaces keep the probe, which is as good as a
    // ray there): the windows, the chrome and the paint's clear coat mirror the real street
    // round them - the coat as sharply as the glass, where it is polished (`coat_rough`)
    // (a dry plain surface - plaster, plastic, a satin wall - is traced up to a lesser
    // roughness: its few per cent of a blurred street are as good from the probe, and the rays
    // are spent where the reflection is seen; between the two the traced one fades in)
    let trace_top = select(0.75, 0.5, wet_only && wet_road <= 0.0);
    let trace_k = 1.0 - smoothstep(trace_top - 0.15, trace_top, refl_rough);
    // (not the player's own panes seen from inside: their faint reflection of the cab is the
    // glass's own, and the street behind them - a wet road through the windscreen - keeps
    // its traced one, see below)
    let traced = RT_ON && camera.clouds.w > 1.5 && reflects && trace_k > 0.0 && !capture && !(glass && own_pane > 0.5);
    if (traced) {
        var w = dot(refl_f, vec3<f32>(0.2126, 0.7152, 0.0722)) * aer.a * trace_k;
        if (glass) {
            // A pane mirrors what the rays find as glass does: 4 % at the normal, Fresnel's
            // rise towards grazing (a tinted one a little more against what little comes
            // through it). The share above is the vanilla picture's, which lays a dim photo
            // over the pane; the traced street at that share - a fifth to a half - turned
            // every window into a mirror of the bright sky.
            let f0_glass = vec3<f32>(mix(0.04, 0.07, clamp(alpha * 1.5, 0.0, 1.0)));
            w = dot(spec_ms(f0_glass, rough, nv).rgb, vec3<f32>(0.2126, 0.7152, 0.0722)) * spec_occ * horizon * env_share * aer.a * trace_k;
            w = w * smoothstep(0.0, 0.05, alpha);
        } else if (mode > 1.5) {
            // (a blended layer reflects only where it is there: a painted ground's brush mask)
            w = w * clamp(alpha, 0.0, 1.0);
        }
        let rough_t = refl_rough;
        if (w > 0.002) {
            reflection = reflection * (1.0 - trace_k);
            rt_gbuf = vec4<f32>(n * w, w);
            rt_aux = vec4<f32>(dist * w, rough_t * w, 0.0, w);
            if (glass) {
                // A pane takes the pixel's surface over (coverage 1, its weight in the
                // normal's length, rt_reflect.wgsl): blended over the seats behind it by its
                // own few per cent, the saloon's surfaces had weighed nine tenths - the rays
                // left from a point between the pane and the seats along a normal halfway
                // between theirs, and the window wore white blotches of the sky with the
                // seats' outlines.
                rt_gbuf = vec4<f32>(n * w, 1.0);
                rt_aux = vec4<f32>(dist, rough_t, 0.0, 1.0);
            }
        }
    }
    // The later screen-space pass replaces only this fraction of the sky reflection.
    // A miss adds zero, so the existing sky, Fresnel and fog stay the fallback. Colour
    // and coverage are resolved together, including terrain painting and glass over roads.
    if (!glass && !reflective_env) {
        // (a pool mirrors by its Fresnel term and its share of the road; so does the sheen of a wet
        // road, at the Fresnel term of water a little under full - the lamps' and the cars'
        // streaks down a wet street at night, which come from the light's own brightness and so
        // need no more than that share - and still water as a whole)
        let fx = 1.0 - clamp(nv, 0.0, 1.0);
        let fx2 = fx * fx;
        let fresnel = 0.02 + 0.98 * (fx2 * fx2 * fx);
        let pool = puddle * (f0.g * dfg.x + dfg.y) * select(wet_road, 1.0, pbr_reflects) * wet_share * aer.a;
        let sheen = select(0.8 * smoothstep(0.55, 0.95, wet_road), 1.0, is_water) * fresnel * aer.a;
        let weight = clamp(max(pool, sheen), 0.0, 1.0);
        *puddle_weight = vec2<f32>(weight, weight * spec_occ);
    }
    // A material's own emissive colour ([matl_allcolor], an .x's emissive) is the texture at
    // full brightness in Omsi.exe: shown at the screen's white, not scaled with the eye's
    // night adaptation - a texture lit that way by [matl_allcolor] glared at several times
    // white at night (#1228, #1236). (The night maps of lit windows keep their light.)
    // (not a pane's: glass gives off no light of its own, see `sf_lit`)
    let painted = select(1.0, smoothstep(0.6, 0.95, alpha), glass);
    var emit = tex.rgb * material.emissive.rgb * (clamp(enh.exposure.z * 2.0, 0.8, 1.0) * painted);
    // (the tile light map on the splines and [LightMapMapping] objects is the vanilla
    // path's: here the map's lamps light them, tinted from that map, as they light every
    // other surface - added on top it lit the roads twice, with a hard edge where a road
    // met a square that is an object)
    if (!PANE && material.extra.w > 0.5) {
        let switched = material.extra.w > 1.5;
        var night = 1.0;
        if (!switched) {
            night = rain_lit_windows(in.local);
        }
        // (a switched one is the display's own state: not dimmed with the instance's night
        // lighting, which is 0 by day and left the Procity's pressure screen black)
        let nm = night_sample.rgb * night * select(clamp(in.params2.y, 0.0, 1.0), 1.0, switched);
        // (The ground gets no light from the tile's light map here: it is the lamps' pools as
        // OMSI bakes them, a `[maplight]`'s colour times (radius / distance)^2 out to sixteen
        // radii, taken through every wall and roof, with no shadow of anything and with a
        // tail past where the lamp itself reaches. The lamps are lights of their own in this
        // picture - the same inverse square, cut off where their reach ends, shadowed by the
        // maps of `LampShadow` - and what the map added three times over was a snow-covered
        // lawn in a courtyard lit orange by floodlights across a building, or the ground of a
        // whole street glowing with one lamp's tail.)
        if (!terrain) {
            // lit windows and signs; a switched lamp or display holds up against daylight
            // as the self-illuminated materials do
            // (a window lit from inside shows some 80 cd/mÂ² - a room's 300 lux off its
            // walls and through a curtain - an illuminated sign more: over the dark street
            // round it, a little over the screen's white, so that it keeps its colour)
            let lit = select(min(enh.exposure.z * 3.6, 1.2), mix(max(enh.exposure.z * 2.0, 0.8), 0.8, near_own_cab * (1.0 - outside)), switched);
            emit = emit + nm * lit;
            // A night map lights a surface (a window, a sign), not an ordinary light map: mark
            // it for `post.wgsl`'s separate glow in the mask's g (0.50..0.89, the band the
            // screens', LEDs' and puddles' codes leave free), with the brightness kept for the
            // post pass to read back. It reads the marker only for the window's own view.
            if (material.flags.x < 0.5 && !glass) {
                *night_glow = clamp(dot(nm, vec3<f32>(0.299, 0.587, 0.114)) * lit * 1.5, 0.0, 1.0);
            }
        }
    }
    // --- the lamps, the cabin light and what glows by itself
    // ([nomaplighting] objects are not lit by the map's lamps; light-mapped roads are, with
    // the tile light map on top)
    // (no shadows inside the player's own vehicle, whose cab the depth hardly shows, nor in
    // the probe's capture)
    let film = select(vec3<f32>(0.0), vec3<f32>(wet_road, refl_rough, wet_share), wet_only && wet_road > 0.0);
    // A clear pane scatters nothing: what lights it shows only in what it mirrors (the
    // lamps' glints, the sky, the street) and in the little its tint takes from the daylight
    // through it. Lit as a grey Lambertian layer, every lamp and the cab's own lamps laid a
    // milky veil over the windows at night, over everything seen through them.
    // (paint and stickers on it, near opaque, are lit as the body is: black at night, #4882)
    var sf_lit = sf;
    sf_lit.albedo = sf.albedo * painted;
    if ((terrain || material.params2.z > 0.0) && !is_water) {
        sf_lit.f0 = sf_lit.f0 * camera.lod.z;
    }
    let map_lighting = !(material.params.y > 0.2 && material.params.y < 0.3);
    // (summed before the loops of the lamps: a value less that waits in a register)
    let lit = direct + ambient;
    let round_share = refl_f * ((1.0 - open) * (1.0 - cab_view));
    let reflect_ground = (reflective_env || glass) && !traced && max(round_share.r, max(round_share.g, round_share.b)) > 1e-5;
    let back_face = dot(geo_n, v) < 0.0 && !is_water;
    var lamps = vec3<f32>(0.0);
    if (LAMPS && !(glass && back_face && !reflect_ground)) {
        lamps = lamp_light(in.world, n, v, sf_lit, thin, !capture, film, back_face, map_lighting, reflect_ground);
    }
    // [interiorlight]: OMSI adds its lamps' light to the lit meshes whatever the daylight,
    // so a switched-on saloon is brighter by day as well and only stands out more at night.
    // Taken as a lamp against the daylight exposure it vanished by day altogether.
    // (in the picture's own terms, as the vanilla pass adds it: scaled with the metering it
    // grew with the night and whitened the saloon)
    // (the lamps' light does not reach into the gaps under the seats and round the
    // handrails either: without the ambient occlusion on it they glowed through there)
    // A sphere-mapped pane or body mirrors the street round it: at night that is lit by the
    // lamps, not by the sky the probe holds (dark then). The street's radiance under them
    // (`lamp_ground`) is laid into the reflection where it points at the street and the
    // walls: a bus's windows and paint under a street lamp show the lit street, the ones on
    // an unlit road stay dark. (Not through the photo's structure: its bright rows are the
    // day's sky, which the lamps do not light.)
    if (LAMPS && (reflective_env || glass) && !traced) {
        reflection = reflection + lamp_ground * round_share;
    }
    // (in the player's saloon: what its lamps' light meets on the way, see `cabin_visibility`)
    var cabin_vis = 1.0;
    // A clear pane has zero diffuse albedo and no cabin light-map contribution.
    // Displays still need the cabin visibility even if their lamp code is zero.
    let display_lightmap = material.params2.x > 0.5 && !terrain && material.emissive.w < -0.5 && material.emissive.w >= -1.5;
    var cabin_light = vec3<f32>(0.0);
    // (the snow on a pane lies outside: lit as a wall of the cabin it hid the road, #4965)
    let lamp_code = select(in.params2.z, 0.0, !PANE && is_snow_pane());
    if (painted > 0.0) {
        // (not on the walls of a rear section: there it cost 16 % of the frames at night)
        if (outside < 0.5 && camera.lamp_atlas.w > 0.5 && (lamp_code > 0.0 || display_lightmap)) {
            cabin_vis = cabin_visibility(in.world, n);
        }
        if (lamp_code > 0.0) {
            // Only the player's sections have boxes to tell the skin from the saloon.
            let skin = lamp_code >= 1.0 && in.params2.w < -500.0 && in_cab < 0.5
                && (near_body > 0.5 || (camera.inside2_c.w > 0.5
                    && all(abs(rear_box_local(in.world)) < camera.inside2_b.yzw + vec3<f32>(0.25))));
            cabin_light = interior_lamps_area(in.world, n, lamp_code, skin) * cabin_vis;
        }
    }
    let cabin = sf_lit.albedo * cabin_light * mix(1.0, ao, 0.85);
    var rgb = (lit + lamps) * pre + cabin;
    if (material.params2.x > 0.5 && !terrain && !glass && in.params2.x > 0.0) {
        // [matl_lightmap]: laid onto the light with ADDSMOOTH in Omsi.exe (see the vanilla
        // shader), so it adds what the surface's own light leaves: little by day, fully at
        // night, and less where the saloon lamps light the surface already. (As an emission
        // at 0.6 of the texture by day and on top of the lamps at night, a switched-on
        // cabin's light-mapped parts were flat white.)
        let lm = textureSampleBias(t_light, s_diffuse, buv, camera.lod.x).rgb * clamp(in.params2.x, 0.0, 1.0);
        if (material.emissive.w < -1.5) {
            let night = clamp(camera.sun_color.w, 0.0, 1.0);
            let left = (vec3<f32>(1.0) - clamp(cabin_light, vec3<f32>(0.0), vec3<f32>(1.0))) * (0.12 + 0.88 * night);
            emit = emit + tex.rgb * lm * left * max(enh.exposure.z * 2.0, 0.6);
        } else if (material.emissive.w < -0.5) {
            // A display's lamp lifts it to its texture's own colour by day as by night,
            // taking off what the day's and the saloon lamps' light already give (#2051).
            // Kept under the tone curve's knee, a white map cannot bleach its colours (#827).
            // (the lift is the saloon lamps' light: where their light does not reach for a
            // handrail or a seat standing in it, the map does not lift the surface either)
            emit = emit + max(display_level(tex.rgb) * enh.exposure.y - rgb, vec3<f32>(0.0)) * lm * cabin_vis;
        } else {
            // A light-mapped surface - a roller blind's illumination, a backlit panel - is
            // not a display: ADDSMOOTH adds only what its own light leaves. Giving it the
            // display's full lift made the stationary MAN SL200's band glow white (#3472).
            let night = clamp(camera.sun_color.w, 0.0, 1.0);
            let left = (vec3<f32>(1.0) - clamp(cabin_light, vec3<f32>(0.0), vec3<f32>(1.0))) * (0.12 + 0.88 * night);
            emit = emit + tex.rgb * lm * left * max(enh.exposure.z * 2.0, 0.6);
        }
    }
    if (!PANE && material.emissive.w < -1.5) {
        // an LED panel (see MaterialExtra::led): the lit dots - the alpha the `\S:n` script
        // texture carries, in the colour of the panel's own texture - are the panel's own
        // light, drawn as bright as the settings ask for (`Led glow`, 16 levels, 0 = off).
        // The glow takes them where it leaves every other screen out of its source
        // (`post.wgsl`) and blooms a halo around the panel. (Kept at their own brightness
        // however the metering treats the scene, as a display's text is.) Its light is its
        // white light map's, so it goes out with that map's variable (the busbar, the
        // lights) as the Omsi.exe stage does.
        let lm_gate = select(1.0, clamp(in.params2.x, 0.0, 1.0), material.params2.x > 0.5);
        // (in the cab - a dashboard's LCD lit by a white map reads as a panel - it dims at night;
        // not a page's destination sign (-3), which is read from the street through the windscreen)
        let cab_dim = select(1.0 - outside, 0.0, material.emissive.w < -2.5);
        // (`material.glow.y`: the share of it the modeller gives the panel, `[led_glow_effect]`)
        emit = emit + tex.rgb * enh.led.x * material.glow.y * alpha * lm_gate * max(enh.exposure.z * 2.0, 0.8) * mix(1.0, display_dim(1.0), cab_dim);
    } else if (!PANE && material.emissive.w < -0.5) {
        // a display's text (see MaterialExtra::display)
        emit = emit + tex.rgb * 0.35 * max(enh.exposure.z * 2.0, 0.8) * display_dim(1.0);
    }
    if (!PANE && material.glow.x > 0.0) {
        // [matl_glow] (see `matl_glow_light`): the material is its own light, drawn in HDR.
        // The classic picture does not know the keyword (`params2.x` is off, see
        // `add_material_extra`).
        emit = emit + matl_glow_light(buv, tex.rgb);
    }
    if (!PANE && material.emission.w > 0.5) {
        // [matl_emissive] (see `emission_light`); the classic picture does not draw it
        emit = emit + emission_light(buv, tex.rgb, in.params2.x, pre);
    }
    rgb = rgb + emit;
    if (DEBUG_ENHANCED && !PANE && enh.debug.x > 0.5) {
        // OMSI_DEBUG_ENHANCED: one term alone, as it lands on the screen
        let dm = i32(enh.debug.x);
        var dc = vec3<f32>(0.0);
        switch dm {
            case 1: {
                let tr = surface_rt;
                let sm = sun_shadow_soft(in.world, n, thin);
                dc = select(vec3<f32>(sm), vec3<f32>(tr.z * sm, tr.z * sm, tr.z * 0.6 + 0.4), tr.w > 0.5 && tr.z >= 0.0);
            }
            case 2: { dc = vec3<f32>(ao); }
            case 3: { dc = n * 0.5 + vec3<f32>(0.5); }
            case 4: { dc = vec3<f32>(aer.a); }
            case 5: { dc = e_amb * pre * 0.1; }
            case 6: { dc = reflection * pre; }
            case 7: { dc = sf.albedo; }
            case 8: { dc = direct * pre; }
            case 9: { dc = aer.rgb * pre; }
            case 11: { dc = vec3<f32>(fract(dist / 10.0), dist / 1000.0, in.clip.z * 100.0); }
            case 12: { dc = vec3<f32>(mode * 0.5, f32(terrain), in.params2.w); }
            case 13: { dc = vec3<f32>(in_cab, ao, spec_occ); }
            case 14: { dc = lit * pre; }
            case 15: { dc = lamps * pre; }
            case 16: { dc = emit; }
            case 17: { dc = vec3<f32>(rough, f0.g * 10.0, metal); }
            // (the traced global illumination: the bounced light as it lands, the sky's
            // visibility; magenta where there is none)
            case 18: { dc = select(vec3<f32>(1.0, 0.0, 1.0), gi.rgb * ambient_albedo / PI * pre, gi.a >= 0.0); }
            case 19: { dc = select(vec3<f32>(1.0, 0.0, 1.0), vec3<f32>(gi.a), gi.a >= 0.0); }
            default: { dc = vec3<f32>(alpha, f32(glass), f32(has_env)); }
        }
        return vec4<f32>(dc, 1.0);
    }
    if (glass) {
        // see-through glass: the reflection is added on top of what shows through, so
        // the blend keeps it where the glass itself is faint - but not where the texture
        // is not there at all: Omsi.exe leaves the alpha as the texture has it, so a
        // see-through part of a blended layer (the clear ground of a sticker on the
        // cab's wall, #861) shows no reflection; made up to a quarter opaque by it, the
        // whole rectangle of the sticker mirrored the sky
        let cover = smoothstep(0.0, 0.05, alpha);
        // (or, from inside the player's bus, the lit cabin it mirrors: `glass_reflection`)
        let refl_rgb = glass_reflection(in.world, n, v, reflection * pre) * cover;
        let rl = dot(refl_rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
        // (a pane passes most light: a reflection making it up to 60 % opaque laid a grey
        // veil over the destination display behind the windscreen and the saloon)
        var a2 = clamp(alpha + (1.0 - alpha) * clamp(rl * 0.25 + fr.g * env_share, 0.0, 0.25) * (1.0 - 0.85 * own_pane) * cover, alpha, 1.0);
        var c = (rgb * alpha + refl_rgb) / max(a2, 1e-3);
        // the rain on a pane without a film of its own (`pane_rain`): the traffic's windows
        {
            let pr = pane_rain(in.world, in.local, in.normal);
            if ((pr.cover > 0.001 || pr.veil > 0.001 || pr.mist > 0.001) && cover > 0.0) {
                let o = pane_rain_compose(pr, c, a2, v, rain_env_enhanced(reflect(-v, pr.n), 1.0) * pre, sh_irradiance(pr.out) / PI * 0.9 * pre);
                c = o.rgb;
                a2 = o.a;
            }
        }
        // the condensation on the player's bus's panes (omsi-app condensation.rs): a film of
        // droplets, each many wavelengths wide, takes twice its shadow out of the light
        // (the extinction paradox): half of what it scatters is diffracted a degree or two
        // forward - what lies behind goes soft, in the tone mapping (post.wgsl `misted`) -
        // and half is refracted and reflected every way, a milky veil lit by the street
        // through the glass and, the part the droplets send back, by the cabin
        // (not on the instruments' glass, #4691: it faces into the cabin, inside the skin;
        // the film is not worked out there at all)
        var fog = 0.0;
        if (!cabin_glass(in.world, base_normal)) {
            fog = glass_condensation(in.world, n) * cover;
        }
        glass_fog = fog;
        if (fog > 0.001) {
            // (of the widely scattered half, some 30 % goes back: a fully misted pane sends
            // some 15 % of the light back, Briscoe and Galvin 1991)
            let back = 0.3;
            let lit_street = avg_e / PI * pre;
            let lit_cabin = cab_e * CAB_AMBIENT / PI * pre + cabin_light;
            let milky = lit_street * (1.0 - back) + lit_cabin * back;
            let veil = 0.5 * fog;
            let a3 = a2 + (1.0 - a2) * veil;
            c = (c * a2 * (1.0 - veil) + milky * veil) / max(a3, 1e-3);
            a2 = a3;
        }
        return vec4<f32>(c * aer.a + aer.rgb * pre, a2);
    }
    rgb = rgb + reflection * pre;
    // water hides what lies under it as far as it reflects (Fresnel): see-through from
    // above, a mirror of the sky towards the horizon
    let a_out = select(alpha, clamp(alpha + (1.0 - alpha) * fr.g, alpha, 1.0), is_water);
    return vec4<f32>(rgb * aer.a + aer.rgb * pre, a_out);
}

// Dedicated lean shading for `PANE` pipelines (`clear_glass` with dry panes): compiles out
// terrain, PBR, AO/GI, cabin shadows, weather films, and debug paths, and short-circuits
// unused sky/envmap reflection work on the player's own cab panes (`glass_reflection` = 0).
fn shade_pane_enhanced(in: FsIn, eye: vec3<f32>) -> vec4<f32> {
    let film_water = window_wetness(in);
    let duv = tex_address(in.uv);
    let buv = tex_address(in.uv - in.params.zw);
    var trans_alpha = 1.0;
    if (material.params.z > 0.5 && material.params.w > 0.5) {
        trans_alpha = sample_transmap(buv).a;
    }
    var tex = diffuse_border(textureSampleBias(t_diffuse, s_diffuse, duv, camera.lod.x + road_mip_bias(in.params2.w, false)), duv);
    if (material.params.z > 0.5) {
        tex.a = trans_alpha;
    }
    tex.a = night_coverage(tex.a, 0.0) * tree_card_fade(in.world, in.uv, in.wipe_uv.x);
    let mode = select(material.params.x, 0.0, OPAQUE_SCENE);
    tex.a = select(tex.a, 0.0, mode > 2.5 && tex.a < ALPHA_REF);
    var alpha = tex.a * material.color.a * clamp(film_water, 0.0, 1.0);
    let pre = enh.exposure.x;
    let to_cam = eye - in.world;
    let dist = length(to_cam);
    let v = to_cam / max(dist, 1e-4);
    let aer = air(-v, fog_distance(in.world), camera.cam_pos.z - enh.fog.z, in.world.z - enh.fog.z);
    let base_normal = safe_normal(in.normal);
    let outside = weather_outside_n(in.world, base_normal, false, in.params2.w);
    let n = select(base_normal, -base_normal, dot(base_normal, v) < 0.0);
    var albedo = tex.rgb * material.color.rgb;
    var ambient_albedo = select(tex.rgb * material.ambient.rgb, albedo, material.ambient.w < -0.5);
    let has_env = material.params2.y > 0.0;
    let probe_only = camera.clouds.w < 1.5;
    var rough = 0.04;
    let share = clamp(alpha * min(material.params2.y, 1.0), 0.0, 1.0);
    var f0 = vec3<f32>(clamp((share - 1.0 / 21.0) * 21.0 / 20.0, 0.04, select(0.9, 0.12, probe_only)));
    if (DIRT && enh.dirt_n.x > 0.5 && in.params2.w < -500.0 && (u32(material.params2.w + 0.5) & (32u | 128u)) == 0u) {
        dirt_wet = 0.0;
        let dirt = road_dirt(in.world, n, true);
        if (dirt.a > 0.0) {
            albedo = mix(albedo, dirt.rgb, dirt.a);
            ambient_albedo = mix(ambient_albedo, dirt.rgb, dirt.a);
            rough = mix(rough, clamp(dirt_rough, 0.2, 1.0), dirt.a);
            f0 = mix(f0, vec3<f32>(0.03), dirt.a);
            alpha = mix(alpha, 1.0, dirt.a * 0.85);
        }
    }
    let s = camera.sun_dir.xyz;
    let nl = dot(n, s);
    let beam = sun_beam_share();
    var cloud = 1.0;
    if (enh.lights.w > 0.0 && ((max(enh.sun.r, enh.sun.g) > 1e-5 && nl > 0.0) || beam < 0.999)) {
        cloud = cloud_shadow_ratio(in.world);
    }
    let sunlit = DAYLIGHT && enh.lights.w > 0.0 && max(enh.sun.r, enh.sun.g) > 1e-5 && nl > 0.0;
    let em = enh.moon_light.rgb;
    let nlm = dot(n, enh.moon.xyz);
    let moonlit = max(em.r, em.g) > 1e-9 && nlm > 0.0;
    let env_share = camera.cam_pos.w;
    let lit_albedo = albedo * alpha;
    ambient_albedo = ambient_albedo * alpha;
    let nv = clamp(dot(n, v), 1e-4, 1.0);
    let spec_e = spec_ms(f0, rough, nv);
    let fr = f_schlick(f0, nv);
    var direct = vec3<f32>(0.0);
    if (sunlit) {
        var shadow = sun_shadow_hard(in.world, n);
        if (RT_ON && camera.clouds.w > 1.5) {
            shadow = shadow * sun_shadow_far(in.world, n);
        }
        let e_sun = enh.sun.rgb * (shadow * cloud * beam);
        let a_sun = max(rough * rough, 0.012);
        let h = normalize(s + v);
        let spec = d_ggx(max(dot(n, h), 0.0), a_sun) * v_smith(nv, nl, a_sun) * f_schlick(f0, dot(v, h));
        direct = e_sun * nl * (lit_albedo / PI * (vec3<f32>(1.0) - spec_e.rgb) + spec * spec_e.w);
    }
    if (moonlit) {
        var ms = 1.0;
        if (DAYLIGHT && enh.moon_light.w > 0.5) {
            ms = sun_shadow_hard(in.world, n);
        }
        direct = direct + em * ms * nlm * (lit_albedo / PI);
    }
    let in_cab = 1.0 - outside;
    let avg_e = enh.fog_color.rgb * (PI / 0.9);
    let cab_e = vec3<f32>(dot(avg_e, vec3<f32>(0.2126, 0.7152, 0.0722))) * vec3<f32>(1.0, 0.98, 0.95);
    var sky_e = sh_irradiance(n);
    if (DAYLIGHT && beam < 0.999 && enh.lights.w > 0.0) {
        sky_e = sky_e + sun_scattered(n, enh.sun.rgb * cloud * (1.0 - beam));
    }
    let e_amb = mix(sky_e, cab_e * CAB_AMBIENT, 0.6 * in_cab)
        + flash_irradiance(n) * (1.0 - 0.7 * in_cab);
    let ambient = e_amb * ambient_albedo / PI * (vec3<f32>(1.0) - spec_e.rgb * env_share);
    let map_lighting = !(material.params.y > 0.2 && material.params.y < 0.3);
    let near_body = near_player_vehicle(in.world);
    let near_own_cab = near_body * inside_vehicle(camera.cam_pos.xyz);
    let cover = smoothstep(0.0, 0.05, alpha);
    // Nearly opaque parts of a pane (stickers, painted film) take full lamp light,
    // cabin light and emissive so they do not turn black at night under street lamps (#4882).
    let painted = smoothstep(0.6, 0.95, alpha);
    let emit = tex.rgb * material.emissive.rgb * (clamp(enh.exposure.z * 2.0, 0.8, 1.0) * painted);
    var cabin_light = vec3<f32>(0.0);
    let lamp_code = in.params2.z;
    if (painted > 0.0 && lamp_code > 0.0) {
        var cabin_vis = 1.0;
        if (outside < 0.5 && camera.lamp_atlas.w > 0.5) {
            cabin_vis = cabin_visibility(in.world, n);
        }
        // Only the player's sections have boxes to tell the skin from the saloon.
        let skin = lamp_code >= 1.0 && in.params2.w < -500.0 && in_cab < 0.5
            && (near_body > 0.5 || (camera.inside2_c.w > 0.5
                && all(abs(rear_box_local(in.world)) < camera.inside2_b.yzw + vec3<f32>(0.25))));
        cabin_light = interior_lamps_area(in.world, n, lamp_code, skin) * cabin_vis;
    }
    let cabin = lit_albedo * painted * cabin_light;
    let env_dx = dpdx(in.env_uv);
    let env_dy = dpdy(in.env_uv);
    glass_fog = 0.0;
    if (near_own_cab >= 0.5) {
        // On the player's own cab glass seen from inside, `glass_reflection` returns zero
        // and `traced` / `reflect_ground` are false: skip all sky-probe and envmap work.
        var lamps = vec3<f32>(0.0);
        if (LAMPS && map_lighting) {
            if (painted > 0.0) {
                let sf_lit = Surface(lit_albedo * painted, f0, rough, vec3<f32>(1.0) - spec_e.rgb, spec_e.w);
                lamps = lamp_light(in.world, n, v, sf_lit, false, true, vec3<f32>(0.0), false, true, false);
            } else {
                lamps = lamp_light_pane(in.world, n, v, f0, rough, spec_e.w, true, true, false);
            }
        }
        let rgb = (direct + ambient + lamps) * pre + cabin + emit;
        let a2 = clamp(alpha + (1.0 - alpha) * clamp(fr.g * env_share, 0.0, 0.25) * (1.0 - 0.85 * near_own_cab) * cover, alpha, 1.0);
        let c = (rgb * alpha) / max(a2, 1e-3);
        return vec4<f32>(c * aer.a + aer.rgb * pre, a2);
    }
    var r = reflect(-v, n);
    let horizon = horizon_occlusion(r, n);
    let below = dot(r, n);
    if (below < 0.0) {
        r = normalize(r - n * below * 1.02);
    }
    let lod = rough * (enh.lights.x - 1.0);
    var env = textureSampleLevel(t_probe, s_lin, to_cube(r), lod).rgb * enh.fog_color.w;
    let surround = enh.fog_color.rgb * (0.25 / 0.9);
    let open = smoothstep(-0.05, 0.35, r.z);
    env = mix(surround, env, mix(open, 1.0, select(0.25, 0.5, has_env && !probe_only)));
    let cab_view = max(in_cab, near_own_cab);
    if (has_env) {
        let outside_env = 1.0 - cab_view;
        let clear_air = exp(-enh.fog.x * 150.0);
        let photo_w = (1.0 - smoothstep(0.25, 0.7, abs(r.z))) * mix(0.25, 1.0, 1.0 - smoothstep(0.05, 0.25, rough)) * outside_env * clear_air * enh.debug.z;
        if (photo_w > 1e-4) {
            let az = atan2(r.y, r.x);
            let env_uv = vec2<f32>(0.5 + 0.3 * sin(az), 0.5 + 0.45 * clamp(r.z, -1.0, 1.0));
            let env_scale = exp2(max(rough * 16.0, 0.0));
            let photo = textureSampleGrad(t_env, s_ao, env_uv, env_dx * env_scale, env_dy * env_scale).rgb;
            let photo_avg = textureSampleLevel(t_env, s_ao, vec2<f32>(0.5, 0.5), 12.0).rgb;
            let lum_avg = max(dot(photo_avg, vec3<f32>(0.2126, 0.7152, 0.0722)), 0.02);
            let ratio = clamp(photo / lum_avg, vec3<f32>(0.12), vec3<f32>(select(3.5, 1.0, probe_only)));
            env = env * mix(vec3<f32>(1.0), ratio, photo_w);
        }
    }
    let refl_f = spec_e.rgb * horizon * (1.0 - 0.85 * near_own_cab) * env_share;
    var reflection = env * refl_f;
    let trace_k = 1.0 - smoothstep(0.6, 0.75, rough);
    let traced = RT_ON && camera.clouds.w > 1.5 && trace_k > 0.0;
    if (traced) {
        let f0_glass = vec3<f32>(mix(0.04, 0.07, clamp(alpha * 1.5, 0.0, 1.0)));
        let w = dot(spec_ms(f0_glass, rough, nv).rgb, vec3<f32>(0.2126, 0.7152, 0.0722)) * horizon * env_share * aer.a * trace_k * cover;
        if (w > 0.002) {
            reflection = reflection * (1.0 - trace_k);
            rt_gbuf = vec4<f32>(n * w, 1.0);
            rt_aux = vec4<f32>(dist, rough, 0.0, 1.0);
        }
    }
    let round_share = refl_f * ((1.0 - open) * (1.0 - cab_view));
    let reflect_ground = !traced && max(round_share.r, max(round_share.g, round_share.b)) > 1e-5;
    var lamps = vec3<f32>(0.0);
    if (LAMPS) {
        if (painted > 0.0) {
            let sf_lit = Surface(lit_albedo * painted, f0, rough, vec3<f32>(1.0) - spec_e.rgb, spec_e.w);
            lamps = lamp_light(in.world, n, v, sf_lit, false, true, vec3<f32>(0.0), false, map_lighting, reflect_ground);
        } else {
            lamps = lamp_light_pane(in.world, n, v, f0, rough, spec_e.w, true, map_lighting, reflect_ground);
        }
        if (reflect_ground) {
            reflection = reflection + lamp_ground * round_share;
        }
    }
    let rgb = (direct + ambient + lamps) * pre + cabin + emit;
    let refl_rgb = reflection * pre * cover;
    let rl = dot(refl_rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
    let a2 = clamp(alpha + (1.0 - alpha) * clamp(rl * 0.25 + fr.g * env_share, 0.0, 0.25) * (1.0 - 0.85 * near_own_cab) * cover, alpha, 1.0);
    let c = (rgb * alpha + refl_rgb) / max(a2, 1e-3);
    return vec4<f32>(c * aer.a + aer.rgb * pre, a2);
}

