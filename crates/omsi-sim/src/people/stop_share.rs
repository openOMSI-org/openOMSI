//! The people there may be at once (`max_people`) shared out among the stops near the player.
//! Omsi.exe fills its stops in the order of its list until its people run out: round a bus
//! station, where more are asked for than there are, the first stops stood full and the others
//! empty, whichever the player drove to (#4935). Short of people, each stop gets its part of
//! what it asks for, and one filled past its part gives somebody nobody sees to one short of
//! it. Omsi.exe does the same later: those left behind at a stop are let go once it is out of
//! range (0x61bf30, 0x6268c8), and the next stops take them (0x61bdf4). On a LAN nobody goes
//! whom any player is near.

use super::*;

/// Nearer than this to a player nobody waiting is taken away, even behind their back.
const TAKE_AWAY_FROM: f64 = 60.0;

/// A stop near a player, for the sharing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Asks {
    pub id: i64,
    /// To the nearest player (m).
    pub distance: f64,
    pub count: usize,
    pub want: usize,
}

/// How many people each stop is to have when there are `room` for all of them: what it asks
/// for, or its part of that when they ask for more; the odd ones go to the nearest stops.
pub(super) fn fair_shares(stops: &[Asks], room: usize) -> HashMap<i64, usize> {
    let asked: usize = stops.iter().map(|s| s.want).sum();
    if asked <= room {
        return stops.iter().map(|s| (s.id, s.want)).collect();
    }
    let mut near: Vec<&Asks> = stops.iter().collect();
    near.sort_by(|a, b| a.distance.total_cmp(&b.distance).then(a.id.cmp(&b.id)));
    let part = |s: &Asks| s.want * room / asked;
    let mut odd = room - near.iter().map(|s| part(s)).sum::<usize>();
    near.into_iter()
        .map(|s| {
            let mut n = part(s);
            if odd > 0 && n < s.want {
                odd -= 1;
                n += 1;
            }
            (s.id, n)
        })
        .collect()
}

impl PeopleSim {
    /// The shares of the stops near the players now, and the order to fill them in: the next
    /// stops of the player's trip (waiting places shared with a neighbour stop would go to
    /// that one, #5221), then the emptiest for its share, the nearest of those.
    pub(super) fn share_stops(&self, stops: &mut [Asks]) -> HashMap<i64, usize> {
        let limit = bounded_people_limit(self.max_people);
        let used = self.pool_used();
        let missing: usize = stops.iter().map(|s| s.want.saturating_sub(s.count)).sum();
        let shares = if missing <= limit.saturating_sub(used) {
            fair_shares(stops, usize::MAX)
        } else {
            let ids: HashSet<i64> = stops.iter().map(|s| s.id).collect();
            // everybody but the stops' own and those out walking who can be taken for them
            let others = self
                .people
                .iter()
                .filter(|p| p.puppet.is_none() && !p.remote && !self.free_for_a_stop(p))
                .filter(|p| {
                    !matches!(&p.state, State::Pax(x) if x.stop.is_some_and(|s| ids.contains(&s)))
                })
                .count();
            fair_shares(stops, limit.saturating_sub(others))
        };
        let filled = |s: &Asks| s.count as f64 / shares[&s.id].max(1) as f64;
        let mut ahead: HashMap<i64, usize> = HashMap::new();
        if let Some((trip, next, _)) = &self.duty {
            for (k, stop) in trip.stops.iter().skip(*next).take(10).enumerate() {
                ahead.entry(stop.0).or_insert(k);
            }
        }
        let turn = |s: &Asks| ahead.get(&s.id).copied().unwrap_or(usize::MAX);
        stops.sort_by(|a, b| {
            turn(a)
                .cmp(&turn(b))
                .then(filled(a).total_cmp(&filled(b)))
                .then(a.distance.total_cmp(&b.distance))
                .then(a.id.cmp(&b.id))
        });
        shares
    }

    /// Room for one more waiting person, if need be by taking somebody out of sight from the
    /// stop furthest past its share. `counts`: who belongs to each stop.
    pub(super) fn room_at_stop(
        &mut self,
        shares: &HashMap<i64, usize>,
        counts: &mut HashMap<i64, usize>,
    ) -> bool {
        if self.pool_room() {
            return true;
        }
        let over = |s: &i64| {
            let have = counts.get(s).copied().unwrap_or(0);
            have.saturating_sub(*shares.get(s)?).checked_sub(1)
        };
        let taken = (0..self.people.len())
            .filter_map(|i| {
                let p = &self.people[i];
                let State::Pax(x) = &p.state else {
                    return None;
                };
                let waits = p.puppet.is_none()
                    && !p.remote
                    && p.place == Place::Ground
                    && x.inside.is_none()
                    && x.bus.is_none()
                    && matches!(x.task, Task::WaitingForBus | Task::WalkingToBusstop);
                if !waits
                    || self.seen(p.position)
                    || !self.far_from_players(p.position, TAKE_AWAY_FROM)
                    || self.near_a_lan_player(p.position)
                    || self.put_out(p.id)
                {
                    return None;
                }
                let stop = x.stop?;
                Some((over(&stop)?, p.id, stop, i))
            })
            .max();
        let Some((_, _, stop, i)) = taken else {
            return false;
        };
        self.release(i);
        let p = self.people.swap_remove(i);
        self.retire(&p);
        if self.demand.on {
            self.demand.on_evicted(stop, p.id);
        }
        if let Some(n) = counts.get_mut(&stop) {
            *n -= 1;
        }
        self.pool_used() < bounded_people_limit(self.max_people)
    }
}

#[cfg(test)]
#[path = "stop_share_tests.rs"]
mod tests;
