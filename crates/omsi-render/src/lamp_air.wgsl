// Enhanced graphics: the lamps as the scene and the sky share them - a headlamp's beam
// and the light the weather's fog scatters from the lamps towards the camera (needs the
// point lights, their grid and `camera.light_grid`).

// A headlamp's intensity towards `t` (from the lamp) by the angles of a road lamp, not
// around its axis: wide across, brightest just under the lamp's horizon where it reaches
// far down the road, weak straight down, and with a low beam a sharp cut-off above it.
// `dir` is the lamp's axis in its vehicle's floor: its rise tilts the horizon with the
// vehicle, up a ramp and down (#1897).
fn headlamp_pre(t: vec3<f32>, fwd: vec2<f32>, tilt: f32, low: bool) -> f32 {
    let ahead = dot(t.xy, fwd);
    if (ahead <= 0.0) {
        return 0.0;
    }
    let across = abs(t.x * fwd.y - t.y * fwd.x) / ahead;
    if (across >= 1.0) {
        return 0.0;
    }
    let rise = t.z / max(length(t.xy), 1e-3);
    // (the tangent of the angle under that horizon)
    let drop = (tilt - rise) / max(1.0 + rise * tilt, 1e-3);
    if (low && drop <= -0.012) {
        return 0.0;
    }
    let wide = 0.12 * smoothstep(1.0, 0.45, across) + 0.88 * exp(-across * across / 0.06);
    // full out to where the road is 0.06 under the lamp's horizon, then less as the cube of
    // the drop and a little more: the road is lit evenly from the bumper on, a little
    // brighter as far as the beam reaches, and not as one hot pool where its axis lands
    var up = min(1.0, pow(0.06 / max(abs(drop), 1e-4), 3.4));
    if (low) {
        up = up * smoothstep(-0.012, 0.025, drop);
        return wide * up;
    }
    // a full beam reaches far: a narrow, bright core along the lamp's horizon
    let hot = exp(-across * across / 0.012 - drop * drop / 0.0004);
    return wide * up + 6.0 * hot;
}

fn headlamp(t: vec3<f32>, dir: vec3<f32>, low: bool) -> f32 {
    let fwd = normalize(dir.xy + vec2<f32>(1e-6, 0.0));
    let tilt = dir.z / max(length(dir.xy), 1e-3);
    return headlamp_pre(t, fwd, tilt, low);
}

// The stretch of `span` on which c + d * t is inside the half-space a0 + a1 * t > 0.
fn clip_span(span: vec2<f32>, a0: f32, a1: f32) -> vec2<f32> {
    if (abs(a1) < 1e-6) {
        return select(vec2<f32>(1.0, 0.0), span, a0 > 0.0);
    }
    let t = -a0 / a1;
    return select(vec2<f32>(span.x, min(span.y, t)), vec2<f32>(max(span.x, t), span.y), a1 > 0.0);
}

// The stretch of `span` along a ray (from `o`, the ray's start as seen from the lamp) that
// `headlamp` can light: up to 45 degrees to either side, a low beam only under its horizon.
fn headlamp_span(span: vec2<f32>, o: vec3<f32>, d: vec3<f32>, dir: vec3<f32>, low: bool, range: f32) -> vec2<f32> {
    let fwd = normalize(dir.xy + vec2<f32>(1e-6, 0.0));
    let left = vec2<f32>(fwd.x - fwd.y, fwd.x + fwd.y);
    let right = vec2<f32>(fwd.x + fwd.y, fwd.y - fwd.x);
    var s = clip_span(span, dot(o.xy, left), dot(d.xy, left));
    s = clip_span(s, dot(o.xy, right), dot(d.xy, right));
    if (low) {
        let top = max(dir.z / max(length(dir.xy), 1e-3) + 0.013, 0.0) * range;
        s = clip_span(s, top - o.z, -d.z);
    }
    return s;
}

// The same lamp's light on the surfaces it reaches (`lamp_light`): a low beam's vertical
// profile, its strongest light just under the cut-off and falling steeply towards the
// foreground, so that with the distance's cube the road runs from some twice the 10 m
// value three metres ahead to a sixth of it at 40 m, as a real beam's isolux plot does.
// (The light in the air keeps `headlamp`'s even sheet: this profile, integrated along a
// view ray through a fog, drew rings round the beams' foot.)
const HEADLAMP_PEAK: f32 = 2.5;
fn headlamp_road(t: vec3<f32>, dir: vec3<f32>, low: bool) -> f32 {
    let fwd = normalize(dir.xy + vec2<f32>(1e-6, 0.0));
    let ahead = dot(t.xy, fwd);
    if (ahead <= 0.0) {
        return 0.0;
    }
    let across = abs(t.x * fwd.y - t.y * fwd.x) / ahead;
    if (across >= 1.0) {
        return 0.0;
    }
    let rise = t.z / max(length(t.xy), 1e-3);
    let tilt = dir.z / max(length(dir.xy), 1e-3);
    // (the tangent of the angle under that horizon)
    let drop = (tilt - rise) / max(1.0 + rise * tilt, 1e-3);
    if (low && drop <= -0.012) {
        return 0.0;
    }
    let wide = 0.12 * smoothstep(1.0, 0.45, across) + 0.88 * exp(-across * across / 0.06);
    // A low beam's vertical profile: its strongest light just under the cut-off (the
    // long-range zone a degree or two down), falling steeply towards the foreground - with
    // the distance's cube on the road the illuminance then runs from some twice the 10 m
    // value three metres ahead to a sixth of it at 40 m, as a real beam's isolux plot does,
    // instead of an even sheet from the bumper on or a hot pool at the bumper
    var up = HEADLAMP_PEAK / (1.0 + pow(abs(drop) / 0.028, 2.8));
    if (low) {
        up = up * smoothstep(-0.012, 0.025, drop);
        return wide * up;
    }
    // a full beam reaches far: a narrow, bright core along the lamp's horizon
    let hot = exp(-across * across / 0.012 - drop * drop / 0.0004);
    return wide * up + 6.0 * hot;
}

// The lamps' light the weather's fog scatters towards the camera (radiance, not
// pre-exposed): single scattering along the view ray from `start` to `len` metres in
// direction `d` - the glow round a street lamp in the mist, its cone under it, a bus's
// beams reaching ahead into the fog or the falling snow. The droplets scatter strongly
// forward (fog and cloud droplets of some ten micrometres: g about 0.8), so the glow is
// brightest looking towards a lamp and a cone shows faintly from the side.
//
// Each lamp is taken once, over the whole stretch of the ray within its reach, in the grid
// cell the ray's point nearest to it lies in (the ray's cells are walked through; every
// cell lists the lamps reaching into it). Along a straight ray past a point source, with
// t - t0 = h tan(phi) (h the ray's distance from the lamp, t0 where it passes nearest),
// the inverse square cancels against the path element: dt / r^2 = dphi / h, and what is
// left is the phase function over the angle, cos(theta) = -sin(phi) - a smooth integral
// taken with five Gauss-Legendre nodes, at each of which a spot's or a headlamp's beam is
// asked how much it sends that way. The fog's extinction dims the light on its way from
// the lamp and to the camera (taken at the nearest point). A beam's light, which reaches
// only part of the way, is summed along the ray instead, its steps staggered by `jitter`.
// The droplets' phase function: a strong forward peak and the back-scattered light a
// fog's lidar ratio of some 18 sr asks for (0.055 per steradian straight back) - a single
// Henyey-Greenstein lobe of g 0.8 gave a tenth of it, and a bus's own headlights lit no
// wall of fog in front of the driver. Two lobes, 0.9 of g 0.85 and 0.1 of g -0.5.
fn fog_phase(c: f32) -> f32 {
    return 0.9 * hg_phase(c, 0.85) + 0.1 * hg_phase(c, -0.5);
}
const AIRLIGHT_CELLS: u32 = 16u;

// The clear night air's own haze, which lights a lamp's halo and a headlamp's beam as the fog's
// droplets do, only fainter: the lowest hundred metres of a city's air hold its dust, exhaust
// and humidity at several times the column's average aerosol extinction (`enh.fog.w`), 1-3e-4
// per metre (a visibility of 15-40 km). A lamp then has a soft glow round it and a low beam
// a faint cone, as in any night photograph, instead of a lit disc on a black ground.
const GROUND_HAZE_GAIN: f32 = 8.0;
// (pre-exposed radiance; the shafts take 0.004 as too little to see, fog_lamps.wgsl `sun_shafts`)
const AIRLIGHT_UNSEEN: f32 = 5e-4;
// (a beam whose bound stays under this shows its 16-step rings at a few per cent of it)
const AIRLIGHT_RINGS: f32 = 0.02;

// `droplets`: how much of the weather's extinction scatters like fog (see `FogLampUniform`).
fn lamp_airlight(c: vec3<f32>, d: vec3<f32>, start: f32, len: f32, jitter: f32, droplets: f32) -> vec3<f32> {
    var sum = vec3<f32>(0.0);
    let sigma0 = enh.fog.x * droplets + enh.fog.w * GROUND_HAZE_GAIN * enh.led.z;
    let cell = camera.light_grid.z;
    let side = u32(camera.light_grid.w);
    if (sigma0 < 4e-5 || cell <= 0.0 || side == 0u || len <= start) {
        return sum;
    }
    // (past a few optical depths nothing comes back)
    let end = min(len, start + 4.0 / sigma0);
    let gx = array<f32, 5>(-0.9061798, -0.5384693, 0.0, 0.5384693, 0.9061798);
    let gw = array<f32, 5>(0.2369269, 0.4786287, 0.5688889, 0.4786287, 0.2369269);
    // the walk through the grid's cells along the ray's plan
    let o = (c.xy - camera.light_grid.xy) / cell;
    let dd = d.xy / cell;
    var ix = i32(floor(o.x + dd.x * start));
    var iy = i32(floor(o.y + dd.y * start));
    let sx = select(-1, 1, dd.x >= 0.0);
    let sy = select(-1, 1, dd.y >= 0.0);
    let inv_x = select(1e9, 1.0 / abs(dd.x), abs(dd.x) > 1e-7);
    let inv_y = select(1e9, 1.0 / abs(dd.y), abs(dd.y) > 1e-7);
    var tx = select((f32(ix) - o.x) / dd.x, (f32(ix + 1) - o.x) / dd.x, dd.x >= 0.0);
    var ty = select((f32(iy) - o.y) / dd.y, (f32(iy + 1) - o.y) / dd.y, dd.y >= 0.0);
    if (abs(dd.x) <= 1e-7) { tx = 1e9; }
    if (abs(dd.y) <= 1e-7) { ty = 1e9; }
    var t = start;
    let clear_air = enh.fog.x < 2e-4;
    let max_cells = select(AIRLIGHT_CELLS, 12u, clear_air);
    let fog_sigma = enh.fog.x * droplets;
    for (var k = 0u; k < max_cells; k = k + 1u) {
        if (t >= end) {
            break;
        }
        let t_out = min(min(tx, ty), end);
        if (ix >= 0 && iy >= 0 && ix < i32(side) && iy < i32(side)) {
            let base = (u32(iy) * side + u32(ix)) * CELL_CAP;
            for (var j = 0u; j < CELL_CAP; j = j + 1u) {
                let li = grid[base + j];
                if (li == 0xffffffffu) {
                    break;
                }
                let l_pos = lights[li].pos;
                let pos = l_pos.xyz;
                let to_l = pos - c;
                let t0 = dot(to_l, d);
                // the ray's point nearest to the lamp: taken in this cell only
                let tc = clamp(t0, start, end);
                if (tc < t || tc > t_out) {
                    continue;
                }
                let ex = lights[li].extra;
                let dir = lights[li].dir;
                // A beam (a headlamp, a spot) is lit in the weather's fog only.
                let beam_lamp = ex.z != 0.0 || dir.w > -1.5;
                if (beam_lamp && clear_air) {
                    continue;
                }
                let downlight = ex.z == 0.0 && dir.z < -0.5;
                if (downlight && d.z >= 0.0 && c.z >= pos.z) {
                    continue;
                }
                // Keep the atmospheric bloom close to the housing, independent
                // of the longer range used to illuminate the road.
                let range = select(ex.w, min(ex.w, 7.0), downlight);
                let perp = to_l - d * t0;
                let h2 = dot(perp, perp);
                let range2 = range * range;
                if (h2 >= range2) {
                    continue;
                }
                let l_color = lights[li].color;
                let l = PointLight(l_pos, l_color, dir, ex);
                let h = sqrt(h2);
                let s0 = select(sigma0, fog_sigma, beam_lamp);
                var core = ex.y;
                if (core <= 0.0) {
                    core = ex.w * 0.125;
                }
                // (inside its core a lamp is as bright as at the core's edge)
                let hh = max(h, select(core * 0.7, 0.4, ex.z != 0.0));
                let scatter = select(1.0, 0.25, downlight);
                // a lamp's irradiance is core^2 / r^2 of its colour's (a headlamp's 1 / r^2)
                let strength = select(core * core, 1.0, ex.z != 0.0);
                // The most this lamp can add to this ray, pre-exposed: its phase integrates to
                // about 1 over the angles the ray sees it under (2 with the sums' slack), a full
                // beam's profile peaks at 7. Under that a pixel cannot show it: a lamp the
                // daylight drowns (street lamps lit in a grey morning's rain) costs nothing.
                let c_max = max(l.color.r, max(l.color.g, l.color.b));
                let most = l.color.w * c_max * strength * select(1.0, 7.0, ex.z < 0.0) * 2.0 * s0 * scatter / hh * enh.lights.y * enh.exposure.x;
                if (most < AIRLIGHT_UNSEEN) {
                    continue;
                }
                let w = sqrt(range2 - h2);
                var ta = max(start, t0 - w);
                var tb = min(end, t0 + w);
                if (downlight) {
                    // A downward fixture's housing blocks the upper hemisphere.
                    // Limit the interval before quadrature so its nodes never
                    // project a broad glow over the fixture.
                    if (abs(d.z) < 1e-5) {
                        if (c.z >= pos.z) { continue; }
                    } else {
                        let plane = (pos.z - c.z) / d.z;
                        if (d.z > 0.0) { tb = min(tb, plane); }
                        else { ta = max(ta, plane); }
                    }
                }
                if (ex.z != 0.0) {
                    let lit = headlamp_span(vec2<f32>(ta, tb), c - pos, d, dir.xyz, ex.z > 0.0, range);
                    ta = lit.x;
                    tb = lit.y;
                }
                if (tb <= ta) {
                    continue;
                }
                var acc = 0.0;
                var half = 0.0;
                if (beam_lamp) {
                    let fine = select(12.0, 32.0, ex.z != 0.0 && most >= AIRLIGHT_RINGS);
                    let pa = atan((ta - t0) / hh);
                    let angle = atan((tb - t0) / hh) - pa;
                    let steps = u32(clamp(ceil(fine * angle / PI), 6.0, fine));
                    let dphi = angle / f32(steps);
                    let tile_k = beam_tile(li, l);
                    let is_headlamp = ex.z != 0.0;
                    let low_beam = ex.z > 0.0;
                    var hl_fwd = vec2<f32>(1.0, 0.0);
                    var hl_tilt = 0.0;
                    if (is_headlamp) {
                        hl_fwd = normalize(dir.xy + vec2<f32>(1e-6, 0.0));
                        hl_tilt = dir.z / max(length(dir.xy), 1e-3);
                    }
                    var lvp_c = vec4<f32>(0.0);
                    var lvp_d = vec4<f32>(0.0);
                    if (tile_k < 44u) {
                        lvp_c = beam_proj(tile_k, vec4<f32>(c, 1.0));
                        lvp_d = beam_proj(tile_k, vec4<f32>(d, 0.0));
                    }
                    for (var q = 0u; q < steps; q = q + 1u) {
                        let tq = t0 + hh * tan(pa + (f32(q) + jitter) * dphi);
                        let to = pos - (c + d * tq);
                        let ld = to * inverseSqrt(max(dot(to, to), 1e-6));
                        var beam = 0.0;
                        if (is_headlamp) {
                            beam = headlamp_pre(-ld, hl_fwd, hl_tilt, low_beam);
                        } else {
                            beam = smoothstep(dir.w, ex.x, dot(-ld, dir.xyz));
                        }
                        var reach = 1.0;
                        if (beam > 0.002 && tile_k < 44u) {
                            reach = beam_reaches_clip(tile_k, lvp_c + lvp_d * tq);
                        }
                        acc = acc + beam * reach * fog_phase(dot(ld, d)) * dphi;
                    }
                    half = 1.0;
                } else {
                    let pa = atan((ta - t0) / hh);
                    let pb = atan((tb - t0) / hh);
                    half = 0.5 * (pb - pa);
                    let mid = 0.5 * (pa + pb);
                    let tile_p = select(beam_tile(li, l), 99u, clear_air && (most < 0.015 || (downlight && tc > 35.0)));
                    let inv_r2 = 1.0 / range2;
                    if (most < 0.02 || tc > 45.0) {
                        // 3-node Gauss-Legendre for dim or distant point/downlight halos.
                        let gx3 = array<f32, 3>(-0.7745967, 0.0, 0.7745967);
                        let gw3 = array<f32, 3>(0.5555556, 0.8888889, 0.5555556);
                        for (var q = 0u; q < 3u; q = q + 1u) {
                            let phi = mid + half * gx3[q];
                            let tq = t0 + hh * tan(phi);
                            let to_lamp = pos - (c + d * tq);
                            let d2 = dot(to_lamp, to_lamp);
                            var beam = 1.0 - smoothstep(0.25, 1.0, d2 * inv_r2);
                            if (dir.z < -0.5) {
                                beam *= smoothstep(0.0, 0.35, to_lamp.z * inverseSqrt(max(d2, 1e-6)));
                            }
                            var reach = 1.0;
                            if (beam > 0.002 && tile_p < 44u) {
                                reach = beam_reaches(tile_p, c + d * tq);
                            }
                            acc = acc + gw3[q] * beam * reach * fog_phase(-sin(phi));
                        }
                    } else {
                        for (var q = 0u; q < 5u; q = q + 1u) {
                            let phi = mid + half * gx[q];
                            let tq = t0 + hh * tan(phi);
                            let to_lamp = pos - (c + d * tq);
                            let d2 = dot(to_lamp, to_lamp);
                            var beam = 1.0 - smoothstep(0.25, 1.0, d2 * inv_r2);
                            if (dir.z < -0.5) {
                                beam *= smoothstep(0.0, 0.35, to_lamp.z * inverseSqrt(max(d2, 1e-6)));
                            }
                            var reach = 1.0;
                            if (beam > 0.002 && tile_p < 44u) {
                                reach = beam_reaches(tile_p, c + d * tq);
                            }
                            acc = acc + gw[q] * beam * reach * fog_phase(-sin(phi));
                        }
                    }
                }
                let xc = c + d * tc;
                let sigma = s0 * exp(-enh.fog.y * max(xc.z - enh.fog.z, 0.0));
                let dl = distance(xc, pos);
                let atten = exp(-layer_depth(s0, enh.fog.y, c.z - enh.fog.z, xc.z - enh.fog.z, tc - start) - sigma * dl);
                sum = sum + l.color.rgb * (l.color.w * strength * acc * half / hh * sigma * atten * scatter);
            }
        }
        t = t_out;
        if (tx < ty) {
            tx = tx + inv_x;
            ix = ix + sx;
        } else {
            ty = ty + inv_y;
            iy = iy + sy;
        }
    }
    return sum * enh.lights.y;
}

// Enhanced: the light a raindrop or a snowflake sends towards the eye - what it scatters of
// the sky's light, the sun's and the lamps' round it, the drop's strongly forward (a
// streak flashes against a lamp seen through the rain, and is next to invisible in the
// dark between the lamps), the flake's nearly every way. (Drawn at the display's level
// whatever the light, the flakes of a snowfall at night shone white in the dark, far from
// any lamp.)
fn precip_light(x: vec3<f32>, to_eye: vec3<f32>, snow: bool) -> vec3<f32> {
    // the sky's and the ground's light round it, and the sun's on a small sphere
    var e = enh.fog_color.rgb * (PI / 0.9) + enh.sun.rgb * 0.25;
    let cell = camera.light_grid.z;
    let side = u32(camera.light_grid.w);
    if (cell > 0.0 && side > 0u) {
        let f = (x.xy - camera.light_grid.xy) / cell;
        let gx = i32(floor(f.x));
        let gy = i32(floor(f.y));
        if (gx >= 0 && gy >= 0 && gx < i32(side) && gy < i32(side)) {
            let base = (u32(gy) * side + u32(gx)) * CELL_CAP;
            for (var j = 0u; j < CELL_CAP; j = j + 1u) {
                let li = grid[base + j];
                if (li == 0xffffffffu) {
                    break;
                }
                let dl = lights[li].pos.xyz - x;
                let dist2 = dot(dl, dl);
                let range = lights[li].extra.w;
                if (dist2 >= range * range) {
                    continue;
                }
                let l = lights[li];
                if (l.color.w == 0.0) {
                    continue;
                }
                let ld = dl * inverseSqrt(max(dist2, 1e-6));
                var core = l.extra.y;
                if (core <= 0.0) {
                    core = range * 0.125;
                }
                let q = dist2 / (range * range);
                let w1 = 1.0 - q * q;
                let window = w1 * w1;
                let core2 = core * core;
                var k = core2 * inverseSqrt(dist2 * dist2 + core2 * core2) * window;
                if (l.extra.z != 0.0) {
                    k = headlamp(-ld, l.dir.xyz, l.extra.z > 0.0) / max(dist2, 0.3) * window;
                } else if (l.dir.w > -1.5) {
                    k = k * smoothstep(l.dir.w, l.extra.x, dot(-ld, l.dir.xyz));
                } else if (l.dir.z < -0.5) {
                    k = k * (0.05 + 0.95 * smoothstep(-0.1, 0.3, ld.z));
                }
                // (the scattering towards the eye relative to an even one: a drop's light
                // goes on forwards, a flake's every way. The angle is the one between the
                // light's way from the lamp, -ld, and on to the eye: taken against -to_eye
                // it put the forward peak behind the drop, and the drops in a bus's own
                // beams, seen from behind the lamps, shone a hundred times too bright as
                // white streaks down the road ahead)
                if (k <= 0.0) {
                    continue;
                }
                let c = dot(-ld, to_eye);
                var phase = 0.0;
                if (snow) {
                    phase = 0.7 * hg_phase(c, 0.3) + 0.3 / (4.0 * PI);
                } else {
                    phase = fog_phase(c);
                }
                let lobe = phase * 4.0 * PI;
                e = e + l.color.rgb * l.color.w * enh.lights.y * k * lobe;
            }
        }
    }
    return e / PI;
}

