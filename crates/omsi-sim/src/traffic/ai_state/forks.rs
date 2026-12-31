//! Which of the open ways on from a fork a random car takes.

use super::*;

/// A car does not turn back onto a lane it has driven this recently (m): once round the
/// largest roundabouts.
pub(super) const DRIVEN_MEMORY: f32 = 500.0;

impl AiState {
    /// Remember the current lane as driven, on leaving it.
    pub(super) fn note_driven(&mut self, net: &Network) {
        self.driven.push(self.lane);
        let mut left = DRIVEN_MEMORY;
        let kept = self.driven.iter().rev().take_while(|&&l| {
            let keep = left > 0.0;
            left -= net.lanes[l].length();
            keep
        });
        let old = self.driven.len() - kept.count();
        self.driven.drain(..old);
    }

    /// Of `choices`, the ways on not driven lately nor in `plan` already, all of them if there
    /// is no other: a car leaves a roundabout rather than go round again (#5067).
    pub(super) fn not_driven(&self, choices: Vec<usize>, plan: &[usize]) -> Vec<usize> {
        let fresh: Vec<usize> = choices
            .iter()
            .copied()
            .filter(|n| *n != self.lane && !plan.contains(n) && !self.driven.contains(n))
            .collect();
        if fresh.is_empty() { choices } else { fresh }
    }

    /// Of the ways on from a fork, the one whose chain has the fewest of the car's traffic
    /// group for its density (Omsi.exe FUN_0071ee40, 0x71f584..0x71f6c4; see `chain_load`).
    /// Omsi.exe takes the first of them on a tie; here one of them is drawn, or every car on
    /// an empty road goes the same way.
    pub(super) fn least_filled(&mut self, net: &Network, choices: &[usize]) -> usize {
        let pool = self.traffic_pool.as_ref();
        let group = load_group(pool.map(|p| p.0));
        let density = |l: &Lane| match pool {
            Some((p, defaults)) => l.pool_density(defaults, *p),
            None => l.density,
        };
        // (a street's own, not what is left of it for cars to appear in its lane for overtaking:
        // nearly everybody who came in that lane turned off the main road)
        let map_density = |l: &Lane| match pool {
            Some((p, defaults)) => l.pool_density(defaults, *p),
            None => l.map_density(),
        };
        let ways: Vec<(usize, f32)> = choices
            .iter()
            .map(|&n| (n, net.chain_fill(n, group, &density)))
            .collect();
        let streets: Option<Vec<f32>> = choices
            .iter()
            .map(|&n| {
                net.street_after(n)
                    .map(|m| map_density(&net.lanes[m]).max(0.0))
            })
            .collect();
        let dice = || (self.rand() >> 40) as f32 / (1u32 << 24) as f32;
        let mut best = f32::INFINITY;
        let mut equal: Vec<usize> = Vec::new();
        for (n, fill) in worth_taking(ways, streets, dice) {
            if fill < best {
                best = fill;
                equal.clear();
            }
            if fill == best {
                equal.push(n);
            }
        }
        // (not past a stub too short for the link tolerance: its light would be skipped)
        let skips = |n: usize| equal.iter().any(|&m| net.lanes[m].next.contains(&n));
        let ways: Vec<usize> = equal.iter().copied().filter(|&n| !skips(n)).collect();
        match ways[..] {
            [] => equal.first().copied().unwrap_or(choices[0]),
            [n] => n,
            _ => ways[(self.rand() % ways.len() as u64) as usize],
        }
    }
}

#[cfg(test)]
mod tests {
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

    /// A ring of eight arcs (0-7, `radius` m) with an exit (8-11) after every other one, and
    /// a car standing on each exit.
    fn busy_ring(radius: f64) -> Network {
        let arc = radius * 45f64.to_radians();
        let mut lanes = Vec::new();
        let (mut at, mut h) = (DVec3::ZERO, 0.0f64);
        let mut exits = Vec::new();
        for k in 0..8 {
            let l = LaneBuilder::arc(at, h, arc, -radius, 0.0, LaneKind::Street, 3.0);
            at = l.end();
            h -= 45.0;
            if k % 2 == 1 {
                exits.push(LaneBuilder::arc(
                    at,
                    h + 30.0,
                    900.0,
                    0.0,
                    0.0,
                    LaneKind::Street,
                    3.0,
                ));
            }
            lanes.push(l);
        }
        lanes.extend(exits);
        for l in lanes.iter_mut() {
            l.density = 1.0;
        }
        let mut net = Network {
            lanes,
            ..Default::default()
        };
        net.link(1.5);
        net.compute_reach();
        net.refresh_load((8..12).map(|l| (l, 0, Vec::new())));
        net
    }

    #[test]
    fn a_car_leaves_a_roundabout_whose_exits_are_busier_than_the_ring() {
        for radius in [12.0, 30.0, 60.0] {
            let net = busy_ring(radius);
            assert_eq!(net.lanes[1].next.len(), 2);
            for seed in 1..20u64 {
                let mut car = AiState::new((seed % 8) as usize, 0.0, seed, &LAWS);
                car.plan_next(&net);
                while car.lane < 8 {
                    assert!(car.drive(&net, 0.1, None, None));
                    let rounds = car.odometer as f64 / (std::f64::consts::TAU * radius);
                    assert!(
                        rounds < 2.0,
                        "radius {radius}, seed {seed}: still on the ring"
                    );
                }
            }
        }
    }

    #[test]
    fn equal_ways_are_all_taken() {
        let mut net = busy_ring(20.0);
        net.refresh_load(Vec::<(usize, u32, Vec<usize>)>::new());
        let left = (1..101u64)
            .filter(|&seed| {
                AiState::new(1, 0.0, seed * 7919, &LAWS).choose_after(&net, 1, &[]) == Some(8)
            })
            .count();
        assert!((25..75).contains(&left), "{left} of 100 left the ring");
    }

    /// A road (0) into a junction whose two paths (1 straight on, 2 a right turn) lead to
    /// streets of their own (3, 4) with these densities; side roads come into both streets.
    fn two_streets(ahead: f32, side: f32) -> Network {
        let street = |at: DVec3, h: f64, len: f64, radius: f64| {
            LaneBuilder::arc(at, h, len, radius, 0.0, LaneKind::Street, 3.0)
        };
        let road = street(DVec3::ZERO, 0.0, 60.0, 0.0);
        let on = street(road.end(), 0.0, 24.0, 0.0);
        let turn = street(road.end(), 0.0, 12.0 * std::f64::consts::FRAC_PI_2, 12.0);
        let (far, right) = (on.end(), turn.end());
        let mut lanes = vec![
            road,
            on,
            turn,
            street(far, 0.0, 600.0, 0.0),
            street(right, 90.0, 600.0, 0.0),
            // (the other ways into the two streets: each begins a chain of its own)
            LaneBuilder::polyline(
                vec![far - DVec3::new(12.0, 12.0, 0.0), far],
                LaneKind::Street,
                3.0,
            ),
            street(right - DVec3::new(24.0, 0.0, 0.0), 90.0, 24.0, 0.0),
        ];
        for (k, l) in lanes.iter_mut().enumerate() {
            l.source = if matches!(k, 0 | 3 | 4) { 1 } else { 2 };
            l.density = 1.0;
        }
        (lanes[3].density, lanes[4].density) = (ahead, side);
        let mut net = Network {
            lanes,
            ..Default::default()
        };
        net.link(1.5);
        net.compute_reach();
        assert_eq!(net.lanes[0].next, vec![1, 2]);
        assert_eq!(
            (net.street_after(1), net.street_after(2)),
            (Some(3), Some(4))
        );
        net.refresh_load(Vec::<(usize, u32, Vec<usize>)>::new());
        net
    }

    /// How many of 1000 cars, one after the other, turn into the side street.
    fn turn_off(net: &Network) -> usize {
        (1..=1000u64)
            .filter(|&k| {
                let seed = k.wrapping_mul(0x9E37_79B9_7F4A_7C15);
                AiState::new(0, 0.0, seed, &Default::default()).choose_after(net, 0, &[]) == Some(2)
            })
            .count()
    }

    #[test]
    fn a_street_gets_the_traffic_its_density_gives_it() {
        let share = |ahead, side| turn_off(&two_streets(ahead, side));
        let (alike, fifth, hundredth) = (share(1.0, 1.0), share(1.0, 0.2), share(1.0, 0.01));
        assert!((400..600).contains(&alike), "alike: {alike} of 1000");
        assert!((60..200).contains(&fifth), "a fifth: {fifth} of 1000");
        assert!(hundredth < 20, "a hundredth: {hundredth} of 1000");
        assert!(share(0.2, 1.0) > 800, "the side street is the busy one");
        assert_eq!(share(1.0, 0.0), 0, "none");
    }

    /// Straight on is the lane for overtaking of a fast road, where fewer cars are put: that
    /// says nothing about how many drive on along the road.
    #[test]
    fn a_lane_for_overtaking_does_not_send_the_cars_off_the_main_road() {
        let mut net = two_streets(1.0, 1.0);
        net.lanes[3].density *= 0.35;
        net.lanes[3].thinned = 0.35;
        let off = turn_off(&net);
        assert!((400..600).contains(&off), "alike: {off} of 1000");
        net.lanes[4].density = 0.2;
        let off = turn_off(&net);
        assert!((60..200).contains(&off), "a fifth: {off} of 1000");
    }

    /// The streets alike, the emptier way is taken as before.
    #[test]
    fn between_streets_alike_the_emptier_way_is_taken() {
        let mut net = two_streets(0.5, 0.5);
        net.refresh_load(vec![(1usize, 0u32, Vec::new())]);
        assert_eq!(turn_off(&net), 1000);
    }
}
