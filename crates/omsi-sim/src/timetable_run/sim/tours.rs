//! Tours: their stops for the menus, the tours LAN players drive, and the player's duty taken
//! from one.

use super::*;

pub struct TourPlan {
    pub line: String,
    pub number: String,
    pub ai_group: String,
    pub extra: String,
    pub available: bool,
    pub trips: Vec<TourPlanTrip>,
}

pub struct TourPlanTrip {
    /// Position in the source tour, including missing trip references.
    pub source_index: usize,
    pub track: String,
    pub reverse: bool,
    pub profile_index: usize,
    pub profile: Option<omsi_timetable::TripProfile>,
    pub trip: PlannedTrip,
}

impl ScheduleSim {
    /// A complete read-only tour snapshot. Times retain the service day's 24:xx values.
    /// Unlike `player_duty`, this neither reserves the AI vehicle nor changes selection.
    pub fn tour_plan(
        &self,
        world: &dyn TimetableWorld,
        line: &str,
        tour: &str,
    ) -> Result<TourPlan, String> {
        let l = self
            .data
            .lines
            .iter()
            .find(|l| l.name.trim().eq_ignore_ascii_case(line.trim()))
            .ok_or("unknown line")?;
        let t = l
            .tours
            .iter()
            .find(|t| t.number.trim().eq_ignore_ascii_case(tour.trim()))
            .ok_or("unknown tour")?;
        Ok(TourPlan {
            line: l.name.clone(),
            number: t.number.clone(),
            ai_group: t.ai_group.clone(),
            extra: t.extra.clone(),
            available: self.tour_available(t),
            trips: self.plan_tour_entries(world, t),
        })
    }

    fn plan_tour_entries(
        &self,
        world: &dyn TimetableWorld,
        t: &omsi_timetable::Tour,
    ) -> Vec<TourPlanTrip> {
        let mut out = Vec::new();
        for (source_index, tt) in t.trips.iter().enumerate() {
            let Some(ti) = self.data.trips.iter().position(|x| x.is_named(&tt.trip)) else {
                continue;
            };
            let trip = &self.data.trips[ti];
            let departure = tt.departure as f64 * 60.0;
            let times = &self.times[ti][usize::try_from(tt.profile)
                .unwrap_or(0)
                .min(self.times[ti].len() - 1)];
            let stops = trip_stations(trip)
                .iter()
                .enumerate()
                .map(|(i, id)| {
                    let name = self.station_name(trip, i, *id);
                    let position = world.object_positions().get(id).map(|p| p.0);
                    let (arr, dep) = times.stations[i];
                    PlannedStop {
                        object_id: *id,
                        name,
                        arr: departure + arr,
                        dep: departure + dep,
                        position,
                        dir: StopDir::default(),
                        stops: times.stops[i],
                        closed: self.closed_stops.get(id).cloned(),
                    }
                })
                .collect();
            let mut planned = PlannedTrip {
                name: trip.name.clone(),
                line: trip.line.clone(),
                terminus: trip.terminus.clone(),
                departure,
                end: departure + times.duration,
                stops,
            };
            planned.set_dirs();
            let profile_index = usize::try_from(tt.profile)
                .unwrap_or(0)
                .min(self.times[ti].len() - 1);
            out.push(TourPlanTrip {
                source_index,
                track: trip.display_name.clone(),
                reverse: trip.train_reverse,
                profile_index,
                profile: trip.profiles.get(profile_index).cloned(),
                trip: planned,
            });
        }
        out
    }
    /// The stops of a tour in the order it drives them, over all its trips: (trip number in
    /// the duty, stop number in the trip, name, departure there in seconds). Passing stations
    /// are left out.
    pub fn tour_stops(&self, line: &str, tour: &str) -> Vec<(usize, usize, String, f64)> {
        let Some(l) = self
            .data
            .lines
            .iter()
            .find(|l| l.name.eq_ignore_ascii_case(line))
        else {
            return Vec::new();
        };
        let Some(t) = l
            .tours
            .iter()
            .find(|t| t.number.eq_ignore_ascii_case(tour) && self.tour_available(t))
            .or_else(|| l.tours.iter().find(|t| t.number.eq_ignore_ascii_case(tour)))
        else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let mut k = 0;
        for tt in &t.trips {
            let Some(ti) = self.data.trips.iter().position(|x| x.is_named(&tt.trip)) else {
                continue;
            };
            let trip = &self.data.trips[ti];
            let departure = tt.departure as f64 * 60.0;
            let times = &self.times[ti][usize::try_from(tt.profile)
                .unwrap_or(0)
                .min(self.times[ti].len() - 1)];
            for (i, id) in trip_stations(trip).iter().enumerate() {
                if !times.stops.get(i).copied().unwrap_or(true) {
                    continue;
                }
                let name = self
                    .data
                    .bus_stops
                    .iter()
                    .find(|b| b.object_id == *id)
                    .map(|b| b.name.clone())
                    .filter(|n| !n.trim().is_empty())
                    .or_else(|| {
                        trip.stations
                            .is_empty()
                            .then(|| {
                                trip.stations_legacy
                                    .get(i)
                                    .and_then(|r| r.get(2))
                                    .map(|n| n.trim().to_string())
                            })
                            .flatten()
                    })
                    .unwrap_or_else(|| format!("{}", i + 1));
                out.push((k, i, name, departure + times.stations[i].1));
            }
            k += 1;
        }
        out
    }

    /// How many trips a tour has that the timetable knows (the trips `tour_stops` numbers).
    pub fn tour_trip_count(&self, line: &str, tour: &str) -> usize {
        let mut n = 0;
        let mut last = None;
        for s in self.tour_stops(line, tour) {
            if last != Some(s.0) {
                n += 1;
                last = Some(s.0);
            }
        }
        n
    }

    /// Add a one-off departure for trip `trip` (from 1 in the order the tour leaves) at
    /// `day_time`, so that a plugin can put an extra bus on an existing trip. It uses the
    /// tour's vehicle and starts at the trip's beginning, but has no next trip to take on.
    /// Its state lives in this timetable only; the bus itself is put on the road by the app.
    pub fn extra_departure(
        &mut self,
        line: &str,
        tour: &str,
        trip: usize,
        day_time: f64,
    ) -> Result<usize, String> {
        if !day_time.is_finite() {
            return Err("the game clock is not set".into());
        }
        let (line, tour) = (line.trim(), tour.trim());
        let pos = trip.checked_sub(1).ok_or("a trip number is from 1")?;
        let l = self
            .data
            .lines
            .iter()
            .find(|l| l.name.trim().eq_ignore_ascii_case(line.trim()))
            .ok_or_else(|| format!("no line {line}"))?;
        // The trip numbers below come from `tour_stops`, so pick the tour the same way
        // it does: the one available today first, then any tour with that number.
        let t = l
            .tours
            .iter()
            .find(|t| t.number.eq_ignore_ascii_case(tour) && self.tour_available(t))
            .or_else(|| l.tours.iter().find(|t| t.number.eq_ignore_ascii_case(tour)))
            .ok_or_else(|| format!("no tour {tour} of line {line}"))?;
        // Number trips the way `duty.start` and `timetable.tour` do: the order the tour's
        // known trips are listed in, skipping references the timetable does not have.
        let mut numbers = Vec::new();
        for (k, _, _, _) in self.tour_stops(line, tour) {
            if numbers.last() != Some(&k) {
                numbers.push(k);
            }
        }
        let wanted = *numbers
            .get(pos)
            .ok_or_else(|| format!("the tour has {} trips", numbers.len()))?;
        let mut k = 0;
        let mut chosen = None;
        for tt in &t.trips {
            let Some(ti) = self.data.trips.iter().position(|x| x.is_named(&tt.trip)) else {
                continue;
            };
            if k == wanted {
                chosen = Some((ti, tt.profile));
                break;
            }
            k += 1;
        }
        let (ti, profile) = chosen.ok_or("the tour's trip is not in the timetable")?;
        let profile = usize::try_from(profile)
            .unwrap_or(0)
            .min(self.times[ti].len().saturating_sub(1));
        let i = self.departures.len();
        self.departures.push(Departure {
            time: day_time - self.day_base,
            trip: ti,
            profile,
            line: l.name.clone(),
            ai_group: t.ai_group.clone(),
            tour: t.number.clone(),
            mask: 1023,
            spawned: true,
            one_off: true,
            yesterday: false,
        });
        if self.trip_departures.len() <= ti {
            self.trip_departures.resize(ti + 1, Vec::new());
        }
        self.trip_departures[ti].push(i);
        self.tour_prev.push(None);
        self.tour_next.push(None);
        self.night_twin.push(None);
        Ok(i)
    }

    /// Drop a one-off departure that did not get a bus (only ever the last one).
    pub fn discard_extra_departure(&mut self, i: usize) {
        if i + 1 != self.departures.len() {
            return;
        }
        if let Some(ti) = self.departures.pop().map(|d| d.trip) {
            if let Some(pos) = self.trip_departures[ti].iter().rposition(|&d| d == i) {
                self.trip_departures[ti].remove(pos);
            }
        }
        self.tour_prev.pop();
        self.tour_next.pop();
        self.night_twin.pop();
        self.car_departure.retain(|_, d| *d != i);
        self.waiting.retain(|&d| d != i);
        self.awaiting.remove(&i);
        self.startup.remove(&i);
        self.retry_at.remove(&i);
        self.later_layover.remove(&i);
    }

    /// The position (in order of departure, as `tour_trip_stops` counts) of the trip of a
    /// tour that is under way or next to leave at `now` (seconds of the day).
    pub fn tour_trip_now(&self, line: &str, tour: &str, now: f64) -> usize {
        let all = self.tour_stops(line, tour);
        let mut order: Vec<(usize, f64, f64)> = Vec::new();
        for s in &all {
            match order.iter_mut().find(|o| o.0 == s.0) {
                Some(o) => o.2 = o.2.max(s.3),
                None => order.push((s.0, s.3, s.3)),
            }
        }
        order.sort_by(|a, b| {
            a.1.partial_cmp(&b.1)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.0.cmp(&b.0))
        });
        order.iter().position(|o| o.2 >= now - 60.0).unwrap_or(0)
    }

    /// All the stops of the trip in position `pos` of the tour's trips in order of the time
    /// they leave. The trip number in the entries is the one `tour_stops` gives it.
    pub fn tour_trip_stops(
        &self,
        line: &str,
        tour: &str,
        pos: usize,
    ) -> Vec<(usize, usize, String, f64)> {
        let all = self.tour_stops(line, tour);
        let mut order: Vec<(usize, f64)> = Vec::new();
        for s in &all {
            if !order.iter().any(|o| o.0 == s.0) {
                order.push((s.0, s.3));
            }
        }
        order.sort_by(|a, b| {
            a.1.partial_cmp(&b.1)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.0.cmp(&b.0))
        });
        let Some(&(k, _)) = order.get(pos) else {
            return Vec::new();
        };
        all.into_iter().filter(|s| s.0 == k).collect()
    }

    /// The stops of the trip of a tour that is under way or next to start at `now` (seconds
    /// of the day): the first trip with a stop still to come (a minute of grace), and only
    /// that trip's stops from there on. A tour with nothing left today lists its first trip
    /// whole. Same entries and numbering as `tour_stops`.
    pub fn tour_stops_from(
        &self,
        line: &str,
        tour: &str,
        now: f64,
    ) -> Vec<(usize, usize, String, f64)> {
        let all = self.tour_stops(line, tour);
        let limit = now - 60.0;
        let Some(k) = all
            .iter()
            .find(|s| s.3 >= limit)
            .map(|s| s.0)
            .or_else(|| all.first().map(|s| s.0))
        else {
            return Vec::new();
        };
        let trip: Vec<_> = all.into_iter().filter(|s| s.0 == k).collect();
        let rest: Vec<_> = trip.iter().filter(|s| s.3 >= limit).cloned().collect();
        if rest.is_empty() { trip } else { rest }
    }

    /// The player drives this tour (line and tour as `player_duty` names them): OMSI leaves
    /// it to the player, so no AI bus runs it as well - one of line 76 tour 1 appeared
    /// 5 m beside the player's own bus at the Bauernhof, where the passengers queued.
    /// Returns how many of today's departures that takes from the AI.
    pub fn reserve_tour(&mut self, line: &str, tour: &str) -> usize {
        self.player_tour = Some((line.to_string(), tour.to_string()));
        self.find_twins();
        let mine: Vec<bool> = (0..self.departures.len())
            .map(|i| self.is_player_tour(i))
            .collect();
        let mut n = 0;
        for (d, m) in self.departures.iter_mut().zip(&mine) {
            if *m {
                n += 1;
                d.spawned = true;
            }
        }
        self.pending.retain(|i| !mine[*i]);
        self.waiting.retain(|i| !mine[*i]);
        self.retry_at.retain(|i, _| !mine[*i]);
        self.purge_player_tour = true;
        log::info!("timetable: {n} departures of line {line} tour {tour} left to the player");
        n
    }

    /// The player drives as an extra bus (`on`): the AI's bus of the tour runs as well. Set
    /// while a tour is driven, the tour's departures to come are the AI's again; taken back,
    /// they are the player's and the AI's bus goes off the road.
    pub fn set_extra_bus(&mut self, on: bool) {
        if on == self.extra_bus {
            return;
        }
        let tour = self.player_tour.clone();
        if on && tour.is_some() {
            let trip = self.player_departure;
            self.give_tour_back(None);
            (self.player_tour, self.player_departure) = (tour.clone(), trip);
        }
        self.extra_bus = on;
        self.find_twins();
        if let Some((line, tour)) = tour.filter(|_| !on) {
            self.reserve_tour(&line, &tour);
        }
    }

    pub(super) fn find_twins(&mut self) {
        self.player_twins.clear();
        let mut twins = HashSet::new();
        let mut stood_in = HashSet::new();
        let own = |s: &Self, i: usize| {
            s.is_player_tour(i)
                && !s.lan_tours.iter().any(|t| {
                    s.departures[i].line.eq_ignore_ascii_case(&t.0)
                        && s.departures[i].tour.eq_ignore_ascii_case(&t.1)
                })
        };
        let off_day = !(0..self.departures.len()).any(|i| own(self, i) && self.runs(i));
        for p in (0..self.departures.len())
            .filter(|&i| off_day && own(self, i) && !self.departures[i].yesterday)
        {
            let d = &self.departures[p];
            for (j, e) in self.departures.iter().enumerate() {
                let dt = (e.time - d.time).rem_euclid(DAY);
                if j != p
                    && !e.yesterday
                    && e.trip == d.trip
                    && e.line.eq_ignore_ascii_case(&d.line)
                    && (dt <= 120.0 || dt >= DAY - 120.0)
                    && self.runs(j)
                {
                    twins.insert(j);
                    stood_in.insert(p);
                }
            }
        }
        self.player_twins = twins;
        let mut driven = HashSet::new();
        let mut add = |mine: Vec<usize>| {
            let idle = !mine.iter().any(|&i| self.runs(i));
            driven.extend(mine.into_iter().filter(|&i| {
                (idle || !self.departures[i].yesterday) && !self.runs(i) && !stood_in.contains(&i)
            }));
        };
        let all = || (0..self.departures.len()).filter(|&i| !self.departures[i].one_off);
        add(all().filter(|&i| own(self, i)).collect());
        // (an extra bus on such a tour has no bus of its own to be beside)
        let extra = self.player_tour.iter().filter(|_| self.extra_bus);
        for (line, tour) in self.lan_tours.iter().chain(extra) {
            add(all()
                .filter(|&i| {
                    let d = &self.departures[i];
                    d.line.eq_ignore_ascii_case(line) && d.tour.eq_ignore_ascii_case(tour)
                })
                .collect());
        }
        self.off_day_driven = driven;
    }

    /// LAN play (host): the tours the other players drive now. A tour taken leaves the
    /// timetable like the player's own (its bus on the road goes); one given up (the player
    /// left, or took another duty) runs again from its next departure.
    pub fn set_lan_tours(&mut self, tours: HashSet<(String, String)>) {
        if tours == self.lan_tours {
            return;
        }
        let added: Vec<(String, String)> = tours.difference(&self.lan_tours).cloned().collect();
        let removed: Vec<(String, String)> = self.lan_tours.difference(&tours).cloned().collect();
        self.lan_tours = tours;
        self.find_twins();
        // (a tour given up and taken again starts over)
        let mut kept = std::mem::take(&mut self.lan_progress);
        kept.0.retain(|_, (departure, _)| {
            self.departures.get(*departure).is_some_and(|d| {
                self.lan_tours
                    .iter()
                    .any(|t| d.line.eq_ignore_ascii_case(&t.0) && d.tour.eq_ignore_ascii_case(&t.1))
            })
        });
        self.lan_progress = kept;
        let of = |d: &Departure, t: &(String, String)| {
            d.line.eq_ignore_ascii_case(&t.0) && d.tour.eq_ignore_ascii_case(&t.1)
        };
        for t in &removed {
            let later: Vec<usize> = (0..self.departures.len())
                .filter(|&i| {
                    of(&self.departures[i], t)
                        && self.departures[i].time > self.last_tod
                        && !self.departures[i].one_off
                        && !self.is_player_tour(i)
                })
                .collect();
            for &i in &later {
                self.departures[i].spawned = false;
            }
            log::info!(
                "timetable: line {} tour {} is no LAN player's any more: its {} later departures run again",
                t.0,
                t.1,
                later.len()
            );
        }
        if !added.is_empty() {
            let mine: Vec<bool> = (0..self.departures.len())
                .map(|i| self.is_player_tour(i))
                .collect();
            for (d, m) in self.departures.iter_mut().zip(&mine) {
                if *m {
                    d.spawned = true;
                }
            }
            self.pending.retain(|i| !mine[*i]);
            self.waiting.retain(|i| !mine[*i]);
            self.retry_at.retain(|i, _| !mine[*i]);
            self.purge_player_tour = true;
            for t in &added {
                log::info!("timetable: line {} tour {} left to a LAN player", t.0, t.1);
            }
        }
    }

    /// Does a player drive departure `i` in the AI's place (we, or another LAN player)?
    pub(super) fn is_player_tour(&self, i: usize) -> bool {
        if self.player_twins.contains(&i) {
            return true;
        }
        if let Some(d) = self.departures.get(i) {
            if self
                .lan_tours
                .iter()
                .any(|t| d.line.eq_ignore_ascii_case(&t.0) && d.tour.eq_ignore_ascii_case(&t.1))
            {
                return true;
            }
        }
        if self.extra_bus {
            return false;
        }
        match (&self.player_tour, self.departures.get(i)) {
            (Some((line, tour)), Some(d)) => {
                d.line.eq_ignore_ascii_case(line)
                    && d.tour.eq_ignore_ascii_case(tour)
                    && self
                        .player_departure
                        .map(|t| {
                            // (yesterday's night trips a day earlier: 00:30 is the trip of 24:30)
                            let dt = (d.time - t).rem_euclid(DAY);
                            dt < 30.0 || dt > DAY - 30.0
                        })
                        .unwrap_or(true)
            }
            _ => false,
        }
    }

    /// Assign the player a tour of a line (names as in the .ttl / `[newtour]`), starting
    /// with the trip that fits the time of day `now`: the one under way, else the next to
    /// leave - as OMSI does when a time is picked for a tour. (The duty used to start with
    /// the tour's first trip whatever the time: Spandau's "Mo-Fr 3" of line 5 at 15:05 began
    /// with the 14:44 depot run, and the IBIS was typed for it.) The AI no longer drives the
    /// tour: its trips are the player's ([`ScheduleSim::reserve_tour`]).
    /// When the line or its tour cannot be driven, the error says why in words a driver can
    /// act on (a line the date's chrono takes off names the chrono and the day it starts);
    /// the callers used to drop that silently and the game started without a duty.
    ///
    /// `trip` is the trip to start with as the player picked it (OMSI's timetable dialog
    /// has line, tour and trip): its departure time "HH:MM" - the first trip leaving then or
    /// later - or its number in the tour (1 = first). The duty goes on with the tour's next
    /// trips from there, as OMSI's does.
    pub fn player_duty(
        &mut self,
        world: &dyn TimetableWorld,
        line: &str,
        tour: &str,
        now: f64,
        trip: Option<&str>,
        whole_tour: bool,
    ) -> Result<PlayerDuty, String> {
        let date = |code: i32| {
            format!(
                "{:04}-{:02}-{:02}",
                code / 10000,
                code / 100 % 100,
                code % 100
            )
        };
        let Some(l) = self
            .data
            .lines
            .iter()
            .find(|l| l.name.eq_ignore_ascii_case(line))
        else {
            let running = self.data.lines.len();
            if let Some((name, dir)) = self
                .deactivated
                .iter()
                .find(|(l, _)| l.trim().eq_ignore_ascii_case(line.trim()))
            {
                let from = Some(omsi_cfg::resolve_path(dir, "Chrono.cfg"))
                    .and_then(|p| omsi_cfg::CfgFile::read(&p).ok())
                    .map(|f| omsi_map::ailists::parse_chrono_cfg(&f).start_date)
                    .filter(|d| *d > 0);
                let (day, change) = (
                    date(world.date()),
                    dir.file_name().unwrap_or_default().to_string_lossy(),
                );
                return Err(match from {
                    Some(d) => format!(
                        "line {name} does not run on {day}: the timetable change '{change}' of {} takes it off. {running} other lines run that day: pick one of them, or an earlier date",
                        date(d)
                    ),
                    None => format!(
                        "line {name} does not run on {day}: the timetable change '{change}' takes it off. {running} other lines run that day: pick one of them, or an earlier date"
                    ),
                });
            }
            return Err(format!(
                "line {line} is not in the timetable of this map on {}: {running} lines run that day",
                date(world.date())
            ));
        };
        let t = match l
            .tours
            .iter()
            .find(|t| t.number.eq_ignore_ascii_case(tour) && self.tour_available(t))
            .or_else(|| l.tours.iter().find(|t| t.number.eq_ignore_ascii_case(tour)))
        {
            Some(t) => t,
            None => {
                let Some(first) = l.tours.first() else {
                    return Err(format!("line {} has no tours", l.name));
                };
                if !tour.is_empty() {
                    log::warn!(
                        "line {} has no tour '{tour}': driving its tour {}",
                        l.name,
                        first.number
                    );
                }
                first
            }
        };
        let mut trips: Vec<_> = self
            .plan_tour_entries(world, t)
            .into_iter()
            .map(|p| p.trip)
            .collect();
        if trips.is_empty() {
            return Err(format!(
                "line {} tour {} has no trip the timetable knows ({} listed)",
                l.name,
                t.number,
                t.trips.len()
            ));
        }
        // Yesterday's night tour, still under way after midnight (its trips past 24:00 are
        // tonight's): its times a day earlier, so the duty goes on with the trip running
        // now. After a restart at 0:45 the night lines begun the day before could not be
        // taken (#1576). A tour that runs every night is yesterday's too while today's has not
        // begun: at 03:25 the 22:00 tour's trip of 27:30 is the one at 03:30, not tomorrow's
        // (#2166).
        if (!self.tour_runs_on(t, self.day_bits) || trips[0].departure > now)
            && self.tour_runs_on(t, self.yesterday_bits())
            && trips.iter().any(|p| p.departure >= DAY)
            && trips.last().is_some_and(|p| p.end - DAY > now)
        {
            for p in &mut trips {
                p.departure -= DAY;
                p.end -= DAY;
                for s in &mut p.stops {
                    s.arr -= DAY;
                    s.dep -= DAY;
                }
            }
            log::info!(
                "player duty: line {} tour {} is yesterday's night tour, under way past midnight",
                l.name,
                t.number
            );
        }
        let (line_name, tour_name) = (l.name.clone(), t.number.clone());
        let trip_index = match trip.map(str::trim).filter(|t| !t.is_empty()) {
            Some(pick) => chosen_trip(&trips, pick).ok_or_else(|| {
                format!(
                    "line {line_name} tour {tour_name} has no trip '{pick}': its {} trips leave {}",
                    trips.len(),
                    trips
                        .iter()
                        .map(|t| hhmm(t.departure))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            })?,
            None => starting_trip(&trips, now),
        };
        let hm = hhmm;
        // A picked trip is the duty, one way to its terminus, as a trip chosen in OMSI is;
        // the rest of the tour only with `--whole-tour`.
        let (trips, trip_index, first_trip) = if trip.is_some() && !whole_tour {
            (vec![trips[trip_index].clone()], 0, trip_index)
        } else {
            (trips, trip_index, 0)
        };
        // the AI leaves the player what the player drives: the tour, or just the one trip
        self.player_departure =
            (trips.len() == 1 && trip.is_some() && !whole_tour).then(|| trips[0].departure);
        let reserved = self.reserve_tour(&line_name, &tour_name);
        let current = &trips[trip_index];
        log::info!(
            "player duty: line {line_name} tour {tour_name}: {} trips from {} ({} of them not driven by the AI); at {} trip {} {} {} (to {}), then {}",
            trips.len(),
            hm(trips[0].departure),
            reserved,
            hm(now),
            trip_index + 1,
            current.name,
            // (a trip after midnight picked in the evening leaves tonight)
            if current.departure < now && now - current.departure < DAY / 2.0 {
                format!("under way since {}", hm(current.departure))
            } else {
                format!("leaves at {}", hm(current.departure))
            },
            current.terminus,
            trips
                .get(trip_index + 1)
                .map(|t| format!("{} at {}", t.name, hm(t.departure)))
                .unwrap_or_else(|| "the end of the duty".into())
        );
        let unnumbered_public = self.unnumbered_public(&trips);
        let mut duty = PlayerDuty::new(
            line_name,
            tour_name,
            trips,
            trip_index,
            first_trip,
            trip.map(|t| !t.trim().is_empty()).unwrap_or(false),
        );
        duty.unnumbered_public = unnumbered_public;
        Ok(duty)
    }

    /// The trips of `trips` without a line number that one of the map's depot files runs as
    /// public trips ([`ibis::serves_unnumbered`]).
    fn unnumbered_public(&self, trips: &[PlannedTrip]) -> Vec<String> {
        let mut hofs: Vec<&Arc<omsi_vehicle::Hof>> = Vec::new();
        for h in self.depots.values().flatten().filter_map(|v| v.2.as_ref()) {
            if !hofs.iter().any(|x| Arc::ptr_eq(x, h)) {
                hofs.push(h);
            }
        }
        let mut out: Vec<String> = Vec::new();
        for t in trips.iter().filter(|t| t.line.trim().is_empty()) {
            let stops: Vec<&str> = t.stops.iter().map(|s| s.name.as_str()).collect();
            if !out.contains(&t.name)
                && hofs
                    .iter()
                    .any(|h| ibis::serves_unnumbered(h, &t.terminus, &stops))
            {
                log::info!(
                    "player duty: trip {} has no line number, but the depot file runs it as a public trip (line 000)",
                    t.name
                );
                out.push(t.name.clone());
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct World {
        path: PathBuf,
        ai: omsi_map::AiLists,
        positions: crate::world_data::ObjectPlaces,
    }
    impl TimetableWorld for World {
        fn root(&self) -> &Path {
            &self.path
        }
        fn map_dir(&self) -> &Path {
            &self.path
        }
        fn chrono_dirs(&self) -> Vec<PathBuf> {
            vec![]
        }
        fn ailists(&self) -> &omsi_map::AiLists {
            &self.ai
        }
        fn raw_tiles(&self) -> Vec<(i32, i32)> {
            vec![]
        }
        fn has_tile(&self, _: (i32, i32)) -> bool {
            false
        }
        fn date(&self) -> i32 {
            20221010
        }
        fn object_positions(&self) -> &crate::world_data::ObjectPlaces {
            &self.positions
        }
        fn stop_side(&self, _: i64) -> f32 {
            0.0
        }
    }
    /// The depot a bus of plain group `group` gets, from a folder with the depot files
    /// `files` on a map whose groups are `groups` (name, depot file, `[aigroup_depot]`).
    fn plain_group_depots(
        test: &str,
        files: &[&str],
        groups: &[(&str, Option<&str>, bool)],
        chosen: &[&str],
    ) -> Vec<String> {
        let dir = std::env::temp_dir().join(format!("omsi_{test}_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for f in files {
            let text = format!("[name]\n{f} depot\n");
            std::fs::write(dir.join(format!("{f}.hof")), text).unwrap();
        }
        let groups = groups
            .iter()
            .map(|(name, hof, is_depot)| omsi_map::ailists::AiGroup {
                name: name.to_string(),
                hof: hof.map(str::to_string),
                is_depot: *is_depot,
                ..Default::default()
            })
            .collect();
        let w = World {
            path: dir.clone(),
            ai: omsi_map::AiLists {
                groups,
                ..Default::default()
            },
            positions: Default::default(),
        };
        let mut v = crate::timetable_run::tests::script_test_vehicle("", "", "");
        Arc::make_mut(&mut v.ty).def.path = dir.join("car.bus");
        let mut s = ScheduleSim::new(&dir, &w, &crate::SimClock::default());
        let mut got = Vec::new();
        for (i, group) in chosen.iter().enumerate() {
            s.departures.push(Departure {
                time: 0.0,
                trip: 0,
                profile: 0,
                line: "1".into(),
                ai_group: group.to_string(),
                tour: i.to_string(),
                mask: 1023,
                spawned: false,
                one_off: false,
                yesterday: false,
            });
            s.pools
                .insert(group.to_ascii_lowercase(), vec![v.ty.clone()]);
            got.push(s.choose(i, &w).unwrap().hof.unwrap().depot_name());
        }
        std::fs::remove_dir_all(&dir).unwrap();
        got
    }

    /// A plain `[aigroup_2]` runs with the depot file it names, not with the folder's first:
    /// "76K-AI" has no word long enough for the guess by the map's place names.
    #[test]
    fn a_plain_group_runs_with_the_depot_it_names() {
        let files = ["0M_Valley", "76K-AI"];
        let groups = [
            ("By file", Some("76k-ai"), false),
            ("By name", Some("76K-AI depot"), false),
        ];
        assert_eq!(
            plain_group_depots("named_depot", &files, &groups, &["By file", "By name"]),
            ["76K-AI", "76K-AI"]
        );
    }

    /// Groups that share a vehicle folder each keep the depot they name, whichever is asked
    /// first, and another group's longer name does not win.
    #[test]
    fn plain_groups_of_one_folder_keep_their_own_depots() {
        let files = ["Aaa", "Cherryland", "Cherryland Addon"];
        let groups = [
            ("Dennis", Some("Cherryland"), false),
            ("Volvo", Some("Cherryland Addon"), false),
            ("Busses", Some("Cherryland Addon"), true),
        ];
        assert_eq!(
            plain_group_depots(
                "own_depots",
                &files,
                &groups,
                &["Dennis", "Volvo", "Dennis"]
            ),
            ["Cherryland", "Cherryland Addon", "Cherryland"]
        );
    }

    /// Without a depot of its own, or with one the folder does not have, a plain group's bus
    /// still gets the map's depot, else the folder's first.
    #[test]
    fn a_plain_group_without_its_depot_falls_back() {
        let groups = [
            ("Unnamed", None, false),
            ("Missing", Some("X10"), false),
            ("Busses", Some("Cherryland"), true),
        ];
        let chosen = ["Unnamed", "Missing"];
        assert_eq!(
            plain_group_depots("maps_depot", &["Aaa", "Cherryland"], &groups, &chosen),
            ["Cherryland", "Cherryland"]
        );
        assert_eq!(
            plain_group_depots("first_depot", &["Aaa", "Bbb"], &groups, &chosen),
            ["Aaa", "Aaa"]
        );
    }

    /// A .zug must carry the car folder's HOF into BusSetup: its destination
    /// trigger uses that depot to build the [matl_freetex] filename.
    #[test]
    fn zug_choice_supplies_hof_for_destination_texture() {
        let dir = std::env::temp_dir().join(format!("omsi_zug_hof_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("rail.hof"), "[name]\nRail depot\nstringcount_terminus\n1\n[addterminus]\n0\nDepot\nblank.bmp\n[addterminus]\n42\nAirport\nairport.bmp\n").unwrap();
        let w = World {
            path: dir.clone(),
            ai: Default::default(),
            positions: Default::default(),
        };
        let mut v = crate::timetable_run::tests::script_test_vehicle(
            "{trigger:ai_scheduled_settarget}\n(L.L.AI_target_index) 0 (M.V.GetTerminusString) (S.$.destination_texture)\n{end}\n",
            "AI_target_index\nSetLineTo\n",
            "destination_texture\n",
        );
        Arc::make_mut(&mut v.ty).def.path = dir.join("car.ovh");
        let mut s = ScheduleSim::new(&dir, &w, &crate::SimClock::default());
        s.departures.push(Departure {
            time: 0.0,
            trip: 0,
            profile: 0,
            line: "R1".into(),
            ai_group: "Rail".into(),
            tour: "1".into(),
            mask: 1023,
            spawned: false,
            one_off: false,
            yesterday: false,
        });
        s.trains
            .insert("rail".into(), vec![vec![(v.ty.clone(), false)]]);
        let choice = s.choose(0, &w).unwrap();
        assert!(choice.train.is_some());
        let hof = choice.hof.expect("a train needs its car's depot");
        assert_eq!(hof.name, "Rail depot");
        v.host.hof = Some(hof.clone());
        set_ai_destination(&mut v, Some(&hof), "R1", "Airport", &[]);
        assert_eq!(v.var("AI_target_index"), Some(1.0));
        let slot = v.ty.program.str_var("destination_texture").unwrap() as usize;
        assert_eq!(v.state.str_vars[slot], "airport.bmp");
        // The cache is shared with plain AI pools; repeated choices keep the depot.
        assert!(Arc::ptr_eq(
            &hof,
            s.choose(0, &w).unwrap().hof.as_ref().unwrap()
        ));
        std::fs::remove_file(dir.join("rail.hof")).unwrap();
        s.pool_hofs.clear();
        assert!(
            s.choose(0, &w).unwrap().hof.is_none(),
            "a missing HOF must still allow a train"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The cars of the day's trips are read with the map, and are there when one is due (#5433).
    #[test]
    fn a_pool_is_read_ahead_of_its_trip() {
        let dir = std::env::temp_dir().join(format!("omsi_pool_ahead_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("model.cfg"), "").unwrap();
        std::fs::write(dir.join("car.bus"), "[type]\n2\n[model]\nmodel.cfg\n").unwrap();
        let mut ai = omsi_map::AiLists::default();
        ai.groups.push(omsi_map::ailists::AiGroup {
            name: "U-Bahn".into(),
            vehicles: vec![omsi_map::ailists::AiVehicleEntry {
                file: "car.bus".into(),
                ..Default::default()
            }],
            ..Default::default()
        });
        let w = World {
            path: dir.clone(),
            ai,
            positions: Default::default(),
        };
        let mut s = ScheduleSim::new(&dir, &w, &crate::SimClock::default());
        s.departures.push(Departure {
            time: 0.0,
            trip: 0,
            profile: 0,
            line: "U1".into(),
            ai_group: "u-bahn".into(),
            tour: "1".into(),
            mask: 1023,
            spawned: false,
            one_off: false,
            yesterday: false,
        });
        s.load_pools(&w);
        assert_eq!(s.pools["u-bahn"].len(), 1);
        // (nothing is read from the disk any more when the trip is due)
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(s.choose(0, &w).is_some());
    }

    #[test]
    fn full_tour_snapshot_preserves_profiles_passing_stops_and_service_day() {
        let w = World {
            path: std::env::temp_dir().join(format!("omsi_tour_plan_{}", std::process::id())),
            ai: Default::default(),
            positions: Default::default(),
        };
        let mut s = ScheduleSim::new(&w.path, &w, &crate::SimClock::default());
        s.data.trips.push(omsi_timetable::Trip {
            name: "night".into(),
            line: "N1".into(),
            terminus: "Airport".into(),
            stations: vec![10, 20],
            display_name: "track".into(),
            train_reverse: true,
            profiles: vec![omsi_timetable::TripProfile {
                name: "night profile".into(),
                factor: 1.2,
                ..Default::default()
            }],
            ..Default::default()
        });
        s.times = vec![vec![TripTimes {
            stations: vec![(0.0, 30.0), (120.0, 150.0)],
            stops: vec![true, false],
            duration: 150.0,
            ..Default::default()
        }]];
        s.data.bus_stops.push(omsi_timetable::BusStopEntry {
            object_id: 10,
            name: "Start".into(),
            ..Default::default()
        });
        let tt = |name: &str, departure| omsi_timetable::TourTrip {
            trip: name.into(),
            departure,
            profile: 0,
        };
        s.data.lines.push(omsi_timetable::Line {
            name: "N1".into(),
            tours: vec![omsi_timetable::Tour {
                number: "1".into(),
                ai_group: "Depot".into(),
                extra: "1023".into(),
                trips: vec![
                    tt("night", 1439.0),
                    tt("missing", 1440.0),
                    tt("night", 1441.0),
                ],
            }],
            ..Default::default()
        });
        let plan = s.tour_plan(&w, "n1", "1").unwrap();
        assert_eq!(plan.trips.len(), 2);
        assert_eq!(plan.trips[1].source_index, 2);
        assert_eq!(plan.trips[1].trip.departure, 86460.0);
        assert_eq!(plan.trips[1].trip.stops[1].arr, 86580.0);
        assert!(!plan.trips[1].trip.stops[1].stops);
        assert_eq!(plan.trips[0].trip.stops[0].name, "Start");
        assert_eq!(
            plan.trips[0].profile.as_ref().unwrap().name,
            "night profile"
        );
        assert!(plan.trips[0].reverse);
        assert!(s.player_tour.is_none() && s.player_departure.is_none() && !s.purge_player_tour);
        assert!(s.tour_plan(&w, "N1", "unknown").is_err());
        // Selecting only the second known trip must not truncate a later read of its tour.
        let duty = s
            .player_duty(&w, "N1", "1", 86400.0, Some("2"), false)
            .unwrap();
        assert_eq!(duty.trips.len(), 1);
        assert_eq!(duty.first_trip, 1);
        assert_eq!(s.tour_plan(&w, "N1", "1").unwrap().trips.len(), 2);
    }

    #[test]
    fn extra_departure_uses_the_tours_trip_numbers_and_rejects_bad_numbers() {
        let w = World {
            path: std::env::temp_dir().join(format!("omsi_extra_trip_{}", std::process::id())),
            ai: Default::default(),
            positions: Default::default(),
        };
        let mut s = ScheduleSim::new(&w.path, &w, &crate::SimClock::default());
        s.data.trips.push(omsi_timetable::Trip {
            name: "day".into(),
            line: "59".into(),
            terminus: "Depot".into(),
            stations: vec![10],
            display_name: "track".into(),
            ..Default::default()
        });
        s.times = vec![vec![TripTimes {
            stations: vec![(0.0, 30.0)],
            stops: vec![true],
            duration: 30.0,
            ..Default::default()
        }]];
        s.data.bus_stops.push(omsi_timetable::BusStopEntry {
            object_id: 10,
            name: "Start".into(),
            ..Default::default()
        });
        s.data.lines.push(omsi_timetable::Line {
            name: "59".into(),
            tours: vec![omsi_timetable::Tour {
                number: "2".into(),
                ai_group: "Depot".into(),
                extra: "1023".into(),
                trips: vec![
                    omsi_timetable::TourTrip {
                        trip: "missing".into(),
                        departure: 300.0,
                        profile: 0,
                    },
                    omsi_timetable::TourTrip {
                        trip: "day".into(),
                        departure: 360.0,
                        profile: 0,
                    },
                ],
            }],
            ..Default::default()
        });
        assert!(s.extra_departure("59", "2", 0, 36_000.0).is_err());
        assert!(s.extra_departure("59", "2", 2, 36_000.0).is_err());
        let i = s.extra_departure("59", "2", 1, 36_000.0).unwrap();
        assert_eq!(i, 0);
        assert_eq!(s.departures[0].trip, 0);
        assert_eq!(s.departures[0].time, 36_000.0);
        assert_eq!(s.trip_departures[0], vec![0]);
        s.discard_extra_departure(i);
        assert!(s.departures.is_empty() && s.trip_departures[0].is_empty());

        // A one-off runs only while its bus is on the road: not a daily departure on the
        // boards before or after it (#3981).
        let i = s.extra_departure("59", "2", 1, 36_000.0).unwrap();
        assert!(!s.runs(i), "no bus yet: not on the boards");
        s.car_departure.insert(7, i);
        assert!(s.runs(i), "its bus is on the road");
        assert_eq!(s.car_of_departure(i), Some(7));
        s.forget_car(7);
        assert!(!s.runs(i), "gone with its bus, also on the next days");
        assert!(
            s.departures[i].spawned,
            "and never spawned again by the timetable"
        );

        // A LAN player giving up that tour lets its later departures run again, but never
        // the one-off: it had its bus already.
        s.last_tod = 0.0;
        s.set_lan_tours(std::iter::once(("59".to_string(), "2".to_string())).collect());
        s.set_lan_tours(Default::default());
        assert!(
            s.departures[i].spawned,
            "a LAN release does not respawn a one-off"
        );
    }

    #[test]
    fn an_off_day_tour_takes_the_same_trip_of_todays_tour_from_the_ai() {
        let w = World {
            path: std::env::temp_dir().join(format!("omsi_tour_twins_{}", std::process::id())),
            ai: Default::default(),
            positions: Default::default(),
        };
        let mut s = ScheduleSim::new(&w.path, &w, &crate::SimClock::default());
        s.day_bits = (1, 1);
        let dep = |time: f64, tour: &str, mask: i32| Departure {
            time,
            trip: 0,
            profile: 0,
            line: "8".into(),
            ai_group: String::new(),
            tour: tour.into(),
            mask,
            spawned: false,
            one_off: false,
            yesterday: false,
        };
        s.departures = vec![
            dep(40000.0, "ND2", 64),
            dep(40000.0, "RD4", 1),
            dep(42400.0, "RD4", 1),
        ];
        s.reserve_tour("8", "ND2");
        assert!(s.is_player_tour(1));
        assert!(!s.is_player_tour(2));
        assert!(s.departures[1].spawned && !s.departures[2].spawned);
        s.departures = vec![dep(40000.0, "ND2", 65), dep(40000.0, "RD4", 1)];
        s.reserve_tour("8", "ND2");
        assert!(!s.is_player_tour(1));
    }
}
