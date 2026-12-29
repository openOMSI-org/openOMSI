use super::*;

impl TrafficSim {
    /// Nearest vehicle ahead of position `s` on `lane` (following the lanes `plan` has
    /// chosen after it, else the first `next`, for up to `look` m): (distance from `s` to
    /// its rear, its speed along the lane, its index). A vehicle beside the lane's middle
    /// far enough to be passed (a bus in its bay) does not count; one coming the other way
    /// round an obstacle does, standing.
    pub fn obstacle_from(
        &self,
        i: usize,
        lane: usize,
        s: f32,
        plan: Option<&[usize]>,
        look: f32,
        by_lane: &HashMap<usize, Vec<(usize, f32, f32, bool)>>,
    ) -> Option<(f32, f32, usize)> {
        let me = &self.cars[i];
        let mut best: Option<(f32, f32, usize)> = None;
        let mut lane = lane;
        let mut offset = 0.0f32;
        let mut s_from = s;
        let mut upcoming = plan.map(|p| p.iter().copied());
        // (as many lanes as fit into `look`: a junction is a string of short ones, and four
        // of them hid a bus standing just behind it)
        for _ in 0..10 {
            if let Some(list) = by_lane.get(&lane) {
                for &(j, os, lat, foreign) in list {
                    if j == i || os <= s_from {
                        continue;
                    }
                    let o = &self.cars[j];
                    // Two that overlap (a car that ended up beside or in a bus) each found the
                    // other ahead - one's front past the other's rear - and each waited for the
                    // other for good. One that follows this car already and whose middle is
                    // behind this one's is not its lead: the front one drives off.
                    if o.lead_car == Some(me.id) {
                        let h = me.vehicle.heading.to_radians();
                        let fwd = DVec2::new(h.sin(), h.cos());
                        if (o.vehicle.position - me.vehicle.position)
                            .truncate()
                            .dot(fwd)
                            < 0.0
                        {
                            continue;
                        }
                    }
                    // (the lateral place this car will have when it gets there: pulling out
                    // round a standing bus, it is clear of it before it arrives)
                    let mine = me.state.lateral_ahead(offset + (os - s_from));
                    let width = me.half_width + o.half_width + 0.3;
                    if !foreign && (lat - mine).abs() > width {
                        let rear_gap = offset + (os - s_from) - o.state.rear - me.state.front;
                        if !bay::returning(o, rear_gap, mine, width) {
                            continue;
                        }
                    }
                    let (d, v) = if foreign {
                        (offset + (os - s_from) - o.state.front, 0.0)
                    } else {
                        (
                            offset + (os - s_from) - o.state.rear,
                            o.state.signed_speed(),
                        )
                    };
                    if best.map(|b| d < b.0).unwrap_or(true) {
                        best = Some((d.max(0.0), v, j));
                    }
                }
            }
            let l = &self.net.lanes[lane];
            offset += l.length() - s_from;
            if offset > look || best.is_some() {
                break;
            }
            let next = match upcoming.as_mut() {
                Some(u) => u.next(),
                None => l.next.first().copied(),
            };
            match next {
                Some(n) => {
                    lane = n;
                    s_from = 0.0;
                }
                None => break,
            }
        }
        best.filter(|d| d.0 < look)
    }

    /// The vehicle car `i` follows: (gap from its front bumper, its speed, its index) along
    /// its lane chain (up to `look` m); during a lane change the target lane counts too.
    pub fn obstacle_ahead(
        &self,
        i: usize,
        look: f32,
        by_lane: &HashMap<usize, Vec<(usize, f32, f32, bool)>>,
        coming: &super::super::tick::Coming,
    ) -> Option<(Lead, usize)> {
        let me = &self.cars[i].state;
        // once well over into the new lane, what stands in the old one no longer matters
        // (that is the whole point of pulling out round it)
        let committed = me
            .change
            .map(|c| c.t > 0.4 || (c.bypass && c.wait <= 0.0))
            .unwrap_or(false);
        let plan: Vec<usize> = me.upcoming().collect();
        let mut best = if committed {
            None
        } else {
            self.obstacle_from(i, me.lane, me.s, Some(&plan), look, by_lane)
        };
        if let Some(c) = me.change {
            // along the way it has chosen from the new lane
            if let Some(o) =
                self.obstacle_from(i, c.to, c.s_to, Some(&me.change_plan), look, by_lane)
            {
                if best.map(|b| o.0 < b.0).unwrap_or(true) {
                    best = Some(o);
                }
            }
        }
        // Merging: a car on another lane that leads into the same lane as the next one of
        // ours, and is nearer to that joint, goes first; this car keeps behind it as if it
        // were already ahead in its own lane. (A left turn and the straight lane beside it
        // end in the same exit; taking the turn at a sensible speed, a car used to be run
        // through by the one going straight.)
        if !committed {
            let mut before = self.net.lanes[me.lane].length() - me.s;
            let mut from = me.lane;
            for (step, next) in me.upcoming().enumerate() {
                if before > look || (step >= 2 && before > 60.0) {
                    break;
                }
                for &f in self.net.prev.get(next).map(|v| v.as_slice()).unwrap_or(&[]) {
                    if f == from {
                        continue;
                    }
                    // Two parallel through lanes can taper into one across
                    // several pieces of a junction. Choose the order before
                    // the taper, not at the crossing on its last piece.
                    let junction_merge = self.net.crossings[from]
                        .iter()
                        .any(|c| c.other == f && c.merge);
                    if junction_merge {
                        let (a, b) = (&self.net.lanes[from], &self.net.lanes[f]);
                        if a.turn != 0
                            || b.turn != 0
                            || self.net.signed(from, f)
                            || crate::traffic::wrap_deg(a.start_heading() - b.start_heading()).abs()
                                > 30.0
                        {
                            continue;
                        }
                    }
                    if before - me.front < 0.5 {
                        continue; // this car is at the joint already
                    }
                    let length = self.net.lanes[f].length();
                    for (j, theirs, on) in
                        super::super::junctions::vehicles_toward(by_lane, coming, f, length)
                    {
                        let other = &self.cars[j];
                        // Two plans may split and rejoin beyond a shared
                        // stretch. Until they split, the rear car is a
                        // follower, even if it would reach the joint first.
                        if j == i
                            || theirs < -2.0
                            || other.state.lane == me.lane
                            || plan[..step].contains(&other.state.lane)
                            || other
                                .state
                                .upcoming()
                                .take_while(|&l| l != next)
                                .any(|l| l == me.lane)
                        {
                            continue;
                        }
                        if on {
                            if other.state.lane != f || other.state.planned_next != Some(next) {
                                continue;
                            }
                        } else if theirs > 60.0
                            || before > 60.0
                            // A short connector can be reached or skipped
                            // from the same arc. Only a shared approach in
                            // the actual plans makes this a following pair.
                            || plan[..step].contains(&f)
                            || other.state.upcoming().take_while(|&l| l != next).any(|l| l == from)
                            || !other
                                .state
                                .upcoming()
                                .zip(other.state.upcoming().skip(1))
                                .any(|pair| pair == (f, next))
                        {
                            continue;
                        }
                        // who reaches the joint first goes first; a near tie goes to the one
                        // already let in (the order is kept, it does not flip frame by frame)
                        let my_dist = (before - me.front).max(0.0);
                        let dist_them = (theirs - other.state.front).max(0.0);
                        // Once the bodies are clear in the direction of travel,
                        // junction_stop and joining_lead already handle the gap.
                        // A second stop at the taper makes a follower brake hard.
                        if junction_merge
                            && (my_dist > theirs + other.tail.max(other.state.rear)
                                || dist_them > before + self.cars[i].tail.max(me.rear))
                        {
                            continue;
                        }
                        let t_me = merge_time(me, my_dist);
                        let kept = self.cars[i].merge_after == Some(other.id);
                        let reverse = other.merge_after == Some(self.cars[i].id);
                        // Taking turns (the zip): a car that has stood at the joint for a
                        // few seconds goes next, unless the other can no longer stop gently.
                        // By arrival alone the one standing there never came first while
                        // the other lane's queue kept rolling, and stood for minutes, the
                        // lanes behind it and the junctions they come out of filling up.
                        let clear = merge_clearance(
                            &self.net,
                            me,
                            &other.state,
                            next,
                            self.cars[i].half_width + other.half_width,
                        );
                        // A light or yield line beyond the taper still sends
                        // both queues through the same strip of road.
                        let held_short = |at: Option<f32>| {
                            at.is_none_or(|d| d - crate::traffic::STOP_LINE_GAP <= theirs - clear)
                        };
                        if (other.light_hold && held_short(other.light_at))
                            || (other.yielding && held_short(other.wait_at))
                        {
                            continue;
                        }
                        let t_them = merge_time(&other.state, dist_them);
                        let me_zip = zip_waiting(&self.cars[i], my_dist, clear);
                        let them_zip = zip_waiting(other, dist_them, clear);
                        // The driver already pulling away must still be able to
                        // stop clear of the other lane before swapping places.
                        let can_stop = |st: &AiState, d: f32, clear: f32| {
                            d > clear + st.speed * st.speed / (2.0 * st.decel.max(1.0)) + 0.5
                        };
                        // The queue can stop inside a long taper. Once a car is
                        // entirely ahead, a longer wait cannot give the driver
                        // behind it a turn in front of it.
                        let first = if my_dist < clear
                            && before + self.cars[i].tail.max(me.rear) < dist_them
                        {
                            false
                        } else if dist_them < clear
                            && theirs + other.tail.max(other.state.rear) < my_dist
                        {
                            true
                        } else if me_zip && them_zip {
                            other.stopped > self.cars[i].stopped + 0.1
                                || ((other.stopped - self.cars[i].stopped).abs() <= 0.1
                                    && other.id < self.cars[i].id)
                        } else if them_zip && can_stop(me, my_dist, clear) {
                            true
                        } else if me_zip && can_stop(&other.state, dist_them, clear) {
                            false
                        } else if kept != reverse && (t_them - t_me).abs() < 1.0 {
                            kept
                        } else {
                            t_them < t_me - 0.4
                                || ((t_them - t_me).abs() <= 0.4 && other.id < self.cars[i].id)
                        };
                        if first {
                            // Until its rear reaches the taper the other car
                            // is still beside us. Yield at the taper, then
                            // follow its rear as it clears that point. Using
                            // the longitudinal gap early turned a parallel
                            // approach into a cut-in a few metres ahead.
                            let taper = (before - clear).max(0.0);
                            let rear = before - theirs - other.tail.max(other.state.rear);
                            let (d, v) = if rear > taper {
                                (rear, other.state.speed)
                            } else {
                                (taper, 0.0)
                            };
                            if best.map(|b| d < b.0).unwrap_or(true) {
                                best = Some((d, v, j));
                            }
                        }
                    }
                }
                before += self.net.lanes[next].length();
                from = next;
            }
        }
        best.map(|(d, v, j)| {
            (
                Lead {
                    gap: d - me.front,
                    speed: v,
                    acc: if v > 0.1 { self.cars[j].state.acc } else { 0.0 },
                },
                j,
            )
        })
    }
}
