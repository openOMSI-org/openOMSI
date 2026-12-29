//! The echo of a place, from recordings of real ones (impulse responses): what the street hears
//! is convolved with a tunnel's and a built-up street's, each as much as the listener is in one.

use super::Clip;

/// Frames convolved at once; the echo comes this much later (some 10 ms: a wall 2 m away).
const BLOCK: usize = 512;
const SIZE: usize = BLOCK * 2;
/// A recording's tail past this many seconds is left out.
const LONGEST: f32 = 2.5;
/// And its end that holds no more than this of its energy (every part costs the same).
const FAINT: f32 = 1e-4;

/// A complex spectrum, real and imaginary parts apart (vector code).
#[derive(Clone)]
struct Spectrum {
    re: [f32; SIZE],
    im: [f32; SIZE],
}

impl Spectrum {
    const ZERO: Spectrum = Spectrum {
        re: [0.0; SIZE],
        im: [0.0; SIZE],
    };
}

struct Fft {
    cos: [f32; BLOCK],
    sin: [f32; BLOCK],
}

impl Fft {
    fn new() -> Fft {
        let w = |i: usize| -std::f64::consts::TAU * i as f64 / SIZE as f64;
        Fft {
            cos: std::array::from_fn(|i| w(i).cos() as f32),
            sin: std::array::from_fn(|i| w(i).sin() as f32),
        }
    }

    /// Radix 2, in place. The inverse is this with the parts swapped, over `SIZE`.
    fn run(&self, re: &mut [f32; SIZE], im: &mut [f32; SIZE]) {
        let bits = SIZE.trailing_zeros();
        for i in 0..SIZE {
            let j = (i as u32).reverse_bits() as usize >> (32 - bits);
            if i < j {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
        let mut half = 1;
        while half < SIZE {
            let step = BLOCK / half;
            for start in (0..SIZE).step_by(half * 2) {
                for k in 0..half {
                    let (c, s) = (self.cos[k * step], self.sin[k * step]);
                    let (a, b) = (start + k, start + k + half);
                    let (x, y) = (re[b] * c - im[b] * s, re[b] * s + im[b] * c);
                    (re[b], im[b]) = (re[a] - x, im[a] - y);
                    (re[a], im[a]) = (re[a] + x, im[a] + y);
                }
            }
            half *= 2;
        }
    }
}

/// A place's echo made ready for a device's rate (left in the real, right in the imaginary part).
pub(super) struct Response {
    parts: Vec<Spectrum>,
}

impl Response {
    /// Of a recording: without the sound that came straight from the source, and made as loud
    /// as what goes in.
    fn new(clip: &Clip, rate: u32) -> Response {
        let ch = clip.channels.max(1) as usize;
        let at = |f: usize, c: usize| {
            clip.samples
                .get(f * ch + c.min(ch - 1))
                .map_or(0.0, |s| *s as f32 / 32768.0)
        };
        let frames = clip.frames();
        let peak = (0..frames)
            .max_by(|a, b| at(*a, 0).abs().total_cmp(&at(*b, 0).abs()))
            .unwrap_or(0);
        let ratio = clip.sample_rate as f32 / rate.max(8_000) as f32;
        let from = peak as f32 + 0.003 * clip.sample_rate as f32;
        let n = (((frames as f32 - from) / ratio).max(0.0) as usize)
            .min((LONGEST * rate as f32) as usize);
        let mut y: Vec<[f32; 2]> = (0..n)
            .map(|i| {
                let x = from + i as f32 * ratio;
                let (f, t) = (x as usize, x.fract());
                std::array::from_fn(|c| at(f, c) + (at(f + 1, c) - at(f, c)) * t)
            })
            .collect();
        let loud = |y: &[f32; 2]| (y[0] * y[0] + y[1] * y[1]) * 0.5;
        let mut faint = y.iter().map(loud).sum::<f32>() * FAINT;
        let heard = y.iter().rposition(|y| {
            faint -= loud(y);
            faint <= 0.0
        });
        let (rise, fall) = ((0.002 * rate as f32), (0.2 * rate as f32));
        let n = n.min(heard.unwrap_or(0) + fall as usize + 1);
        y.truncate(n);
        for (i, v) in y.iter_mut().enumerate() {
            let edge = (i as f32 / rise).min((n - i) as f32 / fall).min(1.0);
            *v = v.map(|x| x * edge);
        }
        let energy: f32 = y.iter().map(loud).sum();
        let gain = 1.0 / energy.sqrt().max(1e-6);
        for v in y.iter_mut().flatten() {
            *v *= gain;
        }
        let fft = Fft::new();
        Response {
            parts: y
                .chunks(BLOCK)
                .map(|part| {
                    let mut s = Spectrum::ZERO;
                    for (i, [l, r]) in part.iter().enumerate() {
                        (s.re[i], s.im[i]) = (*l, *r);
                    }
                    fft.run(&mut s.re, &mut s.im);
                    s
                })
                .collect(),
        }
    }
}

pub(super) struct Echo<const N: usize> {
    rate: u32,
    places: [Response; N],
    fft: Fft,
    /// The spectra of the last blocks, the newest at `newest`.
    heard: Vec<Spectrum>,
    newest: usize,
    input: [f32; SIZE],
    output: [[f32; BLOCK]; 2],
    fill: usize,
    /// How much of each place's echo there is now, on its way to what is asked.
    amount: [f32; N],
    sum: Box<Spectrum>,
    /// Blocks since something was last heard (the tail has rung out after enough).
    quiet: usize,
}

impl<const N: usize> Echo<N> {
    /// Of the recordings of `N` places, for a device at `rate` (any thread but the
    /// callback's: some milliseconds of work).
    pub(super) fn new(places: [&Clip; N], rate: u32) -> Echo<N> {
        let places = places.map(|c| Response::new(c, rate));
        let longest = places.iter().map(|p| p.parts.len()).max().unwrap_or(0);
        Echo {
            rate,
            places,
            fft: Fft::new(),
            heard: vec![Spectrum::ZERO; longest.max(1)],
            newest: 0,
            input: [0.0; SIZE],
            output: [[0.0; BLOCK]; 2],
            fill: 0,
            amount: [0.0; N],
            sum: Box::new(Spectrum::ZERO),
            quiet: usize::MAX,
        }
    }

    pub(super) fn fits(&self, rate: u32) -> bool {
        self.rate == rate
    }

    pub(super) fn start_over(&mut self) {
        self.heard.fill(Spectrum::ZERO);
        self.input = [0.0; SIZE];
        self.output = [[0.0; BLOCK]; 2];
        self.quiet = usize::MAX;
    }

    /// The echo of `send` (mono) added to `out` (`ch` channels), `amount` of each place's.
    pub(super) fn process(
        &mut self,
        send: &[f32],
        out: &mut [f32],
        ch: usize,
        amount: [f32; N],
        mut through: impl FnMut([f32; 2]) -> [f32; 2],
    ) {
        for (f, x) in send.iter().enumerate() {
            self.input[BLOCK + self.fill] = *x;
            let y = through([self.output[0][self.fill], self.output[1][self.fill]]);
            out[f * ch] += y[0];
            if ch > 1 {
                out[f * ch + 1] += y[1];
            }
            self.fill += 1;
            if self.fill == BLOCK {
                self.fill = 0;
                self.block(amount);
            }
        }
    }

    fn block(&mut self, amount: [f32; N]) {
        let ease = 1.0 - (-(BLOCK as f32) / self.rate as f32 / 0.3).exp();
        for (a, to) in self.amount.iter_mut().zip(amount) {
            *a += (to - *a) * ease;
        }
        let loud = self.input[BLOCK..].iter().any(|x| x.abs() > 1e-5);
        self.quiet = if loud {
            0
        } else {
            self.quiet.saturating_add(1)
        };
        self.newest = (self.newest + 1) % self.heard.len();
        let new = &mut self.heard[self.newest];
        if self.quiet <= self.places.iter().map(|p| p.parts.len()).max().unwrap_or(0) + 1 {
            new.re = self.input;
            new.im = [0.0; SIZE];
            self.fft.run(&mut new.re, &mut new.im);
        } else {
            *new = Spectrum::ZERO;
            self.output = [[0.0; BLOCK]; 2];
            self.input.copy_within(BLOCK.., 0);
            return;
        }
        let sum = &mut *self.sum;
        *sum = Spectrum::ZERO;
        for (place, amount) in self.places.iter().zip(self.amount) {
            if amount < 1e-3 {
                continue;
            }
            for (k, h) in place.parts.iter().enumerate() {
                let x = &self.heard[(self.newest + self.heard.len() - k) % self.heard.len()];
                for i in 0..SIZE {
                    sum.re[i] += amount * (x.re[i] * h.re[i] - x.im[i] * h.im[i]);
                    sum.im[i] += amount * (x.re[i] * h.im[i] + x.im[i] * h.re[i]);
                }
            }
        }
        self.fft.run(&mut sum.im, &mut sum.re);
        for i in 0..BLOCK {
            self.output[0][i] = sum.re[BLOCK + i] / SIZE as f32;
            self.output[1][i] = sum.im[BLOCK + i] / SIZE as f32;
        }
        self.input.copy_within(BLOCK.., 0);
    }
}

/// The inside of a bus: windows and panels all round within 3 ms, gone in a quarter of a
/// second, the treble sooner.
pub(super) fn cabin() -> Clip {
    const RATE: u32 = 48_000;
    let mut samples = vec![i16::MAX; 2];
    let (mut seed, mut low) = (1u32, [0.0f32; 2]);
    for i in 1..RATE / 2 {
        let t = i as f32 / RATE as f32;
        let hz = 1_000.0 + 7_000.0 * (-t / 0.04).exp();
        let a = 1.0 - (-std::f32::consts::TAU * hz / RATE as f32).exp();
        for y in &mut low {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            *y += ((seed >> 16) as f32 / 32_768.0 - 1.0 - *y) * a;
            samples.push((*y * 16_000.0 * (-t * 6.9 / 0.25).exp()) as i16);
        }
    }
    Clip {
        sample_rate: RATE,
        channels: 2,
        samples,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Against the sum written out: a click and a second one, through a made-up tail.
    #[test]
    fn the_echo_is_the_recordings_tail() {
        let mut samples = vec![0i16; 48_000];
        samples[100] = 32_000;
        for (k, s) in [(2000, 9000i16), (2700, -5000), (9000, 3000)] {
            samples[k] = s;
        }
        let clip = Clip {
            sample_rate: 48_000,
            channels: 1,
            samples: samples.clone(),
        };
        let mut e = Echo::new([&clip, &clip], 48_000);
        e.amount = [1.0, 0.0];
        let mut send = vec![0.0; 12_000];
        (send[0], send[700]) = (1.0, 0.5);
        let mut out = vec![0.0; 24_000];
        for (s, o) in send.chunks(333).zip(out.chunks_mut(666)) {
            e.process(s, o, 2, [1.0, 0.0], |y| y);
        }
        let from = 100 + 144;
        let energy = (9000f32.powi(2) + 5000f32.powi(2) + 3000f32.powi(2)).sqrt();
        for (k, s) in [(2000, 9000.0), (2700, -5000.0), (9000, 3000.0)] {
            for (at, g) in [(0, 1.0), (700, 0.5)] {
                let mut want = g * s / energy;
                if k + at == 2700 {
                    want = -5000.0 / energy + 0.5 * 9000.0 / energy;
                }
                let got = out[(k - from + at + BLOCK) * 2];
                assert!((got - want).abs() < 1e-3, "{k}+{at}: {got}, not {want}");
            }
        }
    }
}
