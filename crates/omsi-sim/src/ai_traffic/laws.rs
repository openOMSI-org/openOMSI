//! The traffic laws of a country that differ from what OMSI 2's traffic does, chosen by a
//! map with openOMSI's `[openomsi_traffic]` keyword in its `global.cfg` (the next line a
//! country code). Without it, or with a code not known here, the traffic keeps OMSI's
//! behaviour: none of these rules.
//!
//! | code | let a bus out | turn on red | all-way stop |
//! |------|---------------|-------------|--------------|
//! | `omsi`, `br` | no | no | no |
//! | `us` | no | to the kerb side, after a stop | in the order of arrival |
//! | `de` | yes (StVO §20(5)) | no | no |
//! | `gb` | yes (Highway Code r. 223) | no | no |
//! | `ru` | yes (Road Traffic Laws 18.3) | no | no |
//!
//! Brazil's CTB matches OMSI on these points: a red light holds every movement (art. 208)
//! and the law gives a bus leaving its stop no right of way.

use super::junctions::{Junction, vehicles_toward};
use super::{LaneKind, TrafficSim};

const MPH_TO_KMH: f32 = 1.609344;

/// The rules a map's country adds to OMSI's traffic.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrafficLaws {
    /// Cars let a bus indicating out of its stop pull out: one coming up behind it stops
    /// short of it if it can do so comfortably (German StVO §20(5), "Omnibussen des
    /// Linienverkehrs ... ist das Abfahren von gekennzeichneten Haltestellen zu
    /// ermöglichen"; the British Highway Code's rule 223; Russian Road Traffic Laws
    /// clause 18.3).
    pub let_bus_out: bool,
    /// A car turning to the kerb side (right, left on a left-hand-traffic map) may go on
    /// against a red light once it has come to a halt at the line, when no traffic and no
    /// one on foot comes across its way (the United States' right turn on red).
    pub turn_on_red: bool,
    /// Where every way into a junction has a stop sign (an all-way stop), the cars go in
    /// the order they halted at their lines: one that has halted does not go before a car
    /// across its way that halted before it and still waits (the United States' "first to
    /// stop, first to go"). Without it the right of way holds after the halt, as at any
    /// stop sign.
    pub all_way_stop: bool,
    /// A local (urban) speed limit in kilometres per hour used when not stated otherwise
    /// (i.e. no road signs or markings regarding the speed limit are present).
    pub default_speed_limit_kmh: f32,
    /// A tolerance above the limit within which speeding is either not a violation at all,
    /// or a non-finable violation (so it's safe to go at the limit plus tolerance in the
    /// sense of that it's no risk of getting fined). Either a fixed tolerance in km/h or
    /// a value relative to the current limit (e.g. 0.05 meaning 5%) can be set. When both
    /// are provided, they are added together (e.g. British "10% + 2 mph" informal rule).
    pub speeding_tolerance_kmh: f32,
    pub speeding_tolerance_percentage: f32,
    /// Don't apply a tolerance cap for AI drivers.
    pub uncapped: bool,
}

impl Default for TrafficLaws {
    fn default() -> Self {
        Self {
            let_bus_out: false,
            turn_on_red: false,
            all_way_stop: false,
            default_speed_limit_kmh: 50.0,
            speeding_tolerance_kmh: 0.0,
            speeding_tolerance_percentage: 0.0,
            uncapped: true,
        }
    }
}

impl TrafficLaws {
    /// The laws of a country by its code (`[openomsi_traffic]`), case ignored. None: a
    /// code not known here.
    pub fn of_country(code: &str) -> Option<TrafficLaws> {
        let none = TrafficLaws::default();
        match code.trim().to_ascii_lowercase().as_str() {
            "" | "omsi" => Some(none),
            "br" => Some(TrafficLaws {
                default_speed_limit_kmh: 60.0,
                speeding_tolerance_kmh: 7.0,
                uncapped: false,
                ..none
            }),
            "us" => Some(TrafficLaws {
                turn_on_red: true,
                all_way_stop: true,
                default_speed_limit_kmh: 25.0 * MPH_TO_KMH,
                speeding_tolerance_kmh: 5.0 * MPH_TO_KMH,
                uncapped: false,
                ..none
            }),
            "de" => Some(TrafficLaws {
                let_bus_out: true,
                default_speed_limit_kmh: 50.0,
                speeding_tolerance_kmh: 3.0,
                uncapped: false,
                ..none
            }),
            "gb" | "uk" => Some(TrafficLaws {
                let_bus_out: true,
                default_speed_limit_kmh: 30.0 * MPH_TO_KMH,
                speeding_tolerance_kmh: 2.0 * MPH_TO_KMH,
                speeding_tolerance_percentage: 0.1,
                uncapped: false,
                ..none
            }),
            "ru" => Some(TrafficLaws {
                let_bus_out: true,
                default_speed_limit_kmh: 60.0,
                speeding_tolerance_kmh: 20.0,
                uncapped: false,
                ..none
            }),
            _ => None,
        }
    }

    /// The laws a map's `[openomsi_traffic]` asks for: OMSI's own behaviour without the
    /// keyword or with a code not known here (logged).
    pub fn for_map(code: Option<&str>) -> TrafficLaws {
        let Some(code) = code else {
            return TrafficLaws::default();
        };
        TrafficLaws::of_country(code).unwrap_or_else(|| {
            log::warn!(
                "global.cfg: [openomsi_traffic] {code} is not known (omsi, br, us, de, gb, ru); the traffic keeps OMSI's rules"
            );
            TrafficLaws::default()
        })
    }
}

/// At an all-way stop a car that halted this much (s) before another goes before it; two
/// that halted closer together than that are left to the right of way.
const FIRST_TO_STOP_MARGIN: f32 = 0.3;
/// (m/s) A car halted at its line that has set off faster than this goes on.
const FIRST_TO_STOP_ROLLING: f32 = 1.5;
/// (s) A car that halted this long ago and still stands at its line waits for something
/// else (a full exit): it is not waited for any more.
const FIRST_TO_STOP_STUCK: f32 = 15.0;

/// A car turning on red waits for a gap of this many seconds in the traffic it crosses.
pub const ON_RED_GAP: f32 = 7.0;
/// It has halted at the line once it stands within this (m) of where the light holds it.
const ON_RED_HALT_REACH: f32 = 3.0;
/// (m/s) standing
const ON_RED_STANDING: f32 = 0.3;

impl TrafficSim {
    /// `TrafficLaws::all_way_stop`: does car `i`, halted at the stop sign of junction `jn`,
    /// still wait at its line for a car that halted at a stop sign of the same junction
    /// before it, stands there yet and will cross its way (or run into it)? Not once it is
    /// on its way across (its claim made after the halt is let go of while it waits), nor
    /// for a car that has stood there `FIRST_TO_STOP_STUCK`.
    pub(super) fn waits_for_first_to_stop(&self, i: usize, jn: &Junction) -> bool {
        let Some((_, mine)) = self.cars[i].sign_halted else {
            return false;
        };
        // (an object's paths, as `junction_ahead` takes them: a street of the same id on the
        // tile is another thing)
        let object = |l: usize| {
            let lane = &self.net.lanes[l];
            lane.key
                .filter(|_| lane.source == 2)
                .map(|k| (k.tile, k.id))
        };
        let here = object(jn.lanes[0].0);
        let rolling = self.cars[i].state.speed > FIRST_TO_STOP_ROLLING;
        if !self.laws.all_way_stop || rolling || jn.inside || here.is_none() {
            return false;
        }
        let crosses = |m: usize| {
            jn.lanes
                .iter()
                .any(|&(l, _)| self.net.crossings[l].iter().any(|c| c.other == m))
        };
        let first = self.cars.iter().enumerate().any(|(j, o)| {
            o.sign_halted.is_some_and(|(sign, at)| {
                j != i
                    && at + FIRST_TO_STOP_MARGIN < mine
                    && self.time - at < FIRST_TO_STOP_STUCK
                    && o.state.speed < 1.0
                    && object(sign) == here
                    && object(o.state.lane) != here
                    && o.state
                        .upcoming()
                        .take_while(|&m| object(m) == here)
                        .any(crosses)
            })
        });
        // (the order of arrival only where every way in that crosses its own has a stop sign:
        // at a junction with some ways in stop-controlled the right of way decides for all)
        first && self.all_way_stop_at(jn, here)
    }

    /// Every way into junction `jn` (of the object `here`) whose paths cross car's way
    /// through it has a stop sign: each crossing path followed back to where it enters.
    fn all_way_stop_at(&self, jn: &Junction, here: Option<((i32, i32), i64)>) -> bool {
        let object = |l: usize| {
            let lane = &self.net.lanes[l];
            lane.key
                .filter(|_| lane.source == 2)
                .map(|k| (k.tile, k.id))
        };
        jn.lanes
            .iter()
            .take_while(|&&(l, _)| object(l) == here)
            .flat_map(|&(l, _)| self.net.crossings[l].iter())
            .all(|c| {
                let mut m = c.other;
                // (a junction's paths run a handful deep)
                for _ in 0..8 {
                    match self.net.prev[m].iter().find(|&&p| object(p) == here) {
                        Some(&p) => m = p,
                        None => break,
                    }
                }
                let lane = &self.net.lanes[m];
                lane.stop_sign || lane.kind != LaneKind::Street
            })
    }

    /// Where a light holds car `i` (`light_stop`), unless the map's laws let it turn on red
    /// there: it comes to a halt at the line first, and goes on only while nothing comes
    /// across its way through the junction within `ON_RED_GAP` and no one is on foot on it.
    pub(super) fn light_stop_by_law(
        &mut self,
        i: usize,
        way: &[(usize, f32)],
        ts: &super::tick::TickScene,
    ) -> Option<f32> {
        let light = self.light_stop(i, way);
        let kerb_turn = if self.net.left_hand { 1 } else { 2 };
        // `k`: the path with the light; `turn`: the movement it takes - a stop line a junction's
        // paths share turns nowhere, the path after it does
        let Some((k, turn, at)) = light
            .filter(|_| self.laws.turn_on_red)
            .and_then(|at| Some((way.iter().position(|w| w.1 == at)?, at)))
            .map(|(k, at)| match self.net.lanes[way[k].0].turn {
                0 => (k, k + 1, at),
                _ => (k, k, at),
            })
            .filter(|&(_, m, _)| {
                way.get(m)
                    .is_some_and(|w| self.net.lanes[w.0].turn == kerb_turn)
            })
        else {
            self.cars[i].red_halted = None;
            return light;
        };
        let lane = way[k].0;
        let st = &self.cars[i].state;
        if st.speed < ON_RED_STANDING && at - st.front < ON_RED_HALT_REACH {
            self.cars[i].red_halted = Some(lane);
        } else if self.cars[i].red_halted != Some(lane) {
            return light;
        }
        // (the look runs from the path with the light, which may carry a crosswalk of its
        // own, through the movement: it ends at the first path past the turn that crosses
        // nothing, not at a stop line that crosses nothing before it)
        if self.on_red_clear(i, way, k, turn, ts) {
            None
        } else {
            light
        }
    }

    /// Nothing comes across car `i`'s way through the junction from `way[k]` through the
    /// turn `way[turn]` and on within `ON_RED_GAP`, and no one is on foot on it: a car a red light holds short of
    /// the meeting place is not coming. The player's bus and the LAN players' count as the
    /// cars do: the right of way checked after the light follows the lanes' priority and
    /// who came first, not the red or this gap.
    fn on_red_clear(
        &self,
        i: usize,
        way: &[(usize, f32)],
        k: usize,
        turn: usize,
        ts: &super::tick::TickScene,
    ) -> bool {
        let front = self.cars[i].state.front;
        for (m, &(l, dl)) in way.iter().enumerate().skip(k) {
            if m >= turn && self.net.crossings[l].is_empty() && self.net.walks[l].is_empty() {
                break;
            }
            if self.net.lanes[l].kind == LaneKind::Air {
                continue;
            }
            for &(w, _, w_at) in &self.net.walks[l] {
                if ts
                    .walkers
                    .get(&w)
                    .is_some_and(|ps| ps.iter().any(|&p| (p - w_at).abs() < 4.0))
                {
                    return false;
                }
            }
            for c in &self.net.crossings[l] {
                if way.iter().any(|w| w.0 == c.other) || dl + c.at < front - 1.0 {
                    continue;
                }
                for (j, dj, _) in vehicles_toward(&ts.by_lane, &ts.coming, c.other, c.other_at) {
                    let Some(o) = self.cars.get(j).filter(|_| j != i) else {
                        continue;
                    };
                    if dj + c.other_after < -o.tail - 0.3
                        || dj > c.other_at + super::obstacles::way_seen(o.state.speed)
                    {
                        continue; // through, or far off
                    }
                    let theirs = dj - c.other_before - o.state.front;
                    if o.light_hold
                        && o.light_at
                            .is_some_and(|a| a <= theirs + o.state.front + 0.5)
                    {
                        continue; // held at red short of it
                    }
                    if theirs <= 0.0 || theirs < ON_RED_GAP * o.state.speed.max(0.5) {
                        return false;
                    }
                }
                // the player's bus and the LAN players' (`way_users`): the same gap; one
                // standing (at its own red, at a stop) is not coming unless it stands in it
                for u in &self.way_users {
                    let Some(&(_, dm)) = u.lanes.iter().find(|&&(l, _)| l == c.other) else {
                        continue;
                    };
                    let dj = dm + c.other_at;
                    if dj + c.other_after < -u.half_len - 0.3 {
                        continue; // through
                    }
                    let theirs = dj - c.other_before - u.half_len;
                    if theirs <= 0.0 {
                        return false;
                    }
                    if u.speed < 0.5 && u.still > 2.0 {
                        continue;
                    }
                    if theirs < ON_RED_GAP * u.speed.max(0.5) {
                        return false;
                    }
                }
            }
        }
        true
    }
}
