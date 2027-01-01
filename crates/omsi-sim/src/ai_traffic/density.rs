//! How much random traffic the map makes now, of which kinds, and the dice.

use super::*;

impl TrafficSim {
    pub fn prime_pull_out_room(&mut self, ty: &VehicleType, bus: bool) {
        let (front, rear, half_width) = extents(ty, if bus { 12.0 } else { 4.5 });
        self.pull_out_room(ty, front, rear, half_width);
    }

    /// How far behind something standing a vehicle of `ty` stops so that it can pull out
    /// round it later (`crate::ai_motion::pull_out_room` against a standing bus with the
    /// oncoming lane 3.3 m over; by vehicle file).
    pub fn pull_out_room(
        &mut self,
        ty: &VehicleType,
        front: f32,
        rear: f32,
        half_width: f32,
    ) -> f32 {
        if let Some(&r) = self.pull_out_rooms.get(&ty.def.path) {
            return r;
        }
        // (a bus 2.5 m wide that stands up to 0.35 m further over than the car: bus and car
        // are rarely both in the middle of the lane)
        let r = crate::ai_motion::pull_out_room(&ty.def, (front, rear, half_width), 1.6, 3.3);
        if omsi_cfg::flags::OMSI_DEBUG_TRAFFIC.is_set() {
            log::info!(
                "pull-out room of {}: {r:.2} m (front {front:.2}, half width {half_width:.2})",
                ty.def
                    .path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
            );
        }
        self.pull_out_rooms.insert(ty.def.path.clone(), r);
        r
    }

    pub fn rand(&mut self) -> u64 {
        let mut x = self.rng;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rng = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    pub fn rand_f(&mut self) -> f64 {
        (self.rand() >> 11) as f64 / (1u64 << 53) as f64
    }

    /// How much traffic group `g` makes now: its curve of `extended_trafficdens.txt` for
    /// today where the file has one (#2206), else its `unsched_trafficdens.txt` factor times
    /// its curve for this day of the week (+1 Monday to Friday, +2 Saturday, +4 Sunday, 0
    /// every day).
    pub fn group_density(&self, g: usize) -> f32 {
        let Some(gr) = self.groups.get(g) else {
            return 0.0;
        };
        if let Some(d) = self.extended_density(g) {
            return d;
        }
        if !self.group_curves {
            // (beside a group the extended file gives a curve today, the others keep the
            // map's own curve)
            return if self.has_extended() {
                gr.factor * self.map_curve()
            } else {
                1.0
            };
        }
        let bit = match self.weekday {
            0..=4 => 1,
            5 => 2,
            _ => 4,
        };
        match gr
            .densities
            .iter()
            .find(|(mask, _)| *mask == 0 || mask & bit != 0)
        {
            Some((_, curve)) => {
                gr.factor * omsi_map::global::curve_at(curve, self.like_hour()).max(0.0)
            }
            None => 0.0,
        }
    }

    /// Group `g`'s density now from `extended_trafficdens.txt`: its scale times its curve for
    /// today (the day of the week, or a public holiday; in school holidays or not). None
    /// where the file gives the group no curve for today.
    pub fn extended_density(&self, g: usize) -> Option<f32> {
        let e = self.extended.get(g)?.as_ref()?;
        let day = omsi_map::extended_dens::day_number(self.weekday, self.holidays.0);
        e.density(day, self.holidays.1, self.hour())
    }

    fn has_extended(&self) -> bool {
        self.extended.iter().any(Option::is_some)
    }

    /// Group `g`'s weight in the street density: the scale of its curve now.
    fn group_factor(&self, g: usize) -> f32 {
        match self.extended.get(g).and_then(Option::as_ref) {
            Some(e) if self.extended_density(g).is_some() => e.factor,
            _ => self.groups[g].factor,
        }
    }

    /// The hour of the day (0 .. 24).
    fn hour(&self) -> f32 {
        (self.day_time.rem_euclid(86400.0) / 3600.0) as f32
    }

    /// Today, for what the calendar does to the map's curves (`day_shape`).
    fn today(&self) -> crate::day_shape::Today {
        crate::day_shape::Today {
            weekday: self.weekday,
            holiday: self.holidays.0,
            school_holiday: self.holidays.1,
        }
    }

    /// The hour the map's curves are read at: a Friday afternoon runs ahead of the clock, but
    /// not where the map tells the days apart itself.
    fn like_hour(&self) -> f32 {
        if self.varied_days && !self.map_has_days() {
            self.today().like_hour(self.hour())
        } else {
            self.hour()
        }
    }

    /// Does the map itself tell the days of the week apart? Then its curves are today's
    /// already, and the calendar takes nothing off them.
    fn map_has_days(&self) -> bool {
        let mut curves = self.groups.iter().flat_map(|g| &g.densities);
        self.has_extended() || (self.group_curves && curves.any(|(mask, _)| *mask != 0))
    }

    /// The map's own street density curve (global.cfg) now.
    fn map_curve(&self) -> f32 {
        omsi_map::global::curve_at(&self.density_curve, self.like_hour()).clamp(0.0, 2.0)
    }

    /// The street traffic density now, 1 = the map's normal level, times the options' share
    /// of random traffic, the player's time-of-day schedule, the day's mood and the weather.
    pub fn street_density(&self) -> f32 {
        let player_factor =
            omsi_map::global::curve_at(&self.player_density_curve, self.hour()).clamp(0.0, 3.0);
        let day = if self.varied_days {
            let calendar = if self.map_has_days() {
                1.0
            } else {
                self.today().traffic(self.hour())
            };
            self.mood.traffic(self.wet) * calendar
        } else {
            1.0
        };
        self.street_density_map() * self.unsched_factor * player_factor * day
    }

    /// How many times the cars asked for the streets around `center` get: by the number of
    /// lanes there and their mean `trafficdensity`, and never more than the road there is has
    /// room for. By the lanes alone a junction of many short ones got the cars of a whole
    /// quarter, and a lone road as many as a town (#5784).
    pub fn road_scale(&self, center: DVec3) -> f32 {
        let radius = self.spawn_radius;
        let area = ((BASE_SPAWN_RADIUS / radius.max(BASE_SPAWN_RADIUS)) as f32).powi(2);
        let (mut lanes, mut sum) = (0, 0.0);
        for i in self.net.lanes_starting_near(center, radius) {
            let l = &self.net.lanes[i];
            if l.kind == LaneKind::Street && (l.start() - center).length() < radius {
                lanes += 1;
                sum += if l.no_cars {
                    0.0
                } else {
                    l.density.clamp(0.0, 4.0)
                };
            }
        }
        let mean = if lanes > 0 { sum / lanes as f32 } else { 1.0 };
        let by_lanes = (lanes as f32 * area / LANES_FOR_TARGET).clamp(1.0, 4.0) * mean.min(2.0);
        by_lanes.min(self.net.traffic_metres(center, radius) * area / ROAD_FOR_TARGET)
    }

    pub fn street_density_map(&self) -> f32 {
        if !self.group_curves && !self.has_extended() {
            return self.map_curve();
        }
        let groups: Vec<usize> = (0..self.groups.len())
            .filter(|&g| {
                self.types
                    .iter()
                    .any(|t| t.3 == g && t.2 == LaneKind::Street)
            })
            .collect();
        let factors: f32 = groups.iter().map(|&g| self.group_factor(g)).sum();
        if factors <= 0.0 {
            return 0.0;
        }
        (groups.iter().map(|&g| self.group_density(g)).sum::<f32>() / factors).clamp(0.0, 2.0)
    }

    /// How much of group `g`'s traffic `lane` carries: the path's `[rule] trafficdensity`
    /// for the group, else the group's default (see `uvg_defaults`).
    pub fn lane_group_density(&self, lane: &crate::traffic::Lane, g: usize) -> f32 {
        match self.group_uvg.get(g).copied().flatten() {
            Some(u) => lane.pool_density(&self.uvg_defaults, u),
            None => lane.density,
        }
    }

    /// How much random traffic a street lane brings (`Lane::density`) where its paths set
    /// densities per group: each group's density there (its `[rule] trafficdensity`, or what
    /// it inherits) times how much traffic the map makes of that group relative to its
    /// first group (the `unsched_trafficdens.txt` factors, never more than the lane's
    /// own), the largest over the groups. A lane open to some traffic stays a little above
    /// 0. Taking the rarest group's rule as it was, BRT Berlin's Kurfürstendamm bus lanes,
    /// open only to ambulances (3.0 at a factor of 0.0002), spawned queues of ambulances.
    /// None: the lane keeps the density its paths gave it (no rules per group, or the map
    /// has no `unsched_trafficdens.txt`).
    pub fn spawn_density(&self, lane: &crate::traffic::Lane) -> Option<f32> {
        if lane.kind != LaneKind::Street || lane.group_density.is_empty() || !self.group_curves {
            return None;
        }
        let reference = self.groups.first().map(|g| g.factor).filter(|f| *f > 0.0)?;
        let mut busiest: Option<f32> = None;
        for (g, group) in self.groups.iter().enumerate() {
            // (a group with no street vehicles brings nobody here)
            let on_streets = self
                .types
                .iter()
                .any(|t| t.3 == g && t.2 == LaneKind::Street);
            let Some(rules) = self
                .group_uvg
                .get(g)
                .copied()
                .flatten()
                .filter(|_| on_streets)
            else {
                continue;
            };
            let density_here = lane.pool_density(&self.uvg_defaults, rules);
            if density_here > 0.0 {
                let weighed = density_here * (group.factor / reference).clamp(0.0, 1.0);
                busiest = Some(busiest.map_or(weighed, |b| b.max(weighed)));
            }
        }
        Some(busiest.map_or(0.0, |d| d.max(SPAWN_DENSITY_FLOOR)))
    }

    /// `spawn_density` for the lanes `lanes` (those of a new tile, or all at the start).
    pub fn set_spawn_densities(&mut self, lanes: std::ops::Range<usize>) {
        for l in lanes {
            if let Some(d) = self
                .net
                .lanes
                .get(l)
                .and_then(|lane| self.spawn_density(lane))
            {
                self.net.lanes[l].density = d;
            }
            self.thin_overtaking_lane(l);
        }
    }

    /// The lanes `added` came in with new tiles: their densities and their share of the traffic,
    /// and those of the older lanes that changed with them.
    pub fn lanes_added(&mut self, added: std::ops::Range<usize>) {
        self.set_spawn_densities(added.clone());
        let weight = |lanes: &[crate::traffic::Lane]| -> f64 {
            lanes.iter().filter_map(street_lane_weight).sum()
        };
        let mut reopened = std::mem::take(&mut self.net.reopened);
        if reopened.is_empty() {
            self.street_weight += weight(&self.net.lanes[added]);
            return;
        }
        reopened.sort_unstable();
        reopened.dedup();
        for &l in &reopened {
            self.set_spawn_densities(l..l + 1);
        }
        self.street_weight = weight(&self.net.lanes);
    }

    /// A random vehicle type for a lane of `kind`: on a street `lane`, of the groups that
    /// lane carries, as much as it carries of each.
    pub fn pick_type(&mut self, kind: LaneKind, lane: Option<usize>) -> Option<Arc<VehicleType>> {
        // a vehicle's share: its weight within its group times what the group makes now
        let group_weight: Vec<f32> = (0..self.groups.len())
            .map(|g| {
                self.types
                    .iter()
                    .filter(|t| t.3 == g && t.2 == kind)
                    .map(|t| t.1)
                    .sum::<f32>()
            })
            .collect();
        let dens: Vec<f32> = (0..self.groups.len())
            .map(|g| {
                if kind == LaneKind::Street {
                    let here = lane
                        .and_then(|i| self.net.lanes.get(i))
                        .map(|l| self.lane_group_density(l, g))
                        .unwrap_or(1.0);
                    self.group_density(g) * here
                } else {
                    1.0
                }
            })
            .collect();
        // (and only the vehicles the lane is open to: Grundorf's trucks where it says
        // `trucks`, Omsi.exe 0x71d714)
        let barred: Vec<*const VehicleType> = match lane
            .filter(|_| kind == LaneKind::Street)
            .and_then(|i| self.net.lanes.get(i))
        {
            Some(l) => self
                .types
                .iter()
                .filter(|t| !l.allows(t.0.def.ai_veh_type))
                .map(|t| Arc::as_ptr(&t.0))
                .collect(),
            None => Vec::new(),
        };
        let weight = |t: &(Arc<VehicleType>, f32, LaneKind, usize)| -> f32 {
            let gw = group_weight.get(t.3).copied().unwrap_or(0.0);
            if gw <= 0.0 || barred.contains(&Arc::as_ptr(&t.0)) {
                0.0
            } else {
                t.1 / gw * dens.get(t.3).copied().unwrap_or(0.0)
            }
        };
        let total: f32 = self.types.iter().filter(|t| t.2 == kind).map(weight).sum();
        if total <= 0.0 {
            return None;
        }
        let mut x = self.rand_f() as f32 * total;
        for t in self.types.iter().filter(|t| t.2 == kind) {
            let w = weight(t);
            if x < w {
                return Some(t.0.clone());
            }
            x -= w;
        }
        self.types
            .iter()
            .filter(|t| t.2 == kind)
            .next_back()
            .map(|t| t.0.clone())
    }
}

/// The least `spawn_density` of a lane open to some random traffic.
pub const SPAWN_DENSITY_FLOOR: f32 = 0.05;

/// The road around a player that gets as many random cars as the options ask for: metres of
/// lane as `Network::traffic_metres` counts them, in a circle of `BASE_SPAWN_RADIUS`.
const ROAD_FOR_TARGET: f32 = 7000.0;
/// The same as a number of lanes.
const LANES_FOR_TARGET: f32 = 250.0;

#[cfg(test)]
mod tests {
    use super::super::scenario_tests::{Fixture, traffic};

    #[test]
    fn the_cars_follow_the_road_there_is_and_not_its_number_of_lanes() {
        use crate::ai_traffic::lateral_tests::{net_of, street};
        let f = Fixture::new();
        let scale = |lanes: Vec<crate::traffic::Lane>, radius: f64| {
            let mut sim = traffic(&f, net_of(lanes, &[]));
            sim.spawn_radius = radius;
            sim.road_scale(glam::DVec3::ZERO)
        };
        let road = |density: f32| {
            let mut l = street(0.0, -300.0, 0.0, 600.0);
            l.density = density;
            l
        };
        let whole = scale(vec![road(1.0)], 400.0);
        assert!((whole - 600.0 / super::ROAD_FOR_TARGET).abs() < 1e-3);
        let pieces = (0..60).map(|k| street(0.0, -300.0 + 10.0 * k as f64, 0.0, 10.0));
        assert!((scale(pieces.collect(), 400.0) - whole).abs() < 1e-3);
        assert!((scale(vec![road(0.5)], 400.0) - whole / 2.0).abs() < 1e-3);
        assert_eq!(scale(vec![road(0.0)], 400.0), 0.0);
        let through = scale(vec![street(0.0, -600.0, 0.0, 1200.0)], 400.0);
        assert!(
            (through - 800.0 / super::ROAD_FOR_TARGET).abs() < 0.01,
            "{through}"
        );
        let fork = |closed: bool| {
            let mut lanes = vec![road(1.0), street(0.0, 300.0, 0.0, 600.0)];
            lanes.push(street(0.0, 300.0, 5.0, 600.0));
            lanes[2].no_cars = closed;
            scale(lanes, 400.0)
        };
        let on = scale(vec![road(1.0), street(0.0, 300.0, 0.0, 600.0)], 400.0);
        assert!(
            (fork(false) - on).abs() < 1e-3,
            "a car takes one of two ways"
        );
        assert!((fork(true) - on).abs() < 1e-3, "a bus lane is no way on");
        let town = |k: usize| scale(vec![road(1.0); k], 400.0);
        assert_eq!((town(100), town(500)), (1.0, 2.0), "a town keeps its cars");
        let wide = 400.0 * 2.0_f64.sqrt();
        assert!((town(500) - scale(vec![road(1.0); 1000], wide)).abs() < 1e-3);
    }

    #[test]
    fn a_motorway_is_filled_by_the_weight_it_is_counted_with() {
        use crate::ai_traffic::dormant::street_lane_weight;
        use crate::ai_traffic::lateral_tests::{net_of, street};
        let weights = |limit: f32| {
            let mut l = street(0.0, -300.0, 0.0, 600.0);
            l.speed_limit_kmh = Some(limit);
            let filled = street_lane_weight(&l).unwrap();
            let counted = net_of(vec![l], &[]).traffic_metres(glam::DVec3::ZERO, 400.0);
            (filled, f64::from(counted))
        };
        for (limit, metres) in [(30.0, 600.0), (50.0, 600.0), (75.0, 900.0), (120.0, 1200.0)] {
            let (filled, counted) = weights(limit);
            assert!((filled - metres).abs() < 0.1, "{limit} km/h: {filled}");
            assert!((counted - metres).abs() < 0.1, "{limit} km/h: {counted}");
        }
    }

    #[test]
    fn player_schedule_scales_the_maps_traffic_curve_over_time() {
        let f = Fixture::new();
        let mut sim = traffic(&f, crate::traffic::Network::default());
        sim.density_curve = vec![(0.0, 0.8), (24.0, 0.8)];
        sim.player_density_curve = vec![
            (0.0, 0.5),
            (6.0, 2.0),
            (9.0, 1.0),
            (15.0, 1.0),
            (18.0, 0.5),
            (24.0, 0.5),
        ];

        sim.day_time = 3.0 * 3600.0;
        assert!((sim.street_density() - 1.0).abs() < 0.001);
        sim.day_time = 12.0 * 3600.0;
        assert!((sim.street_density() - 0.8).abs() < 0.001);
        sim.day_time = 21.0 * 3600.0;
        assert!((sim.street_density() - 0.4).abs() < 0.001);
    }

    #[test]
    fn the_mood_and_rain_only_ever_thin_the_traffic_the_player_asked_for() {
        let f = Fixture::new();
        let mut sim = traffic(&f, crate::traffic::Network::default());
        sim.density_curve = vec![(0.0, 1.0), (24.0, 1.0)];
        let asked = sim.street_density();
        println!("seed  dry    rain   (cars for 60 asked)");
        let mut seen = std::collections::BTreeSet::new();
        for seed in 1..=8 {
            sim.mood = crate::day_mood::DayMood::from_seed(seed);
            sim.varied_days = false;
            sim.wet = true;
            assert_eq!(sim.street_density(), asked, "the switch is off");
            sim.varied_days = true;
            sim.day_time = 10.0 * 3600.0;
            sim.weekday = 6;
            let sunday = sim.street_density();
            sim.weekday = 0;
            sim.wet = false;
            assert!(sunday < sim.street_density(), "a Sunday is quieter");
            let dry = sim.street_density();
            sim.wet = true;
            let rain = sim.street_density();
            println!("{seed:>4}  {:>4.0}  {:>5.0}", dry * 60.0, rain * 60.0);
            assert!(rain < dry && dry <= asked, "{rain} {dry} {asked}");
            seen.insert((dry * 60.0).round() as i32);
        }
        assert!(seen.len() > 1, "{seen:?}");
        sim.set_lan_seed(7);
        sim.wet = false;
        assert_eq!(sim.street_density(), asked);
    }

    #[test]
    fn a_lane_opened_by_a_new_tile_counts_and_leaves_the_one_beside_it() {
        use crate::ai_traffic::dormant::street_lane_weight;
        use crate::ai_traffic::lateral_tests::street;
        let road = |x: f64, y: f64, density: f32| {
            let mut l = street(x, y, 0.0, 100.0);
            (l.source, l.speed_limit_kmh, l.density) = (1, Some(100.0), density);
            l
        };
        // the fast lane, the closed one beside it, and the first half of what lies on that
        let half = |y: f64| {
            let mut l = street(0.0, y, 0.0, 50.0);
            (l.source, l.speed_limit_kmh, l.density) = (1, Some(100.0), 1.0);
            l
        };
        let mut net = crate::ai_traffic::lateral_tests::net_of(
            vec![road(-3.5, 0.0, 1.0), road(0.0, 0.0, 0.0), half(0.0)],
            &[],
        );
        (net.lanes[0].right, net.lanes[1].left) = (Some(1), Some(0));
        net.half_covered = vec![1];
        let f = Fixture::new();
        let mut sim = traffic(&f, net);
        let before = sim.net.lanes[0].density;
        let added = sim
            .net
            .extend(vec![half(50.0)], crate::traffic::LINK_TOLERANCE);
        sim.lanes_added(added);
        assert!(sim.net.lanes[1].density > 0.0, "it stayed closed");
        assert_eq!(sim.net.lanes[0].density, before);
        let sum: f64 = sim.net.lanes.iter().filter_map(street_lane_weight).sum();
        assert!((sim.street_weight - sum).abs() < 1e-6);
    }

    /// With fewer cars in its overtaking lane the streets around got them, and jammed (Grande
    /// Porto, MAR Shopping).
    #[test]
    fn a_road_opened_again_keeps_the_share_of_the_splines_laid_on_it() {
        use crate::ai_traffic::dormant::street_lane_weight;
        use crate::ai_traffic::lateral_tests::{net_of, street};
        let road = |x: f64, density: f32| {
            let mut l = street(x, 0.0, 0.0, 100.0);
            (l.source, l.speed_limit_kmh, l.density) = (1, Some(100.0), density);
            l
        };
        let lanes = vec![
            road(-3.5, 0.0),
            road(0.0, 0.0),
            road(-3.5, 6.0),
            road(0.0, 6.0),
        ];
        let mut net = net_of(lanes, &[(0, 1)]);
        let share = |net: &crate::traffic::Network| -> f64 {
            net.lanes.iter().filter_map(street_lane_weight).sum()
        };
        let before = share(&net);
        net.open_covered_lanes(0);
        let sim = traffic(&Fixture::new(), net);
        assert!(sim.net.lanes[2].density == 0.0, "still open");
        assert!(
            (share(&sim.net) - before).abs() < 0.1,
            "{before} {}",
            share(&sim.net)
        );
    }
}
