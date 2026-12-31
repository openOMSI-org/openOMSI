use super::*;

impl BusService {
    /// Driving: brake for the next stop, pull into its bay.
    pub(super) fn approach(
        &mut self,
        st: &mut AiState,
        vehicle: &mut VehicleInstance,
        ctx: &Ctx,
        berths: &mut Berths,
    ) -> Option<f32> {
        loop {
            let Some(stop) = self.stops.front().copied() else {
                if !ctx.passing {
                    st.lateral_target = ctx.kerb_swerve.unwrap_or(0.0);
                }
                return None;
            };
            let speed = st.speed;
            // a road stop has a berth; trains and aircraft keep to their stations
            let key = ctx.berth.applies.then(|| BerthKey {
                stop: stop.id,
                lane: st.route.get(stop.ri).copied().unwrap_or(st.lane),
            });
            // A bus creeping the last metres to its stop point is at its stop, even when the
            // point lies past the end of the stop's lane and the lane ahead takes over first:
            // measured from the new lane the stop was suddenly 20-30 m behind, and the bus -
            // blinker on, pulled into the bay - drove on without opening its doors.
            let crept_past = self.near_d < 12.0 && speed < 4.0;
            let holds = key.is_none_or(|k| berths.holder(k) == Some(ctx.id));
            if stop.ri < st.route_index {
                if crept_past && holds {
                    self.near_d = f32::INFINITY;
                    self.arrive(ctx, stop.depart, (st.lane, st.s));
                    return Some(st.front);
                }
                // behind it already (the route was cut short)
                if key.is_some() {
                    self.miss(vehicle, ctx, berths, key, "behind it");
                } else {
                    self.pass_front_stop();
                    self.near_d = f32::INFINITY;
                    self.serve = None;
                }
                continue;
            }
            let d = st.route_distance(ctx.net, stop.ri, stop.s);
            // near enough to see whether anybody wants it (a train keeps to its stations)
            if self.serve.is_none() && d < SKIP_DECIDE {
                let rail = ctx
                    .net
                    .lanes
                    .get(st.lane)
                    .is_some_and(|l| l.kind == LaneKind::Rail);
                // At a terminus with a separate stand, everyone gets off
                // at arrivals even if nobody rang for the stop.
                self.serve = Some(
                    rail || self.must_serve(&stop, ctx.day_time)
                        || ctx.wanted.unwrap_or(true)
                        || self.passenger_call(&vehicle.host) == PassengerCall::Unload,
                );
            }
            if self.serve == Some(false) {
                if ctx.debug || omsi_cfg::flags::OMSI_DEBUG_STOPS.is_set() {
                    log::info!(
                        "t={:.1}: timetable bus {} passes its stop {}: nobody gets off or on",
                        ctx.day_time,
                        ctx.id,
                        stop.id
                    );
                }
                if let Some(k) = key {
                    berths.withdraw(k, ctx.id);
                }
                self.pass_front_stop();
                self.near_d = f32::INFINITY;
                self.serve = None;
                super::super::model::ibis_to_next_stop(vehicle, self.stops.len());
                if !ctx.passing {
                    st.lateral_target = ctx.kerb_swerve.unwrap_or(0.0);
                }
                continue;
            }
            // into the bay over the last metres, but only once no junction lies between
            // the bus and its stop: the meeting places of a junction are laid out for
            // vehicles in the middle of their lane. Not where the stop lies too close
            // behind the junction for the S-curve into the bay (`AiState::lateral`):
            // the bus came to rest in the middle of its lane, too far from the pole for
            // anybody to get on, and stood there for good (DBC_Map, Grand and Peshtigo)
            if !ctx.passing {
                let junction_end = ctx
                    .way
                    .iter()
                    .filter(|&&(l, dl)| dl < d && !ctx.net.crossings[l].is_empty())
                    .map(|&(l, dl)| dl + ctx.net.lanes[l].length())
                    .reduce(f32::max);
                let ramp = ((stop.bay - st.lateral).abs() * 8.0).clamp(8.0, 30.0);
                let junction_first = junction_end.is_some_and(|e| d - e >= ramp);
                let arm = crate::ai_motion::rotation_point(&vehicle.ty.def).1;
                let settle = BAY_SETTLE * arm;
                let reach = BAY_REACH.max(ramp + settle);
                st.lateral_target = if d < reach && d > -25.0 && !junction_first {
                    stop.bay
                } else {
                    ctx.kerb_swerve.unwrap_or(0.0)
                };
                let begins = (st.lateral_target - st.lateral_ramp.1).abs() > 1e-3;
                if begins && st.lateral_target == stop.bay && d >= 0.8 * ramp + settle {
                    let len = (d - settle).min(ramp);
                    st.lateral_ramp = (st.lateral, stop.bay, st.odometer, len);
                    st.lateral_trail = (stop.bay, st.odometer, arm);
                }
            }
            let Some(key) = key else {
                // a station of a train or an aircraft: queued behind something standing at
                // it (another train), after a while it serves it where it stands
                let queued = speed < 0.3 && ctx.stopped > 6.0 && (2.0..45.0).contains(&d);
                if (d < 2.0 && speed < 0.3) || queued || (d < -2.0 && crept_past) {
                    self.near_d = f32::INFINITY;
                    self.arrive(ctx, stop.depart, (st.lane, st.s));
                    return Some(st.front);
                }
                self.near_d = d;
                if d < -2.0 {
                    if ctx.debug || omsi_cfg::flags::OMSI_DEBUG_STOPS.is_set() {
                        log::info!(
                            "t={:.1}: timetable bus {} missed its stop ({:.1} m past, {:.1} m/s, stood {:.1} s, passing {})",
                            ctx.day_time,
                            ctx.id,
                            -d,
                            speed,
                            ctx.stopped,
                            ctx.passing
                        );
                    }
                    self.pass_front_stop();
                    self.near_d = f32::INFINITY;
                    self.serve = None;
                    continue;
                }
                return (d < STOP_REACH).then(|| d.max(0.0) + st.front - 0.3);
            };
            self.rest_t = if speed < DOCK_SPEED {
                self.rest_t + ctx.dt
            } else {
                0.0
            };
            if self.serve.is_none() {
                // not settled yet whether it stops there: braking for it all the same
                self.near_d = d;
                return (d < STOP_REACH).then(|| d.max(0.0) + st.front - 0.3);
            }
            berths.ask(key, ctx.id, ctx.berth.there, d);
            if !berths.grant(key, ctx.id, ctx.berth.free) {
                if let Some(at) = self.wait_for_berth(st, ctx, berths, key, &stop, d) {
                    return at;
                }
                self.miss(
                    vehicle,
                    ctx,
                    berths,
                    Some(key),
                    "past it while waiting for the berth",
                );
                continue;
            }
            // the berth is its own: dock
            self.held = Some((key, stop.ri, stop.s));
            let lat_err = (st.lateral - st.lateral_target).abs();
            let docked = d.abs() < DOCK_LONG && lat_err < DOCK_LAT && speed < DOCK_SPEED;
            let near = d.abs() < SERVE_HERE_LONG
                && lat_err < SERVE_HERE_LAT
                && self.rest_t >= SERVE_HERE_AFTER;
            // (the stop point measured from the next lane all at once metres behind: see
            // `crept_past`; one it crept past by itself is overshot)
            let jumped = crept_past && d < -2.0 && self.near_d - d > 5.0;
            if docked || near || jumped {
                self.near_d = f32::INFINITY;
                self.arrive(ctx, stop.depart, (st.lane, st.s));
                return Some(st.front);
            }
            if d < -SERVE_HERE_LONG {
                self.miss(vehicle, ctx, berths, Some(key), "overshot");
                continue;
            }
            if self.rest_t >= UNREACHABLE_AFTER && d.abs() < SERVE_HERE_LONG {
                self.miss(vehicle, ctx, berths, Some(key), "cannot get to it");
                continue;
            }
            // something came to stand in the berth after it was handed it (a queue at the
            // lights beyond the stop, a car pulled in): the first bus serves the stop where it
            // stands, short of its point, once it has waited for long - nobody waits ahead
            if self.rest_t >= super::super::berths::BLOCKED_LONG
                && !ctx.berth.free
                && (0.0..UNREACHABLE_NEAR).contains(&d)
            {
                self.near_d = f32::INFINITY;
                self.arrive(ctx, stop.depart, (st.lane, st.s));
                return Some(st.front);
            }
            self.near_d = d;
            return (d < STOP_REACH).then(|| d.max(0.0) + st.front - 0.3);
        }
    }
}
