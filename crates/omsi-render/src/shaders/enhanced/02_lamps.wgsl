// What a surface reflects and scatters: diffuse albedo, specular colour at normal
// incidence, perceptual roughness.
struct Surface {
    albedo: vec3<f32>,
    f0: vec3<f32>,
    rough: f32,
    // what the specular reflection leaves the diffuse part (`spec_ms`), and the factor
    // that gives the specular lobe back the light of its multiple scattering
    kd: vec3<f32>,
    comp: f32,
};

// How much of lamp `li` reaches the point (1 for a lamp without a shadow map): its map is
// one of the tiles under the far shadow map (lib.rs `LampShadow`), which the light's record
// names (`light_marks`): looking down from a street lamp's head, or along the road from a
// vehicle's headlamps; a few taps of it soften the edge, as the lamp's glowing bowl does.
// (the player's headlamps - marked so - share one map from between them along the road,
// `passes::headlamp_shadow`; it is read once for the pair, `own_shadow`)
var<private> own_shadow: f32;
fn lamp_shadow_at(l: PointLight, p: vec3<f32>, n: vec3<f32>, to_light: vec3<f32>, dist: f32, thin: bool) -> f32 {
    let marks = light_marks(l);
    let own = marks.x > 0.5;
    if (marks.z < 0.5) {
        return 1.0;
    }
    var k = u32(marks.z - 0.5);
    if (own && own_shadow >= 0.0) {
        return own_shadow;
    }
    let to_lamp = -to_light;
    // a lamp that shines every way has a block of six tiles, one a direction (+x -x +y -y +z -z,
    // lib.rs `CUBE_SLOTS`): the one the lit point lies in
    if (k >= 44u) {
        let a = abs(to_lamp);
        var face = select(5u, 4u, to_lamp.z > 0.0);
        if (a.x >= a.y && a.x >= a.z) {
            face = select(1u, 0u, to_lamp.x > 0.0);
        } else if (a.y >= a.z) {
            face = select(3u, 2u, to_lamp.y > 0.0);
        }
        k = k + face;
    }
    // Reuse the light loop's distance; only foliage needs the direction-dependent offset.
    var off = n * (0.03 + 0.012 * dist);
    if (thin) {
        off = to_light * (0.3 / max(dist, 1e-3));
    }
    let q = camera.lamp_view_proj[k] * vec4<f32>(p + off, 1.0);
    if (q.w <= 0.0) {
        return 1.0;
    }
    let ndc = q.xyz / q.w;
    if (abs(ndc.x) >= 1.0 || abs(ndc.y) >= 1.0 || ndc.z >= 1.0 || ndc.z <= 0.0) {
        return 1.0;
    }

    let tuv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    // (the far map's texture: its width, its height with the tiles under it; the tile's
    // texels in the atlas's terms, kept a texel off its edges)
    let shadow_w = 1.0 / camera.shadow.y;
    let inv_dims = vec2<f32>(camera.shadow.y, 1.0 / camera.lamp_atlas.z);
    let tile = camera.lamp_atlas.x;
    let cols = u32(camera.lamp_atlas.y);
    // One hardware bilinear comparison tap (2x2 PCF in hardware, matching `cabin_lamp_shadow`
    // and `sun_shadow_hard`): keeps tile shadow edges smooth at 1/4 the shadow-atlas bandwidth.
    let tx = clamp(tuv * tile, vec2<f32>(1.0), vec2<f32>(tile - 1.0));
    let base = (vec2<f32>(f32(k % cols) * tile, shadow_w + f32(k / cols) * tile) + tx) * inv_dims;
    let lit = textureSampleCompareLevel(t_shadow_far, s_shadow, base, ndc.z - 0.00002);
    if (own) {
        own_shadow = lit;
    }
    return lit;
}

const CABIN_FILL: f32 = 0.45;
// The share of a saloon lamp's light that comes by way of the lining and so from all round.
const CABIN_ROUND: f32 = 0.3;
// Past this distance (m) a saloon lamp's light is weak against the nearer ones' and its
// shadow is not looked up: it counts as unshadowed.
const CABIN_SHADOW_REACH: f32 = 3.5;

// How a saloon lamp's light reaches a surface turned at `c` (the cosine) to it: a tube's
// length lights what faces a little away from its middle too.
fn cabin_wrap(c: f32) -> f32 {
    return clamp((c + 0.3) / 1.3, 0.0, 1.0);
}

// The saloon's lamps in the Enhanced picture. A bus's saloon lights are tubes and long
// diffusers along the ceiling, not points: a point's inverse square burnt the ceiling round
// every lamp white and left the seats and the floor a metre and a half below it dim, a
// lit ceiling over a dark saloon. A line source falls off as 1/d near it and as 1/d² only
// far away; its light also reaches round onto what faces a little away from it (the tube's
// length). The classic picture keeps Omsi.exe's point lights (`interior_lamps`).
fn interior_lamps_area(p: vec3<f32>, n: vec3<f32>, code: f32, skin: bool) -> vec3<f32> {
    if (code < 1.0) {
        return vec3<f32>(1.0, 0.96, 0.84) * clamp(code, 0.0, 1.0);
    }
    let c = u32(code + 0.5);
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
        // (flat within the tube's own length, an inverse square beyond it - half as much
        // again as a point of the same core far off, the tube's length)
        let att = 1.5 * core * core / (dist2 + 0.5 * core * core);
        let cosine = dot(n, d * inverseSqrt(dist2));
        // A mesh can name the saloon lamps for both sides of a door (#5464).
        // The lining's bounce and the tube's wrap do not pass through the panel.
        let ndl = select(mix(cabin_wrap(cosine), 1.0, CABIN_ROUND), max(cosine, 0.0), skin);
        sum = sum + l.color.rgb * l.color.w * att * ndl;
    }
    // (a soft knee towards white instead of a hard stop: what lies right under a lamp keeps
    // a trace of its shading)
    return min(sum / (vec3<f32>(1.0) + 0.25 * sum), vec3<f32>(1.25));
}

// One tap of a saloon lamp's shadow tile at `p` (see `lamp_shadow_at`, which takes four).
fn cabin_lamp_shadow(l: PointLight, p: vec3<f32>, n: vec3<f32>, dist: f32) -> f32 {
    let marks = light_marks(l);
    if (marks.z < 0.5) {
        return 1.0;
    }
    let k = u32(marks.z - 0.5);
    let q = camera.lamp_view_proj[k] * vec4<f32>(p + n * (0.03 + 0.012 * dist), 1.0);
    if (q.w <= 0.0) {
        return 1.0;
    }
    let ndc = q.xyz / q.w;
    if (abs(ndc.x) >= 1.0 || abs(ndc.y) >= 1.0 || ndc.z >= 1.0 || ndc.z <= 0.0) {
        return 1.0;
    }
    let tuv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    let dims = vec2<f32>(1.0 / camera.shadow.y, camera.lamp_atlas.z);
    let tile = camera.lamp_atlas.x;
    let cols = camera.lamp_atlas.y;
    let tx = clamp(tuv * tile, vec2<f32>(1.0), vec2<f32>(tile - 1.0));
    let base = vec2<f32>(f32(k % u32(cols)) * tile, dims.x + f32(k / u32(cols)) * tile) + tx;
    return textureSampleCompareLevel(t_shadow_far, s_shadow, base / dims, ndc.z - 0.00002);
}

// How much of the player's saloon lamps' light reaches a point past what stands in it, 1 where
// nothing does: each lamp that has a shadow map (`camera.cabin_lamps`: the first sixteen, by
// their records in the light buffer, -1 for none) weighs by what it would give the point
// unshadowed. The saloon's meshes are lit by the sets of lamps their models name and by light
// maps made for the lamps; this is what lets a handrail or a seat shade what it stands over
// in both.
fn cabin_visibility(p: vec3<f32>, n: vec3<f32>) -> f32 {
    var open_light = 0.0;
    var seen_light = 0.0;
    // (the first eight: the strongest by the camera, see `cabin_tiles`; the rest light the
    // far end of a long saloon, where the near ones' shadows are what is seen)
    for (var i = 0u; i < 8u; i = i + 1u) {
        let at = camera.cabin_lamps[i / 4u][i % 4u];
        if (at < 0.0) {
            break;
        }
        let li = u32(at);
        let l = lights[li];
        if (l.color.w <= 0.0) {
            continue;
        }
        let d = l.pos.xyz - p;
        let dist2 = max(dot(d, d), 1e-4);
        let inv_d = inverseSqrt(dist2);
        let ndl = cabin_wrap(dot(n, d * inv_d));
        if (ndl <= 0.0) {
            continue;
        }
        let core = max(l.extra.y, 0.01);
        let share = (l.color.r + l.color.g + l.color.b) * l.color.w * core * core / (dist2 + 0.5 * core * core) * ndl;
        open_light = open_light + share;
        // (one filtered tap a lamp: the saloon's tiles are a few centimetres a texel, and the
        // comparison sampler's own bilinear filter is soft enough there; nine or four taps
        // for every lamp of every saloon pixel cost the main pass half a millisecond)
        var vis = 1.0;
        if (dist2 < CABIN_SHADOW_REACH * CABIN_SHADOW_REACH) {
            vis = cabin_lamp_shadow(l, p, n, dist2 * inv_d);
        }
        seen_light = seen_light + share * vis;
    }
    // (the light a closed room's lining sends back where the lamps do not reach: a saloon's
    // pale walls and ceiling, lit by the lamps again and again - nearly half of what the lit
    // parts have)
    let direct = clamp(seen_light / max(open_light, 1e-6), 0.0, 1.0);
    return select(1.0, mix(CABIN_FILL, 1.0, direct), open_light > 1e-4);
}

// A light cookie layer's texels a side (lib.rs `cookies::COOKIE_SIZE`).
const COOKIE_SIZE: u32 = 32u;

// The enhanced path's marks on a light (lib.rs `prepare_lights`, carried in `pos.w` below
// zero, in steps of 32 for its tile and the low bits below): x 1 for one of the player's
// headlamps, y 1 + the layer of its beam's picture (0: none), z 1 + its shadow map's tile
// (0: none, see `LAMP_MARK`).
fn light_marks(l: PointLight) -> vec3<f32> {
    let m = max(-l.pos.w, 0.0);
    let tile = floor(m / 32.0);
    let rest = m - tile * 32.0;
    let own = select(0.0, 1.0, rest > 15.5);
    return vec3<f32>(own, rest - own * 16.0, tile);
}

// A light cookie's texel (x, y) of the layer whose records start at `base`.
fn cookie_texel(base: u32, x: u32, y: u32) -> vec3<f32> {
    let i = min(y, COOKIE_SIZE - 1u) * COOKIE_SIZE + min(x, COOKIE_SIZE - 1u);
    let rec = lights[base + i / 4u];
    let k = i % 4u;
    return select(select(rec.pos.xyz, rec.color.xyz, k == 1u), select(rec.dir.xyz, rec.extra.xyz, k == 3u), k >= 2u);
}

// What a lamp with a picture of its beam (`[spotlight_cookie]`) sends towards `t` (unit,
// from the lamp): the picture's light there, as the beam would show on a wall square to
// the lamp - the picture's right towards the lamp's right as seen from behind it, its top
// up - and nothing outside the field it covers (`camera.cookies`: x, y its half angles'
// tangents, z where its layer starts in the light buffer, four linear texels a record),
// filtered between its four nearest texels.
fn cookie_light(t: vec3<f32>, l: PointLight) -> vec3<f32> {
    let f = l.dir.xyz;
    let ahead = dot(t, f);
    let rc = cross(f, vec3<f32>(0.0, 0.0, 1.0));
    let r = select(vec3<f32>(1.0, 0.0, 0.0), normalize(rc), dot(rc, rc) > 1e-8);
    let layer = camera.cookies[min(u32(light_marks(l).y - 0.5), 7u)];
    let q = vec2<f32>(dot(t, r), dot(t, cross(r, f))) / (max(ahead, 1e-3) * max(layer.xy, vec2<f32>(1e-3)));
    let st = clamp(vec2<f32>(q.x * 0.5 + 0.5, 0.5 - q.y * 0.5) * f32(COOKIE_SIZE) - vec2<f32>(0.5), vec2<f32>(0.0), vec2<f32>(f32(COOKIE_SIZE) - 1.0));
    let c0 = vec2<u32>(st);
    let w = st - floor(st);
    let base = u32(layer.z);
    let top = mix(cookie_texel(base, c0.x, c0.y), cookie_texel(base, c0.x + 1u, c0.y), w.x);
    let bottom = mix(cookie_texel(base, c0.x, c0.y + 1u), cookie_texel(base, c0.x + 1u, c0.y + 1u), w.x);
    return select(vec3<f32>(0.0), mix(top, bottom, w.y), ahead > 1e-3 && all(abs(q) < vec2<f32>(1.0)));
}

// The radiance of the street round the point as the lamps light it (`lamp_light` leaves it
// here): what a reflection pointing at the street and the walls beside it sees at night.
var<private> lamp_ground: vec3<f32>;

// The point and spot lights of the pixel's grid cell: diffuse and specular.
// `thin`: foliage, lit from whichever side the lamp is on (see the sun below).
// `film`: a wet road's film of water - x how much of the surface it is (0: none), y how
// rough it is, z the share of it that mirrors - with which the lamps are reflected as the
// sky is (`refl_rough`, `wet_share` in fs_enhanced), not by the dry surface's own lobe.
fn lamp_light(p: vec3<f32>, n: vec3<f32>, v: vec3<f32>, sf: Surface, thin: bool, shadows: bool, film: vec3<f32>, back: bool, map_lighting: bool, reflect_ground: bool) -> vec3<f32> {
    var sum = vec3<f32>(0.0);
    lamp_ground = vec3<f32>(0.0);
    own_shadow = -1.0;
    if (!map_lighting && !reflect_ground) {
        return sum;
    }
    // the lamps' light on the ground round the point (a horizontal surface's, unshadowed:
    // the ground the point looks down at is wider than its own shadow)
    var ground_e = vec3<f32>(0.0);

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
    if (grid[base] == 0xffffffffu) {
        return sum;
    }
    let seen = select((1.0 - clamp(n.z, -1.0, 1.0)) * 0.5, 0.5, thin);
    let a = max(sf.rough * sf.rough, 0.02);
    let nv = max(dot(n, v), 1e-4);
    let a2 = a * a;
    var view_root = 0.0;
    if (!thin) {
        view_root = smith_view(nv, a2);
    }
    let diffuse = sf.albedo / PI * sf.kd;
    let check_own_veh = camera.inside_c.w >= 1.5;
    var receiver_local = vec3<f32>(0.0);
    if (check_own_veh) {
        receiver_local = fn_box_local(p);
    }
    for (var j = 0u; j < CELL_CAP; j = j + 1u) {
        let li = grid[base + j];
        if (li == 0xffffffffu) {
            break;
        }
        // Load pos + extra once and reject out-of-range and back-facing lights before
        // touching color/dir or computing inverseSqrt.
        let l_pos = lights[li].pos;
        let l_extra = lights[li].extra;
        let pos = l_pos.xyz;
        let d = pos - p;
        let dist2 = dot(d, d);
        let range = l_extra.w;
        let range2 = range * range;
        if (dist2 >= range2) {
            continue;
        }
        let nd = dot(n, d);
        let direct_needed = map_lighting && (thin || nd > 0.0);
        let ground_needed = (reflect_ground || (map_lighting && camera.clouds.w < 2.5 && seen > 0.0)) && d.z > 0.0;
        if (!direct_needed && !ground_needed) {
            continue;
        }
        let l_color = lights[li].color;
        if (l_color.w == 0.0) {
            continue;
        }
        let l_dir = lights[li].dir;
        let l = PointLight(l_pos, l_color, l_dir, l_extra);
        let inv_d = inverseSqrt(max(dist2, 1e-6));
        let ld = d * inv_d;
        let nl = nd * inv_d;
        // inverse-square beyond the core with a soft knee at it, not flat within it; windowed to zero at
        // the range so the grid cut-off does not show
        let housed_street = l.extra.z == 0.0 && l.dir.w < -1.5 && l.dir.z < -0.5;
        if (check_own_veh && !housed_street && own_vehicle_blocks_local(receiver_local, pos)) {
            continue;
        }
        let q = dist2 / range2;
        let w1 = 1.0 - q * q;
        let window = w1 * w1;
        var e: f32;
        // Headlamps replace the point-source falloff completely.
        if (l.extra.z != 0.0) {
            e = headlamp_road(-ld, l.dir.xyz, l.extra.z > 0.0) / max(dist2, 0.3) * window;
        } else {
            var core = l.extra.y;
            if (core <= 0.0) {
                core = range * 0.125;
            }
            let core2 = core * core;
            e = core2 * inverseSqrt(dist2 * dist2 + core2 * core2) * window;
        }
        // (a lamp's picture of its beam: its colour that way, see `cookie_light`)
        var tint = vec3<f32>(1.0);
        if (l.extra.z == 0.0 && l.dir.w > -1.5) {
            let cd = dot(-ld, l.dir.xyz);
            if (HAS_COOKIES && l.pos.w < -0.5 && light_marks(l).y > 0.5) {
                tint = cookie_light(-ld, l);
                e = e * step(1e-4, max(tint.r, max(tint.g, tint.b)));
            } else {
                e = e * smoothstep(l.dir.w, l.extra.x, cd);
            }
        } else if (housed_street) {
            // a lamp in a housing (a street lamp's head, a platform's light): its reflector
            // sends the light down and out, its housing keeps it from the sky - a few per
            // cent above its horizon, what the bowl and the pole scatter (the upward light
            // ratio of road lighting, EN 13201 / CIE 115). Shining evenly every way, every
            // lamp lit the crowns of the trees and the upper floors over it as brightly
            // as the street.
            e = e * (0.05 + 0.95 * smoothstep(-0.1, 0.3, ld.z));
        }
        if (e <= 0.0) {
            continue;
        }
        var irr = l.color.rgb * tint * l.color.w * enh.lights.y * e;
        if (ground_needed) {
            ground_e = ground_e + irr * ld.z;
        }
        // Ground bounce is unshadowed. A lamp behind an ordinary surface contributes
        // no direct light, so it must not sample its shadow map before being rejected.
        if (!direct_needed) {
            continue;
        }
        // the lamps' own shadow maps (the few lighting the view most, see `lamp_shadow_at`)
        if (shadows && l.pos.w < -31.5 && (thin || max(irr.r, max(irr.g, irr.b)) * nl * enh.exposure.x >= 5e-4)) {
            let visibility = lamp_shadow_at(l, p, n, d, dist2 * inv_d, thin);
            // Ground bounce was accumulated above. A fully blocked direct light
            // contributes no BRDF term, regardless of the material's roughness.
            if (visibility == 0.0) {
                continue;
            }
            irr = irr * visibility;
        }
        if (thin) {
            // a headlamp skims the grass: it lights the tips, not a crown's every side
            let wrap = select(0.45 + 0.25 * nl, 0.15 + 0.6 * max(nl, 0.0), l.extra.z != 0.0);
            sum = sum + irr * wrap * sf.albedo / PI;
            continue;
        }
        // Back-facing materials receive diffuse light but no specular highlight.
        // On rough matte surfaces, dim distant lamps contribute < 0.0003 specular: skip GGX/Smith.
        var spec = vec3<f32>(0.0);
        let irr_nl = max(irr.r, max(irr.g, irr.b)) * nl * enh.exposure.x;
        if (!back && ((!DRY && WET && film.x > 0.0) || sf.rough < 0.55 || irr_nl >= 0.02)) {
            let h = normalize(ld + v);
            let nh = max(dot(n, h), 0.0);
            let fr = f_schlick(sf.f0, dot(v, h));
            spec = d_ggx(nh, a) * v_smith_prepared(nv, nl, a2, view_root) * fr;
            if (!DRY && WET && film.x > 0.0) {
                // The road beam has a finite emitting area. Broaden its wet-road
                // highlight so a point-source peak cannot wash out the asphalt.
                let a_film = max(film.y * film.y, 0.02);
                let a_wet = select(a_film, max(a_film, 0.09), l.extra.z != 0.0);
                spec = mix(spec, d_beckmann(nh, a_wet) * v_smith(nv, nl, a_wet) * fr * film.z, film.x);
            }
            spec = spec * sf.comp;
        }
        sum = sum + irr * nl * (diffuse + spec);
    }
    // What the lit ground throws back up: a diffuse reflector of the street's albedo (asphalt
    // and paving about 0.18, under water darker, fresh snow 0.75), seen by a surface over the
    // lower half of its view, (1 - n.z) / 2 of it - a wall half, the underside of a shelter's
    // roof all, the ground itself nothing. Without it the lamps lit only what faces them, and
    // a facade or a bus's flank beside a lit street stood black.
    if (any(ground_e > vec3<f32>(0.0))) {
        let snow = clamp(enh.weather.y, 0.0, 1.0);
        let rho = mix(0.18, 0.75, snow) * mix(1.0, 0.6, clamp(enh.weather.x, 0.0, 1.0) * (1.0 - snow));
        // (the traced global illumination, `rt_gi`, brings this light back itself: the lamps
        // light its rays' hits on the ground)
        if (map_lighting && camera.clouds.w < 2.5) {
            sum = sum + ground_e * rho * seen * sf.albedo / PI;
        }
        lamp_ground = ground_e * rho / PI;
    }
    return sum;
}

// Lean lamp loop compiled only into `PANE` pipelines: clear glass has zero diffuse albedo,
// no foliage wrap, and no wet-road film, so a tight specular glint can reject ~95% of lamps
// before loading color/direction or evaluating beams, cookies, or shadows.
fn lamp_light_pane(p: vec3<f32>, n: vec3<f32>, v: vec3<f32>, f0: vec3<f32>, rough: f32, comp: f32, shadows: bool, map_lighting: bool, reflect_ground: bool) -> vec3<f32> {
    var sum = vec3<f32>(0.0);
    lamp_ground = vec3<f32>(0.0);
    if (!map_lighting && !reflect_ground) {
        return sum;
    }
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
    if (grid[base] == 0xffffffffu) {
        return sum;
    }
    var ground_e = vec3<f32>(0.0);
    let a = max(rough * rough, 0.02);
    let a2 = a * a;
    let nv = max(dot(n, v), 1e-4);
    let view_root = smith_view(nv, a2);
    let check_own_veh = camera.inside_c.w >= 1.5;
    var receiver_local = vec3<f32>(0.0);
    if (check_own_veh) {
        receiver_local = fn_box_local(p);
    }
    for (var j = 0u; j < CELL_CAP; j = j + 1u) {
        let li = grid[base + j];
        if (li == 0xffffffffu) {
            break;
        }
        let pos = lights[li].pos.xyz;
        let d = pos - p;
        let dist2 = dot(d, d);
        let range = lights[li].extra.w;
        if (dist2 >= range * range) {
            continue;
        }
        let inv_d = inverseSqrt(max(dist2, 1e-6));
        let ld = d * inv_d;
        let nl = dot(n, ld);
        let ground_needed = reflect_ground && ld.z > 0.0;
        var direct_needed = map_lighting && nl > 0.0;
        var spec = vec3<f32>(0.0);
        if (direct_needed) {
            let h = normalize(ld + v);
            let nh = max(dot(n, h), 0.0);
            let dg = d_ggx(nh, a);
            if (dg < 1e-3) {
                direct_needed = false;
                if (!ground_needed) {
                    continue;
                }
            } else {
                let fr = f_schlick(f0, dot(v, h));
                spec = dg * v_smith_prepared(nv, nl, a2, view_root) * fr * comp;
            }
        } else if (!ground_needed) {
            continue;
        }
        let l = lights[li];
        if (l.color.w == 0.0) {
            continue;
        }
        let q = dist2 / (range * range);
        let w1 = 1.0 - q * q;
        let window = w1 * w1;
        var e: f32;
        if (l.extra.z != 0.0) {
            e = headlamp_road(-ld, l.dir.xyz, l.extra.z > 0.0) / max(dist2, 0.3) * window;
        } else {
            var core = l.extra.y;
            if (core <= 0.0) {
                core = range * 0.125;
            }
            let core2 = core * core;
            e = core2 * inverseSqrt(dist2 * dist2 + core2 * core2) * window;
        }
        var tint = vec3<f32>(1.0);
        if (l.extra.z == 0.0 && l.dir.w > -1.5) {
            let cd = dot(-ld, l.dir.xyz);
            if (HAS_COOKIES && l.pos.w < -0.5 && light_marks(l).y > 0.5) {
                tint = cookie_light(-ld, l);
                e = e * step(1e-4, max(tint.r, max(tint.g, tint.b)));
            } else {
                e = e * smoothstep(l.dir.w, l.extra.x, cd);
            }
        } else if (l.extra.z == 0.0 && l.dir.z < -0.5) {
            e = e * (0.05 + 0.95 * smoothstep(-0.1, 0.3, ld.z));
        }
        if (e <= 0.0 || (check_own_veh && !(l.extra.z == 0.0 && l.dir.w < -1.5 && l.dir.z < -0.5) && own_vehicle_blocks_local(receiver_local, pos))) {
            continue;
        }
        var irr = l.color.rgb * tint * l.color.w * enh.lights.y * e;
        if (ground_needed) {
            ground_e = ground_e + irr * ld.z;
        }
        if (!direct_needed) {
            continue;
        }
        let contrib = irr * nl * spec;
        if (shadows && l.pos.w < -31.5 && max(contrib.r, max(contrib.g, contrib.b)) * enh.exposure.x >= 1e-4) {
            let vis = cabin_lamp_shadow(l, p, n, dist2 * inv_d);
            if (vis == 0.0) {
                continue;
            }
            sum = sum + contrib * vis;
        } else {
            sum = sum + contrib;
        }
    }
    if (reflect_ground) {
        let snow = clamp(enh.weather.y, 0.0, 1.0);
        let rho = mix(0.18, 0.75, snow) * mix(1.0, 0.6, clamp(enh.weather.x, 0.0, 1.0) * (1.0 - snow));
        lamp_ground = ground_e * rho / PI;
    }
    return sum;
}

