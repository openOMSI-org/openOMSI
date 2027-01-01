//! Which of the open ways on from a fork a random car takes.

use super::*;

/// A car does not turn back onto a lane it has driven this recently (m): once round the
/// largest roundabouts.
pub(super) const DRIVEN_MEMORY: f32 = 500.0;

/// Of the cars that could turn back at a junction, one in this many may.
pub(super) const TURNS_BACK: u64 = 20;
/// How far down a way (m) it is looked at beside which road it runs, and how near that road is.
const BACK_LOOK: f32 = 30.0;
const BACK_NEAR: f64 = 15.0;
/// The lanes of a ring followed from an exit on.
const RING_DEPTH: u32 = 12;

/// Keep the `choices` that are `good`, all of them if none is.
pub(super) fn prefer(choices: &mut Vec<usize>, good: impl Fn(usize) -> bool) {
    if choices.iter().any(|&n| good(n)) {
        choices.retain(|&n| good(n));
    }
}

/// Does lane `n` lead back beside one of the lanes `came`, against it?
fn runs_back(net: &Network, came: &[usize], n: usize) -> bool {
    let (mut at, mut left) = (n, BACK_LOOK);
    while let Some(&m) = net.lanes[at].next.first()
        && net.lanes[at].length() < left
    {
        left -= net.lanes[at].length();
        at = m;
    }
    let (p, h) = net.lanes[at].at(left.min(net.lanes[at].length()));
    came.iter().map(|&c| &net.lanes[c]).any(|c| {
        !c.ring
            && c.nearest_point(p)
                .is_some_and(|(s, d)| d < BACK_NEAR && wrap_deg(c.at(s).1 - h).abs() > 150.0)
    })
}

/// Does every way on over lane `n` lead back, round the rest of a ring too?
fn turns_back(
    net: &Network,
    open: &dyn Fn(usize, usize) -> bool,
    came: &[usize],
    n: usize,
    depth: u32,
) -> bool {
    let l = &net.lanes[n];
    came.contains(&n)
        || !l.ring && runs_back(net, came, n)
        || l.ring
            && depth > 0
            && !l.next.is_empty()
            && (l.next.iter()).all(|&m| !open(n, m) || turns_back(net, open, came, m, depth - 1))
}

impl AiState {
    /// Of `choices`, the ways on that do not turn back where the car came from; none if that
    /// leaves nothing out or nothing over.
    pub(super) fn ways_on(
        &self,
        net: &Network,
        choices: &[usize],
        plan: &[usize],
        open: &dyn Fn(usize, usize) -> bool,
    ) -> Vec<usize> {
        if choices.len() < 2 {
            return Vec::new();
        }
        let mut came = self.driven.clone();
        came.push(self.lane);
        came.extend_from_slice(plan);
        let on: Vec<usize> = (choices.iter().copied())
            .filter(|&n| !turns_back(net, open, &came, n, RING_DEPTH))
            .collect();
        if on.len() < choices.len() {
            on
        } else {
            Vec::new()
        }
    }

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

    /// A roundabout of four arms: ring 0-7, roads in 8-11 and round to it 12-15, round from
    /// it 16-19 and roads out 20-23. The arm of 8 is the one of 23.
    fn four_arms(radius: f64) -> Network {
        let street = |a, h, len, r| LaneBuilder::arc(a, h, len, r, 0.0, LaneKind::Street, 3.0);
        let dir = |h: f64| DVec3::new(h.to_radians().sin(), h.to_radians().cos(), 0.0);
        let (arc, turn) = (45f64.to_radians(), 5.0 * 90f64.to_radians());
        let (mut at, mut h) = (DVec3::new(radius, 0.0, 0.0), 0.0f64);
        let mut parts: [Vec<Lane>; 5] = Default::default();
        for k in 0..8 {
            let l = street(at, h, radius * arc, -radius);
            if k % 2 == 0 {
                let bend = at - (dir(h - 90.0) + dir(h)) * 5.0;
                parts[1].push(street(bend - dir(h - 90.0) * 300.0, h - 90.0, 300.0, 0.0));
                parts[2].push(street(bend, h - 90.0, turn, 5.0));
            }
            (at, h) = (l.end(), h - 45.0);
            if k % 2 == 1 {
                let bend = street(at, h, turn, 5.0);
                parts[4].push(street(bend.end(), h + 90.0, 600.0, 0.0));
                parts[3].push(bend);
            }
            parts[0].push(l);
        }
        let mut lanes = parts.concat();
        for l in lanes.iter_mut() {
            l.density = 1.0;
        }
        let mut net = Network {
            lanes,
            ..Default::default()
        };
        net.link(1.5);
        assert!(net.lanes[..8].iter().all(|l| l.ring));
        // (the way out of an arm starts where the way in ends)
        for l in &mut net.lanes[12..16] {
            l.next.retain(|&n| n < 8);
        }
        net.compute_reach();
        net
    }

    #[test]
    fn a_car_seldom_turns_back_at_a_roundabout_and_never_goes_round_twice() {
        for radius in [8.0, 15.0, 28.0] {
            let net = four_arms(radius);
            let mut left = [0; 4];
            for seed in 1..401u64 {
                let mut car = AiState::new(8, 200.0, seed * 7919, &LAWS);
                car.plan_next(&net);
                while car.lane >= 8 {
                    assert!(car.drive(&net, 0.1, None, None));
                }
                let start = car.odometer as f64;
                while car.lane < 20 {
                    assert!(car.drive(&net, 0.1, None, None));
                    let rounds = (car.odometer as f64 - start) / (std::f64::consts::TAU * radius);
                    assert!(
                        car.lane >= 8 || rounds < 1.1,
                        "radius {radius}, seed {seed}: {rounds} rounds"
                    );
                }
                left[car.lane - 20] += 1;
            }
            // (the arm it came by is the last it passes)
            assert!(left[3] < 30, "radius {radius}: {left:?}");
            assert!(
                left[..3].iter().all(|&n| n > 60),
                "radius {radius}: {left:?}"
            );
        }
    }
}
