//! The walls around the listener throw the street's sounds back: each from its own side, as
//! much later as it is far.

use super::hrtf::{Ears, Table};
use super::render::cubic;
use super::{Listener, pan_gains, surround_gains};
use glam::Vec3;

/// The ways the game looks for walls in, clockwise from north.
pub const WALLS: usize = 12;
/// No wall farther than this is given (m).
pub const WALL_REACH: f32 = 30.0;
/// What a front of brick and glass throws back, and its treble.
const THROWN: f32 = 0.9;
const THROWN_HZ: f32 = 6_000.0;
/// The way of a sound to the ear without the wall, about (the own bus's from outside, m).
const STRAIGHT: f32 = 12.0;
/// A wall that moved farther than this between two looks is another one (m).
const ANOTHER: f32 = 2.5;

struct Wall {
    distance: f32,
    level: f32,
    ears: Ears,
}

pub(super) struct Walls {
    rate: u32,
    /// What the street sounded like until now, then the block.
    line: Vec<f32>,
    past: usize,
    walls: Vec<Wall>,
    low: f32,
    gain: f32,
}

impl Walls {
    pub(super) fn ready(rate: u32, longest: usize) -> Walls {
        let past = (2.0 * (WALL_REACH + ANOTHER) / 343.0 * rate as f32) as usize + 4;
        Walls {
            rate,
            line: vec![0.0; past + longest],
            past,
            walls: (0..WALLS)
                .map(|_| Wall {
                    distance: 0.0,
                    level: 0.0,
                    ears: Ears::new(rate),
                })
                .collect(),
            low: 0.0,
            gain: 0.0,
        }
    }

    pub(super) fn start_over(&mut self) {
        self.line.fill(0.0);
        self.walls.iter_mut().for_each(|w| w.level = 0.0);
        (self.low, self.gain) = (0.0, 0.0);
    }

    /// `line[past..]` for the next block's sounds, to be filled before [`Walls::throw_back`].
    pub(super) fn heard(&mut self, frames: usize) -> &mut [f32] {
        &mut self.line[self.past..self.past + frames]
    }

    /// What the walls send back of the block, into `out`; `through`: the gain and the low-pass
    /// (1: none) of what the listener's cab leaves of the street.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn throw_back(
        &mut self,
        out: &mut [f32],
        ch: usize,
        frames: usize,
        l: &Listener,
        stereo: f32,
        through: (f32, f32),
        table: &Table,
        (mono, work): (&mut [f32], &mut [f32]),
    ) {
        let rate = self.rate as f32;
        let wall = 1.0 - (-std::f32::consts::TAU * THROWN_HZ / rate).exp();
        let alpha = wall.min(through.1);
        for x in &mut self.line[self.past..self.past + frames] {
            self.gain += (through.0 - self.gain) * 0.0005;
            self.low += (*x - self.low) * alpha;
            *x = self.low * self.gain;
        }
        let up = l.right.cross(l.forward);
        let most = frames as f32 / (0.05 * rate);
        let ease = 1.0 - (-(frames as f32) / rate / 0.1).exp();
        let step = 1.0 / frames.max(1) as f32;
        for (k, w) in self.walls.iter_mut().enumerate() {
            let there = l.walls[k].clamp(0.0, WALL_REACH);
            if w.level == 0.0 {
                if there == 0.0 {
                    continue;
                }
                w.distance = there;
                w.ears.reset();
            }
            let same = there > 0.0 && (there - w.distance).abs() < ANOTHER;
            let wanted = if same {
                THROWN * STRAIGHT / (STRAIGHT + 2.0 * there) * (1.0 - there / WALL_REACH).sqrt()
            } else {
                0.0
            };
            let from = (w.distance, w.level);
            if same {
                w.distance += (there - w.distance) * ease;
            }
            w.level += (wanted - w.level).clamp(-most, most);
            for (f, y) in mono[..frames].iter_mut().enumerate() {
                let t = f as f32 * step;
                let far = from.0 + (w.distance - from.0) * t;
                let at = (self.past + f) as f32 - 2.0 * far / 343.0 * rate;
                let i = (at as usize).clamp(1, self.line.len() - 3);
                let four = std::array::from_fn(|n| self.line[i - 1 + n]);
                *y = cubic(four, (at - i as f32).clamp(0.0, 1.0))
                    * (from.1 + (w.level - from.1) * t);
            }
            let a = k as f32 * std::f32::consts::TAU / WALLS as f32;
            let way = Vec3::new(a.sin(), a.cos(), 0.0);
            if l.headphones && ch == 2 {
                let dir = Vec3::new(way.dot(l.right), way.dot(l.forward), way.dot(up))
                    .normalize_or(Vec3::Y);
                w.ears.hear(table, dir, &mono[..frames], out, work);
                continue;
            }
            let mut gains = [0.0; 6];
            if l.surround && ch >= 6 {
                gains = surround_gains(l, way);
            } else {
                (gains[0], gains[1]) = pan_gains(l, way, stereo);
            }
            for (o, y) in out.chunks_exact_mut(ch).zip(&mono[..frames]) {
                for (o, g) in o.iter_mut().zip(gains) {
                    *o += y * g;
                }
            }
        }
        self.line.copy_within(frames..frames + self.past, 0);
    }
}
