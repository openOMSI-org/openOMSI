//! The traffic laws of a country that differ from what OMSI 2's traffic does, chosen by a
//! map with openOMSI's `[openomsi_traffic]` keyword in its `global.cfg` (the next line a
//! country code). Without it, or with a code not known here, the traffic keeps OMSI's
//! behaviour: none of these rules.
//!
//! | code | let a bus out | turn on red |
//! |------|---------------|-------------|
//! | `omsi`, `br` | no | no |
//! | `us` | no | to the kerb side, after a stop |
//! | `de` | yes (StVO §20(5)) | no |
//! | `gb` | yes (Highway Code r. 223) | no |
//!
//! Brazil's CTB matches OMSI on these points: a red light holds every movement (art. 208)
//! and the law gives a bus leaving its stop no right of way.

use super::junctions::vehicles_toward;
use super::{LaneKind, TrafficSim};

/// The rules a map's country adds to OMSI's traffic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TrafficLaws {
    /// Cars let a bus indicating out of its stop pull out: one coming up behind it stops
    /// short of it if it can do so comfortably (German StVO §20(5), "Omnibussen des
    /// Linienverkehrs ... ist das Abfahren von gekennzeichneten Haltestellen zu
    /// ermöglichen"; the British Highway Code's rule 223).
    pub let_bus_out: bool,
    /// A car turning to the kerb side (right, left on a left-hand-traffic map) may go on
    /// against a red light once it has come to a halt at the line, when no traffic and no
    /// one on foot comes across its way (the United States' right turn on red).
    pub turn_on_red: bool,
}

impl TrafficLaws {
    /// The laws of a country by its code (`[openomsi_traffic]`), case ignored. None: a
    /// code not known here.
    pub fn of_country(code: &str) -> Option<TrafficLaws> {
        let none = TrafficLaws::default();
        match code.trim().to_ascii_lowercase().as_str() {
            "" | "omsi" | "br" => Some(none),
            "us" => Some(TrafficLaws {
                turn_on_red: true,
                ..none
            }),
            "de" | "gb" | "uk" => Some(TrafficLaws {
                let_bus_out: true,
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
                "global.cfg: [openomsi_traffic] {code} is not known (omsi, br, us, de, gb); the traffic keeps OMSI's rules"
            );
            TrafficLaws::default()
        })
    }
}

/// A car turning on red waits for a gap of this many seconds in the traffic it crosses.
pub const ON_RED_GAP: f32 = 7.0;
/// It has halted at the line once it stands within this (m) of where the light holds it.
const ON_RED_HALT_REACH: f32 = 3.0;
/// (m/s) standing
const ON_RED_STANDING: f32 = 0.3;

impl TrafficSim {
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
                    if dj + c.other_after < -o.tail - 0.3 {
                        continue; // through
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
