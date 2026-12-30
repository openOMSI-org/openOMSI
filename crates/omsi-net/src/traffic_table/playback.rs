//! How a client plays the host's world back: the host's clock as its datagrams tell it, how
//! far behind it to draw on the line there is, and each vehicle kept from hopping when a
//! guess past its newest pose turns out wrong.

use super::client::Pose;
use std::collections::VecDeque;

/// The least a client draws behind the host (ms): two frames of moving things to glide
/// between, and room for a late datagram.
pub const BEHIND: f64 = 160.0;
/// The most, on a line whose datagrams come very unevenly.
pub const BEHIND_MOST: f64 = 450.0;
/// Between two datagrams of the host's, and a little for the frame they are read in (ms).
const SPACING: f64 = 130.0;
/// Datagrams whose lateness is looked back on.
const LATENESS: usize = 96;
/// The shortest way a datagram took is looked for over this long, and the one before (ms).
const WINDOW: f64 = 10_000.0;
/// The clocks differ from what was thought by more than this: taken at once (ms).
const JUMP: f64 = 1_000.0;
/// But when what comes is only that much late, once it has been so for this long (ms): a line
/// that stood still for a moment (a tunnel's, a phone's) hands over what it held back, and
/// then goes on as before.
const LATE_FOR: f64 = 2_500.0;

/// The host's clock against ours, from everything that comes stamped with it.
#[derive(Debug, Default)]
pub struct HostTime {
    /// Host's minus ours by the datagram that came fastest: in this window and the last.
    best: Option<(f64, f64)>,
    since: f64,
    /// How much later than the fastest the last ones came (ms).
    late: VecDeque<f64>,
    /// Since when everything has come `JUMP` late or more.
    held_back: Option<f64>,
}

impl HostTime {
    /// A datagram stamped `host_ms` came at `at` (ms, our clock).
    pub fn heard(&mut self, at: f64, host_ms: f64) {
        let off = host_ms - at;
        let known = self.offset();
        if known.is_some_and(|o| o - off >= JUMP) {
            let since = *self.held_back.get_or_insert(at);
            if at - since < LATE_FOR {
                return;
            }
        }
        self.held_back = None;
        if known.is_none_or(|o| (off - o).abs() >= JUMP) {
            *self = HostTime {
                best: Some((off, off)),
                since: at,
                ..Default::default()
            };
            return;
        }
        let (now, before) = self.best.unwrap_or((off, off));
        self.best = Some(if at - self.since >= WINDOW {
            self.since = at;
            (off, now)
        } else {
            (now.max(off), before)
        });
        let best = self.offset().unwrap_or(off);
        if self.late.len() >= LATENESS {
            self.late.pop_front();
        }
        self.late.push_back((best - off).max(0.0));
    }

    /// The host's clock minus ours (ms); None before anything came.
    pub fn offset(&self) -> Option<f64> {
        self.best.map(|(now, before)| now.max(before))
    }

    /// How far behind the host to draw (ms): as little as the line allows. Of twenty
    /// datagrams nineteen are there in time; a fixed delay left a player on an uneven line
    /// guessing at every vehicle most of the time.
    pub fn behind(&self) -> f64 {
        if self.late.len() < 8 {
            return BEHIND;
        }
        let mut late: Vec<f64> = self.late.iter().copied().collect();
        let k = (late.len() * 19 / 20).min(late.len() - 1);
        let (_, late, _) = late.select_nth_unstable_by(k, f64::total_cmp);
        (SPACING + *late).clamp(BEHIND, BEHIND_MOST)
    }
}

/// Drawn off the pose by more than this (m): put where it is, no gliding there.
const GIVE_UP: f64 = 6.0;
/// A step that differs from the way it was going by more than this (m) is a correction.
const HOP: f64 = 0.12;
/// How soon a correction is made up for (s).
const SETTLE: f64 = 0.25;
/// A standing vehicle drawn further ahead than this goes back, slowly (m, m/s).
const STANDING_AHEAD: f64 = 0.6;
const CREEP: f64 = 0.4;

/// A vehicle as it is drawn: where the poses say, but for what a correction moved it, which
/// is made up for as it drives. It never rolls back to where it should have braked.
#[derive(Debug, Clone, Copy)]
pub struct Glide {
    last: Pose,
    /// Drawn minus told, along the way it faces, across it, and up (m).
    off: [f64; 3],
    turn: f64,
}

fn axes(heading: f64) -> ([f64; 2], [f64; 2]) {
    let (s, c) = heading.to_radians().sin_cos();
    ([s, c], [c, -s])
}

impl Glide {
    pub fn new(at: Pose) -> Glide {
        Glide {
            last: at,
            off: [0.0; 3],
            turn: 0.0,
        }
    }

    /// The pose to draw now that the table says `now`, `dt` seconds after the last.
    pub fn step(&mut self, now: Pose, dt: f64) -> Pose {
        let was = std::mem::replace(&mut self.last, now);
        let ([fx, fy], [rx, ry]) = axes(now.heading);
        let moved = [
            now.pos[0] - was.pos[0],
            now.pos[1] - was.pos[1],
            now.pos[2] - was.pos[2],
        ];
        let along = moved[0] * fx + moved[1] * fy;
        let across = moved[0] * rx + moved[1] * ry;
        // what it should have moved by, and what a new pose made of it
        let hop = [along - was.speed * dt, across, moved[2] - was.climb * dt];
        let far = hop.iter().map(|h| h * h).sum::<f64>().sqrt();
        if now.teleported || was.teleported || far > GIVE_UP {
            *self = Glide::new(now);
            return now;
        }
        // (the way it goes: backwards when it backs up)
        let way = if now.speed < -0.05 { -1.0 } else { 1.0 };
        let guessed = was.extrapolated && far > 0.005;
        let mut goes = along * way;
        if guessed || far > HOP || goes < 0.0 {
            goes = was.speed * dt * way;
            for (o, h) in self.off.iter_mut().zip(hop) {
                *o -= h;
            }
            let turned = (now.heading - was.heading + 540.0).rem_euclid(360.0) - 180.0;
            if turned.abs() > 0.5 {
                self.turn -= turned;
            }
        }
        if self.off.iter().map(|h| h * h).sum::<f64>().sqrt() > GIVE_UP {
            *self = Glide::new(now);
            return now;
        }
        let keep = (-dt / SETTLE).exp();
        self.turn *= keep;
        self.off[1] *= keep;
        self.off[2] *= keep;
        let ahead = self.off[0] * way;
        let made_up = ahead * (1.0 - keep);
        self.off[0] = way
            * if ahead > 0.0 {
                let room = goes.max(0.0) * 0.8;
                let creep = if ahead > STANDING_AHEAD {
                    CREEP * dt
                } else {
                    0.0
                };
                ahead - made_up.min(room.max(creep))
            } else {
                ahead - made_up
            };
        let [a, r, z] = self.off;
        Pose {
            pos: [
                now.pos[0] + fx * a + rx * r,
                now.pos[1] + fy * a + ry * r,
                now.pos[2] + z,
            ],
            heading: (now.heading + self.turn).rem_euclid(360.0),
            ..now
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::loopback::{Link, Loopback};
    use super::super::row::{Kind, Look, Meta, Row};
    use super::super::table::TrafficTable;
    use super::*;

    #[test]
    fn the_hosts_clock_is_the_fastest_datagrams_and_follows_a_longer_way() {
        let mut t = HostTime::default();
        assert_eq!((t.offset(), t.behind()), (None, BEHIND));
        for i in 0..100 {
            let sent = i as f64 * 100.0;
            t.heard(sent + 40.0 + (i % 3) as f64 * 5.0, sent + 7_000.0);
        }
        assert_eq!(t.offset(), Some(6_960.0));
        assert_eq!(t.behind(), BEHIND, "an even line is drawn as before");
        // the way is 200 ms longer from now on: after two windows that is the clock
        for i in 100..320 {
            let sent = i as f64 * 100.0;
            t.heard(sent + 240.0, sent + 7_000.0);
        }
        assert_eq!(t.offset(), Some(6_760.0));
        assert_eq!(t.behind(), BEHIND);
        // the host's clock leaps on: at once
        t.heard(40_000.0, 90_000.0);
        assert_eq!(t.offset(), Some(50_000.0));
    }

    /// A line that stands still for two seconds and then hands over what it held back: the
    /// clock stays, so nothing is drawn back to where it was; a clock that was set back is
    /// followed all the same.
    #[test]
    fn a_line_that_stood_still_does_not_set_the_clock_back() {
        let mut t = HostTime::default();
        let ms = |i: i32| f64::from(i) * 100.0;
        for i in 0..100 {
            t.heard(ms(i) + 40.0, ms(i) + 7_000.0);
        }
        for i in 100..120 {
            t.heard(12_000.0 + f64::from(i - 100), ms(i) + 7_000.0);
            assert_eq!(t.offset(), Some(6_960.0));
        }
        for i in 121..140 {
            t.heard(ms(i) + 40.0, ms(i) + 7_000.0);
        }
        assert_eq!(t.offset(), Some(6_960.0));
        for i in 140..170 {
            t.heard(ms(i) + 40.0, ms(i));
        }
        assert_eq!(t.offset(), Some(-40.0));
    }

    #[test]
    fn an_uneven_line_is_drawn_further_behind_within_bounds() {
        let mut t = HostTime::default();
        for i in 0..200 {
            let sent = i as f64 * 100.0;
            t.heard(sent + 40.0 + ((i * 37) % 10) as f64 * 15.0, sent);
        }
        assert!((240.0..=270.0).contains(&t.behind()), "{}", t.behind());
        for i in 200..400 {
            let sent = i as f64 * 100.0;
            t.heard(sent + ((i * 37) % 10) as f64 * 90.0, sent);
        }
        assert_eq!(t.behind(), BEHIND_MOST);
    }

    /// A car that drives, brakes hard for a light, stands and goes on, `t` seconds in: how far
    /// it has come and its speed.
    fn stop_and_go(t: f64) -> (f64, f64) {
        let (v, brake, stand, pull) = (14.0, 5.0, 3.0, 1.5);
        let phases = [4.0, v / brake, stand, v / pull];
        let round = phases.iter().sum::<f64>();
        let whole = 4.0 * v + v * v / (2.0 * brake) + v * v / (2.0 * pull);
        let at = (t / round).floor() * whole;
        let mut t = t % round;
        if t < phases[0] {
            return (at + v * t, v);
        }
        t -= phases[0];
        if t < phases[1] {
            return (at + 4.0 * v + v * t - brake * t * t / 2.0, v - brake * t);
        }
        t -= phases[1];
        let stop = at + 4.0 * v + v * v / (2.0 * brake);
        if t < phases[2] {
            return (stop, 0.0);
        }
        t -= phases[2];
        (stop + pull * t * t / 2.0, pull * t)
    }

    /// What a player sees of that car over a line, up a 10 % slope: how far it goes back in all,
    /// the longest step of a frame beyond what its speed makes, and the furthest it is drawn off
    /// its place and off the road, above or below.
    /// `stall`: every two seconds the host stands still for so long (s; a slow server).
    fn seen(down: Link, stall: f64, glide: bool) -> [f64; 4] {
        let mut net = Loopback::new(down, Link::new(0.0, 0.03, 0.0, 9));
        let mut table = TrafficTable::default();
        let mut time = HostTime::default();
        let (mut play, mut drawn): (Option<f64>, Option<Glide>) = (None, None);
        let [mut back, mut leap, mut off, mut sunk] = [0.0f64; 4];
        let mut last: Option<f64> = None;
        let mut driven = 0.0;
        let dt = 1.0 / 60.0;
        for _ in 0..(120.0 / dt) as usize {
            let stalled = net.now % 2.0 < stall;
            if !stalled {
                driven += dt;
            }
            let (y, v) = stop_and_go(driven);
            table.begin(net.now + dt);
            let row = Row::from_state(
                [500.0, y, 0.1 * y],
                0.0,
                0.0,
                0.0,
                v,
                0.0,
                0,
                false,
                false,
                0,
            );
            let look = || Look {
                file: "Vehicles/A/a.bus".into(),
                scheme: None,
                paint: String::new(),
            };
            let id = table
                .upsert(1, Kind::Car, look, Meta::default, row)
                .unwrap();
            table.finish();
            let before = net.client.stats.datagrams;
            // (nothing leaves a host that stands still, but what is under way arrives)
            net.step(
                &table,
                [500.0, y, 0.0],
                if stalled { 0.0 } else { dt as f32 },
            );
            if stalled {
                net.now += dt;
            }
            let ours = net.now * 1000.0 + 123_456.0;
            if net.client.stats.datagrams > before {
                time.heard(ours, net.client.stamp().unwrap());
            }
            let Some(o) = time.offset() else { continue };
            let behind = if glide { time.behind() } else { BEHIND };
            let want = ours + o - behind;
            let at = match play {
                Some(p) => {
                    let run: f64 = p + dt * 1000.0;
                    run + (want - run).clamp(-dt * 60.0, dt * 60.0)
                }
                None => want,
            };
            play = Some(at);
            let Some(told) = net.client.sample(id, at) else {
                continue;
            };
            let pose = if glide {
                match drawn.as_mut() {
                    Some(g) => g.step(told, dt),
                    None => {
                        drawn = Some(Glide::new(told));
                        told
                    }
                }
            } else {
                told
            };
            let [_, y, z] = pose.pos;
            if net.now > 6.0 {
                if let Some(l) = last {
                    back += (l - y).max(0.0);
                    leap = leap.max((y - l) - 14.0 * dt);
                }
                off = off.max((y - stop_and_go(at / 1000.0).0).abs());
                sunk = sunk.max((z - 0.1 * y).abs());
            }
            last = Some(y);
        }
        [back, leap, off, sunk]
    }

    #[test]
    fn a_car_never_hops_back_on_an_uneven_line() {
        // (loss, latency, spread)
        for (loss, latency, jitter) in [(0.0, 0.02, 0.0), (0.03, 0.05, 0.09), (0.1, 0.08, 0.2)] {
            let line = || Link::new(loss, latency, jitter, 77);
            let [back, leap, off, sunk] = seen(line(), 0.0, true);
            let [raw, raw_leap, ..] = seen(line(), 0.0, false);
            println!(
                "{loss} {jitter}: back {back:.3} (was {raw:.3}), leap {leap:.3} (was {raw_leap:.3}), off {off:.2}, off the road {sunk:.3}"
            );
            assert!(back < 0.02, "it goes back {back} m");
            assert!(leap < 0.12, "a step of {leap} m too many");
            assert!(off < 1.5, "drawn {off} m from its place");
            assert!(sunk < 0.1, "{sunk} m above or below the road");
        }
    }

    /// A server that cannot keep up stands still for a moment again and again, and its cars
    /// with it: their speed says more than they drove.
    #[test]
    fn a_car_never_hops_back_when_the_host_stalls() {
        for stall in [0.25, 0.4] {
            let line = || Link::new(0.02, 0.04, 0.03, 5);
            let [back, leap, ..] = seen(line(), stall, true);
            let [raw, raw_leap, ..] = seen(line(), stall, false);
            println!(
                "stall {stall}: back {back:.3} (was {raw:.3}), leap {leap:.3} (was {raw_leap:.3})"
            );
            assert!(back < 0.02, "it goes back {back} m");
            assert!(leap < 0.25, "a step of {leap} m too many");
            assert!(raw > 1.0, "drawn as told it does: {raw}");
        }
    }

    #[test]
    fn a_vehicle_put_elsewhere_is_there_at_once() {
        let at = |y: f64, teleported: bool| Pose {
            pos: [0.0, y, 0.0],
            heading: 0.0,
            pitch: 0.0,
            bank: 0.0,
            speed: 0.0,
            climb: 0.0,
            steer: 0.0,
            blinker: 0,
            brake: false,
            lights: false,
            at_station: 0,
            extrapolated: false,
            teleported,
        };
        let mut g = Glide::new(at(0.0, false));
        assert_eq!(g.step(at(50.0, true), 0.016).pos[1], 50.0);
        assert_eq!(g.step(at(80.0, false), 0.016).pos[1], 80.0);
    }
}
