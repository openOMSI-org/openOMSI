//! What the world tells a vehicle's scripts of the ground: the surface under a tyre.

use super::*;

impl World {
    /// OMSI's surface byte under a tyre whose contact is at `at` (see
    /// `TileSurface::surface_under`): the `[surface]` id in the low five bits, the texture's
    /// water flags above (`surface_byte`); `None` where no tile is loaded.
    pub fn surface_under(&self, at: DVec3) -> Option<u8> {
        let key = tile_key(at.x, at.y);
        let (lx, ly) = (
            (at.x - key.0 as f64 * tile_size()) as f32,
            (at.y - key.1 as f64 * tile_size()) as f32,
        );
        let data = self.data.peek();
        let terrain = data.ground.terrain_height(at.x, at.y).map(|h| h as f32);
        let s = data.ground.surfaces.get(&key)?;
        Some(s.surface_under(lx, ly, at.z as f32, terrain))
    }
}

impl World {
    /// What stands around `ear` for the ambience: the loaded tiles within earshot of a church
    /// bell, read from their sound data (see [`omsi_soundscape::place`]).
    pub fn sound_place(&self, ear: DVec3) -> omsi_soundscape::place::Place {
        let mut g = omsi_soundscape::place::Gather::new(ear);
        let reach = (omsi_soundscape::place::SPOT_REACH / tile_size()).ceil() as i32;
        let key = tile_key(ear.x, ear.y);
        let data = self.data.peek();
        let surfaces = &data.ground.surfaces;
        for dy in -reach..=reach {
            for dx in -reach..=reach {
                let k = (key.0 + dx, key.1 + dy);
                if let Some(s) = surfaces.get(&k) {
                    g.tile(
                        &s.sound,
                        DVec3::new(k.0 as f64 * tile_size(), k.1 as f64 * tile_size(), 0.0),
                    );
                }
            }
        }
        g.finish()
    }
}

/// A tunnel's half width and height (m) when its profile or object does not say (the sound
/// ambience's 7 m is wider than the tubes the light keeps the sun out of).
const TUBE_HALF_WIDTH: f32 = 4.0;
const TUBE_HEIGHT: f32 = 5.0;
/// How far from its line a piece of tube may lie from the points it replaces (m).
const TUBE_FLATNESS: f64 = 0.3;
/// How tall a tube is at least to have a roof of its own (m); lower ones are the track's.
const TUBE_ROOF_HEIGHT: f32 = 2.5;

impl World {
    /// The pieces of the tunnel tubes within `reach` metres of `ear`, for the light (see
    /// `omsi_render::Lighting::tunnels`): a tunnel's line (a spline's, or a scenery object's
    /// `[tunnel]` tube) cut into straight pieces where it bends.
    pub fn tunnel_tubes(&self, ear: DVec3, reach: f64) -> Vec<omsi_render::TunnelSeg> {
        let mut out = Vec::new();
        let tiles = (reach / tile_size()).ceil() as i32;
        let key = tile_key(ear.x, ear.y);
        let data = self.data.peek();
        for dy in -tiles..=tiles {
            for dx in -tiles..=tiles {
                let k = (key.0 + dx, key.1 + dy);
                let Some(s) = data.ground.surfaces.get(&k) else {
                    continue;
                };
                let corner = DVec3::new(k.0 as f64 * tile_size(), k.1 as f64 * tile_size(), 0.0);
                for line in s
                    .sound
                    .lines
                    .iter()
                    .filter(|l| l.kind == omsi_geometry::LineKind::Tunnel)
                {
                    let half_width = match line.half[0] {
                        w if w > 0.0 => w,
                        _ if line.speed != 0.0 => line.speed.abs(),
                        _ => TUBE_HALF_WIDTH,
                    };
                    let height = match line.half[1] {
                        h if h > 0.0 => h,
                        _ => TUBE_HEIGHT,
                    };
                    let at =
                        |p: [f32; 3]| corner + DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64);
                    let mut points: Vec<DVec3> = Vec::with_capacity(line.points.len());
                    for p in &line.points {
                        let mut w = at(*p);
                        if line.speed < 0.0 {
                            // (without the ground's height the tube is left out: where it
                            // lies is not known, and a dark patch of the surface is worse)
                            match data.ground.terrains.get(&k).map(|t| t.sample(p[0], p[1])) {
                                Some(h) => w.z += h as f64,
                                None => {
                                    points.clear();
                                    break;
                                }
                            }
                        }
                        points.push(w);
                    }
                    if omsi_cfg::flags::OMSI_DEBUG_TUNNELS.is_set() {
                        for p in &points {
                            if (*p - ear).truncate().length() < 150.0 {
                                log::info!(
                                    "tunnel tube point ({:.1}, {:.1}, floor {:.2}) camera ({:.1}, {:.1}, {:.1}) (half width {half_width}, height {height}, kind {})",
                                    p.x,
                                    p.y,
                                    p.z,
                                    ear.x,
                                    ear.y,
                                    ear.z,
                                    if line.speed < 0.0 { "object" } else { "spline" }
                                );
                            }
                        }
                    }
                    let mut from = 0;
                    while from + 1 < points.len() {
                        // the longest piece from `from` whose points all lie near its line
                        let mut to = from + 1;
                        while to + 1 < points.len()
                            && points[from + 1..=to + 1]
                                .iter()
                                .all(|p| near_chord(points[from], points[to + 1], *p))
                        {
                            to += 1;
                        }
                        let (mut a, mut b) = (points[from], points[to]);
                        let mid = (a + b) * 0.5;
                        let span = (b - a).length() * 0.5 + f64::from(half_width);
                        if (mid - ear).truncate().length() < reach + span {
                            // (the joints between pieces overlap a little, so a bend leaves no
                            // gap; the ends of the tunnel stay flat)
                            let dir = (b - a).normalize_or_zero();
                            let lap = dir * f64::from(half_width.min(2.0));
                            if from > 0 {
                                a -= lap;
                            }
                            if to + 1 < points.len() {
                                b += lap;
                            }
                            out.push(omsi_render::TunnelSeg {
                                a,
                                b,
                                half_width,
                                height,
                            });
                        }
                        from = to;
                    }
                }
            }
        }
        if !omsi_cfg::flags::OMSI_NO_TUNNEL_ROOFCHECK.is_set() {
            drop_roofless(&mut out);
        }
        out
    }
}

/// Leaves out the pieces of tube that cannot be roofed: a piece low as the rails (the profiles
/// of a tunnel's track are a hand's breadth high, its roof is a tube of its own, 4 m or more)
/// that lies in no tall tube's plan. Such a piece lies in an open cutting before a portal, where
/// the sky lights the walls and the floor; it darkened them as it did the tunnel.
fn drop_roofless(tubes: &mut Vec<omsi_render::TunnelSeg>) {
    let tall: Vec<omsi_render::TunnelSeg> = tubes
        .iter()
        .copied()
        .filter(|t| t.height >= TUBE_ROOF_HEIGHT)
        .collect();
    tubes.retain(|t| {
        t.height >= TUBE_ROOF_HEIGHT
            || tall.iter().any(|r| {
                let inside = |p: DVec3| {
                    let ab = (r.b - r.a).truncate();
                    let u = ((p - r.a).truncate().dot(ab) / ab.length_squared().max(1e-6))
                        .clamp(0.0, 1.0);
                    let c = r.a + (r.b - r.a) * u;
                    (p - c).truncate().length() < f64::from(r.half_width) + 1.0
                        && (p.z - c.z).abs() < f64::from(r.height) + 1.0
                };
                inside((t.a + t.b) * 0.5)
            })
    });
}

/// Whether `p` lies within [`TUBE_FLATNESS`] of the line from `a` to `b` (seen from above).
fn near_chord(a: DVec3, b: DVec3, p: DVec3) -> bool {
    let ab = (b - a).truncate();
    let len2 = ab.length_squared();
    if len2 < 1e-6 {
        return true;
    }
    let t = ((p - a).truncate().dot(ab) / len2).clamp(0.0, 1.0);
    let c = a + (b - a) * t;
    (p - c).truncate().length() < TUBE_FLATNESS && (p.z - c.z).abs() < 1.0
}
