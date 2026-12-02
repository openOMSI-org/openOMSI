//! A charter trip on a free drive (`--charter-from`, `--charter-to`, `--charter-size`, from
//! the launcher's Drive page): a group waits at a pick-up place and the player takes them to
//! their destination.
//!
//! The two places are stops the game puts down itself where the launcher's map was clicked
//! (see `omsi_sim::people::charter`): on the road nearest the point, the bus's stop in the
//! lane's middle and the group on the kerb beside it. They are put down once the tiles there
//! are loaded; the group turns up when the bus comes within the stops' range (the people's
//! own rule: nobody waits where nobody sees them).
//!
//! The navigator shows the way to the pick-up, then to the destination. Once everybody is
//! aboard the trip gets a time to arrive by, from the length of the route at a city bus's
//! pace; at the destination, when the last of the group is off, the summary says how it
//! went: the times, the distance, how smoothly it was driven and the fare.

use glam::{DVec2, DVec3};
use omsi_sim::people::charter::{CHARTER_DEST, CHARTER_PICKUP, CharterStops};
use omsi_sim::traffic::{LaneKind, Network};

/// The group's destination as the people know it: the destination's name with a zero-width
/// space after it - shown as the name, but no stop of the map is called that, so none of the
/// group gets off at a stop of the same name and nobody else counts as one of them.
fn dest_key(name: &str) -> String {
    format!(
        "{}\u{200b}",
        if name.trim().is_empty() {
            "Destination"
        } else {
            name.trim()
        }
    )
}

/// How far (m) from a clicked point a road may be to put a stop on it.
const ROAD_REACH: f64 = 40.0;
/// A city bus's pace on the way, as a share of the limits of the route's lanes, and a
/// minute's slack for every 3 km - the time to arrive by.
const PACE: f64 = 0.62;
/// Comfort: a braking or pulling away over this (m/s²), or a bend over this sideways.
const HARSH_LONG: f32 = 3.2;
const HARSH_LAT: f32 = 3.0;

/// One of the trip's places: world metres and its name.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Place {
    pub at: DVec2,
    pub name: String,
}

/// `x;y;name` as the launcher writes it.
pub(crate) fn parse_place(s: &str) -> Option<Place> {
    let mut it = s.splitn(3, ';');
    let x: f64 = it.next()?.trim().parse().ok()?;
    let y: f64 = it.next()?.trim().parse().ok()?;
    let name = it.next().unwrap_or("").trim().to_string();
    (x.is_finite() && y.is_finite()).then_some(Place {
        at: DVec2::new(x, y),
        name,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Phase {
    /// On the way to the pick-up.
    ToPickup,
    /// At the pick-up, the group getting on.
    Boarding,
    /// The group aboard, on the way to the destination.
    ToDest,
    Done,
}

/// What the summary shows.
#[derive(Debug, Clone)]
pub(crate) struct Summary {
    pub from: String,
    pub to: String,
    pub carried: usize,
    pub booked: usize,
    /// Clock times (seconds since midnight) of the departure, the time to arrive by and the
    /// arrival.
    pub depart: f64,
    pub due: Option<f64>,
    pub arrive: f64,
    pub km: f64,
    pub harsh_brakes: u32,
    pub harsh_bends: u32,
    /// 0 - 100.
    pub comfort: u32,
    pub fare: f64,
    /// The group got off somewhere else than at the destination.
    pub elsewhere: bool,
}

impl Summary {
    /// Minutes early (negative) or late against the time to arrive by.
    pub fn late_min(&self) -> Option<f64> {
        let due = self.due?;
        let mut d = self.arrive - due;
        // (over midnight)
        if d < -43_200.0 {
            d += 86_400.0;
        } else if d > 43_200.0 {
            d -= 86_400.0;
        }
        Some(d / 60.0)
    }

    pub fn stars(&self) -> u8 {
        let mut s = 5i32;
        if let Some(late) = self.late_min() {
            if late > 10.0 {
                s -= 2;
            } else if late > 3.0 {
                s -= 1;
            }
        }
        if self.comfort < 50 {
            s -= 2;
        } else if self.comfort < 80 {
            s -= 1;
        }
        if self.elsewhere || self.carried < self.booked {
            s -= 1;
        }
        s.clamp(1, 5) as u8
    }
}

#[derive(Debug, Default)]
struct Comfort {
    last: Option<(f32, f64)>,
    long: f32,
    lat: f32,
    cool_brake: f32,
    cool_bend: f32,
    brakes: u32,
    bends: u32,
}

impl Comfort {
    /// One frame of the bus: speed (m/s) and heading (degrees).
    fn step(&mut self, dt: f32, speed: f32, heading: f64) {
        if dt <= 0.0 {
            return;
        }
        if let Some((v0, h0)) = self.last {
            let mut dh = heading - h0;
            if dh > 180.0 {
                dh -= 360.0;
            } else if dh < -180.0 {
                dh += 360.0;
            }
            let long = (speed - v0) / dt;
            let lat = speed * (dh.to_radians() as f32) / dt;
            // (eased over a fraction of a second: a bump is no braking)
            let k = (dt * 4.0).min(1.0);
            self.long += (long - self.long) * k;
            self.lat += (lat - self.lat) * k;
        }
        self.last = Some((speed, heading));
        self.cool_brake = (self.cool_brake - dt).max(0.0);
        self.cool_bend = (self.cool_bend - dt).max(0.0);
        if self.long.abs() > HARSH_LONG && self.cool_brake == 0.0 {
            self.brakes += 1;
            self.cool_brake = 3.0;
        }
        if self.lat.abs() > HARSH_LAT && speed > 3.0 && self.cool_bend == 0.0 {
            self.bends += 1;
            self.cool_bend = 3.0;
        }
    }

    fn score(&self, km: f64) -> u32 {
        // (a harsh moment a kilometre costs most; one on a long trip less)
        let per_km = (self.brakes as f64 * 6.0 + self.bends as f64 * 5.0) / km.max(1.0).sqrt();
        (100.0 - per_km).clamp(0.0, 100.0).round() as u32
    }
}

pub(crate) struct Charter {
    pub from: Place,
    pub to: Place,
    pub size: usize,
    pub phase: Phase,
    placed: [bool; 2],
    retry: f32,
    /// The length (m) of the navigator's route to the destination, once it has one.
    pub route_m: Option<f64>,
    depart: Option<f64>,
    due: Option<f64>,
    odo_start: f64,
    carried: usize,
    comfort: Comfort,
    told_near: bool,
    /// Seconds until the navigator's route is looked for again (none was found).
    pub nav_retry: f32,
    pub summary: Option<Summary>,
}

impl Charter {
    pub(crate) fn from_args(args: &crate::Args) -> Option<Charter> {
        let from = parse_place(args.charter_from.as_deref()?)?;
        let to = parse_place(args.charter_to.as_deref()?)?;
        let size = args.charter_size.unwrap_or(20).clamp(1, 200) as usize;
        log::info!(
            "charter: {size} from '{}' ({:.0}, {:.0}) to '{}' ({:.0}, {:.0})",
            from.name,
            from.at.x,
            from.at.y,
            to.name,
            to.at.x,
            to.at.y
        );
        Some(Charter {
            from,
            to,
            size,
            phase: Phase::ToPickup,
            placed: [false; 2],
            retry: 0.0,
            route_m: None,
            depart: None,
            due: None,
            odo_start: 0.0,
            carried: 0,
            comfort: Comfort::default(),
            told_near: false,
            nav_retry: 0.0,
            summary: None,
        })
    }

    /// Where the navigator should lead now, with the route's key: the pick-up, then the
    /// destination.
    pub(crate) fn nav_target(&self) -> Option<(&'static str, DVec2)> {
        match self.phase {
            Phase::ToPickup | Phase::Boarding => Some(("charter:pickup", self.from.at)),
            Phase::ToDest => Some(("charter:dest", self.to.at)),
            Phase::Done => None,
        }
    }
}

/// The lane path from `from` to `to` on `net`: (lanes, metres), or None where either is off
/// the roads or no way joins them.
pub(crate) fn route(
    net: &Network,
    from: DVec3,
    heading: f64,
    to: DVec2,
) -> Option<(Vec<usize>, f64)> {
    let start = start_lane(net, from, heading)?;
    let (target, _, d) = net.nearest_lane(DVec3::new(to.x, to.y, from.z), LaneKind::Street)?;
    if d > ROAD_REACH * 2.0 {
        return None;
    }
    let lanes = net.shortest_path(start, target)?;
    let m = lanes
        .iter()
        .map(|&l| net.lanes[l].length() as f64)
        .sum::<f64>();
    Some((lanes, m))
}

/// The lane the bus is on: the nearest street lane going its way.
fn start_lane(net: &Network, at: DVec3, heading: f64) -> Option<usize> {
    let (l, s, _) = net.nearest_lane(at, LaneKind::Street)?;
    let (_, h) = net.lanes[l].at(s);
    let mut d = (h as f64 - heading).rem_euclid(360.0);
    if d > 180.0 {
        d = 360.0 - d;
    }
    if d < 100.0 {
        return Some(l);
    }
    // (the opposite lane was nearer: the one beside it going the bus's way)
    let ahead = at + DVec3::new(heading.to_radians().sin(), heading.to_radians().cos(), 0.0) * 2.0;
    net.nearest_lane(ahead, LaneKind::Street).map(|x| x.0)
}

/// How long (s) the route `lanes` takes at a city bus's pace.
pub(crate) fn route_secs(net: &Network, lanes: &[usize]) -> f64 {
    let drive: f64 = lanes
        .iter()
        .map(|&l| {
            let lane = &net.lanes[l];
            let limit = if lane.speed_limit_kmh > 5.0 {
                lane.speed_limit_kmh as f64
            } else {
                50.0
            };
            lane.length() as f64 / (limit / 3.6 * PACE)
        })
        .sum();
    let km = lanes
        .iter()
        .map(|&l| net.lanes[l].length() as f64)
        .sum::<f64>()
        / 1000.0;
    drive + 60.0 * (1.0 + km / 3.0)
}

/// Where a stop goes for clicked point `at`: the nearest street lane's point (the bus's
/// place), its heading and how far beside it the kerb is.
fn stop_place(net: &Network, at: DVec2, z: f64) -> Option<(DVec3, f64, f64)> {
    let (l, s, d) = net.nearest_lane(DVec3::new(at.x, at.y, z), LaneKind::Street)?;
    if d > ROAD_REACH {
        return None;
    }
    let lane = &net.lanes[l];
    let (pos, heading) = lane.at(s);
    let kerb = (lane.width as f64 / 2.0).clamp(1.2, 3.0) + 1.3;
    Some((pos, heading as f64, kerb))
}

/// The fare: a booking, and so much a kilometre a passenger.
fn fare(km: f64, carried: usize) -> f64 {
    (80.0 + km * (2.4 + 0.12 * carried as f64)).round()
}

pub(crate) fn clock_text(t: f64) -> String {
    let t = t.rem_euclid(86_400.0) as u32;
    format!("{:02}:{:02}", t / 3600, t / 60 % 60)
}

impl crate::App {
    fn charter_notice(&mut self, text: String, secs: f32) {
        crate::ui::push_notice(
            &mut self.menus.notices,
            crate::ui::Notice {
                kind: crate::ui::NoticeKind::Info,
                text,
                left: secs,
                total: secs,
            },
        );
    }

    /// The charter trip's step (once a frame).
    pub(crate) fn frame_charter(&mut self, dt: f32) {
        let Some(c) = self.session.charter.as_mut() else {
            return;
        };
        if c.phase == Phase::Done {
            return;
        }
        let (Some(h), Some(w)) = (self.session.humans.as_mut(), self.world.as_ref()) else {
            return;
        };
        if h.charter.is_none() {
            h.charter = Some(CharterStops {
                pickup: CHARTER_PICKUP,
                dest: CHARTER_DEST,
                dest_name: dest_key(&c.to.name),
                active: true,
            });
        }
        // the two stops, once the roads and the ground there are loaded
        c.retry -= dt;
        if !(c.placed[0] && c.placed[1]) && c.retry <= 0.0 {
            c.retry = 1.0;
            if let Some(t) = self.session.traffic.as_ref() {
                let net = &t.sim.net;
                for (k, (id, place)) in [(CHARTER_PICKUP, &c.from), (CHARTER_DEST, &c.to)]
                    .into_iter()
                    .enumerate()
                {
                    if c.placed[k] {
                        continue;
                    }
                    let ground = w.walk_height(place.at.x, place.at.y);
                    let Some(gz) = ground else { continue };
                    let Some((pos, heading, kerb)) = stop_place(net, place.at, gz) else {
                        continue;
                    };
                    let name = if k == 0 {
                        place.name.clone()
                    } else {
                        dest_key(&place.name)
                    };
                    let room = if k == 0 { c.size } else { 2 };
                    c.placed[k] = h.add_charter_stop(
                        &*w.data(),
                        Some(net),
                        id,
                        &name,
                        pos,
                        heading,
                        kerb,
                        room,
                    );
                    if c.placed[k] {
                        log::info!(
                            "charter: {} stop put down at ({:.1}, {:.1}) heading {heading:.0}",
                            if k == 0 { "pick-up" } else { "destination" },
                            pos.x,
                            pos.y
                        );
                    }
                }
            }
        }
        let key = dest_key(&c.to.name);
        let (waiting, aboard) = h.charter_counts(CHARTER_PICKUP, &key);
        let bus = self.player.as_ref().map(|p| {
            (
                p.vehicle.position,
                p.vehicle.heading,
                p.vehicle.physics.velocity_kmh() / 3.6,
                p.vehicle.odometer_km(),
            )
        });
        // the group, as many as the bus has room for, once their stop is in range
        if matches!(c.phase, Phase::ToPickup | Phase::Boarding)
            && c.placed[0]
            && h.charter_stop_near(CHARTER_PICKUP)
        {
            let room = h
                .seats
                .get(&crate::humans::BusId::Player)
                .map_or(c.size, |s| s.len().max(1));
            let want = c.size.min(room);
            let mut have = waiting + aboard;
            while have < want {
                if h.spawn_charter(&*w.data(), CHARTER_PICKUP, &key).is_none() {
                    break;
                }
                have += 1;
            }
        }
        let Some((pos, heading, speed, odo)) = bus else {
            return;
        };
        let to_pickup = (pos.truncate() - c.from.at).length();
        let to_dest = (pos.truncate() - c.to.at).length();
        let mut note: Option<(String, f32)> = None;
        match c.phase {
            Phase::ToPickup => {
                if !c.told_near && to_pickup < 250.0 {
                    c.told_near = true;
                    note = Some((
                        format!(
                            "Charter: your group waits at {} - stop beside them and open the doors",
                            c.from.name
                        ),
                        8.0,
                    ));
                }
                if aboard > 0 {
                    c.phase = Phase::Boarding;
                }
            }
            Phase::Boarding => {
                // everybody aboard (or the bus full and away): off to the destination
                let away = to_pickup > 80.0;
                if (waiting == 0 && aboard > 0 && speed.abs() < 3.0) || (away && aboard > 0) {
                    c.phase = Phase::ToDest;
                    c.carried = aboard;
                    c.depart = Some(self.clock.time);
                    c.odo_start = odo;
                    c.route_m = None;
                    c.comfort = Comfort::default();
                    note = Some((
                        format!(
                            "Charter: {aboard} aboard - to {}. The navigator shows the way",
                            c.to.name
                        ),
                        8.0,
                    ));
                }
                if aboard == 0 && away {
                    c.phase = Phase::ToPickup;
                }
            }
            Phase::ToDest => {
                c.carried = c.carried.max(aboard);
                c.comfort.step(dt, speed, heading);
                // the time to arrive by, once the navigator has the route
                if c.due.is_none() {
                    if let (Some(m), Some(nav)) = (c.route_m, self.menus.navigator.as_ref()) {
                        let secs = nav
                            .map_net()
                            .or(self.session.traffic.as_ref().map(|t| &t.sim.net))
                            .and_then(|net| {
                                route(net, pos, heading, c.to.at).map(|(l, _)| route_secs(net, &l))
                            })
                            .unwrap_or(m / (30.0 / 3.6) + 120.0);
                        let due = c.depart.unwrap_or(self.clock.time) + secs;
                        c.due = Some(due);
                        note = Some((
                            format!(
                                "Charter: {:.1} km to {} - arrive by {}",
                                m / 1000.0,
                                c.to.name,
                                clock_text(due)
                            ),
                            10.0,
                        ));
                    }
                }
                if aboard == 0 {
                    let km = (odo - c.odo_start).max(0.0);
                    let s = Summary {
                        from: c.from.name.clone(),
                        to: c.to.name.clone(),
                        carried: c.carried,
                        booked: c.size,
                        depart: c.depart.unwrap_or(self.clock.time),
                        due: c.due,
                        arrive: self.clock.time,
                        km,
                        harsh_brakes: c.comfort.brakes,
                        harsh_bends: c.comfort.bends,
                        comfort: c.comfort.score(km),
                        fare: fare(km, c.carried),
                        elsewhere: to_dest > 150.0,
                    };
                    log::info!("charter: done {s:?}");
                    c.summary = Some(s);
                    c.phase = Phase::Done;
                    if let Some(st) = h.charter.as_mut() {
                        st.active = false;
                    }
                    note = Some(("Charter trip complete".into(), 5.0));
                }
            }
            Phase::Done => {}
        }
        let done = c.phase == Phase::Done;
        if let Some((text, secs)) = note {
            self.charter_notice(text, secs);
        }
        if done {
            if let Some(s) = self
                .session
                .charter
                .as_ref()
                .and_then(|c| c.summary.clone())
            {
                self.menus.game_panels.charter =
                    Some(crate::game_panels::charter_panel::CharterPanel::new(s));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_come_as_the_launcher_writes_them() {
        assert_eq!(
            parse_place("1200.5;-35;Rathaus; Nord"),
            Some(Place {
                at: DVec2::new(1200.5, -35.0),
                name: "Rathaus; Nord".into()
            })
        );
        assert_eq!(parse_place("1;2").map(|p| p.name), Some(String::new()));
        assert_eq!(parse_place("x;2;a"), None);
        assert_eq!(parse_place("NaN;2;a"), None);
    }

    #[test]
    fn the_summary_weighs_lateness_and_comfort() {
        let s = Summary {
            from: "A".into(),
            to: "B".into(),
            carried: 20,
            booked: 20,
            depart: 9.0 * 3600.0,
            due: Some(9.5 * 3600.0),
            arrive: 9.5 * 3600.0 - 60.0,
            km: 12.0,
            harsh_brakes: 0,
            harsh_bends: 0,
            comfort: 95,
            fare: fare(12.0, 20),
            elsewhere: false,
        };
        assert_eq!(s.stars(), 5);
        assert!((s.late_min().unwrap() + 1.0).abs() < 1e-9);
        let late = Summary {
            arrive: 9.5 * 3600.0 + 15.0 * 60.0,
            comfort: 60,
            ..s.clone()
        };
        assert_eq!(late.stars(), 2);
        // (a trip over midnight is not a day early)
        let night = Summary {
            due: Some(86_000.0),
            arrive: 200.0,
            ..s
        };
        assert!((night.late_min().unwrap() - 10.0).abs() < 1e-9);
    }

    #[test]
    fn a_harsh_stop_counts_once_and_smooth_driving_none() {
        let mut c = Comfort::default();
        for _ in 0..200 {
            c.step(0.02, 10.0, 0.0);
        }
        assert_eq!((c.brakes, c.bends), (0, 0));
        // 10 m/s to standing in one second: 10 m/s²
        let mut v = 10.0;
        for _ in 0..50 {
            v = (v - 0.2f32).max(0.0);
            c.step(0.02, v, 0.0);
        }
        assert_eq!(c.brakes, 1);
        assert_eq!(c.score(1.0), 94);
    }
}
