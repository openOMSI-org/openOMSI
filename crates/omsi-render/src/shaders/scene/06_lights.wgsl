// Sum of the point lights registered in the grid cell of `p`. A light is registered in
// every cell its range touches, so the point's own cell holds every light that reaches it;
// looking into the neighbouring cells as well counted a light up to four times, and how
// often depended on where the cell edges fell - lamp pools brightened and dimmed as the
// camera moved.
// `map_k`: how much of the map's lamps a surface takes (0 on a light-mapped road in the
// classic picture, whose lamps are in its light map); a vehicle's own lights (dir.x 1, see
// lib.rs `gpu_light`) always shine - the headlights lit no road at all in vanilla.
fn point_lights(p: vec3<f32>, n: vec3<f32>, map_k: f32) -> vec3<f32> {
    var sum = vec3<f32>(0.0);
    let cell = camera.light_grid.z;
    let side = u32(camera.light_grid.w);
    if (cell <= 0.0 || side == 0u) {
        return sum;
    }
    let f = (p.xy - camera.light_grid.xy) / cell;
    let x = i32(floor(f.x));
    let y = i32(floor(f.y));
    if (x >= 0 && y >= 0 && x < i32(side) && y < i32(side)) {
        let base = (u32(y) * side + u32(x)) * CELL_CAP;
        // Only compute the receiver's vehicle-space position when a light
        // survives range rejection and actually needs vehicle occlusion.
        var receiver_local = vec3<f32>(0.0);
        var receiver_ready = camera.inside_c.w < 1.5;
        for (var j = 0u; j < CELL_CAP; j = j + 1u) {
            let li = grid[base + j];
            if (li == 0xffffffffu) {
                break;
            }
            let l = lights[li];
            // A light-mapped road or a `[nomaplighting]` surface takes none of the map's lamps.
            // The grid lists every spot and classic headlight stand-in ahead of them
            // (lights.rs `classic_road_light`), so the first lamp that does take `map_k` ends
            // the walk. Without this, every pixel of a city's roads worked through eight night
            // lamps it could not use (#3723).
            if (map_k <= 0.0 && !(l.dir.w >= -1.5 || (l.dir.x > 0.5 && l.dir.w < -1.5))) {
                break;
            }
            // Reject out-of-range lights before taking a square root.
            if (l.color.w == 0.0) {
                continue;
            }
            let d = l.pos.xyz - p;
            let dist2 = dot(d, d);
            if (l.pos.w <= 0.0 || dist2 >= l.pos.w * l.pos.w) {
                continue;
            }
            if (!(l.dir.w < -1.5 && l.dir.z < -0.5)) {
                if (!receiver_ready) {
                    receiver_local = fn_box_local(p);
                    receiver_ready = true;
                }
                if (own_vehicle_blocks_local(receiver_local, l.pos.xyz)) {
                    continue;
                }
            }
            if (l.dir.w >= -1.5 && l.extra.z != 0.0) {
                // a Direct3D spot of the classic picture (lights.rs `push_classic_spot`): a
                // vehicle's [spotlight] (its range negative) is the player's alone, lit by
                // `classic_spot` at the vertices; another - a [spotlight_2], a cookie's
                // cone - is lit so here, its ambient light with the diffuse
                if (l.extra.z < 0.0) {
                    continue;
                }
                let s = d3d_spot(p, n, l.pos.xyz, l.dir, l.extra.x, l.extra.z, l.color.rgb * l.color.w);
                sum = sum + s[0] + s[1];
                continue;
            }
            // full intensity within 1/8 of the range, then inverse-square, cut off at the range;
            // the strength was set by eye while a street lamp was still counted about three
            // times (see above), so it is three times what it was, to keep the lamp pools
            let dist = sqrt(dist2);
            let r0 = l.pos.w * 0.125;
            let att = min(1.0, (r0 * r0) / max(dist2, 0.01)) * clamp(1.0 - dist / l.pos.w, 0.0, 1.0) * 3.75;
            let ld = d / max(dist, 0.01);
            let ndl = max(dot(n, ld), 0.15);
            var k = select(map_k, 1.0, l.dir.x > 0.5 && l.dir.w < -1.5);
            if (l.dir.w >= -1.5) {
                // a spot (a vehicle's [spotlight], as Direct3D lights with it): full inside
                // the inner cone, fading to nothing at the outer one; nothing behind it
                let c = dot(-ld, l.dir.xyz);
                k = smoothstep(l.dir.w, max(l.extra.x, l.dir.w + 1e-3), c);
            }
            sum = sum + l.color.rgb * l.color.w * att * ndl * k;
        }
    }
    return sum;
}

// [interiorlight]: the light of a vehicle's saloon lamps on a mesh that names them in its
// [illumination_interior], 1 = a lamp's full light on a seat under it. `code` is the
// instance's lamp code (lib.rs `Instance::interior_lamps`): the first of its lamp slots in
// `lights` times 64 plus how many; below 1 it is a plain brightness (a passenger standing in
// a lit bus). Each lamp is OMSI's Direct3D point light: attenuation
// 1 / (d² / core²) with `core` the lamp's [interiorlight] range, no cut-off short of 100 m,
// times N·L; the sum saturates, as Direct3D's vertex colour does.
fn interior_lamps(p: vec3<f32>, n: vec3<f32>, code: f32) -> vec3<f32> {
    if (code < 1.0) {
        return vec3<f32>(1.0, 0.96, 0.84) * clamp(code, 0.0, 1.0);
    }
    let c = u32(code + 0.5);
    // (LAMP_CODE_STRIDE: 64 - up to 63 lamps a mesh)
    let first = c >> 6u;
    let count = c & 63u;
    var sum = vec3<f32>(0.0);
    for (var i = 0u; i < count; i = i + 1u) {
        let l = lights[first + i];
        if (l.color.w <= 0.0) {
            continue;
        }
        let r = l.extra.w;
        let d = l.pos.xyz - p;
        let dist2 = max(dot(d, d), 1e-4);
        if (dist2 >= r * r) {
            continue;
        }
        let core = max(l.extra.y, 0.01);
        let att = core * core / dist2;
        let ndl = max(dot(n, d * inverseSqrt(dist2)), 0.0);
        sum = sum + l.color.rgb * l.color.w * att * ndl;
    }
    return min(sum, vec3<f32>(1.0));
}


// A Direct3D spot light of the classic picture at `p` (normal `n`), as Omsi.exe sets its
// up for a vehicle's [spotlight] (0x708acc, see lights.rs `push_classic_spot`): `source`
// is the spotlight's own world position; attenuation 1 / (0.2 + d / R + 40 d² / R²)
// (R the declared range), the cone (`dir`: direction and the cosine of half the outer cone;
// `inner` the inner one's) with a falloff of 2, 0.3 x `color` as diffuse light (times N.L)
// and 0.1 x as ambient light, which lights the material's ambient colour whichever way the
// surface faces. [0] the diffuse light, [1] the ambient light.
fn d3d_spot(p: vec3<f32>, n: vec3<f32>, source: vec3<f32>, dir: vec4<f32>, inner: f32, range: f32, color: vec3<f32>) -> array<vec3<f32>, 2> {
    let to_light = source - p;
    let dl = max(length(to_light), 0.01);
    let att = 1.0 / (0.2 + dl / range + 40.0 * dl * dl / (range * range));
    let rho = dot(-to_light / dl, dir.xyz);
    let cone_base = clamp((rho - dir.w) / (max(inner, dir.w + 1e-4) - dir.w), 0.0, 1.0);
    let cone = cone_base * cone_base;
    let lit = color * att * cone;
    return array<vec3<f32>, 2>(lit * 0.3 * max(dot(n, to_light / dl), 0.0), lit * 0.1);
}

// The classic picture's headlight at a vertex: Omsi.exe's one Direct3D spot light, the
// player's [spotlight] (`camera.spot`, see setup.rs `classic_spot`), lit at the vertices as
// its fixed function lights them. Across a road, whose vertices lie at its edges, the pool
// is spread as OMSI 2 spreads it: lit per pixel it was brightest on the crown of the road
// in front of the bus and gone far sooner. `vs_main` excludes the player's own vehicle.
// [0] is the vehicle-face origin for occlusion; [3] is the declared source for lighting.
// Nothing beyond 4 x its range, as Direct3D cuts it off.
fn classic_spot(p: vec3<f32>, n: vec3<f32>) -> array<vec3<f32>, 2> {
    let s = camera.spot;
    let none = array<vec3<f32>, 2>(vec3<f32>(0.0), vec3<f32>(0.0));
    if (s[0].w <= 0.0 || distance(s[3].xyz, p) >= 4.0 * s[0].w || own_vehicle_blocks(p, s[0].xyz)) {
        return none;
    }
    return d3d_spot(p, n, s[3].xyz, s[1], s[2].w, s[0].w, s[2].rgb);
}
