//! A bounded population of collector drops. Fine spray stays procedural; these
//! drops retain water and momentum, merge on contact and leave the pane at its edges.

use glam::Vec2;

const LIMIT: usize = 128;
const RAIN_LIMIT: usize = LIMIT - 4; // leave room for runoff from the wiper banks
const TRAIL: usize = 4;
// Enlarge the visible footprint without changing the water volume, pinning or runoff.
// Millimetre-sized caps otherwise fade into subpixel specks from the driver's seat (#3019).
// The enlargement follows the rain: a drizzle's drops are small beads, a downpour's are the
// full size (#3076).
const DROP_SCALE: f32 = 2.0;
const DRIZZLE_SCALE: f32 = 1.2;
/// The widest a drop is drawn (m) before the scale, and how much wider a heavy rain's are.
const DROP_CAP: f32 = 0.0022;
const HEAVY_CAP: f32 = 0.7;

fn smooth(lo: f32, hi: f32, x: f32) -> f32 {
    let t = ((x - lo) / (hi - lo)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How drops are drawn at a rain rate (0 .. 1 and more with the air stream): their
/// enlargement and their widest radius.
fn look(rain: f32) -> [f32; 2] {
    let r = rain.clamp(0.0, 1.0);
    [
        DRIZZLE_SCALE + (DROP_SCALE - DRIZZLE_SCALE) * smooth(0.1, 0.8, r),
        DROP_CAP * (1.0 + HEAVY_CAP * smooth(0.5, 1.0, r)),
    ]
}

#[derive(Clone)]
pub struct Drop {
    pub pos: Vec2,
    pub previous: Vec2,
    pub velocity: Vec2,
    // Volume in cubic millimetres, with the common cap-shape factor omitted.
    pub water: f32,
    radius: f32,
    tail: [Vec2; TRAIL],
}

impl Drop {
    fn new(pos: Vec2, water: f32) -> Self {
        Self {
            pos,
            previous: pos,
            water,
            radius: water.cbrt() * 0.001,
            velocity: Vec2::ZERO,
            tail: [pos; TRAIL],
        }
    }

    fn radius(&self) -> f32 {
        self.radius
    }

    fn paint_radius(&self, look: [f32; 2]) -> f32 {
        self.radius().min(look[1]) * look[0]
    }

    pub fn displace(&mut self, pos: Vec2, velocity: Vec2) {
        self.pos = pos;
        self.previous = pos;
        self.velocity = velocity;
        // A blade removes the old trail too; it must not reappear behind the blade.
        self.tail.fill(pos);
    }
}

pub struct Drops {
    pub drops: Vec<Drop>,
    size: Vec2,
    grid: [usize; 2],
    heads: Vec<i32>,
    next: [i32; LIMIT],
    seed: u32,
    arrivals: f32,
    /// The drops' enlargement and widest radius (see `look`).
    look: [f32; 2],
}

/// One stamp of the drops canvas, in pane metres: a capsule from `a` to `b` of
/// `radius` metres. A trail stamp's water filament is a quarter of its radius
/// (its cleared track the full width), a head stamp's is the whole radius.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stamp {
    pub a: Vec2,
    pub b: Vec2,
    pub radius: f32,
    pub trail: bool,
}

impl Drops {
    /// The pane's size in metres (the coordinate space the drops live in).
    pub fn size(&self) -> Vec2 {
        self.size
    }

    /// Every stamp of the current drops, in paint order (each drop's trail
    /// segments, then its head): the input of the GPU splat that draws the
    /// drops canvas.
    pub fn stamps(&self) -> Vec<Stamp> {
        let mut out = Vec::with_capacity(self.drops.len() * 2);
        for drop in &self.drops {
            let radius = drop.paint_radius(self.look);
            // A short, narrowing filament is distinct from the rounded moving head.
            if drop.velocity.length_squared() > 0.0001 {
                let mut start = drop.pos;
                for (k, &end) in drop.tail.iter().enumerate() {
                    let fade = 1.0 - k as f32 / TRAIL as f32;
                    if start.distance_squared(end) > 1e-10 {
                        out.push(Stamp {
                            a: start,
                            b: end,
                            radius: radius * fade,
                            trail: true,
                        });
                    }
                    start = end;
                }
            }
            out.push(Stamp {
                a: drop.pos,
                b: drop.pos,
                radius,
                trail: false,
            });
        }
        out
    }

    pub fn new(size: Vec2, wet: f32, seed: u32) -> Self {
        let grid = [
            (size.x / 0.02).ceil() as usize,
            (size.y / 0.02).ceil() as usize,
        ];
        let mut this = Self {
            drops: Vec::with_capacity(LIMIT),
            size,
            grid,
            heads: vec![-1; grid[0] * grid[1]],
            next: [-1; LIMIT],
            seed,
            arrivals: 0.0,
            look: [DROP_SCALE, DROP_CAP],
        };
        // Match an already wet script state without making all the drops the same age.
        // Larger visible caps need fewer collectors to obstruct the view.
        for _ in 0..((wet * size.element_product() * 30.0) as usize).min(RAIN_LIMIT) {
            let pos = Vec2::new(this.random(), this.random()) * size;
            let water = 0.4 + this.random().powi(3) * 14.0;
            this.drops.push(Drop::new(pos, water));
        }
        this
    }

    /// Transfer pooled water into a nearby drop, or start a bounded new runner.
    pub fn feed(&mut self, pos: Vec2, water: f32, velocity: Vec2) -> bool {
        if let Some(drop) = self
            .drops
            .iter_mut()
            .find(|d| d.pos.distance_squared(pos) < 0.015 * 0.015)
        {
            let sum = drop.water + water;
            drop.velocity = (drop.velocity * drop.water + velocity * water) / sum;
            drop.water = sum;
            drop.radius = sum.cbrt() * 0.001;
        } else if self.drops.len() < LIMIT {
            let mut drop = Drop::new(pos, water);
            drop.velocity = velocity;
            self.drops.push(drop);
        } else {
            return false;
        }
        true
    }

    pub fn random(&mut self) -> f32 {
        self.seed = self.seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (self.seed >> 8) as f32 / 16777216.0
    }

    fn cell(&self, pos: Vec2) -> [usize; 2] {
        let p = pos / self.size;
        [
            ((p.x * self.grid[0] as f32) as usize).min(self.grid[0] - 1),
            ((p.y * self.grid[1] as f32) as usize).min(self.grid[1] - 1),
        ]
    }

    pub fn is_idle(&self) -> bool {
        self.drops.is_empty() && self.arrivals < 1.0
    }

    /// Surface resistance decreases with size; drag grows with relative airspeed
    /// squared. The coefficients approximate ordinary glass, not a CFD solver.
    pub fn advance(
        &mut self,
        dt: f32,
        rain: f32,
        gravity: Vec2,
        air: Vec2,
        spread: f32,
        wetness: impl Fn(Vec2) -> f32,
    ) {
        self.look = look(rain);
        if rain <= 0.0 && self.is_idle() {
            return;
        }
        let steps = (dt / (1.0 / 60.0)).ceil().max(1.0) as usize;
        let step = dt / steps as f32;
        for drop in &mut self.drops {
            drop.previous = drop.pos;
        }
        for _ in 0..steps {
            self.arrivals += step * rain * self.size.element_product() * 12.0;
            while self.arrivals >= 1.0 {
                self.arrivals -= 1.0;
                let pos = Vec2::new(self.random(), self.random()) * self.size;
                // Freshly wiped glass needs time to collect visible drops again.
                if self.drops.len() < RAIN_LIMIT && wetness(pos) > 0.06 {
                    // (raindrops are bigger the harder it rains)
                    let water = (0.12 + self.random() * 0.5) * (1.0 + 1.5 * rain.clamp(0.0, 1.0));
                    self.drops.push(Drop::new(pos, water));
                }
            }
            for drop in &mut self.drops {
                let wet = wetness(drop.pos).clamp(0.0, 1.0);
                let r = (drop.radius() * 1000.0).max(0.4);
                let outward = (drop.pos.x / self.size.x * 2.0 - 1.0) * spread;
                let force = gravity + (air + Vec2::new(outward, 0.0)) / r;
                let strength = force.length();
                // (a downpour's impacts shake the drops loose: the heavier, the less they hold)
                let pinning = 1.7 / (r * r) * (1.0 - 0.3 * smooth(0.3, 1.0, rain));
                let drive = force.normalize_or_zero() * (strength - pinning).max(0.0) * 0.4;
                drop.velocity = (drop.velocity + drive * step) / (1.0 + step * 4.0);
                let previous = drop.pos;
                drop.pos += drop.velocity * step;
                let distance = previous.distance(drop.pos);
                // Rain feeds pinned drops; a runner also collects the fine water in its path.
                drop.water += step * rain * 0.65 + distance * drop.radius() * wet * 12000.0;
                if rain == 0.0 {
                    drop.water = (drop.water - step * 0.015).max(0.0);
                }
                drop.radius = drop.water.cbrt() * 0.001;
                if drop.pos.distance_squared(drop.tail[0]) > 0.08 * 0.08 {
                    drop.tail.copy_within(0..TRAIL - 1, 1);
                    drop.tail[0] = previous;
                }
            }
            self.drops.retain(|d| {
                d.water > 0.01
                    && d.pos.cmpge(Vec2::ZERO).all()
                    && d.pos.cmplt(self.size).all()
                    && wetness(d.pos).is_finite()
            });
            self.merge(step);
        }
    }

    fn merge(&mut self, step: f32) {
        if self.drops.len() < 2 {
            return;
        }
        let mut touched = [0usize; LIMIT];
        let mut n_touched = 0usize;
        let mut overflow = false;
        let padding = self
            .drops
            .iter()
            .map(|d| d.radius() + d.velocity.length() * step)
            .fold(0.0, f32::max);
        for i in 0..self.drops.len() {
            let drop = &self.drops[i];
            let start = drop.pos - drop.velocity * step;
            let reach = Vec2::splat(drop.radius() + padding);
            let lo = self.cell(start.min(drop.pos) - reach);
            let hi = self.cell(start.max(drop.pos) + reach);
            // Query only cells touched by this step, including the other drops' motion.
            for y in lo[1]..=hi[1] {
                for x in lo[0]..=hi[0] {
                    let mut j = self.heads[y * self.grid[0] + x];
                    while j >= 0 {
                        let k = j as usize;
                        let (a, b) = self.drops.split_at_mut(i);
                        let (other, drop) = (&mut a[k], &mut b[0]);
                        let contact = drop.radius() + other.radius();
                        let motion = (drop.velocity - other.velocity) * step;
                        let start = drop.pos - other.pos - motion;
                        let t = (-start.dot(motion) / motion.length_squared().max(1e-12))
                            .clamp(0.0, 1.0);
                        if other.water > 0.0
                            && (start + motion * t).length_squared() < contact * contact
                        {
                            let sum = drop.water + other.water;
                            if other.velocity.length_squared() > drop.velocity.length_squared() {
                                drop.tail = other.tail;
                            }
                            drop.previous =
                                (drop.previous * drop.water + other.previous * other.water) / sum;
                            drop.pos = (drop.pos * drop.water + other.pos * other.water) / sum;
                            drop.velocity =
                                (drop.velocity * drop.water + other.velocity * other.water) / sum;
                            drop.water = sum;
                            drop.radius = sum.cbrt() * 0.001;
                            other.water = 0.0;
                        }
                        j = self.next[k];
                    }
                }
            }
            let [x, y] = self.cell(self.drops[i].pos);
            let idx = y * self.grid[0] + x;
            let head = &mut self.heads[idx];
            if *head < 0 {
                if n_touched < LIMIT {
                    touched[n_touched] = idx;
                    n_touched += 1;
                } else {
                    overflow = true;
                }
            }
            self.next[i] = *head;
            *head = i as i32;
        }
        if overflow {
            self.heads.fill(-1);
        } else {
            for &idx in &touched[..n_touched] {
                self.heads[idx] = -1;
            }
        }
        self.drops.retain(|d| d.water > 0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visible_caps_are_enlarged_without_changing_their_water() {
        let mut drops = Drops::new(Vec2::ONE, 0.0, 1);
        let drop = Drop::new(Vec2::splat(0.5), 8.0);
        drops.look = [DROP_SCALE, DROP_CAP];
        // the stamp's radius is the physical radius enlarged (capped), its water untouched
        let physical = drop.radius();
        let shown = drop.paint_radius(drops.look);
        assert!(shown > physical);
        assert_eq!(drop.water, 8.0);
        assert!((physical - 0.002).abs() < 1e-6);
        drops.drops.push(drop);
        let stamps = drops.stamps();
        assert_eq!(stamps.len(), 1);
        assert!((stamps[0].radius - shown).abs() < 1e-9);
        // an empty pane stamps nothing (its canvas clears)
        drops.drops.clear();
        assert!(drops.stamps().is_empty());
    }

    #[test]
    fn larger_caps_use_fewer_collectors_and_still_rewet_the_pane() {
        assert_eq!(Drops::new(Vec2::ONE, 1.0, 7).drops.len(), 30);
        let mut drops = Drops::new(Vec2::ONE, 0.0, 7);
        drops.advance(1.0, 1.0, Vec2::ZERO, Vec2::ZERO, 0.0, |_| 1.0);
        assert!((10..=12).contains(&drops.drops.len()));
        let mut wiped = Drops::new(Vec2::ONE, 0.0, 7);
        wiped.advance(1.0, 1.0, Vec2::ZERO, Vec2::ZERO, 0.0, |_| -0.04);
        assert!(wiped.drops.is_empty());
    }

    #[test]
    fn a_long_update_keeps_all_elapsed_motion() {
        let mut whole = Drops::new(Vec2::ONE, 0.0, 1);
        let mut split = Drops::new(Vec2::ONE, 0.0, 1);
        for pop in [&mut whole, &mut split] {
            pop.drops.push(Drop::new(Vec2::splat(0.5), 27.0));
        }
        whole.advance(1.0, 0.0, -Vec2::Y, Vec2::ZERO, 0.0, |_| 1.0);
        for _ in 0..60 {
            split.advance(1.0 / 60.0, 0.0, -Vec2::Y, Vec2::ZERO, 0.0, |_| 1.0);
        }
        assert!(whole.drops[0].pos.distance(split.drops[0].pos) < 1e-5);
        assert!(whole.drops[0].pos.y < 0.48);
        whole.drops.clear();
        assert!(whole.stamps().is_empty());
    }

    #[test]
    fn coalescence_conserves_volume_and_momentum() {
        let mut drops = Drops::new(Vec2::ONE, 0.0, 1);
        let mut a = Drop::new(Vec2::splat(0.5), 8.0);
        a.velocity = Vec2::X;
        drops.drops.push(a);
        drops.drops.push(Drop::new(Vec2::new(0.501, 0.5), 1.0));
        drops.merge(0.0);
        assert_eq!(drops.drops.len(), 1);
        assert_eq!(drops.drops[0].water, 9.0);
        assert!((drops.drops[0].velocity.x - 8.0 / 9.0).abs() < 1e-6);
    }

    #[test]
    fn a_runner_collects_crossed_beads_without_swallowing_near_misses() {
        let mut drops = Drops::new(Vec2::ONE, 0.0, 1);
        drops.drops.push(Drop::new(Vec2::new(0.5, 0.5), 1.0));
        drops.drops.push(Drop::new(Vec2::new(0.515, 0.5), 1.0));
        let mut runner = Drop::new(Vec2::new(0.5, 0.49), 8.0);
        runner.velocity = -Vec2::Y;
        drops.drops.push(runner);
        drops.merge(0.02);
        assert_eq!(drops.drops.len(), 2);
        let moving = drops.drops.iter().find(|d| d.velocity.y < 0.0).unwrap();
        assert_eq!(moving.water, 9.0);
        assert!((moving.velocity.y + 8.0 / 9.0).abs() < 1e-6);
        assert_eq!(drops.drops.iter().map(|d| d.water).sum::<f32>(), 10.0);
    }

    #[test]
    fn small_drops_pin_large_drops_fall_and_air_can_reverse_them() {
        let mut drops = Drops::new(Vec2::ONE, 0.0, 1);
        drops.drops.push(Drop::new(Vec2::new(0.25, 0.5), 0.5));
        drops.drops.push(Drop::new(Vec2::new(0.75, 0.5), 27.0));
        drops.advance(0.2, 0.0, -Vec2::Y, Vec2::ZERO, 0.0, |_| 1.0);
        assert_eq!(drops.drops[0].pos.y, 0.5);
        assert!(drops.drops[1].pos.y < 0.5);
        drops.drops[1].velocity = Vec2::ZERO;
        drops.advance(0.2, 0.0, -Vec2::Y, Vec2::Y * 9.0, 0.0, |_| 1.0);
        assert!(drops.drops[1].velocity.y > 0.0);
    }

    #[test]
    fn rain_keeps_arriving_and_large_water_leaves_the_pane() {
        let mut drops = Drops::new(Vec2::ONE, 1.0, 123);
        let original = drops.drops[0].pos;
        for _ in 0..600 {
            drops.advance(0.05, 1.0, -Vec2::Y, Vec2::ZERO, 0.0, |_| 1.0);
        }
        assert!(drops.drops.len() <= LIMIT);
        assert!(
            drops
                .drops
                .iter()
                .all(|d| d.pos.is_finite() && d.water.is_finite())
        );
        assert!(!drops.drops.iter().any(|d| d.pos == original));
        assert!(drops.drops.iter().any(|d| d.velocity.y < -0.02));
        assert!(drops.arrivals < 1.0);
        assert!(!drops.stamps().is_empty());
    }

    #[test]
    fn stamps_match_the_drops() {
        let mut drops = Drops::new(Vec2::ONE, 0.0, 1);
        let mut runner = Drop::new(Vec2::new(0.5, 0.5), 8.0);
        drops.look = [2.0, 0.0022];
        runner.velocity = -Vec2::Y;
        runner.tail = [
            Vec2::new(0.5, 0.52),
            Vec2::new(0.5, 0.55),
            Vec2::new(0.5, 0.55),
            Vec2::new(0.5, 0.6),
        ];
        drops.drops.push(runner);
        drops.drops.push(Drop::new(Vec2::new(0.25, 0.25), 1.0));
        let stamps = drops.stamps();
        // the runner: three trail segments (the zero-length one is skipped) and its head,
        // the still drop: its head only
        assert_eq!(stamps.len(), 5);
        let head = stamps[3];
        assert!(!head.trail);
        assert_eq!(head.a, Vec2::new(0.5, 0.5));
        assert_eq!(head.b, head.a);
        assert!((head.radius - 0.002 * 2.0).abs() < 1e-6);
        assert!(stamps[..3].iter().all(|s| s.trail));
        assert_eq!(stamps[0].a, Vec2::new(0.5, 0.5));
        assert_eq!(stamps[0].b, Vec2::new(0.5, 0.52));
        assert!((stamps[0].radius - head.radius).abs() < 1e-6);
        assert!((stamps[1].radius - head.radius * 0.75).abs() < 1e-6);
        assert!((stamps[2].radius - head.radius * 0.25).abs() < 1e-6);
        assert!(!stamps[4].trail);
        // an empty pane stamps nothing
        assert!(Drops::new(Vec2::ONE, 0.0, 1).stamps().is_empty());
    }
}
