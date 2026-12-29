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
/// Samples heard through one filter while the direction turns.
const GLIDE: usize = 16;

type Filter = [f32; TAPS];

pub(super) struct Table {
    rate: u32,
    /// Samples from one tap to the next: on a 96 kHz device the filters hear every second one,
    /// so that they last as long as at 48 kHz (above 24 kHz there is nothing to hear).
    step: usize,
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
        let rate = rate.max(8_000);
        let step = tap_step(rate);
        let ratio = TABLE_RATE * step as f32 / rate as f32;
        let filters = DATA[14..]
            .chunks_exact(taps * 2)
            .map(|f| {
                let at = |i: usize| {
                    f.get(i * 2..i * 2 + 2)
                        .map_or(0.0, |b| i16::from_le_bytes([b[0], b[1]]) as f32)
                };
                std::array::from_fn(|n| {
                    let x = n as f32 * ratio;
                    let first = (x as usize).saturating_sub(16);
                    let y: f32 = (first..first + 34)
                        .map(|i| at(i) * between_taps(x - i as f32, ratio))
                        .sum();
                    y * ratio * peak / 32767.0
                })
            })
            .collect();
        Table {
            rate,
            step,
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
    past: Vec<f32>,
    /// Each ear's last samples, delayed, for its filter.
    late: [Vec<f32>; 2],
    now: Option<[Hearing; 2]>,
    last_dir: Option<Vec3>,
}

impl Ears {
    pub(super) fn new(rate: u32) -> Ears {
        let late = vec![0.0; (TAPS - 1) * tap_step(rate)];
        Ears {
            past: vec![0.0; past_len(rate)],
            late: [late.clone(), late],
            now: None,
            last_dir: None,
        }
    }

    /// (in the audio callback: nothing is allocated)
    pub(super) fn reset(&mut self) {
        self.past.fill(0.0);
        self.late.iter_mut().for_each(|l| l.fill(0.0));
        self.now = None;
        self.last_dir = None;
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
        let (last, next, same_dir) = if self.last_dir == Some(d) {
            if let Some(prev) = self.now {
                (prev, prev, true)
            } else {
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
                self.now = Some(next);
                (next, next, true)
            }
        } else {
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
            self.last_dir = Some(d);
            let last = self.now.replace(next).unwrap_or(next);
            (last, next, false)
        };
        let (past, k) = (self.past.len(), table.step);
        let held = (TAPS - 1) * k;
        let (line, work) = work.split_at_mut(past + frames);
        let (late, lane) = work.split_at_mut(held + frames);
        line[..past].copy_from_slice(&self.past);
        line[past..].copy_from_slice(mono);
        let step = 1.0 / frames.max(1) as f32;
        for ear in 0..2 {
            let (from, to) = (&last[ear], &next[ear]);
            late[..held].copy_from_slice(&self.late[ear]);
            if from.delay == to.delay {
                let d0 = from.delay;
                for n in 0..frames {
                    late[held + n] = between(line, (past + n) as f32 - d0);
                }
            } else {
                let dd = (to.delay - from.delay) * step;
                for n in 0..frames {
                    let delay = from.delay + dd * n as f32;
                    late[held + n] = between(line, (past + n) as f32 - delay);
                }
            }
            let still = same_dir || from.filter == to.filter;
            if k == 1 {
                let slice = &late[..TAPS - 1 + frames];
                if still {
                    for (n, heard) in slice.windows(TAPS).enumerate() {
                        out[n * 2 + ear] += dot(heard, &to.filter);
                    }
                } else {
                    for start in (0..frames).step_by(GLIDE) {
                        let end = (start + GLIDE).min(frames);
                        let t = (((start + end) / 2) as f32 * step).min(1.0);
                        let filter = std::array::from_fn(|n| {
                            from.filter[n] + (to.filter[n] - from.filter[n]) * t
                        });
                        for (i, heard) in slice[start..end + TAPS - 1].windows(TAPS).enumerate() {
                            out[(start + i) * 2 + ear] += dot(heard, &filter);
                        }
                    }
                }
            } else {
                for first in 0..k.min(frames) {
                    let count = (frames - first).div_ceil(k);
                    let lane = &mut lane[..TAPS - 1 + count];
                    for (x, y) in lane.iter_mut().zip(late[first..].iter().step_by(k)) {
                        *x = *y;
                    }
                    if still {
                        for (i, heard) in lane.windows(TAPS).enumerate() {
                            out[(first + i * k) * 2 + ear] += dot(heard, &to.filter);
                        }
                    } else {
                        for start in (0..count).step_by(GLIDE) {
                            let end = (start + GLIDE).min(count);
                            let t = ((first + (start + end) / 2 * k) as f32 * step).min(1.0);
                            let filter = std::array::from_fn(|n| {
                                from.filter[n] + (to.filter[n] - from.filter[n]) * t
                            });
                            for (i, heard) in lane[start..end + TAPS - 1].windows(TAPS).enumerate()
                            {
                                out[(first + (start + i) * k) * 2 + ear] += dot(heard, &filter);
                            }
                        }
                    }
                }
            }
            self.late[ear].copy_from_slice(&late[frames..]);
        }
        self.past.copy_from_slice(&line[frames..]);
    }
}

/// The weight of a tap this far off in a filter made for a rate `ratio` times lower (a
/// windowed sinc: a straight line between the taps would lose the treble).
fn between_taps(off: f32, ratio: f32) -> f32 {
    let keep = (1.0 / ratio).min(1.0);
    let x = off * keep * std::f32::consts::PI;
    let sinc = if x.abs() < 1e-4 { 1.0 } else { x.sin() / x };
    let window = (off / 17.0).clamp(-1.0, 1.0) * std::f32::consts::FRAC_PI_2;
    keep * sinc * window.cos().powi(2)
}

fn tap_step(rate: u32) -> usize {
    (rate as f32 / TABLE_RATE).ceil().max(1.0) as usize
}

/// Samples kept for the delay between the ears (0.66 ms at most).
fn past_len(rate: u32) -> usize {
    rate as usize / 1400 + 6
}

/// Room [`Ears::hear`] works in for a block of `frames`.
pub(super) fn work_len(rate: u32, frames: usize) -> usize {
    past_len(rate) + TAPS * (tap_step(rate) + 1) + 3 * frames
}

/// The line at a place between its samples (a cubic through four of them).
#[inline]
fn between(line: &[f32], at: f32) -> f32 {
    let i = at as usize;
    let t = at - i as f32;
    if let Some(&[a, b, c, d]) = i.checked_sub(1).and_then(|k| line.get(k..k + 4)) {
        return super::render::cubic([a, b, c, d], t);
    }
    let get = |k: usize| line.get(k).copied().unwrap_or(0.0);
    super::render::cubic([get(i.wrapping_sub(1)), get(i), get(i + 1), get(i + 2)], t)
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
        let mut ears = Ears::new(48_000);
        let mut mono = vec![0.0; 512];
        mono[0] = 1.0;
        let mut out = vec![0.0; 1024];
        let mut work = vec![0.0; work_len(48_000, 512)];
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
            let (mut ears, mut all, mut at) = (Ears::new(44_100), Vec::new(), 0);
            for n in sizes {
                let mut out = vec![0.0; n * 2];
                let mut work = vec![0.0; work_len(44_100, *n)];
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

    #[test]
    fn a_faster_device_hears_the_same_tones() {
        let level = |rate: u32, hz: f32, d: Vec3| {
            let table = Table::ready(rate);
            let mut ears = Ears::new(rate);
            let n = rate as usize / 10;
            let tone = std::f32::consts::TAU * hz / rate as f32;
            let mono: Vec<f32> = (0..n).map(|i| (i as f32 * tone).sin()).collect();
            let mut out = vec![0.0; n * 2];
            let mut work = vec![0.0; work_len(rate, n)];
            ears.hear(&table, d, &mono, &mut out, &mut work);
            [0, 1].map(|e| {
                let late = out[n..].iter().skip(e).step_by(2);
                10.0 * (late.map(|x| x * x).sum::<f32>() / (n / 2) as f32).log10()
            })
        };
        for d in [Vec3::X, Vec3::Y, -Vec3::Y] {
            for hz in [300.0, 500.0, 1_000.0, 4_000.0, 8_000.0] {
                let at_48 = level(48_000, hz, d);
                for rate in [44_100, 88_200, 96_000, 192_000] {
                    let off = level(rate, hz, d);
                    for e in 0..2 {
                        let off = (off[e] - at_48[e]).abs();
                        assert!(off < 1.0, "{d} {hz} Hz at {rate}, ear {e}: {off} dB");
                    }
                }
            }
        }
    }

    /// In a block of any length a turning sound stays between where it was and where it goes.
    #[test]
    fn a_short_block_does_not_turn_too_far() {
        let table = Table::ready(48_000);
        let (ahead, behind) = (Vec3::new(0.6, 0.8, 0.0), Vec3::new(0.6, -0.8, 0.0));
        let mut seed = 1u32;
        let noise: Vec<f32> = (0..512)
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (seed >> 16) as f32 / 32_768.0 - 1.0
            })
            .collect();
        for frames in [1, 4, 20, 40] {
            let last = |from: Vec3, to: Vec3| {
                let mut ears = Ears::new(48_000);
                let mut work = vec![0.0; work_len(48_000, 512)];
                let mut out = vec![0.0; 1024];
                ears.hear(&table, from, &noise, &mut out, &mut work);
                out.fill(0.0);
                ears.hear(&table, to, &noise[..frames], &mut out, &mut work);
                out.truncate(frames * 2);
                out
            };
            let (a, b) = (last(ahead, ahead), last(behind, behind));
            for (i, y) in last(ahead, behind).iter().enumerate() {
                let (low, high) = (a[i].min(b[i]) - 1e-4, a[i].max(b[i]) + 1e-4);
                assert!(
                    (low..=high).contains(y),
                    "{frames} frames, {i}: {y} not in {low}..{high}"
                );
            }
        }
    }
}
