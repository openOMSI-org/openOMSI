//! The streets somebody would ride a bicycle on.

use super::{Lane, LaneKind, Network};

/// The fastest street a cyclist takes (km/h).
const LIMIT: f32 = 60.0;
/// A piece of way shorter than this, as a junction's are, is judged by where it leads (m).
const SHORT: f32 = 40.0;

/// How many such pieces are looked past.
const PIECES: usize = 3;

/// One lane each way, in town.
fn is_quiet(lane: &Lane) -> bool {
    lane.kind == LaneKind::Street
        && lane.speed_limit_kmh.map_or(true, |v| v <= LIMIT)
        && !lane.no_cars
        && lane.left.is_none()
        && lane.right.is_none()
}

/// Is `lane` a quiet street, or a piece of junction on the way into one?
pub fn on_quiet_way(net: &Network, lane: usize) -> bool {
    leads_to_quiet(net, lane, PIECES)
}

fn leads_to_quiet(net: &Network, lane: usize, pieces: usize) -> bool {
    let l = &net.lanes[lane];
    is_quiet(l)
        && (pieces == 0
            || l.length() >= SHORT
            || l.next.is_empty()
            || l.next.iter().any(|&n| leads_to_quiet(net, n, pieces - 1)))
}

/// Of the ways on `choices`, the quiet ones; all of them where there is none.
pub(super) fn quiet_ways(net: &Network, choices: Vec<usize>) -> Vec<usize> {
    let quiet: Vec<usize> = choices
        .iter()
        .copied()
        .filter(|&n| on_quiet_way(net, n))
        .collect();
    if quiet.is_empty() { choices } else { quiet }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::traffic::LaneBuilder;
    use glam::DVec3;

    #[test]
    fn a_cyclist_turns_away_from_the_avenue() {
        let lane = |len: f32, next: Vec<usize>| {
            let mut l =
                LaneBuilder::arc(DVec3::ZERO, 0.0, len as _, 0.0, 0.0, LaneKind::Street, 3.0);
            l.speed_limit_kmh = Some(50.0);
            l.next = next;
            l
        };
        // two ways over a junction: 0 to the avenue's lane 2, 1 to the side street 3
        let mut net = Network {
            lanes: vec![
                lane(12.0, vec![2]),
                lane(12.0, vec![3]),
                lane(200.0, vec![]),
                lane(200.0, vec![]),
            ],
            ..Default::default()
        };
        net.lanes[2].right = Some(3);
        assert_eq!(quiet_ways(&net, vec![0, 1]), vec![1]);
        assert_eq!(quiet_ways(&net, vec![0]), vec![0], "the only way on");
        assert!(!on_quiet_way(&net, 0), "nobody starts there");
    }
}
