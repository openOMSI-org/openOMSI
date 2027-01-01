use super::COURTESY_WAIT;
use crate::traffic::{Crossing, Network};

/// `COURTESY_WAIT` (s) for a car at its own green whose lane weaves with a stream without a
/// light: the green is over long before the other.
const GREEN_WAIT: f32 = 4.0;

/// Has a car on `lane` stood at its line for so long (s) that those on `other` let it in at `c`?
pub(super) fn waits_long(
    wait: f32,
    net: &Network,
    c: &Crossing,
    lane: usize,
    other: usize,
) -> bool {
    wait > COURTESY_WAIT || wait > GREEN_WAIT && weaves_at_light(net, c, lane, other)
}

/// Does `lane`, which has a light, weave at `c` with `other`, which has none?
pub(super) fn weaves_at_light(net: &Network, c: &Crossing, lane: usize, other: usize) -> bool {
    let lit = |l: usize| {
        let mut here = net.prev[l].iter().chain([&l]);
        here.any(|&l| net.lanes[l].traffic_light.is_some())
    };
    c.weaves && lit(lane) && !lit(other)
}

/// A driver who has waited beyond the courtesy threshold may be let into a slow queue,
/// including when already inside a junction. A queued follower is not a waiter in its own
/// right; a car already admitted on courtesy keeps that status while it holds its claim.
pub(super) fn is_long_waiter(queued: bool, wait: f32, courtesy: bool, committed: bool) -> bool {
    (!queued && wait > COURTESY_WAIT) || (courtesy && committed)
}

/// A long-waiting car already inside a junction may take a safe gap in a slow queue,
/// even when the crossing is part of a ring. At the entry, ring traffic keeps priority.
pub(super) fn long_waiter_may_be_let_in(long_waiter: bool, ring_entry: bool, inside: bool) -> bool {
    long_waiter && (!ring_entry || inside)
}

/// A stopped queue on the ring keeps priority over traffic entering it, but must not
/// indefinitely hold a vehicle already inside the junction: that vehicle is judged by
/// the ordinary arrival/gap rules (and still yields to traffic physically in its path).
pub(super) fn ring_queue_blocks(
    ring_lane: bool,
    approach_ring: bool,
    speed: f32,
    distance: f32,
    inside: bool,
    long_waiter: bool,
) -> bool {
    ring_lane
        && !approach_ring
        && speed < 0.3
        && distance < 10.0
        && !long_waiter_may_be_let_in(long_waiter, true, inside)
}

/// Both drivers must agree on a courtesy gap. A driver who has already
/// waited a turn stops offering new gaps, but honours a car already admitted.
pub(super) fn offers_gap(wait: f32, taking_turn: bool, admitted: bool) -> bool {
    admitted || (!taking_turn && wait < COURTESY_WAIT)
}
