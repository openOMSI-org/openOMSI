// Light coronas ([light_enh]): camera-facing additive sprites.
struct Camera {
    view_proj: mat4x4<f32>,
    cam_pos: vec4<f32>,
    // This remains part of the shared camera layout even though coronas only use
    // `view_proj` and `cam_pos` today.  Keeping the prefix aligned prevents later
    // corona effects from reading every lighting field one vec4 too early.
    world_origin: vec4<f32>,
    sun_dir: vec4<f32>,
    ambient: vec4<f32>,
    fog: vec4<f32>,
    sun_color: vec4<f32>,
    sky_color: vec4<f32>,
    light_grid: vec4<f32>,
    sky: vec4<f32>,
    cam_right: vec4<f32>,
    cam_up: vec4<f32>,
};
@group(0) @binding(0) var<uniform> camera: Camera;
@group(1) @binding(0) var t_corona: texture_2d<f32>;
@group(1) @binding(1) var s_corona: sampler;
// How much of each lamp is in sight, one texel a corona of the frame's list in rows of
// `GLARE_SIGHT_ROW` (glare_sight.wgsl). One texel: no sight for this picture (a mirror, a
// headset's eye, a device without the test).
@group(2) @binding(0) var t_glare_sight: texture_2d<f32>;
const GLARE_SIGHT_ROW: u32 = 1024u;

struct CoronaIn {
    @location(0) pos: vec3<f32>,      // relative to the render origin
    @location(1) size: f32,           // world radius
    @location(2) color: vec4<f32>,    // rgb, alpha = brightness (0..2)
    @location(3) dir: vec4<f32>,      // xyz facing direction (0 = omni), w cos of the outer cone
    @location(4) up: vec4<f32>,       // xyz up / rotation axis, w rotating mode (0 flat, 1 about up, 2 billboard)
    @location(5) extra: vec4<f32>,    // x cos of the inner cone, y z offset (<0 default), z parameter bits
    @builtin(vertex_index) vid: u32,
    @builtin(instance_index) iid: u32,
};
struct CoronaOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    // 1 for what is drawn at the scene's level (a precipitation streak, lit fog: a cone or
    // a halo), 0 for a light's glare
    @location(2) kind: f32,
    // 1 for a vehicle's own outside lamp (a headlamp, a tail or brake lamp, an indicator:
    // parameter bit 16, `Corona::vehicle_lamp`) in the Enhanced picture
    @location(3) star: f32,
    // 1 for a light's cone in the fog (OMSI's fan, see below)
    @location(4) beam: f32,
    // the cone's inner and outer half angles (radians); a glass crumb's own numbers, which
    // the smallest rounding between two pixels would change
    @location(5) @interpolate(flat) cone: vec2<f32>,
    // a smoke puff's: how high this point is over the ground it fades into (m), and how
    // high the fade reaches (0: not faded)
    @location(6) ground: vec2<f32>,
    // precipitation (Enhanced, see `precip_light`): the particle's place, w 1 for rain, 2
    // for snow, 0 for anything else
    @location(7) wpos: vec4<f32>,
};

// How many times wider than the light's own sprite the Enhanced picture draws a lamp's quad, for
// the faint glare round it (`fs_enhanced`) - with *Glow of lights* on: 64 times the pixels.
const GLARE_K: f32 = 8.0;
// the glare's strength at the sprite's rim, against the lamp's core
const GLARE_TAIL: f32 = 0.4;

// How many times its sprite a lamp's quad is drawn: `GLARE_K` with *Glow of lights* on (enh.led.z),
// and in mist, fog and rain (which have a halo of their own, in the bitmap) only the sprite.
fn glare_scale(compact: bool) -> f32 {
    let wet = clamp(enh.fog.x * 400.0 + enh.weather.z * 0.7, 0.0, 1.0);
    return select(1.0, GLARE_K, !compact && enh.led.z > 0.5 && wet < 1.0);
}

const VEHICLE_LAMP: u32 = 16u;
// The largest a vehicle lamp's glow is drawn in the Enhanced picture (m, its radius). A
// car's `[light_enh_2]` sizes are made for Omsi.exe's flat sprites, which it draws dim -
// half a metre to a metre and more for a tail lamp. Drawn as bright as a lamp is in the
// high-range picture, at that size every car's lamps were balls of light wider than its
// bumper. A lamp's lens is some ten to twenty centimetres; its glare is the glow pass's.
const VEHICLE_LAMP_MAX: f32 = 0.22;
// How much of a directional lamp's light still shows from the side, outside its cone
// (the lens and the reflector catch it): a headlamp seen from the pavement is a lit lamp,
// not a dark one that snaps on as the eye crosses its cone's edge.
const SIDE_GLOW: f32 = 0.07;

@vertex
fn vs_main(in: CoronaIn) -> CoronaOut {
    return corona_vertex(in, in.iid, 1.0, false);
}

@vertex
fn vs_enhanced(in: CoronaIn) -> CoronaOut {
    let compact = (u32(in.extra.z + 0.5) & VEHICLE_LAMP) != 0u;
    return corona_vertex(in, in.iid, glare_scale(compact), true);
}

// (`iid` read in the entry point: only there does naga add DX12's first instance to it)
fn corona_vertex(in: CoronaIn, iid: u32, glare: f32, enhanced: bool) -> CoronaOut {
    var out: CoronaOut;
    let corners = array<vec2<f32>, 6>(vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(-1.0, 1.0));
    let c = corners[in.vid % 6u];
    if (in.extra.w > 2.5) {
        // a [smoke] puff (`smoke_sprite`): rauch.tga facing the viewer as Omsi.exe lays it
        // out (0x5a2b5c), turned about the line of sight by its own angle (dir: its cosine
        // and sine) and moved up.z towards the eye in depth only - its size on the screen
        // stays (Omsi.exe's 0.1 m: the view depth less 0.1 put through the projection's
        // depth terms)
        let to_cam = camera.cam_pos.xyz - in.pos;
        let dist = length(to_cam);
        let view_dir = to_cam / max(dist, 0.001);
        var side = cross(vec3<f32>(0.0, 0.0, 1.0), view_dir);
        if (length(side) < 0.0001) {
            // (seen from straight above or below)
            side = camera.cam_right.xyz;
        }
        let glass = in.extra.y > 0.5;
        let lying = in.extra.y > 1.5 && in.extra.y < 2.5;
        let right0 = select(normalize(side), vec3<f32>(1.0, 0.0, 0.0), lying);
        let up0 = select(cross(view_dir, right0), vec3<f32>(0.0, 1.0, 0.0), lying);
        let right = right0 * in.dir.x + up0 * in.dir.y;
        let up = up0 * in.dir.x - right0 * in.dir.y;
        let size = select(max(in.size, dist * 0.002) * 0.9, in.size, glass);
        let wp = in.pos + (right * c.x + up * c.y) * size;
        var sout: CoronaOut;
        sout.clip = camera.view_proj * vec4<f32>(wp, 1.0);
        if (in.up.z > 0.0) {
            // (glass on the road keeps ahead of the road's own pull, `scene_clip`, up to an 8 % slope)
            let keep = min(1.0, 2.0 / max(abs(to_cam.z) - 0.08 * dist, 1e-3));
            let nearer_by = max(in.up.z, select(0.0, min(0.005 * dist, 0.5) * keep + 0.02, lying));
            let nearer = camera.view_proj * vec4<f32>(wp + view_dir * min(nearer_by, dist * 0.9), 1.0);
            sout.clip.z = nearer.z / nearer.w * sout.clip.w;
        }
        sout.uv = c * 0.5 + 0.5;
        let a = in.color.a * select(1.0, 1.0 - smoothstep(60.0, 90.0, dist), glass);
        sout.color = vec4<f32>(in.color.rgb, a);
        sout.star = select(select(0.0, 1.0, glass), 2.0, in.extra.y > 2.5);
        sout.cone = in.dir.xy;
        // Omsi.exe lets a puff sink on into the road, which cuts it off in a straight line
        // (under a wheel's spray: bright bands across the road); here it fades out over
        // its lowest part into the ground it was thrown up from (up.x, when up.y is 1),
        // from up.w above it (`smoke_ground_fade`) down to nothing
        if (in.up.y > 0.5) {
            sout.ground = vec2<f32>(wp.z - in.up.x, in.up.w);
        }
        if (!(a > 0.001) || (bitcast<u32>(a) & 0x7f800000u) == 0x7f800000u) {
            sout.clip = vec4<f32>(0.0, 0.0, 2.0, 1.0);
        }
        return sout;
    }
    if (in.extra.w > 1.5) {
        // the halo round a light in fog: licht.bmp turned to the
        // viewer, pulled towards them by its size, seen from in front of the light (for a
        // directional one the more, the further out of its cone's side the viewer stands)
        let to_cam = camera.cam_pos.xyz - in.pos;
        let dist = length(to_cam);
        let vdir = to_cam / max(dist, 0.001);
        var k = in.color.a;
        if (length(in.dir.xyz) > 0.5) {
            let axis = normalize(in.dir.xyz);
            let inner = in.extra.x;
            let outer = in.dir.w;
            let ang = acos(clamp(dot(axis, vdir), -1.0, 1.0));
            var from_side = 0.5;
            if (outer > inner + 0.0001) {
                from_side = clamp((ang - inner) / (outer - inner), 0.0, 1.0);
            }
            let side = min(from_side, clamp(3.0 - ang, 0.0, 1.0));
            let front = (1.0 - side) * clamp(1.0 - (ang - 2.0) * 0.5, 0.5, 1.0);
            k = k * front * front * select(0.0, 1.0, ang < 1.5705);
        }
        let fwd = normalize(cross(camera.cam_up.xyz, camera.cam_right.xyz));
        let on_screen = 2.0 * dot(fwd, -vdir) - 1.0;
        let far = clamp(1.0 - dist / max(in.extra.y, 1.0), 0.0, 1.0);
        k = k * max(on_screen, 0.0) * far;
        let right = normalize(cross(vec3<f32>(0.0, 0.0, 1.0), vdir));
        let up = cross(vdir, right);
        var hout: CoronaOut;
        let centre = in.pos + vdir * min(in.size, dist * 0.9);
        hout.clip = camera.view_proj * vec4<f32>(centre + (right * c.x + up * c.y) * in.size, 1.0);
        hout.uv = c * 0.5 + 0.5;
        hout.color = vec4<f32>(in.color.rgb, k);
        hout.kind = 1.0;
        hout.star = 0.0;
        hout.beam = 0.0;
        hout.cone = vec2<f32>(0.0, 0.0);
        if (k <= 0.001 || on_screen <= 0.01) {
            hout.clip = vec4<f32>(0.0, 0.0, 2.0, 1.0);
        }
        return hout;
    }
    if (in.extra.w > 0.5) {
        // OMSI's cone in the fog: a flat
        // fan from the lamp, `size` in radius, spreading to the outer half angle either side
        // of the light's axis and turned about that axis to face the eye.
        // It is drawn here as a square in that plane; the fragment cuts the fan out of it
        // and maps light_cone.bmp onto it as the fan's vertices do.
        let axis = normalize(in.dir.xyz);
        let inner = in.extra.x;
        let outer = in.dir.w;
        let to_cam = camera.cam_pos.xyz - in.pos;
        let dist = length(to_cam);
        let vdir = to_cam / max(dist, 0.001);
        var side = cross(vdir, axis);
        if (length(side) < 0.001) {
            side = cross(vec3<f32>(0.0, 0.0, 1.0), axis);
        }
        side = normalize(side);
        // seen from the side it shows, from within its inner cone the glow does instead,
        // and from behind (2..3 rad off its axis) it fades out
        let ang = acos(clamp(dot(axis, vdir), -1.0, 1.0));
        var from_side = 0.5;
        if (outer > inner + 0.0001) {
            from_side = clamp((ang - inner) / (outer - inner), 0.0, 1.0);
        }
        let behind = clamp(3.0 - ang, 0.0, 1.0);
        // towards the edge of the view it fades (2 cos - 1 of the angle off the view's axis)
        let fwd = normalize(cross(camera.cam_up.xyz, camera.cam_right.xyz));
        let on_screen = 2.0 * dot(fwd, -vdir) - 1.0;
        // and it goes with the lamp's distance through the fog
        let far = clamp(1.0 - dist / max(in.extra.y, 1.0), 0.0, 1.0);
        let k = in.color.a * min(from_side, behind) * max(on_screen, 0.0) * far;
        var bout: CoronaOut;
        bout.clip = camera.view_proj * vec4<f32>(in.pos + (axis * c.x + side * c.y) * in.size, 1.0);
        bout.uv = c;
        bout.color = vec4<f32>(in.color.rgb, k);
        bout.kind = 1.0;
        bout.star = 0.0;
        bout.beam = 1.0;
        bout.cone = vec2<f32>(inner, outer);
        if (k <= 0.001 || on_screen <= 0.01) {
            bout.clip = vec4<f32>(0.0, 0.0, 2.0, 1.0);
        }
        return bout;
    }
    let to_cam = camera.cam_pos.xyz - in.pos;
    let dist = length(to_cam);
    let view_dir = to_cam / max(dist, 0.001);
    // (a cone of -2 marks a raindrop, of -3 a snowflake: rain.rs)
    let streak = in.dir.w < -1.5 && in.dir.w > -2.5;
    let flake = in.dir.w <= -2.5;
    let directed = length(in.dir.xyz) > 0.5 && !streak;
    var brightness = in.color.a;
    if (directed) {
        // a directional light is seen inside its outer cone, in full inside the inner one,
        // linearly in the angle between them
        let ang = acos(clamp(dot(normalize(in.dir.xyz), view_dir), -1.0, 1.0));
        let outer = acos(clamp(in.dir.w, -1.0, 1.0));
        let inner = select(0.0, acos(clamp(in.extra.x, -1.0, 1.0)), in.extra.x >= -1.0);
        // (equal cones: Omsi.exe's interpolation, 0x7f0aa0, gives the mean at every angle)
        let k = select(clamp((outer - ang) / max(outer - inner, 0.0001), 0.0, 1.0), 0.5, outer - inner < 0.0001);
        if (enhanced) {
            // (smoothly into the cone, and a trace of it outside, in front of the lamp)
            let front = clamp(1.0 - (ang - outer) / 0.6, 0.0, 1.0) * select(0.0, 1.0, ang < 1.65);
            brightness = brightness * max(k * k * (3.0 - 2.0 * k), SIDE_GLOW * front);
        } else {
            brightness = brightness * k;
        }
    }
    let compact = enhanced && (u32(in.extra.z + 0.5) & VEHICLE_LAMP) != 0u && !streak && !flake;
    // the light that reaches the eye through the fog: Beer-Lambert's exp(-density x
    // distance), the same law the scene's own fog follows (`shader.wgsl`). Left out, the
    // street lamps and signals shone at full strength to the end of the view in a fog that
    // had hidden their poles 50 m away, a fan of dots at the horizon (#1212).
    if (!streak) {
        brightness = brightness * exp(-dist * max(camera.fog.w, 0.0));
    }
    // a star grows with the light's strength; every sprite's strength stops at 1
    let star_sprite = (u32(in.extra.z + 0.5) & 8u) != 0u && !streak;
    let grow = select(1.0, brightness, star_sprite);
    if (!streak) {
        brightness = min(brightness, 1.0);
    }
    // the sprite's axes: flat and facing its direction (rotating 0), turned to the viewer
    // about its up axis (1), or turned to the viewer entirely (2)
    let mode = u32(in.up.w + 0.5);
    var right = normalize(cross(vec3<f32>(0.0, 0.0, 1.0), view_dir));
    var up = cross(view_dir, right);
    let axis = select(vec3<f32>(0.0, 0.0, 1.0), normalize(in.up.xyz), length(in.up.xyz) > 0.5);
    if (!streak && mode == 0u && directed) {
        let n = normalize(in.dir.xyz);
        var u = axis - n * dot(axis, n);
        if (length(u) < 0.01) {
            u = vec3<f32>(0.0, 0.0, 1.0) - n * n.z;
        }
        up = normalize(u);
        right = cross(up, n);
    } else if (!streak && mode == 1u) {
        let r = cross(axis, view_dir);
        if (length(r) > 0.01) {
            right = normalize(r);
            up = axis;
        }
    }
    // coronas keep a minimum on-screen size in the distance like the original;
    // precipitation particles (cone < -1.5) follow their motion relative to the eye.
    // A sprite's radius, from the light's size (its diameter) and that distance floor. The
    // 0.9 is measured against Omsi.exe: at the size the game files ask for, every glow reads
    // a shade too wide beside the original, which draws the sprite a little inside the
    // diameter its `size` names. (Streaks keep their size: they are rain, not a light.)
    var own = in.size * grow;
    if (compact) {
        own = min(own, VEHICLE_LAMP_MAX);
    }
    // (Enhanced: a lamp smaller on the screen than the distance floor keeps its light, not
    // its brightness - spread over the floor's sprite it is dimmer, as a far lamp is a
    // fainter point, instead of every far car's lamps reading as large as near ones)
    if (enhanced && !streak && !flake && own < dist * 0.002) {
        let q = own / (dist * 0.002);
        brightness = brightness * max(q * q, 0.18);
    }
    let size = select(max(own, dist * 0.002) * 0.9 * select(glare, 1.0, flake), in.size, streak);
    let stretch = select(vec2<f32>(1.0, 1.0), vec2<f32>(0.06, 4.0), streak);
    var upv = up;
    if (streak) {
        upv = vec3<f32>(0.0, 0.0, 1.0);
        if (length(in.dir.xyz) > 0.5) { upv = normalize(in.dir.xyz); }
        let across = cross(upv, view_dir);
        if (length(across) > 0.001) { right = normalize(across); }
    }
    // the spot moved towards the viewer by its z offset, so that a lamp inside its housing
    // shows (without one: half its size, at most half a metre)
    // Glare enlarges the quad, not the physical lamp housing or its depth offset.
    var pull = select(min(size / max(glare, 1.0) * 0.5, 0.5), in.extra.y, in.extra.y >= 0.0);
    if (enhanced && !streak && !flake) {
        // The minimum pixel size is for visibility, not an offset in world space.
        // Large legacy z offsets must not move a light through an unrelated vehicle.
        let housing = select(clamp(own * 0.5, 0.08, 0.75), clamp(own * 0.5, 0.05, 0.35), compact);
        pull = min(pull, min(housing, max(dist * 0.12, 0.03) + max(dist - 1.2, 0.0) * 0.6));
    }
    let wp = in.pos + (right * c.x * stretch.x + upv * c.y * stretch.y) * size + select(view_dir * min(pull, dist * 0.9), vec3<f32>(0.0), streak);
    out.clip = camera.view_proj * vec4<f32>(wp, 1.0);
    // A lamp's glare quad (Enhanced, *Glow of lights*) is `GLARE_K` times its sprite and flat,
    // facing the eye. Depth-tested as a quad standing in the air it is cut by whatever it
    // reaches into, along the line where that passes through its plane: the bumper, the road
    // in front of the bus, and the facade beside a street lamp - a bright slab with a hard
    // diagonal edge, the larger the further the quad is moved towards the eye. A glare is
    // the eye's and the lens's, not a thing in the world: where the window's picture has the
    // lamps' sight (glare_sight.wgsl) the quad is drawn over the scene, as bright as the
    // lamp is in sight; elsewhere it keeps the depth test, moved towards the eye by the
    // lamp's own sprite only, so that the cut stays at the lamp, where its core hides it.
    if (!streak && !flake && glare > 1.0) {
        let sight_size = textureDimensions(t_glare_sight);
        if (sight_size.x > 1u) {
            let at = vec2<i32>(i32(iid % GLARE_SIGHT_ROW), i32(iid / GLARE_SIGHT_ROW));
            brightness = brightness * textureLoad(t_glare_sight, at, 0).r;
            // (in front of all but the nearest centimetres: the reversed depth's near end)
            out.clip.z = out.clip.w * 0.99999;
        } else {
            let push = min(min(own, 0.5), dist * 0.9);
            let nearer = camera.view_proj * vec4<f32>(wp + view_dir * push, 1.0);
            out.clip.z = nearer.z / nearer.w * out.clip.w;
        }
    }
    // the sun's glow (parameter bit 32, lighting/sun_glow.rs): Omsi.exe draws it with the
    // depth test off, over the whole picture - whether the sun is in sight is decided apart
    if ((u32(in.extra.z + 0.5) & 32u) != 0u) {
        out.clip.z = out.clip.w * 0.99999;
    }
    out.uv = c * 0.5 + 0.5;
    out.color = vec4<f32>(in.color.rgb, brightness);
    out.kind = select(0.0, 1.0, streak);
    out.wpos = vec4<f32>(in.pos, select(select(0.0, 2.0, flake), 1.0, streak));
    out.star = select(0.0, 1.0, compact);
    out.beam = 0.0;
    out.cone = vec2<f32>(0.0, 0.0);
    // (not `<= 0.001`: a NaN brightness is not smaller, and Direct3D drew it as a black
    // square where Metal's fast maths had dropped it)
    if (!(brightness > 0.001) || (bitcast<u32>(brightness) & 0x7f800000u) == 0x7f800000u) {
        out.clip = vec4<f32>(0.0, 0.0, 2.0, 1.0);
    }
    return out;
}

// Reconstruct the original bitmap with a cubic B-spline when magnified.
// Pair adjacent cubic weights so hardware bilinear sampling handles all 16 taps
// with four reads. Use the original mipmapped sample as the sprite gets smaller.
fn soft_picture(uv: vec2<f32>) -> vec4<f32> {
    let dims = vec2<f32>(textureDimensions(t_corona));
    let dx = dpdx(uv);
    let dy = dpdy(uv);
    let footprint = max(length(dx * dims), length(dy * dims));
    if (footprint >= 1.0) {
        return textureSampleGrad(t_corona, s_corona, uv, dx, dy);
    }
    let p = uv * dims - vec2<f32>(0.5);
    let i = floor(p);
    let f = p - i;
    let g = 1.0 - f;
    let w0 = g * g * g / 6.0;
    let w1 = (4.0 - 6.0 * f * f + 3.0 * f * f * f) / 6.0;
    let w2 = (4.0 - 6.0 * g * g + 3.0 * g * g * g) / 6.0;
    let w3 = f * f * f / 6.0;
    let lo_weight = w0 + w1;
    let hi_weight = w2 + w3;
    let lo = (i - 0.5 + w1 / lo_weight) / dims;
    let hi = (i + 1.5 + w3 / hi_weight) / dims;
    let top = mix(
        textureSampleLevel(t_corona, s_corona, lo, 0.0),
        textureSampleLevel(t_corona, s_corona, vec2<f32>(hi.x, lo.y), 0.0),
        hi_weight.x);
    let bottom = mix(
        textureSampleLevel(t_corona, s_corona, vec2<f32>(lo.x, hi.y), 0.0),
        textureSampleLevel(t_corona, s_corona, hi, 0.0),
        hi_weight.x);
    let cubic = mix(top, bottom, hi_weight.y);
    let filtered = textureSampleGrad(t_corona, s_corona, uv, dx, dy);
    return mix(cubic, filtered, smoothstep(0.5, 1.0, footprint));
}

// The sprite's light: the round texture (in its own colours), and for a star light four thin rays across it.
fn corona_shape(in: CoronaOut, enhanced: bool) -> vec3<f32> {
    // (the sprite keeps the bitmap's own colours, modulated by the light's colour)
    // Read the right way up. `in.uv` is built the way the HUD's is (overlay.wgsl), where
    // v = 0 is the picture's *first*, topmost row; but a sprite's corners are placed by its
    // own `up`, which runs up the screen, so v = 1 comes to rest at its top. Taken as it
    // stands the picture is drawn upside down - invisible on a round glow or a star, plain
    // on an asymmetric effect, such as the light streak some buses' `[light_enh_2]`
    // `lights_abbl`/`lights_stand` bitmaps draw. The fan below keeps the unflipped `in.uv`:
    // it maps light_cone.bmp from its own `fan_uv` and only takes `r` and `phi` from here,
    // which its geometry needs as they stand.
    let t = soft_picture(vec2<f32>(in.uv.x, 1.0 - in.uv.y)).rgb;
    // the cone's fan: its apex has uv (0, 1) and a rim vertex (sin a, 1 - cos a)
    // (u = sin a, v = 1 - cos a), a being 0.05 inside
    // the inner cone and rising to 0.9 pi/2 + 0.05 at the outer edge: light_cone.bmp's
    // bright left column runs down the light's axis and fades towards the fan's edges.
    // (With sin and cos the other way round the streaks ran along both edges, a "V" of
    // light reaching out sideways and up from every lamp.)
    let r = length(in.uv);
    let phi = abs(atan2(in.uv.y, in.uv.x));
    let span = max(in.cone.y - in.cone.x, 0.0001);
    let a = 0.05 + 0.9 * 1.5708 * clamp((phi - in.cone.x) / span, 0.0, 1.0);
    let fan_uv = clamp(vec2<f32>(0.0, 1.0) + min(r, 1.0) * vec2<f32>(sin(a), -cos(a)), vec2<f32>(0.0), vec2<f32>(1.0));
    let tb = soft_picture(fan_uv).r;
    if (in.beam > 0.5) {
        let inside = select(0.0, 1.0, r <= 1.0 && phi <= in.cone.y);
        // Fade to zero before the fan reaches the edge of its mesh.
        let radial = 1.0 - smoothstep(0.7, 1.0, r);
        let angular = 1.0 - smoothstep(in.cone.y * 0.82, max(in.cone.y, 1e-4), phi);
        let coverage = select(inside, radial * angular, enhanced);
        return vec3<f32>(tb * coverage);
    }
    return t;
}

@fragment
fn fs_main(in: CoronaOut) -> @location(0) vec4<f32> {
    var shape = corona_shape(in, false);
    if (in.kind < 0.5 && in.beam < 0.5) {
        // A lamp's glare ends softly at its sprite's edge whatever its bitmap does there: a
        // glow picture whose border is not quite black (a model's own, some a few levels
        // off) showed the whole square of the sprite round a bright lamp - the classic
        // picture adds the sprite as it is, and a brightness of 2 doubles the border too.
        // (the Enhanced picture rounds the sprite off, see `fs_enhanced`)
        let edge = max(abs(in.uv.x - 0.5), abs(in.uv.y - 0.5)) * 2.0;
        shape = shape * (1.0 - smoothstep(0.88, 1.0, edge));
    }
    return vec4<f32>(in.color.rgb * shape * in.color.a, 1.0);
}

// Enhanced graphics: the corona in the pre-exposed high-range picture - the glare of a
// lamp is drawn relative to what the eye is adapted to, brighter than white so that the
// glow filter picks it up; precipitation streaks keep the vanilla level.
@fragment
fn fs_enhanced(in: CoronaOut) -> @location(0) vec4<f32> {
    if (in.wpos.w > 0.5) {
        let to_eye = normalize(camera.cam_pos.xyz - in.wpos.xyz);
        let l = precip_light(in.wpos.xyz, to_eye, in.wpos.w > 1.5);
        return vec4<f32>(in.color.rgb * corona_shape(in, false) * in.color.a * l * enh.exposure.x, 1.0);
    }
    // (a fog cone is lit fog, not glare: it keeps the scene's level too)
    let scale = select(enh.exposure.w, enh.exposure.y, in.kind > 0.5);
    // (a lamp's quad is `GLARE_K` times its sprite: the sprite's own coordinates are these
    // stretched out from the middle, and the rest of the quad holds the glare)
    let lamp = in.kind < 0.5 && in.beam < 0.5;
    let compact = in.star > 0.5;
    let glare = glare_scale(compact);
    var qin = in;
    if (lamp) {
        qin.uv = (in.uv - vec2<f32>(0.5)) * glare + vec2<f32>(0.5);
    }
    var shape = corona_shape(qin, true);
    // (taken here, in uniform control flow: how much of the sprite one pixel spans)
    let r = length(qin.uv - vec2<f32>(0.5)) * 2.0;
    let px = fwidth(r);
    // (the same, alike in every direction: `fwidth` of a radius is up to 1.4 times wider
    // along the diagonals, and a far lamp's spot came out a diamond)
    let px_round = 2.0 * max(length(dpdx(qin.uv)), length(dpdy(qin.uv)));
    if (in.kind > 0.5 && in.beam < 0.5) {
        // This is the pulled-forward fog halo. Compress just its additive light
        // so the corona core and the volume can still show through it.
        let radius = 2.0 * length(in.uv - vec2<f32>(0.5));
        let edge = 1.0 - smoothstep(0.6, 1.0, radius);
        let light = in.color.rgb * shape * in.color.a * scale * edge;
        let peak = max(light.r, max(light.g, light.b));
        return vec4<f32>(light * (0.16 / (0.28 + peak)), 1.0);
    }
    var tail = 0.0;
    // (only with the glow on: off, a lamp is drawn exactly as it was before the option)
    if (lamp && glare > 1.0) {
        // The glare of a lens (and of an eye) round a bright source: a long tail falling as the
        // cube of the distance (the near term of the CIE's glare function, 10 / theta^3), from
        // the sprite's rim out to the quad's edge, where it is let go. Mist, fog and rain
        // have their own halo, which the bitmap carries; in clear air this is what is left.
        let wet0 = clamp(enh.fog.x * 400.0 + enh.weather.z * 0.7, 0.0, 1.0);
        let k = 0.8;
        tail = GLARE_TAIL * k * k * k / (r * r * r + k * k * k) * (1.0 - smoothstep(GLARE_K * 0.6, GLARE_K, r)) * (1.0 - wet0);
    }
    if (lamp) {
        // A lamp seen through clear air is a small, very bright core with a faint ring of
        // glare round it, not a lit disc as wide as its sprite (OMSI's glow bitmaps are
        // flat discs with soft rims): a narrow core bright enough for the glow pass to
        // spread it the way a lens does, a short falloff of glare, and a dim trace of the
        // bitmap (which keeps a star's rays and a streak's shape). Mist, fog and rain
        // scatter the light round the lamp, and there the full halo comes back.
        let wet = clamp(enh.fog.x * 400.0 + enh.weather.z * 0.7, 0.0, 1.0);
        // (the core never narrower than a pixel and a half: a far lamp stays a point of
        // light, as the sprite's distance floor keeps it on the screen)
        let lit = textureSampleLevel(t_corona, s_corona, vec2<f32>(0.5, 0.5), 0.0).rgb;
        // The centre sample is a brightness, not a picture to paste over the sprite: taking
        // `max(lit, shape)` filled the Gaussian core with the centre's colour even where the
        // bitmap drew nothing, so a shaped corona collapsed to a dot. Multiplying the bitmap
        // keeps its outline and hue (#3802).
        let w = max(0.1, px * 1.5);
        let core = exp(-r * r / (w * w)) * 3.0 + exp(-r * 9.0) * 0.35;
        shape = mix(shape * (core + 0.22), shape, wet);
        // (round, inside the circle the sprite holds: a far lamp's sprite is a few pixels,
        // the core spans it, and brighter than white even in its corners it showed the
        // whole quad - a square blot of light for every distant headlamp)
        shape = shape * (1.0 - smoothstep(1.0 - px, 1.0, r));
        // (the tail is added after the core is scaled, and soft-limited just under white:
        // pre-exposed at night it clipped to a flat white disc as wide as the sprite - a
        // plane of light - where it should fall off smoothly into the dark; the glow filter
        // takes the core's HDR peak for the halo)
        let halo = vec3<f32>(tail) * max(lit, vec3<f32>(0.25)) * in.color.a * scale;
        let soft = vec3<f32>(0.9) * (vec3<f32>(1.0) - exp(-halo / vec3<f32>(0.9)));
        var light = in.color.rgb * shape * in.color.a * scale;
        if (compact) {
            // (a vehicle lamp's glow held to a few times white: bright enough that the glow
            // pass gives it a small halo, not so bright that a tail lamp floods the screen)
            let peak = max(light.r, max(light.g, light.b));
            light = light * (2.5 / max(peak, 2.5));
        }
        // A far lamp's sprite is a few pixels across. Drawn as above, its core spans the
        // whole sprite and every pixel of it is far brighter than white, so the tone curve
        // flattens it into a disc cut out of the pixel grid: a small square with its corners
        // torn off, for every distant headlamp, tail lamp and street lamp. Below a radius of
        // some eight pixels it becomes a round spot instead, laid out in pixels (a bell at
        // least three quarters of a pixel wide, so that it does not shrink to one hard
        // pixel), its peak held to three times white: the tone curve keeps the falloff, and
        // the spot reads as a point of light in the lamp's own colour.
        let sprite_px = 1.0 / max(px_round, 1e-4);
        let small = 1.0 - smoothstep(3.0, 8.0, sprite_px);
        if (small > 0.0) {
            let s = max(0.3, 0.75 * px_round);
            let bell = exp(-0.5 * r * r / (s * s)) * (1.0 - smoothstep(1.0 - px_round, 1.0, r));
            let point = in.color.rgb * max(lit, vec3<f32>(0.25)) * in.color.a * scale;
            let top = max(point.r, max(point.g, point.b));
            let spot = point * (3.0 / max(top, 3.0)) * bell;
            light = mix(light, spot, small);
        }
        // (the glare stays round the far lamp's spot too: without it the spot was a disc with
        // a hard edge, #5385)
        return vec4<f32>(light + in.color.rgb * soft, 1.0);
    }
    return vec4<f32>(in.color.rgb * shape * in.color.a * scale, 1.0);
}

// A handful of glass crumbs: some twenty small blocks strewn over the sprite, each catching
// the light its own way. `seed` is the sprite's own, `blur` a pixel in sprite widths.
// Gives the brightness and how much is covered.
fn glass_crumbs(uv: vec2<f32>, seed: vec2<f32>, blur: f32) -> vec2<f32> {
    let grid = uv * 6.0;
    let cell = floor(grid);
    let key = vec3<f32>(cell + seed * 37.0, seed.x * 11.0);
    let r = fract(sin(vec4<f32>(
        dot(key, vec3<f32>(12.99, 78.23, 37.72)),
        dot(key, vec3<f32>(39.35, 11.14, 83.16)),
        dot(key, vec3<f32>(73.16, 52.24, 9.15)),
        dot(key, vec3<f32>(26.65, 95.32, 61.41)),
    )) * 43758.55);
    let off_middle = length(cell - vec2<f32>(2.5));
    if (r.x < 0.1 + off_middle * 0.27) {
        return vec2<f32>(0.0);
    }
    let turn = r.y * 6.283;
    let p = fract(grid) - 0.5 - (r.zw - 0.5) * 0.5;
    let q = abs(vec2<f32>(p.x * cos(turn) + p.y * sin(turn), p.y * cos(turn) - p.x * sin(turn)));
    let half_size = vec2<f32>(0.08 + 0.17 * r.x * r.x, 0.07 + 0.13 * r.y);
    let d = max(q.x - half_size.x, q.y - half_size.y);
    let soft = clamp(blur * 6.0, 0.02, 0.5);
    let cover = 1.0 - smoothstep(-soft, soft, d);
    let rim = smoothstep(-0.07, 0.0, d);
    let shine = 0.3 + 0.5 * r.z + 0.9 * step(0.88, r.w) + 0.2 * rim;
    return vec2<f32>(shine, cover);
}

// Smoke ([smoke] particles): the smoke texture tinted with the particle's colour, lit by the
// scene's ambient and sun light, blended with its alpha (the particle's times the texture's),
// faded out into the ground under it (see `vs_main`).
fn smoke_color(in: CoronaOut) -> vec4<f32> {
    // upside up, as the sprite's own picture above
    let t = textureSample(t_corona, s_corona, vec2<f32>(in.uv.x, 1.0 - in.uv.y));
    // (the sun keeps its colour below the horizon, where it lights nothing)
    let sun = camera.sun_color.rgb * 0.6 * smoothstep(-0.02, 0.04, camera.sun_dir.z);
    let light = min(camera.ambient.rgb + sun, vec3<f32>(1.2));
    if (in.star > 0.5) {
        let blur = length(fwidth(in.uv));
        if (in.star > 1.5) {
            // (turning over in the air it shows its edge now and then)
            let p = in.uv * 2.0 - 1.0;
            let rim = (1.0 - p.y * p.y) * 0.6 * (0.25 + 0.75 * abs(in.cone.x)) - abs(p.x);
            let cover = smoothstep(-blur, blur, rim);
            return vec4<f32>(in.color.rgb * light, clamp(cover * in.color.a, 0.0, 1.0));
        }
        let crumbs = glass_crumbs(in.uv, in.cone, blur);
        return vec4<f32>(in.color.rgb * crumbs.x * light, clamp(crumbs.y * in.color.a, 0.0, 1.0));
    }
    let over_ground = select(1.0, smoothstep(0.0, in.ground.y, in.ground.x), in.ground.y > 0.0);
    return vec4<f32>(in.color.rgb * t.rgb * light, clamp(t.a * in.color.a * over_ground, 0.0, 1.0));
}

@fragment
fn fs_smoke(in: CoronaOut) -> @location(0) vec4<f32> {
    return smoke_color(in);
}

@fragment
fn fs_smoke_enhanced(in: CoronaOut) -> @location(0) vec4<f32> {
    let c = smoke_color(in);
    return vec4<f32>(c.rgb * enh.exposure.y, c.a);
}
