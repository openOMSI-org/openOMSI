use super::*;

impl TrafficSim {
    /// The debug output of a tick (`OMSI_DEBUG_TRAILERS`, `OMSI_DEBUG_TRAFFIC`,
    /// `OMSI_TRACE_AI`, `OMSI_CHECK_OVERLAP`).
    pub(super) fn debug_tick(
        &mut self,
        debug: bool,
        player: Option<PlayerBox>,
        others: &[(u32, PlayerBox)],
        frames: &[Option<AiFrame>],
    ) {
        if omsi_cfg::flags::OMSI_DEBUG_TRAILERS.is_set() {
            // coupled parts off the level of what pulls them (#140: trains' and articulated
            // buses' rear parts under bridges)
            for c in &self.cars {
                let mut lead_z = c.vehicle.position.z;
                for (k, t) in c.vehicle.trailers.iter().enumerate() {
                    let (pitch, axle, track) = t.debug_pose();
                    if pitch.abs() > 4.0 || (t.position.z - lead_z).abs() > 1.2 {
                        log::info!(
                            "trailer: car {} {} part {k} at ({:.1}, {:.1}, {:.2}) lead z {:.2} pitch {pitch:.1} axle {:?} track {:?} lane {} kind {:?}",
                            c.id,
                            c.vehicle.ty.def.type_name,
                            t.position.x,
                            t.position.y,
                            t.position.z,
                            lead_z,
                            axle,
                            track.map(|p| p.z),
                            c.state.lane,
                            self.net.lanes[c.state.lane].kind
                        );
                    }
                    lead_z = t.position.z;
                }
            }
        }
        if debug {
            // a car pulled round harder than a driver would: what way was it given?
            for (c, fr) in self.cars.iter().zip(frames) {
                if fr.is_none() || c.body.a_lat.abs() < 4.0 || !self.logged_hard.insert(c.id) {
                    continue;
                }
                let st = &c.state;
                let lanes: Vec<String> = std::iter::once(st.lane)
                    .chain(st.upcoming())
                    .take(5)
                    .map(|l| {
                        let l_ = &self.net.lanes[l];
                        format!(
                            "{l} ({} turn {} len {:.1} h {:.0}->{:.0} k {:.3}->{:.3})",
                            l_.name,
                            l_.turn,
                            l_.length(),
                            l_.start_heading(),
                            l_.end_heading(),
                            l_.curvature.first().copied().unwrap_or(0.0),
                            l_.curvature.last().copied().unwrap_or(0.0)
                        )
                    })
                    .collect();
                log::info!(
                    "t={:.1}: car {} {} at {:.1} m/s pulled {:.1} m/s² sideways (steering {:.1}°), bend speed {:.1}, s {:.1}, way {}",
                    self.time,
                    c.id,
                    c.vehicle
                        .ty
                        .def
                        .path
                        .file_stem()
                        .unwrap_or_default()
                        .to_string_lossy(),
                    st.speed,
                    c.body.a_lat,
                    c.body.steer,
                    st.curve_speed(&self.net),
                    st.s,
                    lanes.join(" / ")
                );
            }
        }
        if let Some(f) = self.trace.as_mut() {
            use std::io::Write;
            // the player's vehicle as id 0 (its box centre, half length both ways)
            if let Some((c, h, hl, hw, v)) = player {
                let _ = writeln!(
                    f,
                    "{:.3},0,player,{:.3},{:.3},{:.3},{:.3},0,0,0,{:.3},-1,0,0,0,0,0,0,0,0,0,0,{hl:.2},{hl:.2},{hw:.2},0,,0,None",
                    self.time, c.x, c.y, c.z, h, v
                );
            }
            // (`OMSI_TRACE_AI_BUSES=1`: the timetable buses only)
            let buses_only = omsi_cfg::flags::OMSI_TRACE_AI_BUSES.is_set();
            for (c, fr) in self.cars.iter().zip(frames) {
                let Some(fr) = fr else { continue };
                if buses_only && !c.is_bus() {
                    continue;
                }
                let v = &c.vehicle;
                let lane_heading = self.net.lanes[c.state.lane]
                    .at(c.state.s)
                    .1
                    .rem_euclid(360.0);
                let _ = writeln!(
                    f,
                    "{:.3},{},{},{:.3},{:.3},{:.3},{:.3},{:.3},{:.3},{:.3},{:.3},{},{:.2},{},{},{:.2},{:.2},{},{:.2},{},{},{},{:.2},{:.2},{:.2},{},{},{:.1},{:?},{:.3}",
                    self.time,
                    c.id,
                    v.ty.def
                        .path
                        .file_stem()
                        .unwrap_or_default()
                        .to_string_lossy(),
                    v.position.x,
                    v.position.y,
                    v.position.z,
                    v.heading,
                    v.pitch,
                    v.bank,
                    fr.steer_deg,
                    c.state.speed,
                    c.state.lane,
                    c.state.s,
                    fr.blinker,
                    self.net.lanes[c.state.lane].turn,
                    lane_heading,
                    c.state.lateral,
                    c.at_station() as i32,
                    c.state.acc,
                    c.yielding as i32,
                    c.light_hold as i32,
                    c.passing.is_some() as i32,
                    c.state.front,
                    c.state.rear,
                    c.half_width,
                    c.is_bus() as i32,
                    c.why.0,
                    c.why.1.min(999.0),
                    c.bus.as_ref().map(|b| b.phase),
                    self.net.lanes[c.state.lane].at(c.state.s).0.z
                );
            }
        }
        if omsi_cfg::flags::OMSI_CHECK_OVERLAP.is_set() {
            self.check_overlaps(player, others);
        }
    }

    /// What holds each car that has stood for over a minute (the offscreen traffic health
    /// report): why, its blinker, its light and the lane.
    pub fn stuck_report(&self) -> Vec<String> {
        self.cars
            .iter()
            .filter(|c| c.stopped > 60.0 || (c.stopped > 15.0 && c.state.signal != 0 && c.yielding))
            .map(|c| {
                let st = &c.state;
                let light = self.way_lanes(st, 60.0).into_iter().find_map(|(l, d)| {
                    self.net.lanes[l].traffic_light.and_then(|(ci, li)| self.lights.get(ci).map(|ctl| format!("light {ci}/{li} state {} at {d:.1} (time {:.0}, held {}, cycle {:.0}, phases {:?}, stops {:?})", ctl.state(li), ctl.time, ctl.held, ctl.cycle, ctl.lights, ctl.stops)))
                });
                format!(
                    "car {} {} stood {:.0} s: why {:?} blinker {} yielding {} light_hold {} lane {} ({}) s {:.1}/{:.1} next {:?} {} lead {:?} bus {:?} pos ({:.1}, {:.1}) junction {} [geo_block {:?} squeeze {:?} wait_at {:?} held {} start_timer {:.2} accel_cap {:?} crawl {:.1} passing {} park {} pull_out {:.1} acc {:.2}]",
                    c.id,
                    c.vehicle.ty.def.path.file_stem().unwrap_or_default().to_string_lossy(),
                    c.stopped,
                    c.why,
                    st.signal,
                    c.yielding,
                    c.light_hold,
                    st.lane,
                    self.net.lanes[st.lane].name,
                    st.s,
                    self.net.lanes[st.lane].length(),
                    st.upcoming().take(3).collect::<Vec<_>>(),
                    light.unwrap_or_default(),
                    c.lead_info,
                    c.bus.as_ref().map(|b| b.phase),
                    c.vehicle.position.x,
                    c.vehicle.position.y,
                    c.junction_why,
                    c.geo_block,
                    c.squeeze,
                    c.wait_at,
                    c.held,
                    st.start_timer,
                    st.accel_cap,
                    c.crawl,
                    c.passing.is_some(),
                    c.park.is_some(),
                    c.pull_out,
                    st.acc
                )
            })
            .collect()
    }

    /// `OMSI_CHECK_OVERLAP`: every AI vehicle whose body has got into another's or into a
    /// player's bus (by more than 20 cm), once per pair and 10 s, with what each was doing.
    pub fn check_overlaps(&mut self, player: Option<PlayerBox>, others: &[(u32, PlayerBox)]) {
        static SEEN: std::sync::OnceLock<parking_lot::Mutex<HashMap<(u64, u64), f32>>> =
            std::sync::OnceLock::new();
        let seen = SEEN.get_or_init(|| parking_lot::Mutex::new(HashMap::new()));
        let feet = self.footprints();
        let boxes: Vec<(u64, Footprint)> = player
            .iter()
            .map(|b| (u64::MAX, *b))
            .chain(others.iter().map(|(id, b)| (u64::MAX - 1 - *id as u64, *b)))
            .map(|(id, (c, h, hl, hw, v))| {
                let hr = h.to_radians();
                (
                    id,
                    Footprint {
                        car: usize::MAX,
                        center: c.truncate(),
                        fwd: DVec2::new(hr.sin(), hr.cos()),
                        right: DVec2::new(hr.cos(), -hr.sin()),
                        half_len: hl as f64,
                        half_w: hw as f64,
                        speed: v,
                        z: c.z,
                    },
                )
            })
            .collect();
        let why = |c: &AiCar| {
            format!(
                "{} v {:.1} lane {} s {:.1} lat {:.2} why {:?} passing {} change {}",
                c.vehicle
                    .ty
                    .def
                    .path
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy(),
                c.state.speed,
                c.state.lane,
                c.state.s,
                c.state.lateral,
                c.why,
                c.passing.is_some(),
                c.state.change.is_some()
            )
        };
        for (a, fa) in feet.iter().enumerate() {
            let ca = &self.cars[fa.car];
            let hit = |other: u64, fb: &Footprint, desc: String| {
                if (fa.z - fb.z).abs() > 3.0 || !fa.overlaps(fb, -0.2) {
                    return;
                }
                let key = (ca.id.min(other), ca.id.max(other));
                let mut m = seen.lock();
                if m.get(&key).is_some_and(|t| self.time - *t < 10.0) {
                    return;
                }
                m.insert(key, self.time);
                log::info!(
                    "t={:.1}: OVERLAP car {} ({}) with {} at ({:.1}, {:.1})",
                    self.time,
                    ca.id,
                    why(ca),
                    desc,
                    fa.center.x,
                    fa.center.y
                );
            };
            for fb in feet.iter().skip(a + 1) {
                if fb.car == fa.car {
                    continue;
                }
                let cb = &self.cars[fb.car];
                hit(cb.id, fb, format!("car {} ({})", cb.id, why(cb)));
            }
            for (id, fb) in &boxes {
                hit(
                    *id,
                    fb,
                    format!("player box {} v {:.1}", u64::MAX - id, fb.speed),
                );
            }
        }
    }
}
