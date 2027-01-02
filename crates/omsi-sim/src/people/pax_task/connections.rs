use super::*;

/// Where somebody changing to another stop goes first when a bus stands in their way: the next
/// corner of the shortest way round it, never close in front of it to cross the road.
pub(in crate::people) fn way_round(from: DVec2, to: DVec2, buses: &[BusNow]) -> Option<DVec2> {
    buses
        .iter()
        .filter(|b| (b.pos.truncate() - from).length() < 200.0)
        .find_map(|bus| round_blocks(from, to, &bus.blocks()))
}

fn round_blocks(from: DVec2, to: DVec2, blocks: &[Block]) -> Option<DVec2> {
    const ROOM: f64 = 0.1;
    const IN_FRONT: f64 = 4.0;
    if !blocks.iter().any(|b| b.near(from, 3.0)) {
        return None;
    }
    let first = blocks.first()?;
    let mut line: Vec<DVec2> = blocks.iter().map(|b| b.center).collect();
    if first.local(to).x.abs() > first.half.x {
        line.insert(0, first.world(DVec2::new(0.0, first.half.y + IN_FRONT)));
    }
    let free = |p: DVec2, q: DVec2, room: f64| {
        !blocks.iter().any(|b| crosses(b, p, q, room))
            && !line.windows(2).any(|l| segments_cross(p, q, l[0], l[1]))
    };
    if free(from, to, 0.0) {
        return None;
    }
    let corners: Vec<DVec2> = blocks
        .iter()
        .flat_map(|b| {
            let (x, y) = (b.half.x + 0.5, b.half.y + 0.8);
            [(x, y), (-x, y), (x, -y), (-x, -y)].map(|(x, y)| b.world(DVec2::new(x, y)))
        })
        .filter(|p| !blocks.iter().any(|b| inside(b, *p, ROOM)))
        .collect();
    // from the target back to every corner: how far, and where next
    let mut left: Vec<(f64, DVec2)> = corners
        .iter()
        .map(|c| match free(*c, to, ROOM) {
            true => (c.distance(to), to),
            false => (f64::INFINITY, to),
        })
        .collect();
    let mut open: Vec<usize> = (0..corners.len()).collect();
    while let Some(k) = (0..open.len()).min_by(|a, b| left[open[*a]].0.total_cmp(&left[open[*b]].0))
    {
        let c = open.swap_remove(k);
        for o in &open {
            let far = left[c].0 + corners[c].distance(corners[*o]);
            if far < left[*o].0 && free(corners[*o], corners[c], ROOM) {
                left[*o] = (far, corners[c]);
            }
        }
    }
    if let Some(here) = corners.iter().position(|c| c.distance(from) < ROOM) {
        let (far, next) = left[here];
        return (far.is_finite() && next != to).then_some(next);
    }
    (corners.iter().zip(&left))
        .map(|(c, l)| (c, c.distance(from) + l.0))
        .filter(|(c, far)| far.is_finite() && free(from, **c, 0.0))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(c, _)| *c)
}

fn inside(b: &Block, p: DVec2, room: f64) -> bool {
    let p = b.local(p);
    p.x.abs() < b.half.x + room && p.y.abs() < b.half.y + 0.3 + room
}

/// Whether the straight way from `p` to `q` goes through `b`. An end inside it lies at its side:
/// a door's point does, and so does a stop a bus stands on.
fn crosses(b: &Block, p: DVec2, q: DVec2, room: f64) -> bool {
    let (p, q) = (b.local(p), b.local(q));
    let mut half = b.half + DVec2::new(room, 0.3 + room);
    for end in [p.abs(), q.abs()] {
        let deep = half - end;
        if deep.x > 0.0 && deep.y > 0.0 {
            if deep.x < deep.y {
                half.x = (end.x - 0.05).max(0.0);
            } else {
                half.y = (end.y - 0.05).max(0.0);
            }
        }
    }
    let (mut from, mut to) = (0.0f64, 1.0f64);
    for (p, d, half) in [(p.x, q.x - p.x, half.x), (p.y, q.y - p.y, half.y)] {
        if d.abs() < 1e-9 {
            if p.abs() >= half {
                return false;
            }
            continue;
        }
        let (a, b) = ((-half - p) / d, (half - p) / d);
        (from, to) = (from.max(a.min(b)), to.min(a.max(b)));
    }
    from < to
}

impl PeopleSim {
    pub(super) fn try_connection(
        &mut self,
        i: usize,
        at: DVec3,
        heading: f64,
        from_stop: Option<i64>,
        from_bus: BusId,
        buses: &[BusNow],
        bus_ix: &HashMap<BusId, usize>,
        world: &dyn World,
    ) -> bool {
        let percent = self.transfer_percent;
        if percent <= 0.0 || !percent.is_finite() || from_stop.is_none() {
            return false;
        }
        let count = self.pax(i).map_or(0, |p| p.transfer_count);
        if count >= 2 {
            return false;
        }
        if self.rand_f() * 100.0 >= percent.clamp(0.0, 100.0) as f64 {
            if from_bus == BusId::Player {
                log::debug!("Passenger connection: chance_percent={percent:.0} outcome=not_drawn");
            }
            return false;
        }
        let mut candidates: Vec<_> =
            self.stops
                .iter()
                .filter_map(|(id, s)| {
                    if (s.pos.z - at.z).abs() > 2.0 || (s.pos - at).length_squared() > 80.0 * 80.0 {
                        return None;
                    }
                    // Check cheaper service availability before sampling up to 40 ground
                    // positions and tracing a collision ray at a busy interchange.
                    let serves = |bn: &BusNow, dest: &str, terms: &HashSet<String>| {
                        !matches!(bn.takes, Takes::Nobody)
                            && !bn.route.as_ref().is_some_and(|r| r.is_last_stop(s))
                            && bn.terminus.as_deref().is_some_and(|term| {
                                fit(*id, s, Some(dest), terms, term, &bn.takes)
                                    .or_else(|| {
                                        bn.route.as_ref().and_then(|r| r.takes_waiting_for(terms))
                                    })
                                    .is_some()
                            })
                    };
                    let mut choices = Vec::new();
                    for (dest, weight) in &s.dests {
                        if !weight.is_finite() || *weight <= 0. || s.is_named(dest) {
                            continue;
                        }
                        let Some(line) = s.lines.iter().position(|(name, terms)| {
                            name.trim() == dest.trim() && !terms.is_empty()
                        }) else {
                            continue;
                        };
                        let terms = &s.lines[line].1;
                        let ready = s.buses.iter().any(|(b, in_box)| {
                            *b != from_bus
                                && *in_box
                                && bus_ix.get(b).is_some_and(|k| {
                                    let bn = &buses[*k];
                                    bn.speed.abs() < 1.
                                        && bn.entry_open.iter().any(|o| *o)
                                        && serves(bn, dest, terms)
                                })
                        });
                        // A connection can wait at the very same pole for ANOTHER service.
                        // At a route's terminus it must not queue for the bus just left.
                        if Some(*id) == from_stop && !ready {
                            let other_service = bus_ix.get(&from_bus).is_some_and(|k| {
                                let origin = &buses[*k];
                                !origin
                                    .terminus
                                    .as_deref()
                                    .is_some_and(|t| terms.contains(t.trim()))
                                    && !origin
                                        .route
                                        .as_ref()
                                        .is_some_and(|r| r.takes_waiting_for(terms).is_some())
                            });
                            if !other_service {
                                continue;
                            }
                        }
                        if !ready
                            && !self.due_dests.as_ref().is_some_and(|d| {
                                d.get(id).is_some_and(|set| set.contains(dest.trim()))
                            })
                        {
                            continue;
                        }
                        choices.push((dest.clone(), line, f64::from(*weight), ready));
                    }
                    if choices.is_empty() {
                        return None;
                    }
                    if !connection_walkable(at, s.gather, |x, y, z| world.walk_height_near(x, y, z))
                    {
                        return None;
                    }
                    if world.collision().ray_blocked(
                        at + DVec3::Z * 0.9,
                        s.gather + DVec3::Z * 0.9,
                        0.1,
                        0.6,
                    ) {
                        return None;
                    }
                    let ready = choices.iter().any(|c| c.3);
                    if ready {
                        choices.retain(|c| c.3);
                    }
                    Some((*id, ready, (s.pos - at).length_squared(), choices))
                })
                .collect();
        candidates.sort_by(|a, b| {
            b.1.cmp(&a.1)
                .then_with(|| a.2.total_cmp(&b.2))
                .then_with(|| a.0.cmp(&b.0))
        });
        if let Some((stop, ready, _, choices)) = candidates.into_iter().next() {
            // The percentage was already drawn. Unlike ordinary street spawning,
            // selecting an onward destination must not draw "no bus journey" again
            // when this map's destination weights add up to less than one.
            let total: f64 = choices.iter().map(|c| c.2).sum();
            let mut roll = self.rand_f() * total;
            let mut selected = &choices[choices.len() - 1];
            for choice in &choices {
                roll -= choice.2;
                if roll < 0. {
                    selected = choice;
                    break;
                }
            }
            let (dest, line, _, _) = selected;
            let walk = self.pax(i).map_or(1.1, |p| p.walk_speed);
            let mut next = Pax::new(walk, self.rand_f());
            next.stop = Some(stop);
            next.dest = Some(dest.clone());
            next.line = Some(*line);
            next.pos = at;
            next.yaw = heading.to_radians();
            next.transfer_from = Some(from_bus);
            next.transfer_count = count + 1;
            let p = &mut self.people[i];
            p.position = at;
            p.heading = heading;
            p.place = Place::Ground;
            p.interior = 0.0;
            p.vel = DVec2::ZERO;
            p.t_state = 0.0;
            p.state = State::Pax(Box::new(next));
            self.set_task(i, Task::WalkingToBusstop, buses, bus_ix, world);
            if from_bus == BusId::Player {
                log::debug!(
                    "Passenger connection: chance_percent={percent:.0} outcome=walking from_stop={from_stop:?} to_stop={stop} destination={dest:?} bus_ready={ready}"
                );
            }
            return true;
        }
        if from_bus == BusId::Player {
            log::debug!(
                "Passenger connection: chance_percent={percent:.0} outcome=no_reachable_onward_service from_stop={from_stop:?}"
            );
        }
        false
    }
}
