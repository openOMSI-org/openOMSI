//! Another player's states as they came, and the state drawn: a little in the past, between
//! two of their states (or carried on from the last one for a moment), on a clock that
//! follows theirs smoothly (`PlayClock`).

use crate::mirror::{PlayClock, lerp_angle};
use omsi_net::Pose;
use std::time::Instant;

/// Their states by their clock (s), oldest first, and how far our clock (`lan_now`) is ahead
/// of theirs as the quickest state showed it: the bus is drawn where their states put it a
/// little in the past, between two of them - never pulled towards the newest as it happened
/// to arrive (network jitter made it jump a few centimetres at every state, and whoever
/// stood in it shook).
#[derive(Default)]
pub struct PoseTrack {
    samples: std::collections::VecDeque<(f64, Pose)>,
    offset: Option<f64>,
    /// The moment of theirs drawn (see `PlayClock`).
    play: PlayClock,
    /// Their moment the model's animations are drawn at (the bus's or earlier), and its clock.
    pub animation_time: Option<f64>,
    animation_play: PlayClock,
    /// How far in the past the animations are drawn at least (s): two of their samples.
    pub min_delay: f64,
    /// The worst their states came later than the quickest of late (s); see `LATE_FADES`.
    late: f64,
    /// Changes when the owner clock restarts, invalidating dependent animation samples.
    pub generation: u64,
    /// A parked bus's scripts: the seconds they have run, and the seconds since they last did.
    still: (f32, f32),
}

/// A server's parked bus stands with everything off and nobody in it: once its scripts have
/// run this long (s) they run twice a second only (by the clock, not by frames: the same on
/// a game that draws 30 frames a second and on one that draws 144) - nothing of it moves, and
/// two dozen of them run every frame took the frame as long as drawing the world.
const SETTLED: f32 = 5.0;
const STILL_EVERY: f32 = 0.5;

/// Seconds on our clock (for comparing with the others' `sent_ms`).
pub fn lan_now() -> f64 {
    static T0: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    T0.get_or_init(Instant::now).elapsed().as_secs_f64()
}

/// A bus is drawn one state back, plus its states' recent lateness (one at most), plus this (s).
const MARGIN: f64 = 0.01;
/// The worst lateness fades to a third within this long (s).
const LATE_FADES: f64 = 5.0;
/// A bus turns no quicker (degrees a second): more between two states is one set down anew.
const MAX_TURN: f64 = 60.0;

impl PoseTrack {
    /// Are the scripts of bus `id` left alone this frame (see `SETTLED`)?
    pub fn stands_still(&mut self, id: u32, dt: f32) -> bool {
        if !omsi_net::is_parked(id) {
            return false;
        }
        if self.still.0 < SETTLED {
            self.still.0 += dt;
            return false;
        }
        self.still.1 += dt;
        if self.still.1 < STILL_EVERY {
            return true;
        }
        self.still.1 = 0.0;
        false
    }

    /// Take in the states that came (with when they arrived).
    pub fn take(&mut self, history: &std::collections::VecDeque<(Instant, Pose)>) {
        self.take_at(history, lan_now(), Instant::now());
    }

    fn take_at(
        &mut self,
        history: &std::collections::VecDeque<(Instant, Pose)>,
        now: f64,
        now_i: Instant,
    ) {
        for (at, p) in history {
            if p.sent_ms == 0 {
                continue;
            }
            let sent = p.sent_ms as f64 / 1000.0;
            if self.samples.back().map(|b| sent <= b.0).unwrap_or(false) {
                // (their game started again: its clock began anew)
                if self
                    .samples
                    .back()
                    .map(|b| b.0 - sent > 30.0)
                    .unwrap_or(false)
                {
                    self.generation = self.generation.wrapping_add(1);
                    self.samples.clear();
                    self.offset = None;
                    self.late = 0.0;
                    self.play = Default::default();
                    self.animation_play = Default::default();
                } else {
                    continue;
                }
            }
            let arrived = now - now_i.saturating_duration_since(*at).as_secs_f64();
            let o = arrived - sent;
            // the quickest way over the network sets the offset; it may creep up slowly
            // (clocks drift, the way changes)
            let off = match self.offset {
                Some(off) if o >= off => off + (o - off) * 0.01,
                _ => o,
            };
            self.offset = Some(off);
            let since = self.samples.back().map_or(0.0, |b| sent - b.0);
            self.late = (o - off).max(self.late * (-since / LATE_FADES).exp());
            self.samples.push_back((sent, p.clone()));
            while self.samples.len() > 40 {
                self.samples.pop_front();
            }
        }
    }

    /// Their state as it was a moment ago (`MARGIN`): between the two states around that
    /// moment, or carried on from the last one along its way for a short while. None without
    /// stamped states (an older game).
    pub fn interpolated(&mut self) -> Option<Pose> {
        self.animation_time = None;
        // (`OMSI_NO_INTERP=1`: the old way, for comparing)
        static OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        if *OFF.get_or_init(|| omsi_cfg::flags::OMSI_NO_INTERP.is_set()) {
            return None;
        }
        self.interpolated_at(lan_now())
    }

    fn interpolated_at(&mut self, now: f64) -> Option<Pose> {
        let off = self.offset?;
        let (last_t, last) = self.samples.back()?;
        // as far back as their recent states are apart: a bus that stood still is sent
        // five times a second, and 0.12 s behind the newest state lay past it - the doors,
        // the wheels and the walker waited for each state and then jumped to it
        let n = self.samples.len();
        let gap = if n >= 2 {
            self.samples
                .iter()
                .skip(n.saturating_sub(4))
                .zip(self.samples.iter().skip(n.saturating_sub(4) + 1))
                .map(|(a, b)| b.0 - a.0)
                .fold(0.0f64, f64::max)
        } else {
            0.05
        };
        // (the moment drawn follows that smoothly: set anew each frame, it went back a
        // few hundredths of a second whenever one of their frames had taken long, and on
        // again when that one was no longer among the last four - the bus jumped)
        // (a state later than the next is due is as good as lost: nothing waits for it)
        let delay = (gap + self.late.min(gap) + MARGIN).min(0.45);
        let t = self.play.step(now, now - off - delay, 0.5);
        // (the animations need two of their samples: the bus drawn as late stood 0.22 s back)
        let animated = now - off - delay.max(self.min_delay);
        self.animation_time = Some(self.animation_play.step(now, animated, 0.5));
        let k = self.samples.iter().rposition(|(st, _)| *st <= t);
        let Some(k) = k else {
            return self.samples.front().map(|x| x.1.clone());
        };
        if k + 1 >= self.samples.len() {
            // past the newest, a third of a second at most: on the way it came (held where it
            // was but for its heading and speed, a lost state set it down a few centimetres off)
            let ahead = (t - last_t).clamp(0.0, 0.3);
            let mut p = last.clone();
            let before = k
                .checked_sub(1)
                .map(|j| &self.samples[j])
                .filter(|(bt, _)| (0.001..=0.3).contains(&(last_t - bt)));
            let (dt, b) = before.map_or((0.0, last), |(bt, b)| (last_t - bt, b));
            // (degrees a second: none where nothing tells, or where it was set anew)
            let turning = |from: f32, to: f32| {
                let by = (to as f64 - from as f64 + 540.0).rem_euclid(360.0) - 180.0;
                if dt > 0.0 && by.abs() <= MAX_TURN * dt {
                    by / dt
                } else {
                    0.0
                }
            };
            let h = (p.heading as f64).to_radians();
            let d = (p.speed_kmh as f64 / 3.6) * ahead;
            // (a part that stood goes along the bus: nothing tells its way)
            let carried = |from: [f64; 3], at: [f64; 3], turn: f64| {
                let (dx, dy) = (at[0] - from[0], at[1] - from[1]);
                let moved = dx.hypot(dy);
                if moved < 0.01 {
                    return [at[0] + h.sin() * d, at[1] + h.cos() * d, at[2]];
                }
                let (sin, cos) = (turn * (dt + ahead) / 2.0).to_radians().sin_cos();
                let (on, rise) = (d.abs() / moved, (at[2] - from[2]) / moved);
                [
                    at[0] + (dx * cos + dy * sin) * on,
                    at[1] + (dy * cos - dx * sin) * on,
                    at[2] + rise.clamp(-0.5, 0.5) * d.abs(),
                ]
            };
            let turn = turning(b.heading, p.heading);
            [p.x, p.y, p.z] = carried([b.x, b.y, b.z], [p.x, p.y, p.z], turn);
            p.heading = (p.heading as f64 + turn * ahead).rem_euclid(360.0) as f32;
            p.pitch += (turning(b.pitch, p.pitch) * ahead) as f32;
            p.bank += (turning(b.bank, p.bank) * ahead) as f32;
            let same = b.rear.len() == p.rear.len();
            for (i, r) in p.rear.iter_mut().enumerate() {
                let from = if same { b.rear[i] } else { *r };
                let turn = turning(from.heading, r.heading);
                [r.x, r.y, r.z] = carried([from.x, from.y, from.z], [r.x, r.y, r.z], turn);
                r.heading = (r.heading as f64 + turn * ahead).rem_euclid(360.0) as f32;
            }
            // the walker on foot goes on its own way (held back, it stood still and jumped
            // on with every state, and the planted feet were torn along behind)
            if let Some(w) = p
                .walker
                .as_mut()
                .filter(|w| w.aboard.is_none() && !w.seated)
            {
                let c = if w.course.is_finite() {
                    w.course
                } else {
                    w.heading
                } as f64;
                let wd = w.speed as f64 * ahead;
                w.x += c.to_radians().sin() * wd;
                w.y += c.to_radians().cos() * wd;
            }
            return Some(p);
        }
        let (ta, a) = &self.samples[k];
        let (tb, b) = &self.samples[k + 1];
        let f = if tb > ta {
            ((t - ta) / (tb - ta)).clamp(0.0, 1.0)
        } else {
            1.0
        };
        // a jump (placed elsewhere): no gliding across it
        if ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt() > 40.0 {
            return Some(if f < 0.5 { a.clone() } else { b.clone() });
        }
        let l = |x: f64, y: f64| x + (y - x) * f;
        let lf = |x: f32, y: f32| x + (y - x) * f as f32;
        let mut p = b.clone();
        p.x = l(a.x, b.x);
        p.y = l(a.y, b.y);
        p.z = l(a.z, b.z);
        p.heading = lerp_angle(a.heading as f64, b.heading as f64, f) as f32;
        p.pitch = lf(a.pitch, b.pitch);
        p.bank = lf(a.bank, b.bank);
        p.speed_kmh = lf(a.speed_kmh, b.speed_kmh);
        p.steer_deg = lf(a.steer_deg, b.steer_deg);
        p.rpm = lf(a.rpm, b.rpm);
        let mix = |x: &[f32], y: &[f32]| -> Vec<f32> {
            if x.len() == y.len() {
                x.iter()
                    .zip(y)
                    .map(|(u, v)| u + (v - u) * f as f32)
                    .collect()
            } else {
                y.to_vec()
            }
        };
        p.doors = mix(&a.doors, &b.doors);
        p.suspension = mix(&a.suspension, &b.suspension);
        p.values = mix(&a.values, &b.values);
        if a.rear.len() == b.rear.len() {
            for (r, (ra, rb)) in p.rear.iter_mut().zip(a.rear.iter().zip(&b.rear)) {
                r.x = l(ra.x, rb.x);
                r.y = l(ra.y, rb.y);
                r.z = l(ra.z, rb.z);
                r.heading = lerp_angle(ra.heading as f64, rb.heading as f64, f) as f32;
            }
        }
        if let (Some(wa), Some(wb)) = (a.walker, p.walker.as_mut()) {
            wb.x = l(wa.x, wb.x);
            wb.y = l(wa.y, wb.y);
            wb.z = l(wa.z, wb.z);
            wb.heading = lerp_angle(wa.heading as f64, wb.heading as f64, f) as f32;
            if wa.course.is_finite() && wb.course.is_finite() {
                wb.course = lerp_angle(wa.course as f64, wb.course as f64, f) as f32;
            }
            wb.speed = lf(wa.speed, wb.speed);
            if let (Some(aa), Some(ab)) = (wa.aboard, wb.aboard.as_mut()) {
                if aa.owner == ab.owner {
                    for i in 0..3 {
                        ab.local[i] = lf(aa.local[i], ab.local[i]);
                    }
                }
            }
        }
        Some(p)
    }
    /// Whether their clock against ours is known yet (a stamped state came).
    pub fn has_offset(&self) -> bool {
        self.offset.is_some()
    }
}

#[cfg(test)]
mod playback;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_parked_bus_runs_its_scripts_until_they_have_settled_and_now_and_then_after() {
        let mut t = PoseTrack::default();
        assert!(
            (0..100).all(|_| !t.stands_still(7, 0.25)),
            "a player's bus runs them every frame"
        );
        let bus = omsi_net::FIRST_PARKED_ID;
        assert_eq!(
            (0..20).filter(|_| !t.stands_still(bus, 0.25)).count(),
            20,
            "five seconds, every frame"
        );
        // then twice a second, whatever the frame rate: ten seconds at 32 and at 128 frames a second
        assert_eq!(
            (0..320)
                .filter(|_| !t.stands_still(bus, 1.0 / 32.0))
                .count(),
            20
        );
        assert_eq!(
            (0..1280)
                .filter(|_| !t.stands_still(bus, 1.0 / 128.0))
                .count(),
            20
        );
    }

    /// A state of a bus that drives ten metres a second along x, sent at `sent` (s, their
    /// clock) and come at `arrives` (s, ours).
    fn arrive(track: &mut PoseTrack, base: Instant, sent: f64, arrives: f64) {
        arrive_heading(track, base, sent, arrives, 90.0);
    }

    fn arrive_heading(track: &mut PoseTrack, base: Instant, sent: f64, arrives: f64, heading: f32) {
        let pose = Pose {
            sent_ms: (sent * 1000.0).round() as u32,
            x: sent * 10.0,
            speed_kmh: 36.0,
            heading,
            ..Default::default()
        };
        let at = base + std::time::Duration::from_secs_f64(arrives);
        track.take_at(&[(at, pose)].into_iter().collect(), arrives, at);
    }

    #[test]
    fn the_bus_is_drawn_a_state_back_and_its_animations_as_far_back_as_they_need() {
        let base = Instant::now();
        for (min_delay, animated) in [(0.0, 1.94), (0.22, 1.78), (0.42, 1.58)] {
            let mut track = PoseTrack {
                min_delay,
                ..Default::default()
            };
            // (their clock is half a second behind ours)
            for k in 0..=20 {
                let sent = 1.0 + 0.05 * k as f64;
                arrive(&mut track, base, sent, sent + 0.5);
            }
            let pose = track.interpolated_at(2.5).expect("a state to draw");
            assert!((pose.x - 19.4).abs() < 1e-6, "drawn at {}", pose.x);
            let at = track.animation_time.expect("the animations' moment");
            assert!((at - animated).abs() < 1e-9, "animations at {at}");
        }
    }

    #[test]
    fn states_that_come_late_move_the_bus_back_as_far_and_no_farther_than_a_state() {
        let base = Instant::now();
        let mut track = PoseTrack::default();
        let drawn = |track: &mut PoseTrack, now: f64| {
            *track = PoseTrack {
                play: Default::default(),
                ..std::mem::take(track)
            };
            track.interpolated_at(now).expect("a state to draw").x
        };
        for k in 0..=20 {
            let sent = 1.0 + 0.05 * k as f64;
            // (every other one 30 ms late)
            arrive(&mut track, base, sent, sent + 0.5 + 0.03 * (k % 2) as f64);
        }
        assert!((drawn(&mut track, 2.5) - 19.1).abs() < 0.01);
        // (300 ms late: no farther back than one more state, 50 ms)
        arrive(&mut track, base, 2.05, 2.85);
        assert!((drawn(&mut track, 2.85) - 22.37).abs() < 0.01);
    }

    #[test]
    fn past_its_newest_state_a_bus_goes_on_turning_unless_it_was_set_down_anew() {
        let base = Instant::now();
        // (20 degrees a second to the right: its way bends 0.8 degrees over those 0.3 m)
        let bent = -0.3 * 0.8f64.to_radians().sin();
        for (headings, then, y) in [
            ([10.0, 11.0], 11.6, bent),
            ([359.5, 0.5], 1.1, bent),
            ([10.0, 100.0], 100.0, 0.0),
        ] {
            let mut track = PoseTrack::default();
            arrive_heading(&mut track, base, 1.0, 1.5, headings[0]);
            arrive_heading(&mut track, base, 1.05, 1.55, headings[1]);
            // (0.06 s back: 0.03 s past the newest)
            let pose = track.interpolated_at(1.64).expect("a state to draw");
            assert!(
                (pose.heading - then).abs() < 1e-3,
                "heading {}",
                pose.heading
            );
            assert!((pose.x - 10.8).abs() < 1e-4 && (pose.y - y).abs() < 1e-6);
        }
    }

    #[test]
    fn past_its_newest_state_a_bus_and_its_rear_go_on_the_way_each_came() {
        let base = Instant::now();
        // (a bend up a slope at 10 m/s: the bus slips 10 degrees, its rear follows 8 m behind)
        let part = |t: f64| {
            let (course, radius) = ((20.0 * t).to_radians(), 10.0 / 20.0f64.to_radians());
            omsi_net::PartPose {
                x: radius * (1.0 - course.cos()),
                y: radius * course.sin(),
                z: 0.5 * t,
                heading: (20.0 * t) as f32,
            }
        };
        let state = |sent: f64| {
            let front = part(sent);
            Pose {
                sent_ms: (sent * 1000.0).round() as u32,
                x: front.x,
                y: front.y,
                z: front.z,
                heading: front.heading + 10.0,
                pitch: (2.0 * sent) as f32,
                speed_kmh: 36.0,
                rear: vec![part(sent - 0.8)],
                ..Default::default()
            }
        };
        let mut track = PoseTrack::default();
        for sent in [1.0, 1.05] {
            let at = base + std::time::Duration::from_secs_f64(sent + 0.5);
            track.take_at(&[(at, state(sent))].into_iter().collect(), sent + 0.5, at);
        }
        // (0.03 s past the newest: where the bus is at 1.08 s)
        let (pose, there) = (track.interpolated_at(1.64).unwrap(), state(1.08));
        let near = |a: f64, b: f64| (a - b).abs() < 1e-4;
        assert!(near(pose.x, there.x) && near(pose.y, there.y) && near(pose.z, there.z));
        assert!(near(pose.heading as f64, there.heading as f64));
        assert!(near(pose.pitch as f64, there.pitch as f64));
        let (rear, at) = (pose.rear[0], there.rear[0]);
        assert!(near(rear.x, at.x) && near(rear.y, at.y) && near(rear.z, at.z));
        assert!(near(rear.heading as f64, at.heading as f64));
    }

    #[test]
    fn past_its_only_state_a_bus_goes_on_along_itself() {
        let base = Instant::now();
        let mut track = PoseTrack::default();
        arrive(&mut track, base, 1.0, 1.5);
        let pose = track.interpolated_at(1.64).expect("a state to draw");
        assert!((pose.x - 10.8).abs() < 1e-6 && pose.y.abs() < 1e-6 && pose.z == 0.0);
    }

    #[test]
    fn a_restarted_owner_clock_invalidates_dependent_animation_samples() {
        let mut track = PoseTrack::default();
        let at = Instant::now();
        track.take(
            &[(
                at,
                Pose {
                    sent_ms: 40000,
                    ..Default::default()
                },
            )]
            .into_iter()
            .collect(),
        );
        assert_eq!(track.generation, 0);
        track.take(
            &[(
                at,
                Pose {
                    sent_ms: 100,
                    ..Default::default()
                },
            )]
            .into_iter()
            .collect(),
        );
        assert_eq!(track.generation, 1);
        assert_eq!(track.samples.len(), 1);
        assert_eq!(track.samples[0].1.sent_ms, 100);
    }
}
