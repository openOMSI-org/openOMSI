struct Camera {
    view_proj: mat4x4<f32>,
    cam_pos: vec4<f32>,
    world_origin: vec4<f32>, // world-space origin removed from render coordinates
    sun_dir: vec4<f32>,      // xyz direction to the sun, w intensity
    ambient: vec4<f32>,      // rgb ambient (envir light C)
    fog: vec4<f32>,          // rgb, density
    sun_color: vec4<f32>,    // rgb (envir light A), w night factor 0..1 (nightmap strength)
    sky_color: vec4<f32>,    // rgb secondary light from above (envir light B), w 1 = vanilla (as OMSI 2), 0 = Vanilla+
    light_grid: vec4<f32>,   // x,y grid origin (render-origin relative), z cell size, w cells per side
    sky: vec4<f32>,
    cam_right: vec4<f32>,
    cam_up: vec4<f32>,
    clouds: vec4<f32>,
    light_view_proj: mat4x4<f32>,
    light_view_proj_far: mat4x4<f32>,
    shadow: vec4<f32>,       // x enabled, y texel size, z near cascade half range
    post: vec4<f32>,         // x enhanced, y time, zw sun ndc
    inside_a: vec4<f32>,     // player vehicle box: origin xyz, sin(heading)
    inside_b: vec4<f32>,     // cos(heading), half extents xyz
    inside_c: vec4<f32>,     // box centre offset xyz, w = 1 when there is a box, 2 with the eye in it, and some eighths more seen from aboard (`saloon_open`)
    flags: vec4<f32>,        // x detail texturing, y enhanced graphics, z never set (see fs_main's end), w close cascade half range
    light_view_proj_close: mat4x4<f32>,
    wind: vec4<f32>,         // the player's vehicle's velocity (m/s, world): the airstream on its glass
    // Enhanced: the lamps' shadow maps (the tiles under the far map; zero where nothing is
    // drawn) and where the tiles lie: x a tile's side, y tiles to a row, z the far map's
    // texture height, w the number of tiles (`LampAtlas::uniform`)
    lamp_view_proj: array<mat4x4<f32>, 56>,
    lamp_atlas: vec4<f32>,
    // Windy trees: xy the weather's wind (m/s, world; 0 with the setting off), zw how far
    // the air has carried the gusts since the start (m, modulo PATTERN_PERIOD)
    tree_wind: vec4<f32>,
    // an articulated bus's rear section (as inside_*): read by the snowfall and, for the rain
    // and the windows' light on a vehicle's parts, by `rear_section_open` - a test of it here,
    // inlined into every use of inside_vehicle, brought Apple's M4 shader compiler down (see
    // 0.2.21's Metal note)
    inside2_a: vec4<f32>,
    inside2_b: vec4<f32>,
    inside2_c: vec4<f32>,
    // Enhanced: the field each light cookie layer covers (xy: the tangents of its half
    // angles across and up; z: its first record in the light buffer), see enhanced.wgsl
    // `cookie_light`
    cookies: array<vec4<f32>, 8>,
    // Enhanced: the lights of the player's saloon that have a shadow map (their places in the
    // light buffer, 4 a vector, -1 for none): see `cabin_visibility`
    cabin_lamps: array<vec4<f32>, 4>,
    // x: the textures' mip bias (FSR 1: negative, see `CameraUniform::lod`)
    lod: vec4<f32>,           // x mip bias, y ground-prepass flag, z road sunlight glare, w air temperature (degC)
    // x frost on the player's bus's panes, y how far its defroster has cleared the windscreen
    glass: vec4<f32>,
    // the classic picture's headlight (`CameraUniform::spot`, see `classic_spot`)
    spot: array<vec4<f32>, 4>,
    // x: the `ground_bump` graphics option - fine relief from the surface texture where no
    // normal map is supplied (Enhanced only)
    // z: 1 where the trees' shadows sway with them (`Lighting::moving_tree_shadows`)
    ground: vec4<f32>,
    // (the tunnel tubes about, `CameraUniform::tunnels`: read by the scene shader only)
    tunnels: array<vec4<f32>, 64>,
};

// 1 when the point lies inside the player's vehicle (its [boundingbox], shrunk a little so
// that the outer skin, the glass and the roof stay outside): weather stays out of the cab.
// The side/front/back shrink was a bare 0.12 m, which left an interior fixture close to the
// wall (a window sill, the handbrake by the windscreen) just outside the box, wearing the
// up-facing wet/snow coat meant for the body panel beside it (see the `outside` weight
// below). A previous fix WIDENED this margin to 0.6 m, reasoning by analogy with the falling-
// particle exclusion box in `rain.rs` - but that box works the other way round (its margin
// is added, growing the excluded region outward, away from the body) from this one (whose
// margin is subtracted, shrinking the "inside" region inward, toward the body): widening it
// here shrank the cabin's own "inside" zone and threw the *whole* cabin outside it, coating
// the entire interior in snow instead of just the ledge. Narrowed to 0.03 m instead - just
// enough that the true outer skin and glass stay outside, without giving up real interior
// floor space near the wall.
// A normal of no length (a mesh saved with zero normals) is upright instead of NaN:
// normalize(0) is NaN on Vulkan and Metal and the pixel went black.
fn safe_normal(v: vec3<f32>) -> vec3<f32> {
    let d = dot(v, v);
    if (d > 1e-20) {
        return v * inverseSqrt(d);
    }
    return vec3<f32>(0.0, 0.0, 1.0);
}

fn inside_vehicle(world: vec3<f32>) -> f32 {
    if (camera.inside_c.w < 0.5) {
        return 0.0;
    }
    let d = world - camera.inside_a.xyz;
    let sh = camera.inside_a.w;
    let ch = camera.inside_b.x;
    let x = d.x * ch - d.y * sh - camera.inside_c.x;
    let y = d.x * sh + d.y * ch - camera.inside_c.y;
    let z = d.z - camera.inside_c.z;
    let h = camera.inside_b.yzw;
    let in_x = abs(x) < h.x - 0.03;
    let in_y = abs(y) < h.y - 0.03;
    let in_z = z > -h.z - 0.6 && z < h.z - 0.03;
    return select(0.0, 1.0, in_x && in_y && in_z);
}

// 1 when the point belongs to the player's vehicle: its `[boundingbox]` grown a little,
// so that the skin and the glass the cab test (`inside_vehicle`) leaves out are in.
fn near_player_vehicle(world: vec3<f32>) -> f32 {
    if (camera.inside_c.w < 0.5) {
        return 0.0;
    }
    let d = world - camera.inside_a.xyz;
    let sh = camera.inside_a.w;
    let ch = camera.inside_b.x;
    let x = d.x * ch - d.y * sh - camera.inside_c.x;
    let y = d.x * sh + d.y * ch - camera.inside_c.y;
    let z = d.z - camera.inside_c.z;
    let h = camera.inside_b.yzw + vec3<f32>(0.25);
    return select(0.0, 1.0, abs(x) < h.x && abs(y) < h.y && abs(z) < h.z);
}

// How much of the way from the camera to `world` lies outside the player's vehicle: there is
// no fog in the cab. From the driver's seat the whole saloon (seats 2 m away, the doors 5 m
// away) took the fog of that distance and in thick ground fog the interior went milky, the
// door panes nearly opaque - outside the bus there was nothing of the kind. The box is the
// one `inside_vehicle` uses; the part of the ray inside it is taken off the fogged distance.
fn fog_distance(world: vec3<f32>) -> f32 {
    let full = distance(world, camera.cam_pos.xyz);
    if (camera.inside_c.w < 0.5) {
        return full;
    }
    let sh = camera.inside_a.w;
    let ch = camera.inside_b.x;
    let to_local = fn_box_local(camera.cam_pos.xyz);
    let p1 = fn_box_local(world);
    let d = p1 - to_local;
    let h = camera.inside_b.yzw;
    // slab test of the segment against the box (x, y the plan, z height)
    let still = abs(d) < vec3<f32>(1e-6);
    if (any(still & (abs(to_local) > h))) {
        return full;
    }
    let along = select(d, vec3<f32>(1.0), still);
    let a = (-h - to_local) / along;
    let b = (h - to_local) / along;
    let enter = select(min(a, b), vec3<f32>(0.0), still);
    let leave = select(max(a, b), vec3<f32>(1.0), still);
    let t0 = max(max(enter.x, enter.y), max(enter.z, 0.0));
    let t1 = min(min(leave.x, leave.y), min(leave.z, 1.0));
    if (t1 <= t0) {
        return full;
    }
    return max(full * (1.0 - (t1 - t0)), 0.0);
}

// A point in the player's vehicle box frame (centred, x across, y along, z up).
fn fn_box_local(world: vec3<f32>) -> vec3<f32> {
    let d = world - camera.inside_a.xyz;
    let sh = camera.inside_a.w;
    let ch = camera.inside_b.x;
    return vec3<f32>(d.x * ch - d.y * sh - camera.inside_c.x, d.x * sh + d.y * ch - camera.inside_c.y, d.z - camera.inside_c.z);
}

fn own_vehicle_blocks(p: vec3<f32>, l: vec3<f32>) -> bool {
    if (camera.inside_c.w < 1.5) {
        return false;
    }
    return own_vehicle_blocks_local(fn_box_local(p), l);
}

// Light loops share the receiver's transform instead of rotating it for every lamp.
fn own_vehicle_blocks_local(p_local: vec3<f32>, l: vec3<f32>) -> bool {
    if (camera.inside_c.w < 1.5) {
        return false;
    }
    let a = fn_box_local(l);
    let h = camera.inside_b.yzw - vec3<f32>(0.15);
    if (all(abs(a) < h)) {
        return false;
    }
    let d = p_local - a;
    let inv = 1.0 / select(d, vec3<f32>(1e-6), abs(d) < vec3<f32>(1e-6));
    let lo = (-h - a) * inv;
    let hi = (h - a) * inv;
    let near = min(lo, hi);
    let far = max(lo, hi);
    return min(1.0, min(far.x, min(far.y, far.z))) > max(0.0, max(near.x, max(near.y, near.z)));
}

// How much of the sun's and the sky's light a tube keeps out (`TUNNEL_DARKNESS` of the CPU side).
const TUBE_DARKNESS: f32 = 0.88;

// How much of the sun and the sky's light a surface at `p` with the normal `n` keeps: 1 in the
// open, an eighth inside the tube of a tunnel (`CameraUniform::tunnels`: the sun does not reach
// into it, and what leaks in at the mouths is a little). A tube is a prism as wide and high as
// its profile, flat at its ends; what lies in it is dark - the road, the walls and ceiling
// from inside, the vehicles - and what lies at its skin facing outwards (the roof, the outer
// walls) is in the sun.
fn tube_open(p: vec3<f32>, n: vec3<f32>) -> f32 {
    var inside = 0.0;
    for (var k = 0; k < 32; k = k + 1) {
        let a = camera.tunnels[k * 2];
        let b = camera.tunnels[k * 2 + 1];
        if (b.w < 0.5) {
            break;
        }
        let hw = a.w + 0.1;
        let top = b.w - 1.0;
        let ab = b.xyz - a.xyz;
        let len2 = max(dot(ab.xy, ab.xy), 0.0001);
        let t = dot(p.xy - a.xy, ab.xy) / len2;
        let foot = a.xy + ab.xy * t;
        let floor_z = a.z + ab.z * clamp(t, 0.0, 1.0);
        let d = length(p.xy - foot);
        if (d > hw + 0.3) {
            continue;
        }
        let beyond = max(max(-t, t - 1.0), 0.0) * sqrt(len2);
        let dz = p.z - floor_z;
        var w = (1.0 - smoothstep(hw, hw + 0.3, d)) * (1.0 - smoothstep(0.0, 0.4, beyond));
        w = w * smoothstep(-1.5, -0.5, dz) * (1.0 - smoothstep(top + 0.3, top + 0.8, dz));
        // (at the skin, a surface that faces away from the tube's middle is its outside)
        let rel = vec3<f32>(p.xy - foot, dz - top * 0.5);
        if ((d > hw - 1.0 || dz > top - 1.0) && dot(n, rel) > 0.15 * length(rel)) {
            w = 0.0;
        }
        inside = max(inside, w);
        if (inside > 0.999) {
            break;
        }
    }
    return 1.0 - TUBE_DARKNESS * inside;
}

// A lamp inside a tunnel's tube (a `[tunnellight]`, or any lamp set there; marked by the CPU:
// `dir.y` 1) lights what lies in the tube only: how much of `p` lies inside a tube. Its light
// does not pass the tunnel's walls and the ground over it to the buildings and trees above.
fn tunnel_lamp_gate(p: vec3<f32>, n: vec3<f32>) -> f32 {
    return clamp((1.0 - tube_open(p, n)) / TUBE_DARKNESS, 0.0, 1.0);
}


// 1 where the weather reaches the point. The cab test above reaches 0.6 m below the
// vehicle's box so that the floor stays dry, and that takes in the road under the bus as
// well: the snow on it vanished in a bus-shaped patch of bare asphalt (which read as the
// bus's shadow wiping the snow off). The ground - terrain, roads, painted ground, flagged
// by `terrain` or the instance's surface flag - is never inside a vehicle.
fn weather_outside(world: vec3<f32>, terrain: bool, surface: f32) -> f32 {
    if (terrain || surface > 0.5) {
        return 1.0;
    }
    return 1.0 - inside_vehicle(world);
}

// As `weather_outside`, knowing the surface's normal: the bus's own outer skin is outside
// even where it lies inside the box. A side wall leans in towards the roof (and bulges over
// the wheel arches), so the box's side plane cuts through the panel: above the cut the paint
// took the cab's light and stayed dry, below it the sky's - the wall looked half glossy,
// half matt, along a sharp line. A face within 0.35 m of a side, the front, the back or the
// roof of the box and turned out through it is skin, not cabin.
fn weather_outside_n(world: vec3<f32>, n: vec3<f32>, terrain: bool, surface: f32) -> f32 {
    if (terrain || surface > 0.5) {
        return 1.0;
    }
    let d = world - camera.inside_a.xyz;
    let sh = camera.inside_a.w;
    let ch = camera.inside_b.x;
    let p = vec3<f32>(d.x * ch - d.y * sh, d.x * sh + d.y * ch, d.z) - camera.inside_c.xyz;
    let h = camera.inside_b.yzw;
    // all ahead of the roof of the player's van, seen from outside, is its bonnet (#5468)
    let bonnet = camera.inside_c.w > 0.5 && p.y > h.y - camera.ground.y && all(abs(p) < h + vec3<f32>(0.3));
    // a vehicle's part (lib.rs `Instance::roof`): under its roof it is dry, whichever
    // vehicle it is - the one the camera is in, another player's, a timetable bus
    // (what faces up only: taken for every face below the roof, the whole outer skin of
    // every car and bus below the roof's edge was cab - lit by the dim cab light in the
    // enhanced picture, dry in the rain - with a hard seam round the body 0.3 m under the
    // roof where the sky's light began, #805)
    if (surface < -500.0) {
        // (the code carries the roof's snow in its ten thousands, see scene/upload.rs)
        let code = -surface;
        let roof = code - 10000.0 * floor(code / 10000.0) - 5000.0;
        if (world.z < roof - 0.3 && n.z > 0.5 && !bonnet) {
            return 0.0;
        }
    }
    if (camera.inside_c.w < 0.5) {
        return 1.0;
    }
    // how far past each plane of the box, and how much a face near one turns out through it
    let over = vec3<f32>(abs(p.xy), p.z) - h;
    let out = vec3<f32>(vec2<f32>(n.x * ch - n.y * sh, n.x * sh + n.y * ch) * sign(p.xy), n.z);
    let turned = select(vec3<f32>(0.0), out, over > vec3<f32>(-0.35));
    // the lining and the ceiling of a body wider or taller than its box are cabin too, or the
    // box cut a dark band across them (#2361); its panes stay the boundary they are
    // (0.3 m and no more: the next vehicle's side faces this one too)
    let lining = surface < -500.0 && material.params.x < 1.5 && any(turned < vec3<f32>(-0.5));
    if (any(over >= vec3<f32>(select(-0.03, 0.3, lining))) || p.z <= -h.z - 0.6 || bonnet) {
        return 1.0;
    }
    return select(0.0, 1.0, any(turned > vec3<f32>(0.5)));
}

// 0 in the saloon of an articulated bus's rear section, which `weather_outside_n` knows
// nothing of: its walls, seats and ceiling took the rain's film and drops as the paint
// outside does (#5118). The same box and the same skin as there, on a vehicle's parts alone.
// (asked for by the rain and by the enhanced picture's window light, and without branches or
// short-circuits: see `inside2_a`)
fn rear_section_open(world: vec3<f32>, n: vec3<f32>, surface: f32) -> f32 {
    let d = world - camera.inside2_a.xyz;
    let sh = camera.inside2_a.w;
    let ch = camera.inside2_b.x;
    let p = vec3<f32>(d.x * ch - d.y * sh, d.x * sh + d.y * ch, d.z) - camera.inside2_c.xyz;
    let m = vec3<f32>(n.x * ch - n.y * sh, n.x * sh + n.y * ch, n.z);
    let h = camera.inside2_b.yzw;
    let side = vec3<f32>(sign(p.xy), 1.0);
    let within = vec4<bool>(p.z > -h.z - 0.6, p * side < h - vec3<f32>(0.03));
    let skin = (h - p * side < vec3<f32>(0.35)) & (m * side > vec3<f32>(0.5));
    let saloon = vec4<bool>(camera.inside2_c.w > 0.5, surface < -500.0, all(within), !any(skin));
    return select(1.0, 0.0, all(saloon));
}

// A point in the box frame of an articulated bus's rear section (as `fn_box_local`).
fn rear_box_local(world: vec3<f32>) -> vec3<f32> {
    let d = world - camera.inside2_a.xyz;
    let sh = camera.inside2_a.w;
    let ch = camera.inside2_b.x;
    return vec3<f32>(d.x * ch - d.y * sh, d.x * sh + d.y * ch, d.z) - camera.inside2_c.xyz;
}

// Whether a pane stands in that rear section's saloon: a glass screen by a door, not a window,
// which lies in a side of the box.
fn rear_screen(world: vec3<f32>, n: vec3<f32>) -> bool {
    let sh = camera.inside2_a.w;
    let ch = camera.inside2_b.x;
    let m = abs(vec3<f32>(n.x * ch - n.y * sh, n.x * sh + n.y * ch, n.z));
    let depth = camera.inside2_b.yzw - abs(rear_box_local(world));
    let window = (depth < vec3<f32>(0.35)) & (m > vec3<f32>(0.5));
    return all(vec3<bool>(all(depth > vec3<f32>(0.0)), !any(window), camera.inside2_c.w > 0.5));
}

// 0 where the player's bus keeps the rain off what `weather_outside_n` calls outside, on a
// vehicle's parts alone: in the rear saloon (`rear_section_open`) and, seen from aboard, on all
// of a section. A window post, a door frame or a handrail near the wall turns a side out through
// the box as the skin does, and a roof hatch's frame stands above it - they were covered in
// drops. The skin itself is out of sight from in there, but for the side of a bent bus's other
// section (the eighths in `inside_c.w` and `inside2_c.w`, see `skin_out_of_sight`); only that
// and the outside mirrors stay in the rain.
// (asked for by the rain only, and without branches or short-circuits: see `inside2_a`)
fn saloon_open(world: vec3<f32>, n: vec3<f32>, surface: f32) -> f32 {
    let q = fn_box_local(world);
    let p = rear_box_local(world);
    let h = camera.inside2_b.yzw;
    let above = vec2<bool>(q.z > -camera.inside_b.w - 0.6, p.z > -h.z - 0.6);
    // (how far a lining, and a hatch's frame, may stand out of the box)
    let reach = vec3<f32>(0.1, 0.1, 0.5);
    let lined = vec2<bool>(all(vec3<f32>(abs(q.xy), q.z) < camera.inside_b.yzw + reach), all(vec3<f32>(abs(p.xy), p.z) < h + reach));
    let eighths = fract(vec2<f32>(camera.inside_c.w, camera.inside2_c.w)) * 8.0;
    let aboard = eighths > vec2<f32>(0.5);
    // (the side in sight: 1 the right one, -1 the left one, 0 none)
    let sight = step(vec2<f32>(1.5), eighths) - 2.0 * step(vec2<f32>(2.5), eighths);
    let across = vec2<f32>(n.x * camera.inside_b.x - n.y * camera.inside_a.w, n.x * camera.inside2_b.x - n.y * camera.inside2_a.w);
    let shown = (sight * vec2<f32>(q.x, p.x) > vec2<f32>(camera.inside_b.y, h.x) - vec2<f32>(0.35)) & (sight * across > vec2<f32>(0.5));
    let mirror = abs(material.params.y - 0.725) < 0.225;
    let dry = (surface < -500.0) & any(aboard & lined & above & !shown) & !mirror;
    return rear_section_open(world, n, surface) * select(1.0, 0.0, dry);
}
