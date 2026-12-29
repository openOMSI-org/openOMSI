struct VsIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @builtin(instance_index) inst: u32,
};
// Logical shading inputs. Keep the material helpers independent of the packed interface.
struct FsIn {
    clip: vec4<f32>,
    world: vec3<f32>,
    normal: vec3<f32>,
    uv: vec2<f32>,
    params: vec4<f32>,
    params2: vec4<f32>,
    spec_sun: vec3<f32>,
    spec_sky: vec3<f32>,
    env_uv: vec2<f32>,
    wipe_uv: vec3<f32>,
    local: vec3<f32>,
};
// Eight locations instead of ten partly occupied ones. All float
// components retain their precision and perspective interpolation; instance data stays flat.
struct VsOut {
    // Match the depth prepass exactly, including the position's invariant decoration.
    @builtin(position) @invariant clip: vec4<f32>,
    @location(0) world_sun_x: vec4<f32>,
    @location(1) normal_sun_y: vec4<f32>,
    @location(2) uv_env: vec4<f32>,
    @location(3) @interpolate(flat) params: vec4<f32>,
    @location(4) @interpolate(flat) params2: vec4<f32>,
    @location(5) sky_sun_z: vec4<f32>,
    @location(6) wipe_uv: vec3<f32>,
    @location(7) local: vec3<f32>,
};
// GLSL cannot put the vertex-only invariant decoration on gl_FragCoord.
struct SceneInput {
    @builtin(position) clip: vec4<f32>,
    @location(0) world_sun_x: vec4<f32>,
    @location(1) normal_sun_y: vec4<f32>,
    @location(2) uv_env: vec4<f32>,
    @location(3) @interpolate(flat) params: vec4<f32>,
    @location(4) @interpolate(flat) params2: vec4<f32>,
    @location(5) sky_sun_z: vec4<f32>,
    @location(6) wipe_uv: vec3<f32>,
    @location(7) local: vec3<f32>,
};

fn pack_scene_varyings(v: FsIn) -> VsOut {
    return VsOut(v.clip, vec4<f32>(v.world, v.spec_sun.x), vec4<f32>(v.normal, v.spec_sun.y),
        vec4<f32>(v.uv, v.env_uv), v.params, v.params2, vec4<f32>(v.spec_sky, v.spec_sun.z),
        v.wipe_uv, v.local);
}

fn unpack_scene_varyings(v: SceneInput) -> FsIn {
    return FsIn(v.clip, v.world_sun_x.xyz, v.normal_sun_y.xyz, v.uv_env.xy, v.params, v.params2,
        vec3<f32>(v.world_sun_x.w, v.normal_sun_y.w, v.sky_sun_z.w), v.sky_sun_z.xyz,
        v.uv_env.zw, v.wipe_uv, v.local);
}

// Enhanced lighting is per fragment; omit the two unused classic-lighting vectors.
struct EnhancedVertexOut {
    @builtin(position) @invariant clip: vec4<f32>,
    @location(0) world_env_x: vec4<f32>,
    @location(1) normal_env_y: vec4<f32>,
    @location(2) uv_wipe_xy: vec4<f32>,
    @location(3) @interpolate(flat) params: vec4<f32>,
    @location(4) @interpolate(flat) params2: vec4<f32>,
    @location(5) local_wipe_z: vec4<f32>,
};
struct EnhancedSceneInput {
    @builtin(position) clip: vec4<f32>,
    @location(0) world_env_x: vec4<f32>,
    @location(1) normal_env_y: vec4<f32>,
    @location(2) uv_wipe_xy: vec4<f32>,
    @location(3) @interpolate(flat) params: vec4<f32>,
    @location(4) @interpolate(flat) params2: vec4<f32>,
    @location(5) local_wipe_z: vec4<f32>,
};

fn pack_enhanced_varyings(v: FsIn) -> EnhancedVertexOut {
    return EnhancedVertexOut(v.clip, vec4<f32>(v.world, v.env_uv.x),
        vec4<f32>(v.normal, v.env_uv.y), vec4<f32>(v.uv, v.wipe_uv.xy),
        v.params, v.params2, vec4<f32>(v.local, v.wipe_uv.z));
}

fn unpack_enhanced_varyings(v: EnhancedSceneInput) -> FsIn {
    let zero = vec3<f32>(0.0);
    return FsIn(v.clip, v.world_env_x.xyz, v.normal_env_y.xyz, v.uv_wipe_xy.xy,
        v.params, v.params2, zero, zero, vec2<f32>(v.world_env_x.w, v.normal_env_y.w),
        vec3<f32>(v.uv_wipe_xy.zw, v.local_wipe_z.w), v.local_wipe_z.xyz);
}

// Direct3D's D3DTSS_TCI_SPHEREMAP, by which Omsi.exe's environment stage reads the sphere
// map of a [matl_envmap] (0x7ff670): at the vertex, from the reflection R in camera space
// (x right, y up, z ahead), u = Rx/m + 0.5 and v = Ry/m + 0.5 with m = 2|R - (0, 0, 1)| -
// as Windows draws it (wine's d3d9 test_generated_texcoords, measured there). What a pane
// facing the camera mirrors is the map's middle, at half the scale of the u = Rx/2 + 0.5
// taken before (which showed the whole street of the picture across a bus's flank); the
// map's rim is the reflection running on away from the camera, at a grazing angle, where
// the picture swings round between two vertices - the seam the original shows there.
// `eye` is the camera's position, or its mirror image under the road for the player
// vehicle seen in a puddle; the camera's own axes lay the map out either way.
// (The headset: laid out by the bus's heading, level, not by each eye's view.)
fn sphere_map_uv(world: vec3<f32>, n: vec3<f32>, eye: vec3<f32>) -> vec2<f32> {
    let r = reflect(normalize(world - eye), n);
    var right = camera.cam_right.xyz;
    var up = camera.cam_up.xyz;
    if (camera.cam_up.w > 0.5) {
        right = vec3<f32>(cos(camera.cam_right.w), -sin(camera.cam_right.w), 0.0);
        up = vec3<f32>(0.0, 0.0, 1.0);
    }
    let rc = vec3<f32>(dot(r, right), dot(r, up), dot(r, cross(up, right)));
    let m = 2.0 * length(rc - vec3<f32>(0.0, 0.0, 1.0));
    return rc.xy / max(m, 1e-6) + 0.5;
}

// Direct3D's specular term at a vertex (Omsi.exe switches it on in FormActivate, 0x8254e0):
// Omsi.exe's sun (light 0, 0x7089f0: directional, specular = light A) and the light from
// straight above (light 1: specular = light B), each (N.H)^power with the local viewer's
// half vector, only where the light falls on the face, times the material's specular colour
// and clamped at 1 - then interpolated across the face. Computed per pixel instead, every
// small flat part (a gear selector, a switch, a dashboard screen) caught a sharp spot of the
// sun in its middle that the original, lighting only at the corners, never shows.
fn vertex_specular(wp: vec3<f32>, n: vec3<f32>) -> array<vec3<f32>, 2> {
    var out = array<vec3<f32>, 2>(vec3<f32>(0.0), vec3<f32>(0.0));
    if (material.specular.w <= 0.0 || material.params.y >= 0.5 || all(material.specular.rgb == vec3<f32>(0.0))) {
        return out;
    }
    let l = camera.sun_dir.xyz;
    // A light that contributes exactly zero cannot change the highlight. Avoid
    // its half-vector and power calculation, and the viewer vector if both are off.
    let sun = dot(n, l) > 0.0 && camera.sun_dir.w != 0.0 && any(camera.sun_color.rgb != vec3<f32>(0.0));
    let sky = n.z > 0.0 && any(camera.sky_color.rgb != vec3<f32>(0.0));
    if (!sun && !sky) {
        return out;
    }
    let v = normalize(camera.cam_pos.xyz - wp);
    let p = material.specular.w;
    if (sun) {
        out[0] = camera.sun_color.rgb * camera.sun_dir.w * pow(max(dot(n, normalize(v + l)), 0.0), p);
    }
    let up = vec3<f32>(0.0, 0.0, 1.0);
    if (sky) {
        out[1] = camera.sky_color.rgb * pow(max(dot(n, normalize(v + up)), 0.0), p);
    }
    let total = out[0] + out[1];
    let k = min(vec3<f32>(1.0), total) / max(total, vec3<f32>(1e-6));
    out[0] = min(vec3<f32>(1.0), out[0] * k * material.specular.rgb);
    out[1] = min(vec3<f32>(1.0), out[1] * k * material.specular.rgb);
    return out;
}

// How much of the wind takes hold of a tree: on an ordinary day it only stirs, and from a fresh
// wind (10 m/s) on it moves in full.
fn wind_grip(speed: f32) -> f32 {
    return clamp(speed / 10.0, 0.35, 1.0);
}

// Windy trees: how far the wind moves a vertex of a tree's foliage (world, m). `local` is
// the vertex in the mesh, `m` its model matrix, whose origin is the tree's foot.
//
// The tree is bent, not shifted: nothing under its pivot (`material.sway.y`, where the crown
// leaves the trunk) moves, and above it the crown bends over as a cantilever does, by the
// square of the height above the pivot, sinking a little so that its branches keep their
// length. The crown moves as one heavy body - a tree is a lightly damped oscillator, and
// what it does is smooth: no part of the picture moves on its own (each corner of a card
// wobbling in its own phase made the crown jelly).
//
// What bends it is the drag of the air, taken to grow with the wind speed alone, up to some
// 3.5 % of the tree's height at 20 m/s, a storm: with the power 1.5 of a real crown (Vogel's
// reconfiguration exponent) a light wind moved a tree by 2 cm, which nobody saw. The gusts are
// a frozen pattern of faster and slower air carried along at the mean wind (Taylor): three
// smooth waves 54 .. 149 m long, a turbulence intensity of 0.3 as over a town, so that
// neighbouring trees bow together as a gust passes and the ones further on follow - and,
// being smooth, the gusts never stop the tree dead as the corners of a value noise did.
// Around that lean the tree swings at its own natural frequency (0.2 .. 1 Hz, lower the
// taller it is), its amplitude and phase wandering slowly as a resonance driven by
// turbulence does, and a little across the wind; the crown's top lags its middle a little.
// On an ordinary day `wind_grip` holds most of it back: a crown that always bows looks wrong.
fn tree_sway(local: vec3<f32>, m: mat4x4<f32>) -> vec3<f32> {
    let sw = material.sway;
    if (sw.x < 0.5) {
        return vec3<f32>(0.0);
    }
    let wind = camera.tree_wind.xy;
    let speed = length(wind);
    if (speed < 0.05) {
        return vec3<f32>(0.0);
    }
    let h = clamp((local.z - sw.y) / max(sw.z - sw.y, 1e-4), 0.0, 1.0);
    if (h <= 0.0) {
        return vec3<f32>(0.0);
    }
    let scale = length(m[2].xyz);
    let crown = max((sw.z - sw.y) * scale, 0.1);
    let height = max(sw.z * scale, crown);
    let foot = (m * vec4<f32>(0.0, 0.0, 0.0, 1.0)).xyz;
    let foot_map = world_pattern_xy(foot);
    let t = camera.post.y;
    // each tree its own phase
    let seed = hash_cell(floor(foot_map * 2.0), 2000.0);
    let phase = seed * 6.2831853;
    // the gusts at the tree: whole waves per PATTERN_PERIOD (the map position and the
    // drift arrive modulo it), 149, 93 and 54 m long - a gust lasts some seconds; their sum has a standard deviation of
    // 0.51 (0.6, 0.35, 0.2 over sqrt 2), scaled to the turbulence intensity 0.3
    let gp = (foot_map - camera.tree_wind.zw) * (6.2831853 / PATTERN_PERIOD);
    let waves = 0.6 * sin(dot(gp, vec2<f32>(6.0, 3.0)) + 1.3)
        + 0.35 * sin(dot(gp, vec2<f32>(-4.0, 10.0)) + 4.1)
        + 0.2 * sin(dot(gp, vec2<f32>(17.0, -7.0)) + 2.2);
    let gust = max(1.0 + 0.59 * waves, 0.0);
    let along = wind / speed;
    let across = vec2<f32>(-along.y, along.x);
    // the lean under the gusting wind, and the tree's swing about it
    let give = 0.035 * height * sw.w * wind_grip(speed);
    let gust_load = speed * gust / 20.0;
    let lean = give * gust_load;
    // (in strong wind the swing is of the order of the mean lean itself)
    let swing_size = 0.7 * give * speed / 20.0;
    let f0 = clamp(1.6 / sqrt(height), 0.2, 1.0);
    let w0 = 6.2831853 * f0 * t + phase + 0.8 * sin(0.17 * t + 9.0 * seed);
    let envelope = 0.65 + 0.35 * sin(0.23 * t + 5.0 * seed);
    let swing = swing_size * envelope;
    // (the top lags the middle by a fraction of a cycle: the crown bends, not only leans)
    let lag = 0.35 * h;
    let move_xy = along * (lean + swing * sin(w0 - lag)) + across * (0.35 * swing * sin(0.93 * w0 + 1.7 - lag));
    var d = vec3<f32>(move_xy * h * h, 0.0);
    // the crown's big boughs: lobes about the crown's size swaying at about twice the tree's
    // frequency, each with its own slowly wandering phase, harder in a gust - neighbouring
    // parts of the picture move nearly together, so the crown stirs rather than wobbles
    let lm = (m * vec4<f32>(local, 0.0)).xyz;
    let bp = dot(lm, vec3<f32>(0.45, 0.35, 0.3) * (4.0 / crown)) + phase;
    let fb = clamp(2.2 * f0, 0.8, 2.0);
    let wb = 6.2831853 * fb * t + bp + 0.6 * sin(0.31 * t + bp);
    let bough = 0.25 * give * gust_load * h;
    d = d + vec3<f32>(along * sin(wb) + across * 0.5 * sin(1.17 * wb + 2.0), 0.25 * sin(0.9 * wb + 1.0)) * bough;
    // the bent crown keeps its length: it sinks as it leans
    let above = max((local.z - sw.y) * scale, 0.3);
    d.z = d.z - 0.5 * dot(d.xy, d.xy) / above;
    return d;
}

// Where a scene vertex lands on the screen: the main pass's and the depth passes' vertex
// shaders (`vs_main`, `vs_depth`) both take it from here, so that their depths agree to the
// last bit (the main pass tests against the depth the prepass left).
fn depth_plane_normal(e: u32, fallback: vec3<f32>) -> vec3<f32> {
    let encoded = vec2<f32>(models[e * 4u + 1u].w, models[e * 4u + 2u].w);
    if (any(abs(encoded) > vec2<f32>(1.0))) {
        return safe_normal(fallback);
    }
    var n = vec3<f32>(encoded, 1.0 - abs(encoded.x) - abs(encoded.y));
    let fold = clamp(-n.z, 0.0, 1.0);
    n.x += select(fold, -fold, n.x >= 0.0);
    n.y += select(fold, -fold, n.y >= 0.0);
    return normalize(n);
}

fn scene_clip(e: u32, wp: vec4<f32>, nw: vec3<f32>) -> vec4<f32> {
    // Road surfaces (splines, the objects lying on them, a shadow blob) are pulled towards
    // the eye along the line of sight - the picture does not move, only the depth - so that
    // they win over the flush ground beside them. Code 0.9 keeps the surface shading without
    // the pull; painted ground (0.75) stays put.
    let surf = inst_params[e * 2u + 1u].w;
    var cp = wp.xyz;
    if (surf > 0.9) {
        let to = wp.xyz - camera.cam_pos.xyz;
        let d = length(to);
        // The same share of the way to the eye at every vertex (0.3 %, a few millimetres of
        // height seen from the cab): the pulled road is still the plane it was, so a spline
        // laid a millimetre over another - the rails or markings over a road - stays over it
        // however the two are cut into triangles. A fixed 2 cm more along each vertex's own
        // line of sight bowed the road's long triangles over the short ones of what lies on
        // it, by millimetres near the eye, and the rails went under the road there (#1196).
        // (surface objects, 1.25, a little more than the splines under them)
        // (a vehicle's shadow blob, 2: drawn without a depth test in the original, right
        // over the road it lies on - with the road's own pull alone the two fought for
        // every pixel and the road mostly won. Keep the extra bias just above painted
        // road markings; a larger fixed pull can bring the blob through a tyre.)
        // The share stops growing at 5 cm. The pull is a depth, not a place - the picture
        // does not move - but the pole of a traffic light that a mod's map tagged as a
        // surface is pulled with the road under it, and a share still growing at distance
        // (a third of a metre at 90 m) carried the pole through the signal head it stands
        // beside. Capped, the pole stays behind what it stands by, and the depth a road
        // needs over flush ground is a few millimetres at most (a floor raised 3 cm above
        // the road is still seen - `surface_bias_keeps_raised_floors_visible_at_a_distance`).
        // (a road's painted lines, 1.4, a little more again: a crossing object laid over
        // the road covered the lines it overlaps, which in Omsi.exe lie a millimetre over
        // the road and win the depth test against it - #1694)
        let decal = surf > 1.1 && surf < 1.35;
        let paint = surf > 1.35 && surf < 1.5;
        let share = select(select(select(0.003, 0.004, decal), 0.0045, paint), 0.0046, surf > 1.5);
        let fixed = select(select(select(0.0, 0.01, decal), 0.015, paint), 0.018, surf > 1.5);
        // The cap on the share is for upright faces, the poles. A flat surface keeps its
        // share all the way: pulled by the same part of the way to the eye at every vertex
        // the road is still one plane, however long its triangles, and a marking on it keeps
        // its place. Capped at 5 cm the pull of a triangle from the eye to the horizon
        // stopped growing with the distance and turned the road's plane into a bowl: at
        // 40 m from a low eye the road came in front of the lines on it, and they were
        // gone, and back as the bus came on (#3085). (Half a metre of it, at 170 m and
        // beyond: millimetres of height from a driver's eye.)
        let flat = abs(safe_normal(nw).z) > 0.5;
        // (from higher up the share is less, or the road covers the footways and signs laid on it)
        let above = abs(dot(safe_normal(nw), to));
        let keep = select(1.0, min(1.0, 2.0 / max(above, 1e-3)), flat);
        let pull = min(min(share * keep * d, select(0.05, 0.5, flat)) + fixed * keep, d * 0.3);
        cp = wp.xyz - to / max(d, 1e-3) * pull;
    }
    // Omsi.exe draws a model mesh by mesh and subset by subset with LESSEQUAL into a 24-bit
    // depth buffer: of two of its surfaces in one plane - a dashboard and the instruments
    // printed on it - the later one is seen. Here their depths differed by rounding alone
    // and every pixel was a coin toss. A slot lying on an earlier surface of its object
    // (`draw_order_level`, 1 to 3; everything else 0) is brought nearer by two steps, each
    // the same over a whole plane however it is cut into triangles (a step worked out per
    // vertex from its own distance bends the surface): the reversed depth times 1 + 1e-5 a
    // level, above the vertices' rounding; and 2e-5 a level over the plane's distance from
    // the eye, against the tilt the rasterizer's snapping of each corner to a fraction of a
    // pixel gives a triangle's depth, the more the flatter it is seen. Seen from above the
    // plane that lifts it by 3e-5 a level times the distance: 0.9 mm at 10 m at level 3.
    // (The plane's distance is at least 5 % of the vertex's own: the edge of a curved mesh,
    // whose tangent plane runs through the eye, is not pulled metres forward.)
    let clip = camera.view_proj * vec4<f32>(cp, 1.0);
    let encoded_level = models[e * 4u].w;
    let level_code = u32(round(abs(encoded_level)));
    var level = f32(level_code & 3u);
    if (level <= 0.0) {
        return clip;
    }
    let plane_normal = depth_plane_normal(e, nw);
    let distance = length(cp - camera.cam_pos.xyz);
    var shared_cap = 1e30;
    // Only a nearby surface on the viewer's side can be overtaken by the depth step.
    let has_positive_cap = (level_code & 0x400000u) != 0u;
    let has_negative_cap = (level_code & 0x800000u) != 0u;
    if (has_positive_cap || has_negative_cap) {
        let positive_view = dot(plane_normal, camera.cam_pos.xyz - cp) >= 0.0;
        let has_view_cap = select(has_negative_cap, has_positive_cap, positive_view);
        if (has_view_cap) {
            let cap = select(
                f32((level_code >> 12u) & 1023u),
                f32((level_code >> 2u) & 1023u),
                positive_view,
            ) * 1e-6;
            if encoded_level < 0.0 || level >= 2.0 {
                shared_cap = cap;
            } else {
                level = min(level, cap / max(3e-5 * distance, 1e-9));
            }
        }
    }
    let at_eye = (camera.view_proj * vec4<f32>(camera.cam_pos.xyz, 1.0)).z;
    let plane = max(abs(dot(plane_normal, cp - camera.cam_pos.xyz)), 0.05 * distance);
    let slant = level * 2e-5 * at_eye * clip.w / plane;
    var depth = clip.z * (1.0 + level * 1e-5) + slant;
    // 共面的框線和文字不會因幾何法線不同而得到不同的深度上限。
    if shared_cap < distance {
        depth = min(depth, clip.z + at_eye * shared_cap / max(distance - shared_cap, 1e-9));
    }
    return vec4<f32>(clip.xy, depth, clip.w);
}

// How far off a tree's first tufts come, in its own heights (omsi-scene's `tree_shape` stops
// drawing them a little nearer, where next to nothing of them shows).
const TUFT_REACH: f32 = 8.0;
// And a hedge its own, in metres (omsi-scene's `hedge`).
const HEDGE_REACH: f32 = 22.0;

fn is_hedge() -> bool {
    return material.sway.x > 1.5 && material.sway.x < 2.5;
}

fn has_tufts() -> bool {
    return is_tree_card() || is_hedge();
}

// A vertex of a tree's tuft (`add_tufts` in omsi-scene): the normal is no normal there.
fn is_tuft(normal: vec3<f32>) -> bool {
    return has_tufts() && normal.z > 1.5;
}

// A vertex of the round trunk a tree has close by (`add_trunk` in omsi-scene).
fn is_trunk(normal: vec3<f32>) -> bool {
    return is_tree_card() && normal.z > 8.0;
}

// 0 on a tuft's rim, 1 in its middle and on everything else but a crown thinned by the winter;
// 2 on a round trunk, which `tree_card_fade` leaves whole.
fn tuft_middle(normal: vec3<f32>) -> f32 {
    if (is_trunk(normal)) {
        return 2.0;
    }
    let card = select(1.0, 0.38, is_tree_card() && normal.z > 1.1);
    return select(card, fract(normal.z * 0.5) * 2.0, is_tuft(normal));
}

// 1 where a tree shows its tufts, falling to 0 at the end of their reach.
fn tuft_near(m: mat4x4<f32>) -> f32 {
    let reach = select(TUFT_REACH, HEDGE_REACH, is_hedge()) * length(m[2].xyz);
    let far = length(camera.cam_pos.xyz - m[3].xyz) / reach;
    return 1.0 - smoothstep(select(0.4, 0.7, is_hedge()), 1.0, far);
}

// How much of a tuft has come (0..1): each at its own distance, or the whole crown changes at once.
fn tuft_grown(middle: vec3<f32>, m: mat4x4<f32>) -> f32 {
    let start = 0.6 * tuft_own(middle);
    return smoothstep(start, start + 0.4, tuft_near(m));
}

// `tuft_middle` for the cut-out: a tuft comes leaf by leaf (`leaves_left`), at its own place.
fn tuft_shown(local: vec3<f32>, normal: vec3<f32>, m: mat4x4<f32>) -> f32 {
    let middle = tuft_middle(normal);
    if (!is_tuft(normal) || is_trunk(normal) || is_leaf(normal)) {
        return middle;
    }
    return middle * tuft_grown(local, m);
}

// What the fragment stage needs of a tree's card (`FsIn::wipe_uv`, which no tree uses): the
// tuft's middle; how much farther towards the sun it looks its shadow up (m), so that a tuft
// behind the trunk is not black with the shadow of its own cards; and its shade - the cards
// are the crown's dark inside once the tufts stand round them, a tuft's rim lies deeper than
// its middle.
fn tree_detail(local: vec3<f32>, normal: vec3<f32>, m: mat4x4<f32>) -> vec3<f32> {
    let middle = tuft_middle(normal);
    if (!detailed_trees() || !has_tufts()) {
        return vec3<f32>(middle, 0.0, 1.0);
    }
    if (is_leaf(normal)) {
        return vec3<f32>(1.0, 0.0, 1.5);
    }
    let near = tuft_near(m);
    // (no two trees of a row the same green)
    let tint = 1.0 + 0.1 * sin(tree_phase(m));
    if (is_trunk(normal)) {
        return vec3<f32>(middle, 0.0, tint);
    }
    if (!is_tuft(normal)) {
        let crown = smoothstep(material.sway.y, material.sway.y + 0.15, local.z);
        return vec3<f32>(middle, 0.0, tint * (1.0 - 0.3 * near * crown));
    }
    if (is_hedge()) {
        return vec3<f32>(tuft_shown(local, normal, m), 1.0, tint * mix(0.75, 1.15, middle));
    }
    let out = (m * vec4<f32>(local.xy, 0.0, 0.0)).xy;
    let sun = camera.sun_dir.xyz;
    let behind = max(-dot(out, sun.xy), 0.0) / max(dot(sun.xy, sun.xy), 0.1);
    return vec3<f32>(tuft_shown(local, normal, m), min(2.0 * behind, 14.0), tint * mix(1.0, mix(0.75, 1.15, middle), near));
}

fn tuft_own(middle: vec3<f32>) -> f32 {
    return fract(dot(middle, vec3<f32>(37.1, 17.7, 53.3)));
}

fn tree_phase(m: mat4x4<f32>) -> f32 {
    return 6.2831853 * dot(world_pattern_xy(m[3].xyz), vec2<f32>(0.37, 0.61));
}

// How the wind stirs a tuft: how far it moves (m) and how much it turns (w, radians). Each
// has its own pace, and the air passes over the crown in waves, some tufts still while the
// next ones stir.
fn tuft_stir(middle: vec3<f32>, m: mat4x4<f32>, t: f32) -> vec4<f32> {
    let wind = camera.tree_wind.xy;
    let speed = length(wind);
    if (material.sway.x < 0.5 || speed < 0.05) {
        return vec4<f32>(0.0);
    }
    let along = wind / speed;
    let at = (m * vec4<f32>(middle, 0.0)).xyz;
    let own = tuft_own(middle);
    let tree = tree_phase(m);
    let wave = 0.55 + 0.45 * sin(1.3 * t + tree - dot(at.xy, along) * 0.5 - at.z * 0.35);
    let a = 6.2831853 * ((0.3 + 0.3 * own) * t + own) + tree;
    let force = min(speed / 8.0, 2.0) * wind_grip(speed) * wave;
    let size = length(m[2].xyz) * material.sway.z * 0.01 * force;
    let push = along * sin(a) + vec2<f32>(-along.y, along.x) * (0.4 * sin(1.31 * a + 1.0));
    return vec4<f32>(vec3<f32>(push, 0.6 * sin(1.7 * a + 2.0)) * size, 0.1 * force * sin(0.83 * a + 3.0));
}

fn is_leaf(normal: vec3<f32>) -> bool {
    return is_tree_card() && normal.z > 6.5 && normal.z < 8.0;
}

// A falling leaf is too small to see from as far as the tufts.
fn leaf_near(m: mat4x4<f32>) -> f32 {
    return 1.0 - smoothstep(2.8, 4.0, length(camera.cam_pos.xyz - m[3].xyz) / length(m[2].xyz));
}

// A leaf an autumn tree loses: it comes off at a twig, rocks down to the ground turning over,
// drifts with the wind, lies there a while, and is gone; then the next one comes off.
fn leaf_place(leaf: vec3<f32>, corner: vec2<f32>, m: mat4x4<f32>, time: f32) -> vec3<f32> {
    let own = fract(dot(leaf, vec3<f32>(37.1, 17.7, 53.3)));
    let high = leaf.z * length(m[2].xyz);
    let falls = high / 0.9;
    let cycle = falls + 5.0 + 9.0 * own;
    let turns = time / cycle + own + tree_phase(m) * 0.16;
    let since = fract(turns) * cycle;
    let s = min(since, falls);
    // (never from the same twig twice)
    let a = floor(turns) * 2.4;
    let twig = vec2<f32>(leaf.x * cos(a) - leaf.y * sin(a), leaf.x * sin(a) + leaf.y * cos(a));
    let air = smoothstep(0.0, 1.5, falls - since);
    let wind = camera.tree_wind.xy;
    let drift = wind * min(0.25, 0.6 / max(length(wind), 0.01)) * s;
    let rock = vec2<f32>(sin(2.1 * s + 6.28 * own), 0.6 * sin(1.7 * s + 11.0 * own)) * 0.35;
    let middle = m[3].xyz + vec3<f32>((m * vec4<f32>(twig, 0.0, 0.0)).xy + drift + rock,
        high - 0.9 * s + 0.12 * sin(4.2 * s + 9.0 * own) * air + 0.03);
    let turn = 1.3 * s + 20.0 * own;
    let tilt = 1.2 * sin(2.6 * s + 6.28 * own) * air;
    let right = vec3<f32>(cos(turn), sin(turn), 0.0);
    let up = vec3<f32>(-sin(turn) * cos(tilt), cos(turn) * cos(tilt), sin(tilt));
    let size = smoothstep(0.0, 0.5, since) * smoothstep(0.0, 1.0, cycle - since) * leaf_near(m);
    return middle + (right * corner.x + up * corner.y) * size;
}

// Where a vertex stands in the wind. A tuft - a piece of the tree's picture, all of it at
// its middle in the mesh - is spread out there, half towards the eye; behind the trunk, where the
// cards hide it, it shrinks to nothing.
fn scene_place(local: vec3<f32>, normal: vec3<f32>, uv: vec2<f32>, m: mat4x4<f32>) -> vec4<f32> {
    return scene_place_at(local, normal, uv, m, camera.post.y);
}

fn scene_place_at(local: vec3<f32>, normal: vec3<f32>, uv: vec2<f32>, m: mat4x4<f32>, time: f32) -> vec4<f32> {
    if (is_leaf(normal)) {
        return vec4<f32>(leaf_place(local, normal.xy, m, time), 1.0);
    }
    var at = local;
    if (detailed_trees() && is_tree_card()) {
        // Close by the round trunk stands in for the flat one: it swells round it first, then
        // the flat one folds into its middle.
        let turn = 2.0 * tuft_near(m);
        if (is_trunk(normal)) {
            at -= vec3<f32>(normal.xy, 0.0) * (1.0 - min(turn, 1.0));
        } else if (!is_tuft(normal)) {
            at += vec3<f32>(normal.xy, 0.0) * clamp(turn - 1.0, 0.0, 1.0);
        }
    }
    let tuft = is_tuft(normal) && !is_trunk(normal);
    if (tuft && tuft_grown(local, m) <= 0.0) {
        return m[3];
    }
    let own = m * vec4<f32>(at, 1.0) + vec4<f32>(tree_sway(at, m), 0.0);
    if (!tuft) {
        return own;
    }
    let to_eye = safe_normal(camera.cam_pos.xyz - own.xyz);
    let out = own.xy - m[3].xy;
    let side = dot(out, to_eye.xy) / max(length(out) * length(to_eye.xy), 1e-4);
    let size = select(smoothstep(-0.5, -0.15, side), 1.0, is_hedge());
    if (size <= 0.0) {
        return own;
    }
    let wide = length(m[0].xyz);
    let high = length(m[2].xyz);
    // (half outwards: turned wholly to the eye, the crown's leaves spun round as the bus went by)
    let outwards = select(0.8, 0.0, is_hedge()) * out / max(length(out), 0.5);
    let facing = safe_normal(to_eye + vec3<f32>(outwards, 0.0));
    let right = safe_normal(vec3<f32>(-facing.y, facing.x, 0.0));
    let up = cross(facing, right);
    let stir = tuft_stir(local, m, time);
    let corner = vec2<f32>(normal.x * wide, normal.y * high) * size;
    let turned = corner * cos(stir.w) + vec2<f32>(-corner.y, corner.x) * sin(stir.w);
    return vec4<f32>(own.xyz + stir.xyz + right * turned.x + up * turned.y, 1.0);
}

// A vertex's place in the picture. A round trunk shows its bark to the eye from every side: laid
// round it, the picture was stretched to a blur and met itself in a seam.
fn scene_uv(uv: vec2<f32>, normal: vec3<f32>, m: mat4x4<f32>) -> vec2<f32> {
    if (!is_trunk(normal)) {
        return uv;
    }
    let to_eye = camera.cam_pos.xy - m[3].xy;
    let right = vec2<f32>(-to_eye.y, to_eye.x) / max(length(to_eye), 1e-4);
    let out = (m * vec4<f32>(normal.xy, 0.0, 0.0)).xy / length(m[0].xyz);
    // (its very edge is see-through)
    return uv + vec2<f32>(0.85 * dot(out, right), 0.0);
}

fn is_tree_card() -> bool {
    return material.params.y > 0.1 && material.params.y < 0.2;
}

fn is_tree_crown() -> bool {
    return is_tree_card() || (material.sway.x > 0.5 && material.sway.z - material.sway.y > 2.5);
}

fn detailed_trees() -> bool {
    return DETAILED_TREES;
}

fn tree_crown_normal(local: vec3<f32>, m: mat4x4<f32>, up: vec3<f32>) -> vec3<f32> {
    let pivot = select(0.28, material.sway.y, material.sway.x > 0.5);
    let centre = mix(pivot, select(1.0, material.sway.z, material.sway.x > 0.5), 0.45);
    // (never downwards: against `up` it cancels out and flips, a black edge across the crown)
    let out = (m * vec4<f32>(local.x, local.y, max(local.z - centre, 0.0), 0.0)).xyz;
    let crown = smoothstep(pivot * 0.5, pivot + 0.1, local.z);
    return safe_normal(mix(up, safe_normal(out), 0.65 * crown));
}

fn leaf_noise(cell: vec2<f32>) -> f32 {
    let c0 = floor(cell);
    let k = smoothstep(vec2<f32>(0.0), vec2<f32>(1.0), cell - c0);
    return mix(
        mix(hash_cell(c0, 128.0), hash_cell(c0 + vec2<f32>(1.0, 0.0), 128.0), k.x),
        mix(hash_cell(c0 + vec2<f32>(0.0, 1.0), 128.0), hash_cell(c0 + vec2<f32>(1.0), 128.0), k.x),
        k.y,
    );
}

fn leaves_left(uv: vec2<f32>, left: f32) -> f32 {
    if (left <= 0.0 || left >= 1.0) {
        return left;
    }
    let leaf = mix(leaf_noise(uv * 32.0), leaf_noise(uv * 118.0), 0.6);
    return smoothstep(leaf - 0.05, leaf + 0.05, left);
}

// How much of a leaf picture seen side-on is left: it thins out leaf by leaf towards its edge
// on view. Cut at one angle, it ended in a straight line that moved along ahead of the bus.
fn tree_card_fade(world: vec3<f32>, uv: vec2<f32>, middle: f32) -> f32 {
    // Shrubs and hedges bend from the ground (up to 3 m in foliage_sway).
    // Keep their long side visible between the short crosswise cards, as a taller plant's
    // whose cards mostly stand one way (sway.x 3).
    let crown_mesh = material.sway.x > 0.5 && material.sway.x < 1.5
        && material.sway.z - material.sway.y > 3.0;
    if (!detailed_trees() || (!has_tufts() && !crown_mesh) || middle > 1.5) {
        return 1.0;
    }
    if (is_hedge()) {
        // (its picture is several times as long as it is high)
        return leaves_left(uv * vec2<f32>(5.0, 1.0), smoothstep(0.0, 0.7, middle));
    }
    let c = cross(dpdx(world), dpdy(world));
    let v = (camera.cam_pos.xyz - world).xy;
    if (dot(c, c) < 1e-20 || dot(v, v) < 1e-6) {
        return 1.0;
    }
    let n = normalize(c);
    let upright = smoothstep(0.6, 0.9, length(n.xy));
    let facing = abs(dot(normalize(n.xy + vec2<f32>(1e-6, 0.0)), normalize(v)));
    // (a tuft is leafy at its rim as well: cut straight, it would show as a tile)
    let left = mix(1.0, smoothstep(0.1, 0.5, facing), upright) * smoothstep(0.0, 0.7, middle);
    return leaves_left(uv, left);
}

fn scene_vertex(in: VsIn, classic_lighting: bool) -> FsIn {
    let e = draw_list[in.inst];
    let pr = inst_params[e * 2u];
    var out: FsIn;
    // Every vertex of a hidden slot is clipped; do not fetch its model or shade it.
    if (pr.y < 0.5) {
        out.clip = vec4<f32>(0.0, 0.0, 2.0, 1.0);
        return out;
    }
    let m = model_matrix(e);
    let wp = scene_place(in.pos, in.normal, in.uv, m);
    let nw = (m * vec4<f32>(in.normal, 0.0)).xyz;
    out.clip = scene_clip(e, wp, nw);
    out.world = wp.xyz;
    out.local = in.pos;
    // (a tree card's normal says more than its way, `tree_mesh_data`)
    out.normal = safe_normal(select(nw, m[2].xyz, is_tree_card()));
    if (is_trunk(in.normal)) {
        // (half upright like the tufts: level, its far side from the sun stood black)
        out.normal = safe_normal(safe_normal((m * vec4<f32>(in.normal.xy, 0.0, 0.0)).xyz) + vec3<f32>(0.0, 0.0, 0.8));
    } else if (detailed_trees() && (is_tree_crown() || is_hedge())) {
        let tuft = is_tuft(in.normal);
        out.normal = tree_crown_normal(in.pos, m, select(out.normal, vec3<f32>(0.0, 0.0, 1.0), tuft));
        if (tuft) {
            // (rounded: its rim turns away from its middle; and half upright, or the tufts
            // on the crown's far side from the sun stand black before its lit cards)
            let middle = (m * vec4<f32>(in.pos, 1.0)).xyz;
            let round = safe_normal(wp.xyz - middle) * (0.5 * (1.0 - tuft_middle(in.normal)));
            out.normal = safe_normal(out.normal + vec3<f32>(0.0, 0.0, 0.8) + round);
        }
    }
    let params2 = inst_params[e * 2u + 1u];
    // Only the classic fragment shader consumes the vertex-lit specular terms.
    // Enhanced computes them per fragment.
    if (classic_lighting) {
        let sp = vertex_specular(wp.xyz, out.normal);
        out.spec_sun = sp[0];
        out.spec_sky = sp[1];
    }
    out.env_uv = vec2<f32>(0.5);
    if (material.params2.y > 0.0) {
        out.env_uv = sphere_map_uv(wp.xyz, out.normal, camera.cam_pos.xyz);
    }
    // (a texture-rain film, `MaterialExtra::texture_rain`: its drops a third the size)
    let k = select(1.0, 3.0, material.sway.x < 0.5 && material.sway.w < -1.5);
    out.uv = (scene_uv(in.uv, in.normal, m) + pr.zw) * k;
    out.params = vec4<f32>(pr.xy, pr.zw * k);
    out.params2 = params2;
    out.wipe_uv = tree_detail(in.pos, in.normal, m);
    if (material.wipe_bounds.z != 0.0) {
        let side_pane = material.wipe_bounds.z < 0.0;
        let pane = select(in.pos.xz, in.pos.yz, side_pane);
        out.wipe_uv = vec3<f32>((pane - material.wipe_bounds.xy) * abs(material.wipe_bounds.zw), select(in.pos.y, in.pos.x, side_pane));
    }
    return out;
}

@vertex
fn vs_main(in: VsIn) -> VsOut {
    return pack_scene_varyings(scene_vertex(in, true));
}

@vertex
fn vs_enhanced_main(in: VsIn) -> EnhancedVertexOut {
    return pack_enhanced_varyings(scene_vertex(in, false));
}

// What the depth-only passes (the depth prepass, the multisampled prefill) take from a
// vertex: its place and what a cut-out or a transmap needs to decide its coverage. The
// highlights, the sphere map and the normal of `vs_main` are not worked out for them.
struct DepthOut {
    @builtin(position) @invariant clip: vec4<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) @interpolate(flat) params: vec4<f32>,
    // the instance's surface code (`inst_params` w, see `scene_clip`)
    @location(4) surf: f32,
    @location(5) world: vec3<f32>,
};
struct DepthIn {
    @builtin(position) clip: vec4<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) @interpolate(flat) params: vec4<f32>,
    @location(4) surf: f32,
    @location(5) world: vec3<f32>,
};

struct ShadowOut {
    @builtin(position) @invariant clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) uv_shift: vec2<f32>,
    @location(2) @interpolate(flat) middle: f32,
};
struct ShadowIn {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) uv_shift: vec2<f32>,
    @location(2) @interpolate(flat) middle: f32,
};

@vertex
fn vs_depth(in: VsIn) -> DepthOut {
    let e = draw_list[in.inst];
    let pr = inst_params[e * 2u];
    var out: DepthOut;
    // Every vertex of a hidden slot is clipped; do not fetch its model or shade it.
    if (pr.y < 0.5) {
        out.clip = vec4<f32>(0.0, 0.0, 2.0, 1.0);
        return out;
    }
    let m = model_matrix(e);
    let wp = scene_place(in.pos, in.normal, in.uv, m);
    out.clip = scene_clip(e, wp, (m * vec4<f32>(in.normal, 0.0)).xyz);
    out.world = wp.xyz;
    out.uv = scene_uv(in.uv, in.normal, m) + pr.zw;
    out.params = pr;
    // (a tree is no surface)
    out.surf = select(inst_params[e * 2u + 1u].w, tuft_shown(in.pos, in.normal, m), is_tree_crown() || is_hedge());
    return out;
}

struct VehicleBox { a: vec4<f32>, b: vec4<f32>, c: vec4<f32> };
struct VehicleReflection { plane: vec4<f32>, parts: array<VehicleBox, 4> };
@group(2) @binding(0) var<uniform> vehicle_reflection: VehicleReflection;

@vertex
fn vs_puddle_vehicle(in: VsIn) -> VsOut {
    let e = draw_list[in.inst];
    let m = model_matrix(e);
    var out: FsIn;
    out.world = (m * vec4<f32>(in.pos, 1.0)).xyz;
    out.normal = safe_normal((m * vec4<f32>(in.normal, 0.0)).xyz);
    let pr = inst_params[e * 2u];
    out.uv = in.uv + pr.zw;
    out.params = pr;
    out.params2 = inst_params[e * 2u + 1u];
    out.spec_sun = vec3<f32>(0.0);
    out.spec_sky = vec3<f32>(0.0);
    let plane = vehicle_reflection.plane;
    // the sphere map from the reflected eye fs_puddle_vehicle shades the vehicle from
    out.env_uv = sphere_map_uv(out.world, out.normal, camera.cam_pos.xyz - 2.0 * plane.xyz * (dot(plane.xyz, camera.cam_pos.xyz) - plane.w));
    let reflected = out.world - 2.0 * plane.xyz * (dot(plane.xyz, out.world) - plane.w);
    out.clip = camera.view_proj * vec4<f32>(reflected, 1.0);
    if (out.params.y < 0.5) { out.clip = vec4<f32>(0.0, 0.0, 2.0, 1.0); }
    return pack_scene_varyings(out);
}

// Close an open legacy underbody with one depth-tested face in the same reflected
// view. Wheels and authored panels occlude it normally; no screen-space bands.
@vertex
fn vs_puddle_chassis(@builtin(vertex_index) i: u32, @builtin(instance_index) part: u32) -> @builtin(position) vec4<f32> {
    let corners = array<vec2<f32>, 6>(vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(-1.0, 1.0));
    let box = vehicle_reflection.parts[part];
    let local = corners[i] * max(box.b.yz - vec2<f32>(0.12, 0.18), vec2<f32>(0.0)) + box.c.xy;
    let sh = box.a.w;
    let ch = box.b.x;
    let xy = box.a.xy + vec2<f32>(local.x * ch + local.y * sh, -local.x * sh + local.y * ch);
    let plane = vehicle_reflection.plane;
    let road_z = (plane.w - dot(plane.xy, xy)) / plane.z;
    let z = max(road_z + 0.18, box.a.z + box.c.z - box.b.w + 0.04);
    let world = vec3<f32>(xy, z);
    let reflected = world - 2.0 * plane.xyz * (dot(plane.xyz, world) - plane.w);
    return camera.view_proj * vec4<f32>(reflected, 1.0);
}

