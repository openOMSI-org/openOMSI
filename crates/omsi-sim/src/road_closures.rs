//! Roads closed for works (#5336), from the map's `closures.txt` (docs/FORMATS.md): which
//! lanes nobody drives on, the way round that the timetable's trips take instead, the stops
//! nobody calls at, and where the barriers stand. In force by the map's date.

use crate::timetable_run::Step;
use crate::traffic::{Lane, LaneKey, Network};
use glam::DVec3;
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// A stretch of road in one direction, and the way round it: from a lane trips drive on
/// before it to one they drive on after it (empty: none is given, and trips drive through).
#[derive(Debug, Clone, Default, PartialEq)]
struct Stretch {
    road: Vec<LaneKey>,
    round: Vec<(LaneKey, f64)>,
}

#[derive(Debug, Clone, Default, PartialEq)]
struct Closure {
    name: String,
    stretches: Vec<Stretch>,
    stops: Vec<String>,
}

/// The closures in force.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RoadClosures {
    all: Vec<Closure>,
    closed: HashSet<LaneKey>,
}

/// Where a barrier stands across a lane.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Barrier {
    pub at: DVec3,
    /// Along the road (degrees, clockwise from north).
    pub heading: f32,
    pub width: f32,
}

/// So far behind the ends of the closed road (m) the barriers stand.
const INSIDE: f32 = 2.0;

/// How many steps beyond `road` a way round may leave out (a junction path at each end).
const EXTRA_STEPS: usize = 2;

impl RoadClosures {
    /// The map's closures of `date` (yyyymmdd); `tiles`: as the timetable's files count them.
    pub fn load(map_dir: &Path, date: i32, tiles: &[(i32, i32)]) -> RoadClosures {
        let file = omsi_cfg::resolve_path(map_dir, "closures.txt");
        if !omsi_cfg::vfs::is_file(&file) {
            return RoadClosures::default();
        }
        let cfg = match omsi_cfg::CfgFile::read(&file) {
            Ok(c) => c,
            Err(e) => {
                log::warn!("road closures: {e}");
                return RoadClosures::default();
            }
        };
        let track = |name: &str| -> Vec<(LaneKey, f64)> {
            let name = name.trim();
            let path = omsi_cfg::resolve_path(map_dir, &format!("TTData/{name}.ttr"));
            match omsi_timetable::Track::load(&path) {
                Ok(t) => lanes_of(&t, tiles),
                Err(e) => {
                    log::warn!("road closures: {e}");
                    Vec::new()
                }
            }
        };
        let c = Self::read(&cfg, date, track);
        for x in &c.all {
            log::info!(
                "road closures: {} ({} stretches of road, {} stops)",
                x.name,
                x.stretches.len(),
                x.stops.len()
            );
        }
        c
    }

    fn read(
        cfg: &omsi_cfg::CfgFile,
        date: i32,
        track: impl Fn(&str) -> Vec<(LaneKey, f64)>,
    ) -> RoadClosures {
        let mut all: Vec<Closure> = Vec::new();
        // (of the closure being read: in force, or passed over)
        let mut on = false;
        let mut r = cfg.reader();
        while let Some(k) = r.next_keyword() {
            let key = k.to_ascii_lowercase();
            if key == "closure" {
                let name = r.str().trim().to_string();
                let (from, to) = (r.i32(), r.i32());
                on = (from <= 0 || date >= from) && (to <= 0 || date <= to);
                if on {
                    all.push(Closure {
                        name,
                        ..Default::default()
                    });
                }
                continue;
            }
            let Some(c) = all.last_mut().filter(|_| on) else {
                continue;
            };
            match key.as_str() {
                "road" => c.stretches.push(Stretch {
                    road: track(r.str()).into_iter().map(|l| l.0).collect(),
                    round: Vec::new(),
                }),
                "way_round" => {
                    let round = track(r.str());
                    if let Some(s) = c.stretches.last_mut() {
                        s.round = round;
                    }
                }
                "closed_stop" => c.stops.push(r.str().trim().to_string()),
                _ => {}
            }
        }
        let roads = all.iter().flat_map(|c| &c.stretches).flat_map(|s| &s.road);
        let closed = roads.copied().collect();
        RoadClosures { all, closed }
    }

    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    /// Take the closed lanes out of the traffic, before they are linked into a network.
    pub fn mark(&self, lanes: &mut [Lane]) {
        if self.closed.is_empty() {
            return;
        }
        let closed = |l: &&mut Lane| l.key.is_some_and(|k| self.closed.contains(&k));
        for l in lanes.iter_mut().filter(closed) {
            l.closed = true;
            l.no_cars = true;
            l.rule_bus = false;
            l.rule_trucks = false;
            l.density = 0.0;
            l.group_density.clear();
        }
    }

    /// The closure that shuts the stop of this name, by its own name.
    pub fn stop(&self, name: &str) -> Option<&str> {
        let shut = |c: &&Closure| c.stops.iter().any(|s| s.eq_ignore_ascii_case(name.trim()));
        self.all.iter().find(shut).map(|c| c.name.as_str())
    }

    /// A trip's `steps` led round the closed roads. With each step goes its number in the
    /// trip as the map has it (none for those of a way round).
    pub(crate) fn led_round(&self, steps: Vec<Step>) -> Vec<(Step, Option<usize>)> {
        let mut out: Vec<(Step, Option<usize>)> = steps
            .into_iter()
            .enumerate()
            .map(|(i, s)| (s, Some(i)))
            .collect();
        let mut from = 0;
        while let Some(i) = (from..out.len()).find(|&i| self.shut(&out[i].0)) {
            let at = |k: usize| out[k].0.key;
            // (of the ways round that leave the trip before this place and come back to it
            // after, the one that leaves out least)
            let best = (self.all.iter().flat_map(|c| &c.stretches))
                .filter(|s| s.round.len() > 1 && at(i).is_some_and(|k| s.road.contains(&k)))
                .filter_map(|s| {
                    let (first, last) = (s.round.first()?.0, s.round.last()?.0);
                    let a = (from..i).rev().find(|&k| at(k) == Some(first))?;
                    let b = (i + 1..out.len()).find(|&k| at(k) == Some(last))?;
                    let skipped = &out[a + 1..b];
                    let extra = skipped
                        .iter()
                        .filter(|x| !x.0.key.is_some_and(|k| s.road.contains(&k)))
                        .count();
                    (skipped.len() <= s.road.len() + EXTRA_STEPS && extra <= EXTRA_STEPS)
                        .then_some((a, b, s))
                })
                .min_by_key(|(a, b, _)| b - a);
            let Some((a, b, s)) = best else {
                from = i + 1;
                continue;
            };
            let leg = out[a].0.leg;
            let inner = &s.round[1..s.round.len() - 1];
            let round: Vec<_> = inner
                .iter()
                .map(|&(key, length)| {
                    let key = Some(key);
                    (Step { key, leg, length }, None)
                })
                .collect();
            from = a + 1 + round.len();
            out.splice(a + 1..b, round);
        }
        out
    }

    fn shut(&self, s: &Step) -> bool {
        s.key.is_some_and(|k| self.closed.contains(&k))
    }

    /// The barriers at both ends of every closed stretch whose lanes `net` has.
    pub fn barriers(&self, net: &Network) -> Vec<Barrier> {
        let lanes = |k: &LaneKey| net.by_key.get(k).map(Vec::as_slice).unwrap_or_default();
        // (of a two-way path the direction that leads on to the next one)
        let gap = |a: usize, b: usize| net.lanes[a].end().distance(net.lanes[b].start());
        let pick = |own: &LaneKey, other: Option<&LaneKey>, ahead: bool| {
            let far = |l: usize| {
                let others = other.map(lanes).unwrap_or_default().iter();
                let gaps = others.map(|&o| if ahead { gap(l, o) } else { gap(o, l) });
                gaps.fold(f64::MAX, f64::min)
            };
            lanes(own)
                .iter()
                .copied()
                .min_by(|a, b| far(*a).total_cmp(&far(*b)))
        };
        let mut out = Vec::new();
        for s in self.all.iter().flat_map(|c| &c.stretches) {
            let n = s.road.len();
            let ends = [
                (s.road.first(), s.road.get(1), true),
                (
                    s.road.last(),
                    n.checked_sub(2).and_then(|k| s.road.get(k)),
                    false,
                ),
            ];
            for (own, other, start) in ends {
                let Some(l) = own.and_then(|k| pick(k, other, start)) else {
                    continue;
                };
                let lane = &net.lanes[l];
                let inside = INSIDE.min(lane.length() * 0.5);
                let place = if start {
                    inside
                } else {
                    lane.length() - inside
                };
                let (at, heading) = lane.at(place);
                out.push(Barrier {
                    at,
                    heading,
                    width: lane.width.max(2.5),
                });
            }
        }
        out
    }
}

/// The lanes of a track, each with its length (m).
fn lanes_of(t: &omsi_timetable::Track, tiles: &[(i32, i32)]) -> Vec<(LaneKey, f64)> {
    let entries = t.entries.iter().filter(|e| e.values.len() >= 5);
    entries
        .filter_map(|e| {
            let key = LaneKey {
                tile: *tiles.get(e.values[2] as usize)?,
                id: e.values[0] as i64,
                path: e.values[1] as u16,
            };
            Some((key, e.values[4]))
        })
        .collect()
}

/// The closed stops of a timetable: the stop's object and the closure's name.
pub(crate) fn closed_stops(
    c: &RoadClosures,
    data: &omsi_timetable::TimetableData,
) -> HashMap<i64, String> {
    if c.is_empty() {
        return HashMap::new();
    }
    let own = data
        .bus_stops
        .iter()
        .map(|b| (b.object_id, b.name.as_str()));
    // (the trip files name their stations too)
    let in_trips = data.trips.iter().flat_map(|t| &t.stations_legacy);
    let named =
        in_trips.filter_map(|s| Some((s.first()?.trim().parse().ok()?, s.get(2)?.as_str())));
    own.chain(named)
        .filter_map(|(id, name)| Some((id, c.stop(name)?.to_string())))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::traffic::{LaneBuilder, LaneKind};

    fn key(id: i64) -> LaneKey {
        LaneKey {
            tile: (0, 0),
            id,
            path: 0,
        }
    }

    /// Main street 1-2-3-4-5 with 3 closed; round it by 12 and 13, back by 14.
    fn works(date: i32) -> RoadClosures {
        let text = "[closure]\nMain Street\n20240301\n20240430\n\
            [road]\nmain\n[way_round]\nround\n[road]\nmain back\n[way_round]\nround back\n\
            [closed_stop]\nTown Hall\n\n[closure]\nOld\n0\n20200101\n[closed_stop]\nMarket\n";
        let cfg = omsi_cfg::CfgFile::from_str("closures.txt", text);
        let track = |name: &str| -> Vec<(LaneKey, f64)> {
            let ids: &[i64] = match name.trim() {
                "round" => &[2, 12, 13, 4],
                "round back" => &[4, 14, 2],
                _ => &[3],
            };
            ids.iter().map(|&i| (key(i), 50.0)).collect()
        };
        RoadClosures::read(&cfg, date, track)
    }

    fn trip(ids: &[i64]) -> Vec<Step> {
        let step = |(leg, &id): (usize, &i64)| Step {
            key: Some(key(id)),
            leg: leg / 3,
            length: 50.0,
        };
        ids.iter().enumerate().map(step).collect()
    }

    fn driven(c: &RoadClosures, ids: &[i64]) -> Vec<i64> {
        let steps = c.led_round(trip(ids));
        steps.iter().map(|s| s.0.key.unwrap().id).collect()
    }

    #[test]
    fn trips_go_round_in_both_directions() {
        let c = works(20240315);
        assert_eq!(driven(&c, &[1, 2, 3, 4, 5]), [1, 2, 12, 13, 4, 5]);
        assert_eq!(driven(&c, &[5, 4, 3, 2, 1]), [5, 4, 14, 2, 1]);
        // there and back in one trip
        assert_eq!(
            driven(&c, &[2, 3, 4, 5, 4, 3, 2]),
            [2, 12, 13, 4, 5, 4, 14, 2]
        );
        // it begins in the works, and one that has nothing to do with them
        assert_eq!(driven(&c, &[3, 4, 5]), [3, 4, 5]);
        assert_eq!(driven(&c, &[1, 2, 7]), [1, 2, 7]);
    }

    #[test]
    fn a_way_round_does_not_drop_a_long_stretch_outside_the_closed_road() {
        let c = works(20240315);
        assert_eq!(driven(&c, &[2, 7, 8, 9, 3, 4]), [2, 7, 8, 9, 3, 4]);
        assert_eq!(driven(&c, &[2, 3, 7, 8, 9, 4]), [2, 3, 7, 8, 9, 4]);
        // a junction path at either end of the closed road is still led round
        assert_eq!(driven(&c, &[2, 10, 3, 11, 4]), [2, 12, 13, 4]);
    }

    #[test]
    fn the_steps_keep_their_numbers_and_legs() {
        let steps = works(20240315).led_round(trip(&[1, 2, 3, 4, 5]));
        let numbers: Vec<_> = steps.iter().map(|s| (s.1, s.0.leg)).collect();
        let round = (None, 0);
        let end = [(Some(3), 1), (Some(4), 1)];
        assert_eq!(numbers[..4], [(Some(0), 0), (Some(1), 0), round, round]);
        assert_eq!(numbers[4..], end);
    }

    #[test]
    fn a_closure_has_its_days() {
        let c = works(20240315);
        assert_eq!(c.stop(" town hall"), Some("Main Street"));
        assert_eq!(c.stop("Market"), None);
        assert!(works(20240501).is_empty());
        assert_eq!(driven(&works(20240501), &[2, 3, 4]), [2, 3, 4]);
    }

    #[test]
    fn closed_lanes_are_marked_and_have_barriers_at_their_ends() {
        let lane = |id: i64, y: f64| {
            let p = |y: f64| DVec3::new(0.0, y, 1.0);
            let mut l = LaneBuilder::polyline(vec![p(y), p(y + 50.0)], LaneKind::Street, 3.0);
            l.key = Some(key(id));
            l
        };
        let mut lanes = vec![lane(2, 0.0), lane(3, 50.0), lane(4, 100.0)];
        let mut c = works(20240315);
        c.all[0].stretches.truncate(1);
        c.mark(&mut lanes);
        let closed: Vec<bool> = lanes.iter().map(|l| l.closed).collect();
        assert_eq!(closed, [false, true, false]);
        assert!((0..4).all(|kind| !lanes[1].allows(kind)) && lanes[1].allows(-1));
        let mut net = Network {
            lanes,
            ..Default::default()
        };
        net.link(1.5);
        let at: Vec<f64> = c.barriers(&net).iter().map(|b| b.at.y).collect();
        assert!((at[0] - 52.0).abs() < 1e-3 && (at[1] - 98.0).abs() < 1e-3);
    }
}
