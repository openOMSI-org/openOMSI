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
        let mut best = f32::INFINITY;
        let mut equal: Vec<usize> = Vec::new();
        for &n in choices {
            let fill = net.chain_fill(n, group, &density);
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
}
