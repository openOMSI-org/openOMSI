//! The simulation's fixed step: the traffic, the player's vehicle with its scripts, the
//! people, the duty and the clock move on in ticks of one length (1/60 s, [`RATE_HZ`]),
//! however long the frames are. The frame's time is collected and spent in whole ticks; what
//! is left over says how far the picture stands between the last two ticks (`Ticks::alpha`),
//! and the player's bus and the camera are drawn there (`BodyPose::between`).
//!
//! Two runs of one session at different frame rates step the same ticks with the same inputs,
//! which is what makes them comparable at all (and the bus's physics the same at 30 and at
//! 144 frames a second).

use crate::ai_traffic::fixed_step::advance_fixed_clock;
use glam::{DVec3, Mat3, Mat4, Quat};

/// The offscreen loop's fixed steps kept to the clock when other games take part (a LAN
/// session, the dedicated server): a step of `dt` every `dt` on the wall, the step's own work
/// included. A whole step slept after each frame's work made a dedicated server's frames
/// 41 ms long on Gladbeck: its world ran at 80 % of the clock while its world frames were
/// stamped with the clock, so the players saw its cars and people a fifth too slow, mostly
/// guessed on past the last frame they had, and standing still for a moment again and again
/// (#660); its clock and timetable fell behind the day as well.
#[derive(Default)]
pub struct RealTime {
    /// When the last step was to end (its wait ran until then).
    end: Option<std::time::Instant>,
}

impl RealTime {
    /// Further behind than this (a stall: a long load, the machine busy), the steps go on
    /// from now rather than run back to back until they have caught up - the same quarter of
    /// a second after which the session's stamps take the wall clock again
    /// (`LanSession::tick`).
    const BEHIND_MAX: std::time::Duration = std::time::Duration::from_millis(250);

    /// How long to wait at `now`, at the end of a step of `dt` seconds.
    pub fn wait(&mut self, now: std::time::Instant, dt: f32) -> std::time::Duration {
        let dt = std::time::Duration::from_secs_f32(dt);
        let due = self.end.map(|e| e + dt).unwrap_or(now + dt);
        let due = if now > due + Self::BEHIND_MAX {
            now
        } else {
            due
        };
        self.end = Some(due);
        due.saturating_duration_since(now)
    }
}

/// The simulation's ticks a second, in the window and the offscreen run alike. (At 120 every
/// frame below 120 a second ran the whole simulation two to four times - its cost per
/// second the same at any frame rate, 3.5 times what one step a frame had cost at 30 frames
/// a second - and a slower frame held more ticks, which made it slower still.)
pub const RATE_HZ: f64 = 60.0;
/// The window's frame is at most a tenth of a second (`timing.rs`): at most that much time
/// is kept to be made up; a longer stall is dropped, as the frame's own time was.
const MAX_FRAME_S: f64 = 0.1;
/// At most this many ticks in one frame (the rest of the debt waits for the next frames, up
/// to `MAX_FRAME_S`): the simulation keeps the wall clock down to 15 frames a second and
/// runs that much slower below it. Thirteen ticks a frame let a machine that could not keep
/// up spiral down: the longer the frame, the more ticks it ran.
const MAX_TICKS_PER_FRAME: u32 = 4;

/// What a frame runs: `n` ticks, and where the picture stands between the last two of them
/// (0: at the second last, towards 1: at the last).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ticks {
    pub n: u32,
    pub alpha: f32,
}

/// The accumulator of the fixed step.
#[derive(Debug, Clone)]
pub struct FixedStep {
    rate: f64,
    dt: f32,
    accum: f64,
    ticks: u64,
    max_per_frame: u32,
    max_held: u32,
}

impl FixedStep {
    /// The step at `rate` ticks a second (the game's is [`RATE_HZ`]; the tests take others).
    pub fn new(rate: f64) -> Self {
        FixedStep {
            rate,
            dt: (1.0 / rate) as f32,
            accum: 0.0,
            ticks: 0,
            max_per_frame: MAX_TICKS_PER_FRAME,
            max_held: ((MAX_FRAME_S * rate).ceil() as u32 + 1).max(MAX_TICKS_PER_FRAME),
        }
    }

    /// Ticks a second.
    pub fn rate(&self) -> f64 {
        self.rate
    }

    /// One tick (s): the time every simulation stage is given.
    pub fn dt(&self) -> f32 {
        self.dt
    }

    /// Ticks run since the start.
    pub fn ticks(&self) -> u64 {
        self.ticks
    }

    /// The simulation's time since the start (s): the ticks run, each `dt` long.
    pub fn sim_time(&self) -> f64 {
        self.ticks as f64 * self.dt as f64
    }

    /// A frame of `frame_dt` seconds went by: the whole ticks it completes, at most
    /// `MAX_TICKS_PER_FRAME` (a tenth of a second's worth is kept to be made up in the next
    /// frames; the rest of a longer stall is dropped).
    pub fn advance(&mut self, frame_dt: f32) -> Ticks {
        let n = advance_fixed_clock(
            &mut self.accum,
            frame_dt,
            self.dt,
            self.max_per_frame,
            self.max_held,
        );
        self.ticks += n as u64;
        Ticks {
            n,
            alpha: self.alpha(),
        }
    }

    /// Where the picture stands between the last two ticks.
    pub fn alpha(&self) -> f32 {
        ((self.accum / self.dt as f64) as f32).clamp(0.0, 1.0)
    }
}

/// A body's pose as the picture takes it: position, heading (degrees, clockwise from north),
/// pitch and bank.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BodyPose {
    pub position: DVec3,
    pub heading: f64,
    pub pitch: f32,
    pub bank: f32,
}

/// A body that moved further than this in one tick was put somewhere (placed, reset, taken
/// over): it is drawn where it is, not swept there.
const JUMP_M: f64 = 10.0;

impl BodyPose {
    /// The pose `alpha` of the way from `prev` to `self` (the heading the short way round).
    pub fn between(prev: &BodyPose, cur: &BodyPose, alpha: f32) -> BodyPose {
        if (cur.position - prev.position).length() > JUMP_M {
            return *cur;
        }
        let a = alpha.clamp(0.0, 1.0);
        let dh = (cur.heading - prev.heading + 540.0).rem_euclid(360.0) - 180.0;
        BodyPose {
            position: prev.position.lerp(cur.position, a as f64),
            heading: cur.heading - dh * (1.0 - a as f64),
            pitch: prev.pitch + (cur.pitch - prev.pitch) * a,
            bank: prev.bank + (cur.bank - prev.bank) * a,
        }
    }
}

/// The poses of a vehicle as drawn: the body, then each trailer.
pub fn poses_of(v: &crate::VehicleInstance) -> Vec<BodyPose> {
    let mut out = Vec::with_capacity(1 + v.trailers.len());
    out.push(BodyPose {
        position: v.position,
        heading: v.heading,
        pitch: v.pitch,
        bank: v.bank,
    });
    out.extend(v.trailers.iter().map(|t| BodyPose {
        position: t.position,
        heading: t.heading,
        pitch: t.pitch,
        bank: t.bank,
    }));
    out
}

/// Puts a vehicle at `poses` (as [`poses_of`] gave them).
pub fn put(v: &mut crate::VehicleInstance, poses: &[BodyPose]) {
    if let Some(b) = poses.first() {
        (v.position, v.heading, v.pitch, v.bank) = (b.position, b.heading, b.pitch, b.bank);
    }
    for (t, p) in v.trailers.iter_mut().zip(poses.iter().skip(1)) {
        (t.position, t.heading, t.pitch, t.bank) = (p.position, p.heading, p.pitch, p.bank);
    }
}

/// A moving part's transform `alpha` of the way from `prev` to `cur`: turned about the line it
/// turns about, wherever its own pivot is (a tyre keeps its shape and its hub). A part put
/// somewhere, scaled or turned by more than a radian in one tick is drawn where it is.
fn part_between(prev: &Mat4, cur: &Mat4, alpha: f32) -> Mat4 {
    const JUMP: f32 = 0.5;
    let step = *cur * prev.inverse();
    let turn = Mat3::from_mat4(step);
    if !step.is_finite() || (turn.determinant() - 1.0).abs() > 1e-3 {
        return *cur;
    }
    // Turned about a stretched pivot (the Scania Citywide's heating knobs): volume kept, but no
    // rotation, and read as one the part swings metres away. The trace still gives its angle.
    if !(turn.transpose() * turn).abs_diff_eq(Mat3::IDENTITY, 1e-4) {
        let trace = turn.x_axis.x + turn.y_axis.y + turn.z_axis.z;
        return if trace < 1.0 + 2.0 * 1f32.cos() {
            *cur
        } else {
            *prev + (*cur - *prev) * alpha
        };
    }
    let moved = step.w_axis.truncate();
    let (axis, angle) = Quat::from_mat3(&turn).normalize().to_axis_angle();
    let (axis, angle) = if angle > std::f32::consts::PI {
        (-axis, std::f32::consts::TAU - angle)
    } else {
        (axis, angle)
    };
    if angle < 1e-2 {
        return if moved.length() > JUMP {
            *cur
        } else {
            *prev + (*cur - *prev) * alpha
        };
    }
    let along = axis * axis.dot(moved);
    if angle > 1.0 || along.length() > JUMP {
        return *cur;
    }
    let across = moved - along;
    let centre = 0.5 * (across + axis.cross(across) / (angle * 0.5).tan());
    let turn = Quat::from_axis_angle(axis, angle * alpha);
    Mat4::from_rotation_translation(turn, centre - turn * centre + along * alpha) * *prev
}

/// Mesh `i` bends or bends another: its vertices are worked out anew each time it moves.
fn bends(ty: &crate::VehicleType, i: usize) -> bool {
    let def = ty.meshes[i].def_index;
    !ty.meshes[i].skin.is_empty()
        || ty
            .meshes
            .iter()
            .any(|m| m.skin.iter().any(|b| b.def_index == Some(def)))
}

/// The parts of a vehicle [`SimTicks::parts_to_drawn`] moved, as the simulation has them.
pub struct SimParts(Vec<(usize, usize, Mat4)>);

/// The mesh transforms of a vehicle's body (0) or one of its trailers.
fn parts_of(v: &mut crate::VehicleInstance, k: usize) -> &mut Vec<Mat4> {
    match k {
        0 => &mut v.mesh_transforms,
        k => &mut v.trailers[k - 1].mesh_transforms,
    }
}

/// The fixed step of a session as its frames take it: the accumulator, the player's vehicle
/// before the last tick (to draw it between), the last tick's daylight, and a line in the log
/// every ten seconds of the wall clock.
pub struct SimTicks {
    pub step: FixedStep,
    /// The tick being run (its end), or the last one run between the frame's ticks.
    now: u64,
    prev: Vec<BodyPose>,
    prev_parts: Vec<Vec<Mat4>>,
    alpha: f32,
    daylight: Option<crate::Daylight>,
    frames: u32,
    since: Option<std::time::Instant>,
    /// Whether the tick being run is the frame's last (true between frames): what only the
    /// picture and the sound read of the simulation is brought up to date in that one alone.
    last: bool,
}

impl Default for SimTicks {
    /// The game's: [`RATE_HZ`] ticks a second.
    fn default() -> Self {
        Self::new(RATE_HZ)
    }
}

impl SimTicks {
    pub fn new(rate_hz: f64) -> Self {
        SimTicks {
            step: FixedStep::new(rate_hz),
            now: 0,
            prev: Vec::new(),
            prev_parts: Vec::new(),
            alpha: 1.0,
            daylight: None,
            frames: 0,
            since: None,
            last: true,
        }
    }

    /// The simulation's time (s) and its ticks since the start: at the end of the tick being
    /// run (the same at any frame rate), between ticks at the end of the last one.
    pub fn sim_time(&self) -> (f64, u64) {
        (self.now as f64 * self.step.dt() as f64, self.now)
    }

    /// The frame runs the `k`-th of its `n` ticks now (`n` as `FixedStep::advance` gave them).
    pub fn enter_tick(&mut self, k: u32, n: u32) {
        self.now = self.step.ticks() - n as u64 + k as u64 + 1;
        self.last = k + 1 >= n;
    }

    /// Whether the tick being run is the frame's last, or no tick is being run: the view
    /// syncs (the traffic's and the people's meshes, the traffic's sounds) are made then
    /// only. Made on every tick, they cost up to thirteen times a frame what the picture
    /// needs once (at 30 frames a second four times), and only the last one is drawn.
    pub fn view_due(&self) -> bool {
        self.last
    }

    /// The vehicle as it stands before the frame's last tick.
    pub fn remember(&mut self, v: Option<&crate::VehicleInstance>) {
        self.prev = v.map(poses_of).unwrap_or_default();
        self.prev_parts.resize_with(self.prev.len(), Vec::new);
        let Some(v) = v else { return };
        let parts = std::iter::once(&v.mesh_transforms)
            .chain(v.trailers.iter().map(|t| &t.mesh_transforms));
        for (kept, now) in self.prev_parts.iter_mut().zip(parts) {
            kept.clone_from(now);
        }
    }

    /// Where the picture stands between the last two ticks (see [`Ticks::alpha`]).
    pub fn alpha(&self) -> f32 {
        self.alpha
    }

    /// The vehicle's moving parts (steering wheel, needles, wipers, doors, tyres) put where
    /// the frame draws them; [`SimTicks::parts_back`] undoes it.
    pub fn parts_to_drawn(&self, v: &mut crate::VehicleInstance) -> SimParts {
        let mut moved = Vec::new();
        if self.prev_parts.len() != 1 + v.trailers.len() {
            return SimParts(moved);
        }
        for (k, prev) in self.prev_parts.iter().enumerate() {
            let ty = match k {
                0 => v.ty.clone(),
                k => v.trailers[k - 1].ty.clone(),
            };
            let now = parts_of(v, k);
            if prev.len() != now.len() {
                continue;
            }
            for (i, (a, b)) in prev.iter().zip(now.iter_mut()).enumerate() {
                if *a != *b && !bends(&ty, i) {
                    moved.push((k, i, *b));
                    *b = part_between(a, b, self.alpha);
                }
            }
        }
        SimParts(moved)
    }

    pub fn parts_back(v: &mut crate::VehicleInstance, sim: SimParts) {
        for (k, i, m) in sim.0 {
            parts_of(v, k)[i] = m;
        }
    }

    /// The vehicle's poses now and where the frame draws it (between its last two ticks), or
    /// none when there is nothing to blend.
    pub fn between(&self, v: &crate::VehicleInstance) -> Option<(Vec<BodyPose>, Vec<BodyPose>)> {
        let cur = poses_of(v);
        (!self.prev.is_empty() && cur.len() == self.prev.len()).then(|| {
            let at = self
                .prev
                .iter()
                .zip(&cur)
                .map(|(a, b)| BodyPose::between(a, b, self.alpha))
                .collect();
            (cur, at)
        })
    }

    pub fn to_drawn(
        &self,
        v: &mut crate::VehicleInstance,
    ) -> Option<(Vec<BodyPose>, Vec<BodyPose>)> {
        let (cur, at) = self.between(v)?;
        put(v, &at);
        Some((cur, at))
    }

    pub fn behind(&self) -> f32 {
        (1.0 - self.alpha) * self.step.dt()
    }

    /// `behind`, and under 0 while whole ticks are still to be made up.
    pub fn behind_time(&self) -> f32 {
        self.step.dt() - self.step.accum as f32
    }

    /// The daylight the frame takes: its last tick's, else the one kept from before.
    pub fn daylight(&self) -> Option<crate::Daylight> {
        self.daylight
    }

    /// The frame's ticks are done: where the picture stands, the last daylight.
    pub fn frame_done(&mut self, ticks: Ticks, daylight: crate::Daylight) {
        self.alpha = ticks.alpha;
        self.daylight = Some(daylight);
        self.frames += 1;
        let since = *self.since.get_or_insert_with(std::time::Instant::now);
        let wall = since.elapsed().as_secs_f32();
        if wall >= 10.0 {
            let (t, n) = self.sim_time();
            log::debug!(
                "fixed step: {n} ticks, {t:.2} s simulated; {} frames in the last {wall:.1} s",
                self.frames
            );
            self.frames = 0;
            self.since = Some(std::time::Instant::now());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ticks of `secs` seconds in frames of the given lengths, repeated.
    fn ticks_of(frames: &[f32], secs: f32) -> u64 {
        let mut f = FixedStep::new(120.0);
        let (mut t, mut k) = (0.0f32, 0);
        while t < secs - 1e-4 {
            let dt = frames[k % frames.len()];
            f.advance(dt);
            t += dt;
            k += 1;
        }
        f.ticks()
    }

    #[test]
    fn the_ticks_do_not_depend_on_the_frame_rate() {
        // ten seconds at 30, 45, 60, 144 and 240 frames a second, and frames of uneven length:
        // 1200 ticks each (one either way where the frames' sum ends a hair before or after)
        for frames in [
            vec![1.0 / 30.0],
            vec![1.0 / 45.0],
            vec![1.0 / 60.0],
            vec![1.0 / 144.0],
            vec![1.0 / 240.0],
            vec![0.011, 0.023, 0.016, 0.0067],
        ] {
            let n = ticks_of(&frames, 10.0);
            assert!((1199..=1201).contains(&n), "{frames:?}: {n} ticks");
        }
        // whole multiples come out exact
        assert_eq!(ticks_of(&[1.0 / 30.0], 10.0), 1200);
        assert_eq!(ticks_of(&[1.0 / 60.0], 10.0), 1200);
    }

    #[test]
    fn a_frame_of_a_tick_s_multiple_gives_that_many_ticks() {
        let mut f = FixedStep::new(120.0);
        for _ in 0..1000 {
            assert_eq!(f.advance(1.0 / 30.0).n, 4);
        }
    }

    #[test]
    fn alpha_is_where_the_frame_ends_between_two_ticks() {
        let mut f = FixedStep::new(100.0);
        let t = f.advance(0.025);
        assert_eq!(t.n, 2);
        assert!((t.alpha - 0.5).abs() < 1e-3, "{t:?}");
        let t = f.advance(0.004);
        assert_eq!(t.n, 0);
        assert!((t.alpha - 0.9).abs() < 1e-3, "{t:?}");
    }

    #[test]
    fn a_stall_is_not_made_up_beyond_a_tenth_of_a_second() {
        let mut f = FixedStep::new(120.0);
        // a tenth of a second (13 ticks) is kept, four of them run in a frame
        let t = f.advance(2.0);
        assert_eq!(t.n, 4);
        let mut rest = 0;
        for _ in 0..10 {
            rest += f.advance(1e-6).n;
        }
        // (one more where 2 s in f32 ends a hair past a whole tick)
        assert!((9..=10).contains(&rest), "{rest}");
        // (and nothing of it is owed afterwards)
        assert!(f.advance(1.0 / 120.0).n <= 2);
    }

    #[test]
    fn a_slow_frame_runs_no_more_than_four_ticks() {
        // at 10 frames a second the simulation runs four ticks a frame and falls behind the
        // wall clock instead of running six and making the next frame slower still
        let mut f = FixedStep::new(RATE_HZ);
        for _ in 0..100 {
            assert!(f.advance(0.1).n <= MAX_TICKS_PER_FRAME);
        }
        // down to 15 frames a second it keeps up
        let mut f = FixedStep::new(RATE_HZ);
        let n: u32 = (0..150).map(|_| f.advance(1.0 / 15.0).n).sum();
        assert!((599..=601).contains(&n), "{n}");
    }

    #[test]
    fn a_tick_s_time_is_its_own_whatever_frame_it_runs_in() {
        // the times the ticks run at, at 30 and at 144 frames a second: the same sequence
        let times = |fps: f32| {
            let mut s = SimTicks::new(120.0);
            let mut out = Vec::new();
            while out.len() < 600 {
                let t = s.step.advance(1.0 / fps);
                for k in 0..t.n {
                    s.enter_tick(k, t.n);
                    out.push(s.sim_time().1);
                }
            }
            out.truncate(600);
            out
        };
        assert_eq!(times(30.0), times(144.0));
        assert_eq!(times(30.0), (1..=600).collect::<Vec<u64>>());
    }

    #[test]
    fn a_part_turns_about_its_hub_between_two_ticks() {
        use glam::Vec3;
        // a tyre whose pivot is the model's origin, its hub 6 m away and riding up 1 cm
        let hub = Vec3::new(1.2, 6.0, 0.5);
        let at = |deg: f32, up: f32| {
            Mat4::from_translation(hub + Vec3::Z * up)
                * Mat4::from_rotation_x(deg.to_radians())
                * Mat4::from_translation(-hub)
        };
        let m = part_between(&at(10.0, 0.0), &at(40.0, 0.01), 0.5);
        assert!((m.transform_point3(hub) - (hub + Vec3::Z * 0.005)).length() < 2e-3);
        assert!((Mat3::from_mat4(m).determinant() - 1.0).abs() < 1e-4);
        let rim = m.transform_point3(hub + Vec3::Z * 0.5);
        let want = at(25.0, 0.005).transform_point3(hub + Vec3::Z * 0.5);
        assert!((rim - want).length() < 3e-3, "{rim} {want}");
        // the ends are the ticks themselves
        for (alpha, want) in [(0.0, at(10.0, 0.0)), (1.0, at(40.0, 0.01))] {
            let got = part_between(&at(10.0, 0.0), &at(40.0, 0.01), alpha);
            assert!(got.abs_diff_eq(want, 1e-3), "{alpha}");
        }
        // slid by a hair: straight
        let slid = Mat4::from_translation(Vec3::X * 0.02);
        let half = part_between(&Mat4::IDENTITY, &slid, 0.5);
        assert!((half.w_axis.x - 0.01).abs() < 1e-6);
        // hidden by a scale of nothing, put far away, or half a turn: where it is
        for cur in [
            Mat4::from_scale(Vec3::ZERO),
            Mat4::from_translation(Vec3::X * 50.0),
            Mat4::from_rotation_z(3.0),
        ] {
            assert_eq!(part_between(&Mat4::IDENTITY, &cur, 0.5), cur);
            let back = part_between(&cur, &Mat4::IDENTITY, 0.5);
            assert_eq!(back, Mat4::IDENTITY);
        }
    }

    #[test]
    fn a_knob_with_a_stretched_pivot_stays_on_its_panel() {
        use glam::{Vec3, Vec4};
        // the Scania Citywide's `Panel_button_kond2.o3d`, in the model frame
        let centre = Vec3::new(-1.1386, 5.3236, 1.3851);
        let pivot = Mat4::from_cols(
            Vec4::new(0.0874, 0.0177, 1.1159, 0.0),
            Vec4::new(1.1166, 0.0, -0.0874, 0.0),
            Vec4::new(0.0, 1.0006, 0.0, 0.0),
            centre.extend(1.0),
        );
        let at = |deg: f32| pivot * Mat4::from_rotation_x(deg.to_radians()) * pivot.inverse();
        for from in [0.0, 30.0, 60.0, 90.0, 120.0] {
            for step in [1.0, 5.0, 20.0, 50.0, 90.0] {
                for alpha in [0.0, 0.25, 0.5, 0.75, 1.0] {
                    let m = part_between(&at(from), &at(from + step), alpha);
                    let off = (m.transform_point3(centre) - centre).length();
                    assert!(off < 1e-3, "{from} + {step} at {alpha}: {off} m");
                }
            }
        }
    }

    #[test]
    fn a_pose_between_two_ticks() {
        let a = BodyPose {
            position: DVec3::new(0.0, 0.0, 0.0),
            heading: 350.0,
            pitch: 0.0,
            bank: 1.0,
        };
        let b = BodyPose {
            position: DVec3::new(1.0, 2.0, 0.0),
            heading: 10.0,
            pitch: 2.0,
            bank: 1.0,
        };
        let m = BodyPose::between(&a, &b, 0.5);
        assert!((m.position - DVec3::new(0.5, 1.0, 0.0)).length() < 1e-9);
        assert!(
            (m.heading.rem_euclid(360.0) - 0.0).abs() < 1e-9
                || (m.heading.rem_euclid(360.0) - 360.0).abs() < 1e-9,
            "{m:?}"
        );
        assert_eq!(m.pitch, 1.0);
        assert_eq!(BodyPose::between(&a, &b, 1.0), b);
        // a jump is not swept
        let far = BodyPose {
            position: DVec3::new(100.0, 0.0, 0.0),
            ..b
        };
        assert_eq!(BodyPose::between(&a, &far, 0.3), far);
    }
}
