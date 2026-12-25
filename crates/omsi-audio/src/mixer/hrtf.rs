//! Sounds placed around the head for headphones: each ear hears a source through the filter a
//! head gives its direction (`data/hrtf.bin`, made by `tools/hrtf/build_table.py`) and with the
//! delay of the way round the head.

use glam::Vec3;

pub(super) const TAPS: usize = 96;
const TABLE_RATE: f32 = 48_000.0;
const DATA: &[u8] = include_bytes!("../../data/hrtf.bin");
/// The lowest elevation of the table and the step between two (degrees).
const LOWEST: f32 = -45.0;
const EL_STEP: f32 = 15.0;
const HEAD_RADIUS: f32 = 0.0875;
/// Samples kept for the delay between the ears (0.66 ms at most: 126 at 192 kHz).
const PAST: usize = 136;

type Filter = [f32; TAPS];

pub(super) struct Table {
    rate: u32,
    els: usize,
    azs: usize,
    /// The left ear's filters, by elevation then azimuth (clockwise from ahead).
    filters: Vec<Filter>,
}

impl Table {
    pub(super) fn ready(rate: u32) -> Table {
        let u16_at = |i: usize| u16::from_le_bytes([DATA[i], DATA[i + 1]]) as usize;
        let (els, azs, taps) = (u16_at(4), u16_at(6), u16_at(8));
        let peak = f32::from_le_bytes([DATA[10], DATA[11], DATA[12], DATA[13]]);
        let ratio = TABLE_RATE / rate.max(8_000) as f32;
        let filters = DATA[14..]
            .chunks_exact(taps * 2)
            .map(|f| {
                let at = |i: usize| {
                    f.get(i * 2..i * 2 + 2)
                        .map_or(0.0, |b| i16::from_le_bytes([b[0], b[1]]) as f32)
                };
                std::array::from_fn(|n| {
                    let x = n as f32 * ratio;
                    let (i, t) = (x as usize, x.fract());
                    (at(i) + (at(i + 1) - at(i)) * t) * ratio * peak / 32767.0
                })
            })
            .collect();
        Table {
            rate,
            els,
            azs,
            filters,
        }
    }

    pub(super) fn fits(&self, rate: u32) -> bool {
        self.rate == rate
    }

    /// The left ear's filter for a direction (right, ahead, up), latest sample first in time
    /// order reversed, ready for [`dot`].
    fn left(&self, d: Vec3) -> Filter {
        let az = d.x.atan2(d.y).to_degrees().rem_euclid(360.0) / 360.0 * self.azs as f32;
        let el = ((d.z.clamp(-1.0, 1.0).asin().to_degrees() - LOWEST) / EL_STEP)
            .clamp(0.0, (self.els - 1) as f32);
        let (a0, e0) = (az as usize % self.azs, (el as usize).min(self.els - 2));
        let a1 = (a0 + 1) % self.azs;
        let (ta, te) = (az.fract(), el - e0 as f32);
        let f = |e: usize, a: usize| &self.filters[e * self.azs + a];
        let (p, q, r, s) = (f(e0, a0), f(e0, a1), f(e0 + 1, a0), f(e0 + 1, a1));
        std::array::from_fn(|n| {
            let k = TAPS - 1 - n;
            let low = p[k] + (q[k] - p[k]) * ta;
            let high = r[k] + (s[k] - r[k]) * ta;
            low + (high - low) * te
        })
    }
}

/// How one ear hears a direction: its filter (reversed) and its delay in samples.
#[derive(Clone, Copy)]
struct Hearing {
    filter: Filter,
    delay: f32,
}

/// One source's way to the two ears, with the sound still on it.
pub(super) struct Ears {
    past: [f32; PAST],
    /// Each ear's last samples, delayed, for its filter.
    late: [[f32; TAPS - 1]; 2],
    now: Option<[Hearing; 2]>,
}

impl Ears {
    pub(super) fn new() -> Ears {
        Ears {
            past: [0.0; PAST],
            late: [[0.0; TAPS - 1]; 2],
            now: None,
        }
    }

    pub(super) fn reset(&mut self) {
        *self = Ears::new();
    }

    /// `mono` heard from direction `d` (right, ahead, up; of length 1) added to `out` (stereo,
    /// as many frames), on its way from the direction of the last call. `work` holds two
    /// blocks and their past ([`work_len`]).
    pub(super) fn hear(
        &mut self,
        table: &Table,
        d: Vec3,
        mono: &[f32],
        out: &mut [f32],
        work: &mut [f32],
    ) {
        let frames = mono.len();
        let side = d.x.clamp(-1.0, 1.0).asin();
        let way = HEAD_RADIUS / 343.0 * table.rate as f32 * 0.5 * (side + side.sin());
        let middle = HEAD_RADIUS / 343.0 * table.rate as f32 * 0.5 * 2.6 + 2.0;
        let next = [
            Hearing {
                filter: table.left(d),
                delay: middle + way,
            },
            Hearing {
                filter: table.left(Vec3::new(-d.x, d.y, d.z)),
                delay: middle - way,
            },
        ];
        let last = self.now.replace(next).unwrap_or(next);
        let (line, late) = work.split_at_mut(PAST + frames);
        line[..PAST].copy_from_slice(&self.past);
        line[PAST..].copy_from_slice(mono);
        let step = 1.0 / frames.max(1) as f32;
        for ear in 0..2 {
            let (from, to) = (&last[ear], &next[ear]);
            let late = &mut late[..TAPS - 1 + frames];
            late[..TAPS - 1].copy_from_slice(&self.late[ear]);
            for n in 0..frames {
                let delay = from.delay + (to.delay - from.delay) * n as f32 * step;
                late[TAPS - 1 + n] = between(line, (PAST + n) as f32 - delay);
            }
            let still = from.filter == to.filter;
            for n in 0..frames {
                let heard = &late[n..n + TAPS];
                let mut y = dot(heard, &to.filter);
                if !still {
                    let old = dot(heard, &from.filter);
                    y = old + (y - old) * n as f32 * step;
                }
                out[n * 2 + ear] += y;
            }
            self.late[ear].copy_from_slice(&late[frames..]);
        }
        self.past.copy_from_slice(&line[frames..]);
    }
}

/// Room [`Ears::hear`] works in for a block of `frames`.
pub(super) fn work_len(frames: usize) -> usize {
    PAST + TAPS + 2 * frames
}

/// The line at a place between its samples (a cubic through four of them).
fn between(line: &[f32], at: f32) -> f32 {
    let i = at as usize;
    let t = at - i as f32;
    let get = |k: usize| line.get(k).copied().unwrap_or(0.0);
    let (a, b, c, d) = (get(i.wrapping_sub(1)), get(i), get(i + 1), get(i + 2));
    b + 0.5 * t * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a)))
}

/// (in eight lanes: a plain sum of floats is not made into vector code)
fn dot(x: &[f32], h: &Filter) -> f32 {
    let mut sum = [0.0f32; 8];
    for (x, h) in x.chunks_exact(8).zip(h.chunks_exact(8)) {
        for k in 0..8 {
            sum[k] += x[k] * h[k];
        }
    }
    sum.iter().sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The energy each ear gets of a noise from `d`, and when its first sound comes.
    fn heard(d: Vec3) -> ([f32; 2], [usize; 2]) {
        let table = Table::ready(48_000);
        let mut ears = Ears::new();
        let mut mono = vec![0.0; 512];
        mono[0] = 1.0;
        let mut out = vec![0.0; 1024];
        let mut work = vec![0.0; work_len(512)];
        ears.hear(&table, d.normalize(), &mono, &mut out, &mut work);
        let energy = |e: usize| out.iter().skip(e).step_by(2).map(|x| x * x).sum::<f32>();
        let first = |e: usize| {
            let peak = out
                .iter()
                .skip(e)
                .step_by(2)
                .fold(0.0f32, |m, x| m.max(x.abs()));
            out.iter()
                .skip(e)
                .step_by(2)
                .position(|x| x.abs() > peak * 0.3)
                .unwrap()
        };
        ([energy(0), energy(1)], [first(0), first(1)])
    }

    #[test]
    fn the_near_ear_hears_first_and_louder() {
        let ([l, r], [tl, tr]) = heard(Vec3::X);
        assert!(r > 8.0 * l, "right ear {r}, left {l}");
        assert!((20..45).contains(&(tl as i32 - tr as i32)), "{tl} {tr}");
        let ([l, r], [tl, tr]) = heard(Vec3::Y);
        assert!((l - r).abs() < 1e-6 && tl == tr);
        assert!((0.4..2.5).contains(&l), "as loud as it is: {l}");
    }

    #[test]
    fn ahead_and_behind_differ() {
        let table = Table::ready(48_000);
        let (a, b) = (table.left(Vec3::Y), table.left(-Vec3::Y));
        let off: f32 = a.iter().zip(b).map(|(a, b)| (a - b) * (a - b)).sum();
        assert!(off > 0.05, "{off}");
    }

    #[test]
    fn blocks_of_any_length_join_up() {
        let table = Table::ready(44_100);
        let mono: Vec<f32> = (0..1000).map(|i| (i as f32 * 0.05).sin()).collect();
        let d = Vec3::new(0.6, 0.8, 0.0);
        let run = |sizes: &[usize]| {
            let (mut ears, mut all, mut at) = (Ears::new(), Vec::new(), 0);
            for n in sizes {
                let mut out = vec![0.0; n * 2];
                let mut work = vec![0.0; work_len(*n)];
                ears.hear(&table, d, &mono[at..at + n], &mut out, &mut work);
                all.extend(out);
                at += n;
            }
            all
        };
        let (one, many) = (run(&[1000]), run(&[7, 300, 1, 64, 628]));
        let off = one
            .iter()
            .zip(&many)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f32::max);
        assert!(off < 1e-3, "{off}");
    }
}
