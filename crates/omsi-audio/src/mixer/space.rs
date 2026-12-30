//! Where a sound is and what stands around it: buildings that hide it, the air it comes
//! through, the echo of the place and, on headphones, its direction (`echo`, `hrtf`). Off
//! (`Listener::acoustics`, `Listener::headphones`), nothing here runs.

use super::echo::{Echo, cabin};
use super::hrtf::{Ears, Table, work_len};
use super::render::{Cmd, Voice, mix_voice};
use super::walls::Walls;
use super::{AudioEngine, Clip, Listener, distance_gain, pan_gains, surround_gains};
use glam::{Quat, Vec3};
use std::sync::Arc;
use std::sync::atomic::Ordering;

/// Frames mixed at once at most (a longer block is mixed in parts).
pub(super) const LONGEST_BLOCK: usize = 4096;
/// Sounds placed around the head at once, the loudest first; the others are panned.
const MOST_EARS: usize = if cfg!(any(target_os = "android", target_os = "ios")) {
    10
} else {
    32
};
/// And the right halves of the stereo sounds of the bus the listener is in.
const MOST_TWINS: usize = if cfg!(any(target_os = "android", target_os = "ios")) {
    0
} else {
    16
};
const ALL_EARS: usize = MOST_EARS + MOST_TWINS;
/// A sound fully behind a building: this much quieter, and its treble over this lost.
const HIDDEN_GAIN: f32 = 0.35;
const HIDDEN_HZ: f32 = 700.0;
/// How loud the inside of the bus answers its own sounds.
const CABIN_LEVEL: f32 = 0.25;
/// Half the width of a stereo recording of the bus around its place, seen from inside it.
const SPREAD: f32 = 0.6;
/// What a sound behind the driver loses over this, on top of the head's own filter: with
/// another head's ears ahead and behind are easily mixed up.
const BEHIND_HZ: f32 = 2_000.0;
const BEHIND_CUT: f32 = 0.5;
/// Over this the ear hears no difference: no filter.
const OPEN_HZ: f32 = 18_000.0;
/// How loud a tunnel's and a street's echo are against the sound itself close by.
const ECHO_LEVEL: [f32; 2] = [0.45, 0.16];

/// What the acoustics keep of a voice.
#[derive(Default)]
pub(super) struct VoiceSpace {
    hidden: f32,
    hidden_now: Option<f32>,
    /// The corner of the building it comes round, and how far that turns its direction now.
    corner: Option<Vec3>,
    turned: Vec3,
    low: [f32; 2],
    alpha: Option<f32>,
    ears: Option<u8>,
    /// How much of it goes through its ears (the rest is panned).
    placed: f32,
    /// The right half's own ears, for a stereo sound of the bus the listener is in.
    twin: Option<u8>,
    aboard: Option<f32>,
    dull: [f32; 2],
    cut: f32,
}

impl VoiceSpace {
    pub(super) fn hide(&mut self, hidden: f32, corner: Option<Vec3>) {
        self.hidden = hidden.clamp(0.0, 1.0);
        self.corner = corner;
    }
}

pub(super) struct Space {
    rate: u32,
    table: Table,
    ears: Vec<Ears>,
    taken: [bool; ALL_EARS],
    loudness: Vec<f32>,
    /// The loudness a voice needs to be placed around the head.
    bar: f32,
    voice: Vec<f32>,
    mono: Vec<f32>,
    other: Vec<f32>,
    work: Vec<f32>,
    send: Vec<f32>,
    pub(super) echo: Option<Box<Echo<2>>>,
    cabin: Echo<1>,
    cabin_send: Vec<f32>,
    walls: Walls,
    through: [f32; 2],
    through_gain: f32,
}

impl Space {
    pub(super) fn ready(rate: u32) -> Space {
        Space {
            rate,
            table: Table::ready(rate),
            ears: (0..ALL_EARS).map(|_| Ears::new(rate)).collect(),
            taken: [false; ALL_EARS],
            loudness: Vec::with_capacity(4096),
            bar: 0.0,
            voice: vec![0.0; LONGEST_BLOCK * 2],
            mono: vec![0.0; LONGEST_BLOCK],
            other: vec![0.0; LONGEST_BLOCK],
            work: vec![0.0; work_len(rate, LONGEST_BLOCK)],
            send: vec![0.0; LONGEST_BLOCK],
            echo: None,
            cabin: Echo::new([&cabin()], rate),
            cabin_send: vec![0.0; LONGEST_BLOCK],
            walls: Walls::ready(rate, LONGEST_BLOCK),
            through: [0.0; 2],
            through_gain: 0.0,
        }
    }

    pub(super) fn fits(&self, rate: u32) -> bool {
        self.rate == rate && self.table.fits(rate)
    }

    /// Before a block: whether this stage mixes it, and which voices get ears.
    pub(super) fn begin(
        &mut self,
        voices: &mut [Voice],
        l: &Listener,
        ch: usize,
        rate: u32,
        frames: usize,
    ) -> bool {
        if !self.fits(rate) || !(l.acoustics || l.headphones) {
            return false;
        }
        self.send[..frames].fill(0.0);
        self.cabin_send[..frames].fill(0.0);
        self.walls.heard(frames).fill(0.0);
        self.taken = [false; ALL_EARS];
        for v in voices.iter().filter(|v| !v.finished) {
            for e in [v.space.ears, v.space.twin].into_iter().flatten() {
                self.taken[e as usize] = true;
            }
        }
        self.bar = f32::MAX;
        if l.headphones && ch == 2 {
            self.loudness.clear();
            for v in voices.iter().filter(|v| !v.finished) {
                if self.loudness.len() < self.loudness.capacity() {
                    self.loudness.extend(arriving(v, l).filter(|g| *g > 1e-4));
                }
            }
            self.bar = 1e-4;
            if self.loudness.len() > MOST_EARS {
                let (_, nth, _) = self
                    .loudness
                    .select_nth_unstable_by(MOST_EARS - 1, |a, b| b.total_cmp(a));
                self.bar = *nth;
            }
        }
        true
    }

    /// The switches were turned: nothing from before is heard after.
    pub(super) fn start_over(&mut self, voices: &mut [Voice]) {
        for v in voices {
            v.space = VoiceSpace {
                hidden: v.space.hidden,
                corner: v.space.corner,
                ..Default::default()
            };
        }
        self.walls.start_over();
        self.cabin.start_over();
        if let Some(e) = &mut self.echo {
            e.start_over();
        }
        (self.through, self.through_gain) = ([0.0; 2], 0.0);
    }

    /// A voice went silent: its ears are free, and what it kept of the way to it is old.
    pub(super) fn leave(&mut self, s: &mut VoiceSpace) {
        for e in [s.ears.take(), s.twin.take()].into_iter().flatten() {
            self.taken[e as usize] = false;
        }
        (s.hidden_now, s.alpha, s.low) = (None, None, [0.0; 2]);
    }

    /// A voice with a place, mixed into `out`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn mix(
        &mut self,
        v: &mut Voice,
        out: &mut [f32],
        ch: usize,
        frames: usize,
        rate: u32,
        l: &Listener,
        stereo: f32,
    ) {
        let Some(at) = v.params.position.filter(|p| p.is_finite()) else {
            return mix_voice(v, out, ch, frames, rate, l, stereo);
        };
        let mut d = at - l.position;
        let distance = d.length();
        let fresh = v.cur_gain == 0.0;
        let buf = &mut self.voice[..frames * 2];
        buf.fill(0.0);
        // (gain, distance and cab filter as ever, but not panned yet: no stereo effect)
        let facing = Listener {
            surround: false,
            ..*l
        };
        mix_voice(v, buf, 2, frames, rate, &facing, 0.0);

        let most = frames as f32 / (0.05 * rate as f32);
        let step = 1.0 / frames as f32;
        let near = distance_gain(v.params.range, distance).max(1e-3);
        // (the walls of a place throw a far sound back as well as a near one: its echo
        // falls off half as fast)
        let sent = (1.0 / near.sqrt()).min(4.0) * 0.5;
        let s = &mut v.space;
        let inside = v.params.aboard.clamp(0.0, 1.0);
        let was_in = s.aboard.filter(|_| !fresh).unwrap_or(inside);
        let inside = was_in + (inside - was_in).clamp(-most, most);
        s.aboard = Some(inside);
        if l.acoustics && was_in + inside > 0.0 {
            for f in 0..frames {
                let g = was_in + (inside - was_in) * f as f32 * step;
                self.cabin_send[f] += (buf[f * 2] + buf[f * 2 + 1]) * sent * g;
            }
        }
        if l.acoustics && !v.params.indoors {
            let ease = 1.0 - (-(frames as f32) / rate as f32 / 0.2).exp();
            let straight = d.normalize_or_zero();
            let turn = s.corner.map_or(Vec3::ZERO, |c| {
                ((c - l.position).normalize_or(straight) - straight) * (1.0 - inside)
            });
            let ease_turn = if s.hidden_now.is_none() { 1.0 } else { ease };
            s.turned += (turn - s.turned) * ease_turn;
            d = (straight + s.turned).normalize_or(straight) * distance;
            let from = s.hidden_now.unwrap_or(s.hidden);
            let to = from + (s.hidden * (1.0 - inside) - from) * ease;
            s.hidden_now = Some(to);
            let gain = |h: f32| 1.0 + (HIDDEN_GAIN - 1.0) * h;
            let hz = air_hz(distance).min(OPEN_HZ * (HIDDEN_HZ / OPEN_HZ).powf(to));
            let alpha = if hz >= OPEN_HZ {
                1.0
            } else {
                1.0 - (-std::f32::consts::TAU * hz / rate as f32).exp()
            };
            let last = s.alpha.replace(alpha).unwrap_or(alpha);
            let thrown = self.walls.heard(frames);
            for f in 0..frames {
                let t = f as f32 * step;
                let g = gain(from + (to - from) * t);
                let a = last + (alpha - last) * t;
                for c in 0..2 {
                    s.low[c] += (buf[f * 2 + c] - s.low[c]) * a;
                    buf[f * 2 + c] = s.low[c] * g;
                }
                let both = buf[f * 2] + buf[f * 2 + 1];
                self.send[f] += both * sent;
                thrown[f] += both * 0.5;
            }
        }

        let wanted = l.headphones && ch == 2 && arriving(v, l).is_some_and(|g| g >= self.bar);
        let s = &mut v.space;
        if wanted
            && s.ears.is_none()
            && let Some(free) = self.taken[..MOST_EARS].iter().position(|t| !t)
        {
            self.taken[free] = true;
            self.ears[free].reset();
            s.ears = Some(free as u8);
            s.placed = 0.0;
        }
        if s.ears.is_some()
            && s.twin.is_none()
            && inside > 0.0
            // (later its width would jump)
            && (s.placed == 0.0 || was_in == 0.0)
            && v.clip.channels == 2
            && let Some(free) = self.taken[MOST_EARS..].iter().position(|t| !t)
        {
            let free = MOST_EARS + free;
            self.taken[free] = true;
            self.ears[free].reset();
            s.twin = Some(free as u8);
        }
        let (left, right) = pan_gains(l, d, stereo);
        let Some(e) = s.ears else {
            if l.surround && ch >= 6 {
                let g = surround_gains(l, d);
                for (o, b) in out.chunks_exact_mut(ch).zip(buf.chunks_exact(2)) {
                    let (x, y) = (b[0], b[1]);
                    o[0] += x * g[0];
                    o[1] += y * g[1];
                    o[2] += (x + y) * 0.5 * g[2];
                    o[4] += x * g[4];
                    o[5] += y * g[5];
                }
            } else {
                for (o, b) in out.chunks_exact_mut(ch).zip(buf.chunks_exact(2)) {
                    o[0] += b[0] * left;
                    if ch > 1 {
                        o[1] += b[1] * right;
                    }
                }
            }
            return;
        };
        // (a sound in the head itself has no direction)
        let to = if wanted {
            ((distance - 0.1) / 0.4).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let from = if fresh { to } else { s.placed };
        let to = from + (to - from).clamp(-most, most);
        s.placed = to;
        let up = l.right.cross(l.forward);
        let dir = Vec3::new(d.dot(l.right), d.dot(l.forward), d.dot(up)).normalize_or(Vec3::Y);
        let cut = (-dir.y).max(0.0) * inside * BEHIND_CUT;
        let was_cut = if fresh { cut } else { s.cut };
        s.cut = cut;
        let dull = 1.0 - (-std::f32::consts::TAU * BEHIND_HZ / rate as f32).exp();
        // (without a twin the width goes to the two ears as it is)
        let apart = if s.twin.is_some() { 1.0 } else { 0.0 };
        for f in 0..frames {
            let p = from + (to - from) * f as f32 * step;
            let c = was_cut + (cut - was_cut) * f as f32 * step;
            let [x, y] = std::array::from_fn(|c2| {
                let x = buf[f * 2 + c2];
                s.dull[c2] += (x - s.dull[c2]) * dull;
                x + (s.dull[c2] - x) * c
            });
            // (a recording in stereo keeps its width: made one point it sounds small)
            let (middle, side) = ((x + y) * 0.5 * p, (x - y) * 0.5 * p);
            let apart = apart * (was_in + (inside - was_in) * f as f32 * step);
            let wide = side * (1.0 - apart);
            if s.twin.is_some() {
                self.mono[f] = middle * 0.5 + side * apart * 0.7;
                self.other[f] = middle * 0.5 - side * apart * 0.7;
            } else {
                self.mono[f] = middle;
            }
            out[f * ch] += x * left * (1.0 - p) + wide;
            out[f * ch + 1] += y * right * (1.0 - p) - wide;
        }
        let turned = |by: f32| Quat::from_rotation_z(by * inside * apart) * dir;
        let halves = [
            (Some(e), turned(SPREAD), &self.mono),
            (s.twin, turned(-SPREAD), &self.other),
        ];
        for (ears, dir, half) in halves {
            let Some(e) = ears else { continue };
            self.ears[e as usize].hear(&self.table, dir, &half[..frames], out, &mut self.work);
            if !wanted && to == 0.0 {
                self.taken[e as usize] = false;
            }
        }
        if !wanted && to == 0.0 {
            (s.ears, s.twin) = (None, None);
        }
    }

    /// The place's echo of the block, into `out`. False without a recording of one: OMSI's
    /// own reverb (`Reverb`) stands in then.
    pub(super) fn echo(
        &mut self,
        out: &mut [f32],
        ch: usize,
        frames: usize,
        l: &Listener,
        stereo: f32,
    ) -> bool {
        let rate = self.rate;
        let open = l.open.clamp(0.0, 1.0);
        let hz = crate::soundset::cab_lowpass_hz(open);
        let alpha = if hz > 0.0 {
            1.0 - (-std::f32::consts::TAU * hz / rate as f32).exp()
        } else {
            1.0
        };
        let gain = 0.25 + 0.75 * open;
        if l.acoustics {
            let sent = &self.cabin_send[..frames];
            self.cabin.process(sent, out, ch, [CABIN_LEVEL], |y| y);
            let room = (&mut self.mono[..], &mut self.work[..]);
            self.walls
                .throw_back(out, ch, frames, l, stereo, (gain, alpha), &self.table, room);
        }
        let Some(echo) = self.echo.as_mut().filter(|e| e.fits(rate)) else {
            return false;
        };
        if !l.acoustics {
            return false;
        }
        // (a map's own `[triggerbox_setreverb]` is a tunnel or a bridge)
        let tunnel = l.echo[0].max(l.reverb_mix).clamp(0.0, 1.0);
        let street = l.echo[1].clamp(0.0, 1.0) * (1.0 - tunnel);
        let (low, now) = (&mut self.through, &mut self.through_gain);
        echo.process(
            &self.send[..frames],
            out,
            ch,
            [tunnel * ECHO_LEVEL[0], street * ECHO_LEVEL[1]],
            |y| {
                *now += (gain - *now) * 0.0005;
                std::array::from_fn(|c| {
                    low[c] += (y[c] - low[c]) * alpha;
                    low[c] * *now
                })
            },
        );
        true
    }
}

/// What the air leaves of a sound's treble: some 5 dB per km at 4 kHz, more over the first
/// 400 m, where the ground and all that stands on it take their share.
fn air_hz(distance: f32) -> f32 {
    let far = (4_800_000.0 / distance.max(1.0)).clamp(1_200.0, 3_200.0);
    (1_280_000.0 / distance.max(1.0)).max(far)
}

/// How loud a voice with a place arrives.
fn arriving(v: &Voice, l: &Listener) -> Option<f32> {
    let d = v.params.position? - l.position;
    Some(v.params.gain * distance_gain(v.params.range, d.length()))
}

/// The recordings the echo is made from, and the rate it was last made for.
#[derive(Default)]
pub(super) struct EchoSource {
    clips: Option<[Arc<Clip>; 2]>,
    made_for: u32,
}

/// Voices looked at for buildings in the way, at most, in a frame.
const LOOKS: usize = 8;
/// Nearer than this nothing stands between, farther a sound comes over the roofs (m).
const LOOK_FROM: f32 = 8.0;
const LOOK_TO: f32 = 400.0;

impl AudioEngine {
    /// The recordings of a tunnel's and a street's echo.
    pub fn set_echo(&self, tunnel: Arc<Clip>, street: Arc<Clip>) {
        let mut e = self.echo.lock();
        e.clips = Some([tunnel, street]);
        e.made_for = 0;
    }

    /// Once a frame with the acoustics on: which sounds are behind buildings (`hidden` says
    /// how much of the way from the listener to a place is, 0..1, and the corner the sound comes
    /// round), a few of them a frame, the new ones first; and the echo made for the device's rate.
    pub fn look_around(&self, hidden: impl Fn(Vec3, Vec3) -> (f32, Option<Vec3>)) {
        self.make_echo();
        let mut due = [(u64::MAX, 0, Vec3::ZERO); LOOKS];
        let (at, look) = {
            let mut g = self.game.lock();
            g.looks += 1;
            let at = g.listener.position;
            for (id, v) in g.live.iter() {
                let p = v.pending.map_or(v.params, |p| p.1);
                let Some(place) = p.position.filter(|p| p.is_finite()) else {
                    continue;
                };
                if p.indoors || p.aboard >= 1.0 || p.gain <= 0.0 {
                    continue;
                }
                let last = (0..LOOKS).max_by_key(|k| due[*k].0).unwrap_or(0);
                if v.looked < due[last].0 {
                    due[last] = (v.looked, *id, place);
                }
            }
            (at, g.looks)
        };
        for (_, id, place) in due.into_iter().filter(|d| d.0 != u64::MAX) {
            let far = (place - at).length();
            let h = if (LOOK_FROM..LOOK_TO).contains(&far) {
                hidden(at, place)
            } else {
                (0.0, None)
            };
            let mut g = self.game.lock();
            let Some(v) = g.live.get_mut(&id) else {
                continue;
            };
            v.looked = look;
            if v.hidden.unwrap_or((0.0, None)) != h {
                v.hidden = Some(h);
                self.send(&mut g, Cmd::Hidden(id, h.0, h.1));
            }
        }
    }

    fn make_echo(&self) {
        let rate = self.shared.sample_rate.load(Ordering::Relaxed);
        let mut e = self.echo.lock();
        let Some([tunnel, street]) = e.clips.clone().filter(|_| e.made_for != rate) else {
            return;
        };
        e.made_for = rate;
        drop(e);
        let made = Box::new(Echo::new([&tunnel, &street], rate));
        let mut g = self.game.lock();
        self.send(&mut g, Cmd::Echo(made));
    }
}
