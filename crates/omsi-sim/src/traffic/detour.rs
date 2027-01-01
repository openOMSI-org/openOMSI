//! A fork whose ways meet again a little further on (a bus bay beside the road, a short
//! path round an island): a car, taxi or lorry takes the shorter way, not the bay (#4632).
//! Before, the way on was the one whose chain had the fewest cars for its density
//! (`AiState::least_filled`), and an empty bay always had the fewest: the traffic pulled
//! into every bay the map let it. The lanes of an approach laid as roads of their own, each
//! with its own light at the crossing, are no detours either: they queue side by side (#5181).

use super::*;

/// How far along each way the ways are looked at for where they meet (m), and through how
/// many lanes.
const LOOK: f32 = 300.0;
const DEPTH: usize = 6;
/// A way longer than another to where they meet by more than this (m) is a detour.
const LONGER: f32 = 1.0;

/// The lanes a vehicle of `[ai_veh_type]` `veh_type` can reach from lane `n`'s start (by
/// the lanes it may use, `Lane::allows`: a shortcut closed to it joins no ways), with the
/// least distance to each one's start (m), over `most` lanes.
fn reach(net: &Network, n: usize, veh_type: i32, most: usize) -> HashMap<usize, f32> {
    // (each lane's visits that no other beats in both distance and depth: a longer way to a
    // lane in fewer lanes still searches further on from it)
    let mut seen: HashMap<usize, Vec<(f32, usize)>> = HashMap::new();
    let mut edge = vec![(n, 0.0f32, 0usize)];
    while let Some((l, d, depth)) = edge.pop() {
        let visits = seen.entry(l).or_default();
        if visits
            .iter()
            .any(|&(hd, hdepth)| hd <= d && hdepth <= depth)
        {
            continue;
        }
        visits.retain(|&(hd, hdepth)| hd < d || hdepth < depth);
        visits.push((d, depth));
        let len = net.lanes[l].length();
        if depth < most && d + len < LOOK {
            for &m in &net.lanes[l].next {
                if net.lanes[m].allows(veh_type) {
                    edge.push((m, d + len, depth + 1));
                }
            }
        }
    }
    seen.into_iter()
        .map(|(l, v)| (l, v.iter().map(|x| x.0).fold(f32::MAX, f32::min)))
        .collect()
}

/// Two lanes of one road side by side (`Lane::left`/`right`): not detours of each other.
fn side_by_side(net: &Network, a: usize, b: usize) -> bool {
    let (la, lb) = (&net.lanes[a], &net.lanes[b]);
    la.left == Some(b) || la.right == Some(b) || lb.left == Some(a) || lb.right == Some(a)
}

/// Does the way of `dist` m from lane `n`'s start to lane `to`'s pass a traffic light?
fn passes_light(
    net: &Network,
    n: usize,
    to: usize,
    dist: f32,
    depth: usize,
    veh_type: i32,
) -> bool {
    let left = dist - net.lanes[n].length();
    if n == to || depth == 0 || left < -0.01 {
        return false;
    }
    let lit = net.lanes[n].traffic_light.is_some();
    net.lanes[n].next.iter().any(|&m| {
        if m == to {
            lit && left < 0.01
        } else {
            net.lanes[m].allows(veh_type)
                && if lit {
                    reach(net, m, veh_type, DEPTH)
                        .get(&to)
                        .is_some_and(|&d| d < left + 0.01)
                } else {
                    passes_light(net, m, to, left, depth - 1, veh_type)
                }
        }
    })
}

/// Of `choices`, the ways on from one lane, those that are not a detour: where two of them
/// meet again within `LOOK`, the one with the longer way there is left out. A road's lanes
/// side by side are not detours of each other, nor are two ways that each pass a light
/// before they meet. At least one way is kept. `veh_type`: the
/// car's `[ai_veh_type]`, whose lanes alone are followed.
pub(super) fn not_detours(net: &Network, choices: Vec<usize>, veh_type: i32) -> Vec<usize> {
    not_detours_over(net, choices, veh_type, DEPTH)
}

/// `not_detours` where the ways are followed over `most` lanes.
pub(super) fn not_detours_over(
    net: &Network,
    choices: Vec<usize>,
    veh_type: i32,
    most: usize,
) -> Vec<usize> {
    if choices.len() < 2 {
        return choices;
    }
    let reached: Vec<HashMap<usize, f32>> = choices
        .iter()
        .map(|&n| reach(net, n, veh_type, most))
        .collect();
    let detour = |a: usize| -> bool {
        (0..choices.len()).any(|b| {
            b != a
                && !side_by_side(net, choices[a], choices[b])
                && reached[a]
                    .iter()
                    .filter(|(l, _)| **l != choices[a] && **l != choices[b])
                    .filter_map(|(l, &da)| reached[b].get(l).map(|&db| (da, db, *l)))
                    // (the nearest meeting point; of two as near, the lower lane number - not
                    // the map's order, which differs from run to run)
                    .min_by(|x, y| (x.0 + x.1).total_cmp(&(y.0 + y.1)).then(x.2.cmp(&y.2)))
                    .is_some_and(|(da, db, l)| {
                        da > db + LONGER
                            && !(passes_light(net, choices[a], l, da, DEPTH, veh_type)
                                && passes_light(net, choices[b], l, db, DEPTH, veh_type))
                    })
        })
    };
    let kept: Vec<usize> = (0..choices.len())
        .filter(|&a| !detour(a))
        .map(|a| choices[a])
        .collect();
    if kept.is_empty() { choices } else { kept }
}

#[cfg(test)]
mod tests {
    use crate::ai_traffic::laws::TrafficLaws;

    use super::*;

    const LAWS: TrafficLaws = TrafficLaws {
        let_bus_out: false,
        turn_on_red: false,
        all_way_stop: false,
        default_speed_limit_kmh: 50.0,
        speeding_tolerance_kmh: 0.0,
        speeding_tolerance_percentage: 0.0,
        uncapped: true,
    };

    fn street(a: DVec3, heading: f64, length: f64) -> Lane {
        LaneBuilder::arc(a, heading, length, 0.0, 0.0, LaneKind::Street, 3.0)
    }

    /// A road north with a bay beside it: 0 the road up to the fork, 1 the road past the
    /// stop, 2-4 the bay (out, along, back in), 5 the road on after they meet.
    fn road_with_bay() -> Network {
        // (the bay 5.8 m out to the right: 43 m along it against 40 m on the road)
        let out = 10.0 / 30f64.to_radians().cos();
        let lanes = vec![
            street(DVec3::ZERO, 0.0, 100.0),
            street(DVec3::new(0.0, 100.0, 0.0), 0.0, 40.0),
            street(DVec3::new(0.0, 100.0, 0.0), 30.0, out),
            street(DVec3::new(5.8, 110.0, 0.0), 0.0, 20.0),
            street(DVec3::new(5.8, 130.0, 0.0), -30.0, out),
            street(DVec3::new(0.0, 140.0, 0.0), 0.0, 200.0),
        ];
        let mut net = Network {
            lanes,
            ..Default::default()
        };
        net.lanes[0].next = vec![1, 2];
        net.lanes[1].next = vec![5];
        net.lanes[2].next = vec![3];
        net.lanes[3].next = vec![4];
        net.lanes[4].next = vec![5];
        net
    }

    #[test]
    fn the_bay_is_a_detour_and_the_road_is_not() {
        let net = road_with_bay();
        assert_eq!(not_detours(&net, vec![1, 2], 0), vec![1]);
        assert_eq!(not_detours(&net, vec![2, 1], 0), vec![1]);
        assert_eq!(not_detours(&net, vec![2], 0), vec![2]);
    }

    #[test]
    fn a_road_lane_beside_is_no_detour() {
        let mut net = road_with_bay();
        net.lanes[1].right = Some(2);
        assert_eq!(not_detours(&net, vec![1, 2], 0), vec![1, 2]);
    }

    /// An approach laid as in #5181: 0 the road, 1-2 the left lane and 3 the middle one (roads
    /// of their own), 4 the turn from the left lane, 5 the turn and 6 the way straight on from
    /// the middle one, 7 the road both turns lead into. The left lane is the longer way there.
    fn two_lanes_to_a_junction() -> Network {
        let turn = |at: DVec3, r: f64| {
            let quarter = r * std::f64::consts::FRAC_PI_2;
            LaneBuilder::arc(at, 0.0, quarter, -r, 0.0, LaneKind::Street, 3.0)
        };
        let mut net = Network {
            lanes: vec![
                street(DVec3::ZERO, 0.0, 100.0),
                street(DVec3::new(0.0, 100.0, 0.0), -30.0, 7.0),
                street(DVec3::new(-3.5, 106.0, 0.0), 0.0, 44.0),
                street(DVec3::new(0.0, 100.0, 0.0), 0.0, 45.0),
                turn(DVec3::new(-3.5, 150.0, 0.0), 12.0),
                turn(DVec3::new(0.0, 145.0, 0.0), 12.0),
                street(DVec3::new(0.0, 145.0, 0.0), 0.0, 700.0),
                street(DVec3::new(-15.5, 160.0, 0.0), -90.0, 700.0),
            ],
            ..Default::default()
        };
        for (l, next) in [
            (0, vec![1, 3]),
            (1, vec![2]),
            (2, vec![4]),
            (3, vec![5, 6]),
            (4, vec![7]),
            (5, vec![7]),
        ] {
            net.lanes[l].next = next;
        }
        for l in net.lanes.iter_mut() {
            l.density = 1.0;
        }
        net
    }

    #[test]
    fn the_lanes_of_an_approach_with_lights_are_no_detours() {
        let mut net = two_lanes_to_a_junction();
        assert_eq!(not_detours(&net, vec![1, 3], 0), vec![3], "no lights");
        net.lanes[4].traffic_light = Some((0, 7));
        assert_eq!(not_detours(&net, vec![1, 3], 0), vec![3], "one light");
        net.lanes[5].traffic_light = Some((0, 6));
        net.lanes[6].traffic_light = Some((0, 6));
        assert_eq!(not_detours(&net, vec![1, 3], 0), vec![1, 3]);

        // the cars of a queue use both lanes
        net.link(0.0);
        for (l, next) in two_lanes_to_a_junction().lanes.iter().enumerate() {
            net.lanes[l].next = next.next.clone();
        }
        net.compute_reach();
        let mut taken = [0; 2];
        let mut cars: Vec<(usize, u32, Vec<usize>)> = Vec::new();
        for seed in 1..9u64 {
            net.refresh_load(cars.iter().cloned());
            match AiState::new(0, 0.0, seed, &LAWS).choose_after(&net, 0, &[]) {
                Some(1) => {
                    taken[0] += 1;
                    cars.push((2, 0, Vec::new()));
                }
                Some(3) => {
                    taken[1] += 1;
                    cars.push((3, 0, Vec::new()));
                }
                other => panic!("{other:?}"),
            }
        }
        assert!(taken.iter().all(|&n| n > 0), "{taken:?}");
    }

    #[test]
    fn ways_that_part_for_good_are_both_kept() {
        let mut net = road_with_bay();
        // the bay leads off somewhere else instead
        net.lanes[4].next = vec![];
        assert_eq!(not_detours(&net, vec![1, 2], 0), vec![1, 2]);
    }

    /// The bay's way back onto the road is closed to cars (a bus-only link) and it leads off
    /// elsewhere too: for a car the two ways part, both are kept; a vehicle that may use every lane (-1) rejoins.
    #[test]
    fn a_link_closed_to_the_car_joins_no_ways() {
        let mut net = road_with_bay();
        net.lanes[4].no_cars = true;
        net.lanes[4].rule_bus = true;
        net.lanes
            .push(street(DVec3::new(5.8, 130.0, 0.0), 30.0, 50.0));
        net.lanes[3].next = vec![4, 6];
        assert_eq!(not_detours(&net, vec![1, 2], 0), vec![1, 2]);
        assert_eq!(not_detours(&net, vec![1, 2], -1), vec![1]);
    }

    /// A lane first reached by many short lanes (at the depth limit) and then by a longer
    /// way of fewer lanes is searched on from the second visit: the bay's meeting with the
    /// road is still found.
    #[test]
    fn a_lane_reached_again_in_fewer_lanes_is_searched_on() {
        let mut net = road_with_bay();
        // 6-10: five short lanes from the bay's start to its middle (lane 3 at depth 6),
        // 11: one 10 m lane there (lane 3 at depth 2)
        for k in 0..5 {
            net.lanes.push(street(
                DVec3::new(5.8, 109.0 + k as f64 * 0.2, 0.0),
                0.0,
                0.5,
            ));
            let me = net.lanes.len() - 1;
            net.lanes[me].next = vec![if k < 4 { me + 1 } else { 3 }];
        }
        net.lanes
            .push(street(DVec3::new(5.8, 100.0, 0.0), 0.0, 10.0));
        net.lanes[11].next = vec![3];
        // (the short lanes searched first: the last pushed is taken first)
        net.lanes[2].next = vec![11, 6];
        assert_eq!(not_detours(&net, vec![1, 2], 0), vec![1]);
    }
}
