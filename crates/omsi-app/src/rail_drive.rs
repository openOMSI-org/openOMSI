//! Driving a rail vehicle (a tram, a train): the player's vehicle is bound to the track.
//! Its own physics give its speed along the rails; where it stands and which way it faces
//! come from the rail lanes of the map's paths, as the AI trains' do. At a fork it takes
//! the branch its indicator points to (Berlin's trams set their points so), else the
//! branch the switch is set to, else the straightest - and throws the points it runs over
//! (`World::set_switches`), so they move with it.
//!
//! A vehicle is rail-bound when its file says so: `[rail_body_osc]`, a `[contact_shoe]` or
//! `[boogies]`.

use crate::player::Player;
use crate::scene::World;
use glam::DVec3;
use omsi_sim::rail::trail::{Spot, Trail};
use omsi_sim::traffic::{LaneKind, Network};

/// Where on the track the vehicle is.
#[derive(Debug, Clone)]
pub(crate) struct RailDrive {
    pub lane: usize,
    pub s: f32,
    /// The vehicle faces the lane's direction (else it drives it backwards).
    pub along: bool,
    /// The track the vehicle has come along - where its coupled parts are placed (see
    /// `VehicleInstance::retrail`), and where it goes back backing (`omsi_sim::rail::Trail`).
    trail: Trail,
    /// Distance travelled along the track (forward positive).
    u: f64,
    /// The body on its springs (see `omsi_sim::rail::Body`) and the heading of the last frame.
    body: omsi_sim::rail::Body,
    last_heading: Option<f64>,
}

/// How much trail is kept behind the vehicle (m): a long train's length.
const TRAIL: f64 = 400.0;
/// How much of the track ahead of the origin is kept while backing (m): where its front
/// bogie and the parts hung ahead of it stand.
const AHEAD: f64 = 30.0;

/// Whether the vehicle the arguments name is bound to rails (it then needs the rail
/// network the traffic builds, with or without cars).
pub(crate) fn args_rail(args: &crate::Args) -> bool {
    args.bus
        .as_deref()
        .map(|b| omsi_cfg::resolve_path(&args.root, b))
        .and_then(|p| omsi_vehicle::Vehicle::load(&p).ok())
        .is_some_and(|d| is_rail(&d))
}

/// Whether the vehicle `def` is bound to rails.
pub(crate) fn is_rail(def: &omsi_vehicle::Vehicle) -> bool {
    def.is_rail()
}

/// Beyond this the vehicle was not put on the track beside it: `attach` had to reach for a
/// lane far away, which puts a tram on a line its entry point is nowhere near. Kept
/// generous, because a map's entry point is a stop for every vehicle and a rail vehicle
/// often gets a road one.
const NEAR_TRACK: f64 = 100.0;

/// How far (m) a vehicle placed away from any track is taken to the nearest one.
const REACH: f64 = 3000.0;

/// Where a rail vehicle was put: at what height, and whether it was moved there and the player
/// not told yet if there is a track (see [`frame`]).
pub(crate) struct Place {
    pub(crate) z: f64,
    pub(crate) moved: bool,
}

/// Put the vehicle on the rail lane nearest it (within `reach` m) that runs the way the
/// vehicle faces: the two tracks of a tram street are both `RailKind::Rail` and a metre or
/// two apart, so the nearest one is as often the one going the opposite way, and the whole
/// consist is then laid out along it facing back the way it came.
pub(crate) fn attach(p: &mut Player, net: &Network, reach: f64) -> Option<RailDrive> {
    let pos = search_point(p.vehicle.position, p.rail_place.z);
    let heading = p.vehicle.heading;
    let (lane, s, dist) = track_for(net, pos, heading, reach)?;
    let (_, h) = net.lanes[lane].at(s);
    let diff = angle_diff(h as f64, heading);
    if dist > NEAR_TRACK {
        log::warn!(
            "rail: {} stands on rail lane {lane} {dist:.0} m from its entry point ({:.0}, {:.0}) - the map's entry point is not on a tram line",
            p.vehicle.ty.def.path.display(),
            pos.x,
            pos.y
        );
    }
    let mut r = RailDrive {
        lane,
        s,
        along: diff.abs() <= 90.0,
        trail: Default::default(),
        u: 0.0,
        body: omsi_sim::rail::Body::new(lane as u64 + 7),
        last_heading: None,
    };
    // the train moves up until its last car is on the track too: at the end of a line (the
    // Zurich Cobra at Auzelg) its cars all stood in one place, at the buffer (#4421)
    let reach = p.vehicle.rail_reach() + 0.5;
    if let Some((short, _)) = r.track_missing(net, reach) {
        r.step(net, None, short as f32, 0);
        r.u = 0.0;
        log::info!("rail: the track ends behind it, the train stands {short:.1} m further on");
    }
    r.lay_trail(net);
    let (here, _) = net.lanes[r.lane].at(r.s);
    log::info!(
        "rail: {} stands on rail lane {} at {:.1} m ({dist:.1} m away) at ({:.1}, {:.1})",
        p.vehicle.ty.def.path.display(),
        r.lane,
        r.s,
        here.x,
        here.y
    );
    Some(r)
}

fn search_point(at: DVec3, placed_z: f64) -> DVec3 {
    DVec3::new(at.x, at.y, placed_z)
}

pub(crate) fn placed(p: &mut Player, z: f64) {
    p.rail_place = Place { z, moved: true };
    p.rail = None;
    // Off its track until `attach` finds one: the vehicle step sets a vehicle on rails down
    // on the ground no more (#4559), so one moved where no track is would stay at the height
    // it was put at.
    p.vehicle.set_rail_env(None);
}

/// The rail lane to put a vehicle at `pos` on: the nearest one within `reach` that runs
/// within 60° of `heading` - a tram's own track, not its neighbour going the other way - and
/// failing that (a map that runs its trams the other way round, a stub of track) simply the
/// nearest one, so a vehicle is never left standing off the rails.
fn track_for(net: &Network, pos: DVec3, heading: f64, reach: f64) -> Option<(usize, f32, f64)> {
    let facing = nearest_rail(net, pos, heading, reach, Some(60.0));
    facing.or_else(|| nearest_rail(net, pos, heading, reach, None))
}

/// The nearest rail lane of the whole network within `reach` of `p` (the grid only looks
/// nearby, and a rail vehicle may have to be lifted onto the line from across the map),
/// taking only those running within `within` degrees of `heading` where that is given.
fn nearest_rail(
    net: &Network,
    p: DVec3,
    heading: f64,
    reach: f64,
    within: Option<f64>,
) -> Option<(usize, f32, f64)> {
    let mut best: Option<(usize, f32, f64)> = None;
    for (i, l) in net
        .lanes
        .iter()
        .enumerate()
        .filter(|(_, l)| l.kind == LaneKind::Rail)
    {
        let Some((s, d)) = l.nearest_point(p) else {
            continue;
        };
        if d > reach || best.is_some_and(|b| d >= b.2) {
            continue;
        }
        if let Some(within) = within {
            let turn = angle_diff(l.at(s).1 as f64, heading);
            if turn.abs() > within {
                continue;
            }
        }
        best = Some((i, s, d));
    }
    best
}

fn angle_diff(a: f64, b: f64) -> f64 {
    (a - b + 540.0).rem_euclid(360.0) - 180.0
}

/// The height of the contact wire over the rails (m): the standard one of the vehicle's class,
/// kept within what its pantograph reaches (a wire it cannot touch would strand it on a map
/// that draws none).
fn wire_height(class: Option<omsi_sim::rail::RailClass>, shape: &omsi_trolley::PantoShape) -> f32 {
    use omsi_sim::rail::RailClass;
    let standard = match class {
        Some(RailClass::Train) => 5.6,
        _ => 5.7,
    };
    let (lo, hi) = (shape.height_at(0.15), shape.height_at(0.92));
    if (lo..=hi).contains(&standard) {
        standard
    } else {
        shape.height_at(0.6)
    }
}

/// How rough the wire is for the head: more in the wet, and in frost with ice on it.
fn wire_roughness(wet: f32, temperature: f32) -> f32 {
    let cold = temperature < 0.0 && wet > 0.05;
    1.3 + 0.5 * wet.clamp(0.0, 2.0) + if cold { 1.5 } else { 0.0 }
}

impl RailDrive {
    /// A copy to look ahead along the track with: the position only, not the trail kept for the
    /// coupled parts (about 100 KB).
    fn probe(&self) -> RailDrive {
        RailDrive {
            u: self.u,
            ..RailDrive::at(self.spot())
        }
    }

    /// How many metres of the `reach` behind it have no track, and where that ends.
    fn track_missing(&self, net: &Network, reach: f64) -> Option<(f64, DVec3)> {
        let mut back = self.probe();
        back.u = 0.0;
        // (a step goes over 16 lanes at most)
        while back.u > -reach {
            let ds = (reach + back.u).min(5.0);
            if !back.step(net, None, -ds as f32, 0) {
                let end = net.lanes[back.lane].at(back.s).0;
                return Some((reach + back.u, end)).filter(|m| m.0 > 0.01);
            }
        }
        None
    }

    /// The track behind it, for its coupled parts: walked backwards from where it stands, and
    /// straight on from where the track ends.
    fn lay_trail(&mut self, net: &Network) {
        let step_dist = 0.5;
        let steps = (TRAIL / step_dist).round() as i32;
        let mut back = self.probe();
        let mut points = Vec::new();
        let mut off: Option<(DVec3, DVec3)> = None;
        for k in 1..=steps {
            let pos = match &mut off {
                Some((at, on)) => {
                    *at += *on;
                    *at
                }
                None => {
                    let before = back.u;
                    let more = back.step(net, None, -step_dist as f32, 0);
                    let (end, h) = net.lanes[back.lane].at(back.s);
                    if more {
                        end
                    } else {
                        let h = (h as f64).to_radians();
                        let way = if back.along { -1.0 } else { 1.0 };
                        let on = DVec3::new(h.sin(), h.cos(), 0.0) * way;
                        let at = end + on * (step_dist - (before - back.u));
                        off = Some((at, on * step_dist));
                        at
                    }
                }
            };
            points.push((-step_dist * k as f64, pos, back.spot()));
        }
        points.reverse();
        points.push((0.0, net.lanes[self.lane].at(self.s).0, self.spot()));
        self.trail = Trail::laid(points, 60.0);
    }

    /// Where on the rails it is.
    fn spot(&self) -> Spot {
        (self.lane, self.s, self.along)
    }

    /// A probe standing at `spot`.
    fn at(spot: Spot) -> RailDrive {
        RailDrive {
            lane: spot.0,
            s: spot.1,
            along: spot.2,
            trail: Default::default(),
            u: 0.0,
            body: omsi_sim::rail::Body::default(),
            last_heading: None,
        }
    }

    /// Where the rails are `ds` on from `spot`, the switches untouched.
    fn look(net: &Network, spot: Spot, ds: f32) -> Spot {
        let mut p = RailDrive::at(spot);
        p.step(net, None, ds, 0);
        p.spot()
    }

    /// Where the vehicle's origin is on the rails at travelled distance `u` of its trail.
    fn state_at(&self, net: &Network, u: f64) -> Option<Spot> {
        self.trail
            .spot_at(u, (self.u, self.spot()), |s, d| RailDrive::look(net, s, d))
    }

    /// Whether the trail reaches travelled distance `u`.
    fn covers(&self, u: f64) -> bool {
        self.trail.covers(u, self.u)
    }

    /// Backing (`ds` < 0): the track beyond the train's rear end is found anew - the switches
    /// as they are set now (`blinker`: the rear cab's indicator), the points it takes thrown
    /// - and the vehicle moves back along the trail its train lies on. False at the end of
    /// the track (it stays where it is).
    fn reverse(
        &mut self,
        net: &Network,
        mut world: Option<(&World, &mut omsi_sim::scenery::SceneryState)>,
        ds: f32,
        blinker: u8,
    ) -> bool {
        let target = self.u + ds as f64;
        let found = self.trail.back_up(self.u, target, |spot, d| {
            let mut st = RailDrive::at(spot);
            st.step(net, world.as_mut().map(|(w, s)| (*w, &mut **s)), d, blinker)
                .then(|| (st.spot(), net.lanes[st.lane].at(st.s).0))
        });
        if !found {
            return false;
        }
        match self.state_at(net, target) {
            Some(spot) => (self.lane, self.s, self.along) = spot,
            None if !self.step(net, None, ds, 0) => return false,
            None => {}
        }
        self.u = target;
        true
    }

    /// Where the track is `rel` metres ahead of the origin (behind: negative) and which way
    /// it runs there, as the vehicle faces (degrees): on the trail where it reaches, else
    /// looked for along the rails - ahead of a vehicle driving forward by the switches it
    /// meets (and thrown), otherwise without touching them.
    fn track_at(
        &self,
        net: &Network,
        world: &World,
        scenery: &mut omsi_sim::scenery::SceneryState,
        rel: f64,
        blinker: u8,
        backing: bool,
    ) -> (DVec3, f64) {
        let u = self.u + rel;
        if let Some((p, h)) = self
            .trail
            .heading_at((self.u, net.lanes[self.lane].at(self.s).0), u)
        {
            if let Some(h) = h {
                return (p, h);
            }
            if let Some((lane, s, along)) = self.state_at(net, u) {
                let h = net.lanes[lane].at(s).1 as f64;
                return (
                    p,
                    if along {
                        h
                    } else {
                        (h + 180.0).rem_euclid(360.0)
                    },
                );
            }
        }
        let mut probe = self.probe();
        let ahead_driving = rel > 0.0 && !backing;
        if ahead_driving {
            probe.step(net, Some((world, &mut *scenery)), rel as f32, blinker);
        } else {
            probe.step(net, None, rel as f32, 0);
        }
        let (pos, h) = net.lanes[probe.lane].at(probe.s);
        (
            pos,
            if probe.along {
                h as f64
            } else {
                (h as f64 + 180.0).rem_euclid(360.0)
            },
        )
    }

    /// Net, not an odometer: backing up takes metres off, below zero too.
    pub(crate) fn travelled(&self) -> f64 {
        self.u
    }

    /// The contact wire above the track at the pantograph: at the standard height of the
    /// vehicle's class, kept within what its pantograph reaches (a wire it cannot touch would
    /// strand it on a map that draws none), staggered across the track as a real wire is so
    /// that the strip wears evenly, hard where the track forks or crosses, rougher in the wet.
    pub(crate) fn catenary(
        &self,
        net: &Network,
        v: &omsi_sim::VehicleInstance,
    ) -> Option<omsi_sim::vehicle::Catenary> {
        let g = v.pantograph()?;
        let shape = g.shape()?;
        use omsi_sim::rail::RailClass;
        let height = wire_height(RailClass::of(&v.ty.def), shape);
        // the stagger: a zigzag of 20 cm either side, 60 m to the swing
        let lateral = 0.2 * (self.u * std::f64::consts::TAU / 60.0).sin() as f32;
        // the pantograph's head is ahead of or behind the origin: look where it is on the lane
        let mut probe = self.probe();
        probe.step(net, None, shape.head[1], 0);
        let lane = &net.lanes[probe.lane];
        let to_end = (lane.length() - probe.s).min(probe.s);
        let junction = (probe.s < lane.length() * 0.5
            && net.prev.get(probe.lane).is_some_and(|p| p.len() > 1))
            || (probe.s >= lane.length() * 0.5 && lane.next.len() > 1);
        let hard = if junction {
            (1.0 - to_end / 4.0).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let roughness = wire_roughness(v.host.street_cond, v.host.temperature);
        Some(omsi_sim::vehicle::Catenary {
            height,
            lateral,
            live: true,
            hard,
            roughness,
        })
    }

    /// Move `ds` metres (forward along the vehicle, negative backwards) and put the
    /// vehicle there. `blinker`: 1 left, 2 right (the branch at the next fork); `back_blinker`
    /// the same for the train's rear end, where it leads backing (the rear cab's indicator).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn advance(
        &mut self,
        p: &mut Player,
        net: &Network,
        world: &World,
        scenery: &mut omsi_sim::scenery::SceneryState,
        dt: f32,
        ds: f32,
        blinker: u8,
        back_blinker: u8,
    ) {
        // Backing, the vehicle follows the trail its train lies on: the rear end chooses at the
        // points.
        let backing = ds < 0.0;
        if backing {
            if !self.reverse(net, Some((world, &mut *scenery)), ds, back_blinker) {
                p.vehicle.set_speed(0.0);
            }
        } else {
            if !self.step(net, Some((world, &mut *scenery)), ds, blinker) {
                p.vehicle.set_speed(0.0);
            }
        }
        let track_pos = net.lanes[self.lane].at(self.s).0;
        if backing {
            self.trail.drop_ahead(self.u + AHEAD);
        } else {
            self.trail.record(self.u, track_pos, self.spot(), TRAIL);
        }
        // (`[boogies]` is how far each bogie stands from the origin, not the span between
        // them: the A3's axles at ±2.835 and ±4.735 m are its 3.785. Halved, the bogies ran
        // under the middle of the car and its ends swung off the track in every bend.)
        let bogie_dist = p
            .vehicle
            .ty
            .def
            .boogies
            .map(|b| b.abs())
            .filter(|&b| b > 0.5)
            .or_else(|| {
                let axles = &p.vehicle.ty.def.axles;
                if axles.len() >= 2 {
                    let front = axles.iter().map(|a| a.long).fold(f32::MIN, f32::max);
                    let rear = axles.iter().map(|a| a.long).fold(f32::MAX, f32::min);
                    let span = (front - rear).abs() * 0.5;
                    if span > 0.5 { Some(span) } else { None }
                } else {
                    None
                }
            });

        let center_y = if p.vehicle.ty.def.is_rail() {
            if p.vehicle.ty.def.rot_pnt_long != 0.0 {
                p.vehicle.ty.def.rot_pnt_long
            } else if p.vehicle.ty.def.axles.len() >= 4 {
                // If 4 axles (2 bogies), center_y is the midpoint between front and rear bogie centers
                let mut longs: Vec<f32> = p.vehicle.ty.def.axles.iter().map(|a| a.long).collect();
                longs.sort_by(|a, b| b.partial_cmp(a).unwrap());
                let b0 = (longs[0] + longs[1]) * 0.5;
                let b1 = (longs[longs.len() - 2] + longs[longs.len() - 1]) * 0.5;
                (b0 + b1) * 0.5
            } else {
                0.0
            }
        } else {
            0.0
        };

        let (pos, heading, pitch) = if let Some(l) = bogie_dist {
            let (pos_f, h_track_f) =
                self.track_at(net, world, scenery, (center_y + l) as f64, blinker, backing);
            let (pos_r, h_track_r) =
                self.track_at(net, world, scenery, (center_y - l) as f64, blinker, backing);

            let diff = pos_f - pos_r;
            let run = diff.truncate().length();
            let (h, p_deg) = if run > 0.05 {
                let h = diff.x.atan2(diff.y).to_degrees().rem_euclid(360.0);
                let p = (diff.z / run).atan().to_degrees() as f32;
                (h, p)
            } else {
                let (_, h) = net.lanes[self.lane].at(self.s);
                let heading = if self.along {
                    h as f64
                } else {
                    (h as f64 + 180.0).rem_euclid(360.0)
                };
                (heading, 0.0)
            };

            let bogie_0_deg = angle_diff(h_track_f, h) as f32;
            let bogie_1_deg = angle_diff(h_track_r, h) as f32;
            p.vehicle.bogie_turn = Some([bogie_0_deg, bogie_1_deg]);
            p.vehicle.show_bogie_turn();

            let bogie_midpoint = (pos_f + pos_r) * 0.5;
            let car_pos = if center_y.abs() > 0.001 {
                let h_rad = h.to_radians();
                bogie_midpoint - DVec3::new(h_rad.sin(), h_rad.cos(), 0.0) * center_y as f64
            } else {
                bogie_midpoint
            };
            (car_pos, h, p_deg)
        } else {
            let (pos, h) = net.lanes[self.lane].at(self.s);
            let heading = if self.along {
                h as f64
            } else {
                (h as f64 + 180.0).rem_euclid(360.0)
            };
            (pos, heading, 0.0)
        };

        // the track's cant (#4615): the car leans with it, the right side lower for a positive
        // bank the way the lane runs - the other way along, the left
        let lane_bank = net.lanes[self.lane].bank_at(self.s);
        let track_bank = if self.along { lane_bank } else { -lane_bank };
        let v = &mut p.vehicle;
        v.position = pos;
        v.heading = heading;
        v.pitch = pitch;
        v.bank = track_bank;
        // the body rides on its springs: it leans out of bends, as every car does in Omsi.exe;
        // with the realistic physics it also dips under braking and bounces
        v.rail_sway = true;
        if let (Some(class), true) = (omsi_sim::rail::RailClass::of(&v.ty.def), dt > 0.0) {
            let span = bogie_dist.map_or(8.0, |l| l * 2.0);
            let yaw = self
                .last_heading
                .map_or(0.0, |h| angle_diff(heading, h).to_radians() / dt as f64)
                as f32;
            let a_long = v.rail_outcome().map_or(0.0, |o| o.accel);
            let params = omsi_sim::rail::BodyParams::for_car(&v.ty.def, class, span);
            let out = self
                .body
                .step(&params, dt, v.physics.speed, a_long, yaw.clamp(-1.0, 1.0));
            v.bank = track_bank + out.roll_deg * omsi_sim::rail::ROLL_SHOWN;
            if omsi_sim::rail::realistic() {
                v.pitch += out.pitch_deg;
                v.position.z += out.heave as f64;
                v.set_engine_var("rail_body_roll", out.roll_deg);
                v.set_engine_var("rail_body_pitch", out.pitch_deg);
                v.set_engine_var("rail_body_heave", out.heave);
                v.set_engine_var("rail_accel_side", out.a_side);
                v.set_engine_var("rail_accel_vert", out.a_vert);
            }
        }
        self.last_heading = Some(heading);
        // the track steers: the wheel stays straight
        let mut c = v.physics.controls;
        c.steering = 0.0;
        v.set_controls(c);
        // the coupled parts on the trail: the rail centerline at their places, not chord-inset
        if !v.trailers.is_empty() {
            let trail = &self.trail;
            let u = self.u;
            let r_probe = self.probe();
            // (the parts are looked for along the track with the points as the vehicle takes them
            // - its indicator, the switches as they are set - or a part ahead of the origin took
            // the straightest way at a fork while the vehicle took the other, and it jumped
            // between the two with every frame)
            let scen = std::cell::RefCell::new(&mut *scenery);
            let probe = |d: f64| {
                let mut probe = r_probe.clone();
                let mut s = scen.borrow_mut();
                probe.step(net, Some((world, &mut **s)), -d as f32, blinker);
                Some(net.lanes[probe.lane].at(probe.s).0)
            };
            // (a part may run ahead of the vehicle's origin - a bogie frame under its front
            // end - where the trail, which holds on to its newest point, has nothing yet)
            let head = Some((u, track_pos));
            let farthest = std::cell::Cell::new(0.0f64);
            v.retrail(dt, &|d| {
                farthest.set(farthest.get().max(d));
                if trail.covers(u - d, u) {
                    trail.point_at(head, u - d).or_else(|| probe(d))
                } else {
                    probe(d)
                }
            });
            self.trail.reach_back = farthest.get().max(5.0) + 1.0;
        }
        p.vehicle.feel_train_track(
            center_y as f64,
            bogie_dist.unwrap_or(0.0) as f64,
            |rel, turned| {
                let u = self.u + rel;
                let (lane, s, along) = self
                    .covers(u)
                    .then(|| self.state_at(net, u))
                    .flatten()
                    .unwrap_or_else(|| RailDrive::look(net, self.spot(), rel as f32));
                let lane = &net.lanes[lane];
                omsi_sim::vehicle::BogieGround::new(
                    lane.curvature_at(s),
                    &lane.third_rails,
                    along != turned,
                )
            },
        );
    }

    /// Move along the rails by `ds` (the vehicle's forward); false at the end of the track.
    /// `world`: the switches (read and thrown); None looks without touching them.
    fn step(
        &mut self,
        net: &Network,
        mut world: Option<(&World, &mut omsi_sim::scenery::SceneryState)>,
        ds: f32,
        blinker: u8,
    ) -> bool {
        // along the lane: the vehicle's forward is the lane's if it faces it
        let mut d = if self.along { ds } else { -ds };
        let mut guard = 0;
        while guard < 16 {
            guard += 1;
            let len = net.lanes[self.lane].length();
            let t = self.s + d;
            if t > len {
                let facing = self.along;
                match self.pick(
                    net,
                    world.as_mut().map(|(w, s)| (*w, &mut **s)),
                    &net.lanes[self.lane].next,
                    true,
                    blinker,
                    facing,
                ) {
                    Some(n) => {
                        d = t - len;
                        self.lane = n;
                        self.s = 0.0;
                        continue;
                    }
                    None => {
                        // the end of the track: the vehicle stops at its buffer
                        self.s = len;
                        self.travel(ds, t - len);
                        return false;
                    }
                }
            } else if t < 0.0 {
                let prev = net.prev.get(self.lane).cloned().unwrap_or_default();
                match self.pick(
                    net,
                    world.as_mut().map(|(w, s)| (*w, &mut **s)),
                    &prev,
                    false,
                    blinker,
                    !self.along,
                ) {
                    Some(n) => {
                        d = t;
                        self.lane = n;
                        self.s = net.lanes[n].length();
                        continue;
                    }
                    None => {
                        self.s = 0.0;
                        self.travel(ds, t);
                        return false;
                    }
                }
            } else {
                self.s = t;
                d = 0.0;
                break;
            }
        }
        self.travel(ds, d);
        true
    }

    fn travel(&mut self, ds: f32, short: f32) {
        let short = if self.along { short } else { -short };
        self.u += (ds - short) as f64;
    }

    /// What the track under the vehicle is like for its dynamics: the grade in the direction
    /// the vehicle faces, the radius of the curve and whether it is in a tunnel.
    pub(crate) fn env(
        &self,
        net: &Network,
        supply: (Option<omsi_transit::Supply>, Option<omsi_transit::Supply>),
    ) -> omsi_sim::vehicle::RailEnv {
        let lane = &net.lanes[self.lane];
        let len = lane.length();
        // the rise over 10 m of this lane (the two ends of a lane are joined by `step`, so a
        // short lane just looks at what it has)
        let (s0, s1) = ((self.s - 5.0).max(0.0), (self.s + 5.0).min(len));
        let (p0, p1) = (lane.at(s0).0, lane.at(s1).0);
        let run = (p1.truncate() - p0.truncate()).length();
        let along_slope = if run > 0.5 {
            ((p1.z - p0.z) / run) as f32
        } else {
            0.0
        };
        let grade = if self.along {
            along_slope
        } else {
            -along_slope
        };
        let k = lane.curve_over(self.s, 12.0);
        let name = lane.name.to_ascii_lowercase();
        omsi_sim::vehicle::RailEnv {
            grade: grade.clamp(-0.2, 0.2),
            radius: if k > 1e-4 { 1.0 / k } else { f32::INFINITY },
            in_tunnel: lane.track.is_some_and(|t| t.tunnel)
                || [
                    "tunnel", "tunel", "subway", "ubahn", "u-bhf", "u_bhf", "metro",
                ]
                .iter()
                .any(|t| name.contains(t)),
            wire: supply.0,
            third_rail: supply.1,
        }
    }

    /// The next (or previous) rail lane among `candidates`: the indicator's branch, else
    /// the one the switch is set to, else the straightest. The points it takes are thrown,
    /// but not a switch that already sends it there (its script may be moving it).
    fn pick(
        &self,
        net: &Network,
        mut world: Option<(&World, &mut omsi_sim::scenery::SceneryState)>,
        candidates: &[usize],
        forward: bool,
        blinker: u8,
        _facing: bool,
    ) -> Option<usize> {
        let here = &net.lanes[self.lane];
        let h0 = if forward {
            here.at(here.length()).1
        } else {
            here.at(0.0).1
        } as f64;
        let mut rails: Vec<(usize, f64)> = candidates
            .iter()
            .copied()
            .filter(|&i| {
                net.lanes
                    .get(i)
                    .map(|l| l.kind == LaneKind::Rail)
                    .unwrap_or(false)
            })
            .map(|i| {
                let l = &net.lanes[i];
                // how the branch turns over its first 15 m (positive: right)
                let h1 = if forward {
                    l.at(15.0f32.min(l.length())).1
                } else {
                    l.at((l.length() - 15.0).max(0.0)).1
                } as f64;
                let turn = angle_diff(h1, h0) * if forward { 1.0 } else { -1.0 };
                (i, turn)
            })
            .collect();
        // (a lane another candidate leads on to is no way of its own, see `direct_branches`)
        let direct = net.direct_branches(&rails.iter().map(|r| r.0).collect::<Vec<_>>(), forward);
        rails.retain(|r| direct.contains(&r.0));
        if rails.len() <= 1 {
            return rails.first().map(|r| r.0);
        }
        rails.sort_by(|a, b| a.1.total_cmp(&b.1));
        let (chosen, throw) = match blinker {
            1 => (rails.first().map(|r| r.0), true),
            2 => (rails.last().map(|r| r.0), true),
            _ => match rails.iter().find(|(i, _)| {
                points_of(net, *i).and_then(|k| {
                    world
                        .as_mut()
                        .and_then(|(w, s)| w.switch_set_to(s, k.id, k.path))
                }) == Some(true)
            }) {
                Some(r) => (Some(r.0), false),
                None => (
                    rails
                        .iter()
                        .min_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
                        .map(|r| r.0),
                    true,
                ),
            },
        };
        let chosen = chosen?;
        if let (true, Some(k), Some((w, s))) = (throw, points_of(net, chosen), world) {
            w.set_switches(s, &[(k.id, k.path)]);
        }
        Some(chosen)
    }
}

/// The points a lane stands for: its own switch path, or - for the short piece that starts a
/// branch (1 to 2 m, it leads on to the branch's own path) - the path of the branch it leads on to.
fn points_of(net: &Network, lane: usize) -> Option<omsi_sim::traffic::LaneKey> {
    let own = net.switch_key(lane);
    let l = &net.lanes[lane];
    if l.length() < 3.0 {
        let on: Vec<_> = l
            .next
            .iter()
            .filter(|&&n| n != lane)
            .filter_map(|&n| net.switch_key(n))
            .filter(|k| Some((k.id, k.path)) != own.map(|o| (o.id, o.path)))
            .collect();
        if on.len() == 1 {
            return Some(on[0]);
        }
    }
    own
}

/// How far ahead (m) `change_switch` looks for points.
const SWITCH_REACH: f32 = 50.0;

/// What setting points did, from `World::switch_set_to` after the set.
#[derive(Debug, PartialEq)]
enum Thrown {
    Moved,
    Stuck,
    /// No switch object, or its path has no `[switchdir]`: nothing there to set.
    NoSwitch,
}

impl From<Option<bool>> for Thrown {
    fn from(set_to: Option<bool>) -> Self {
        match set_to {
            Some(true) => Thrown::Moved,
            Some(false) => Thrown::Stuck,
            None => Thrown::NoSwitch,
        }
    }
}

/// The first points ahead of the train's leading end within `SWITCH_REACH`, and how far
/// from that end they are (the front end, or the rear end; see `leads_from_rear` and
/// `Network::points_ahead`). `ends`: how far the train reaches ahead of the vehicle's origin
/// and behind it (`VehicleInstance::train_ends`), so points under the train are not the ones ahead of it.
/// `world`: the switches the track beyond the origin is found by, as it lies.
fn switch_ahead(
    r: &RailDrive,
    net: &Network,
    world: Option<(&World, &mut omsi_sim::scenery::SceneryState)>,
    from_rear: bool,
    (front, rear): (f64, f64),
) -> Option<(f32, Vec<(usize, f64)>)> {
    let (lane, s, along) = if from_rear {
        // (the trail it has come along, else the track behind it as it lies)
        r.state_at(net, r.u - rear).unwrap_or_else(|| {
            let mut probe = RailDrive::at(r.spot());
            probe.step(net, world, -rear as f32, 0);
            probe.spot()
        })
    } else {
        let mut probe = RailDrive::at(r.spot());
        probe.step(net, world, front as f32, 0);
        probe.spot()
    };
    net.points_ahead(lane, s, along != from_rear, SWITCH_REACH)
}

/// Whether the train's rear end leads: moving, the end it moves towards (`speed` is along the
/// train's front, so backing from the rear cab runs front first); standing, the end of the
/// cab it is driven from (`turned`: a cab in a car turned round, at the rear end).
fn leads_from_rear(turned: bool, speed: f32) -> bool {
    const MOVING: f32 = 0.1;
    if speed.abs() > MOVING {
        speed < 0.0
    } else {
        turned
    }
}

/// `change_switch` (J): the points ahead of the train's leading end are set to their next
/// branch, as a tram driver sets them from the cab (Berlin's and Essen's by a button, the
/// map's own points otherwise only by a click on them). What it did, for the screen.
pub(crate) fn change_switch(
    p: &Player,
    net: &Network,
    world: &World,
    scenery: &mut omsi_sim::scenery::SceneryState,
) -> String {
    let Some(r) = p.rail.as_ref() else {
        return omsi_ui::tr("Not on rails").into_owned();
    };
    let turned = p
        .vehicle
        .active_cab
        .and_then(|k| p.vehicle.trailers.get(k))
        .is_some_and(|t| t.reversed);
    let from_rear = leads_from_rear(turned, p.vehicle.physics.speed);
    let ends = p.vehicle.train_ends(r.trail.reach_back);
    let Some((dist, branches)) =
        switch_ahead(r, net, Some((world, &mut *scenery)), from_rear, ends)
    else {
        return omsi_ui::i18n::tr_fill(
            "No points within {reach} m ahead",
            &[("{reach}", &SWITCH_REACH)],
        );
    };
    let states: Vec<Option<bool>> = branches
        .iter()
        .map(|(i, _)| {
            let key = net.switch_key(*i)?;
            world.switch_set_to(scenery, key.id, key.path)
        })
        .collect();
    let (branches, set) = omsi_sim::traffic::settable_branches(&branches, &states);
    let metres = dist.round() as i64;
    let cannot = || {
        omsi_ui::i18n::tr_fill(
            "The points {dist} m ahead cannot be set",
            &[("{dist}", &metres)],
        )
    };
    if branches.len() < 2 {
        return cannot();
    }
    let (next, way) = omsi_sim::traffic::next_branch(&branches, set);
    let Some(key) = net.switch_key(branches[next].0) else {
        return cannot();
    };
    // (a switch a crossing's light program drives is where the program has put it)
    if scenery.lamps.drives_switch(key.id) {
        return cannot();
    }
    world.set_switches(scenery, &[(key.id, key.path)]);
    match Thrown::from(world.switch_set_to(scenery, key.id, key.path)) {
        Thrown::Moved => {}
        Thrown::Stuck => {
            return omsi_ui::i18n::tr_fill(
                "The points {dist} m ahead do not move",
                &[("{dist}", &metres)],
            );
        }
        Thrown::NoSwitch => return cannot(),
    }
    log::info!(
        "change_switch: the points {dist:.0} m ahead ({} end) set {way} (lane {})",
        if from_rear { "rear" } else { "front" },
        branches[next].0
    );
    omsi_ui::i18n::tr_fill(
        "Points {dist} m ahead: {way}",
        &[("{dist}", &metres), ("{way}", &omsi_ui::tr(way))],
    )
}

/// The indicator the driver has set (1 left, 2 right, else 0), from the script's switch or
/// its lamps.
fn blinker_of(v: &omsi_sim::VehicleInstance) -> u8 {
    let on = |n: &str| v.var(n).map(|x| x > 0.5).unwrap_or(false);
    match v.var("lights_sw_blinker") {
        Some(s) if (0.5..2.5).contains(&s) => s.round() as u8,
        _ => match (on("lights_blinker_l"), on("lights_blinker_r")) {
            (true, false) => 1,
            (false, true) => 2,
            _ => 0,
        },
    }
}

/// The rail network a rail-bound vehicle is driven on this frame. Only a vehicle its track
/// drives keeps the height the track gives it (#4559): without a network (or not rail-bound)
/// it is off its rails, and the vehicle step sets it down on the ground.
fn driven_on<'a>(p: &mut Player, net: Option<&'a Network>) -> Option<&'a Network> {
    let net = net.filter(|_| p.rail_bound);
    if net.is_none() {
        p.vehicle.set_rail_env(None);
    }
    net
}

/// `attach`, leaving the vehicle off its rails (set down on the ground) while no track is
/// found for it.
fn attach_or_off(p: &mut Player, net: &Network) -> Option<RailDrive> {
    let r = attach(p, net, REACH);
    if r.is_none() {
        p.vehicle.set_rail_env(None);
    }
    r
}

/// Whether a tile that is still to bring its tracks (`unread`) lies nearer to the vehicle than
/// the nearest track read so far: moved across the map, a tram went onto the tracks of the
/// place it came from (#5038).
/// So does the track under its last cars.
fn waits_for_track(p: &Player, net: &Network, unread: impl Fn((i32, i32)) -> bool) -> bool {
    let at = p.vehicle.position;
    let found = track_for(
        net,
        search_point(at, p.rail_place.z),
        p.vehicle.heading,
        REACH,
    );
    let d = found.map_or(NEAR_TRACK, |f| f.2.min(NEAR_TRACK));
    let near = |at: DVec3, d: f64| {
        [(-d, -d), (-d, d), (d, -d), (d, d)]
            .iter()
            .any(|(dx, dy)| unread(omsi_sim::world_data::tile_key(at.x + dx, at.y + dy)))
    };
    if near(at, d) {
        return true;
    }
    let behind = found.and_then(|(lane, s, _)| {
        let diff = angle_diff(net.lanes[lane].at(s).1 as f64, p.vehicle.heading);
        let r = RailDrive::at((lane, s, diff.abs() <= 90.0));
        r.track_missing(net, p.vehicle.rail_reach())
    });
    behind.is_some_and(|(_, end)| near(end, 2.0))
}

/// One frame of a rail-bound player vehicle after its own update: onto the track (first),
/// then along it by the distance its speed covered. Returns what to tell the player.
pub(crate) fn frame(
    p: &mut Player,
    traffic: Option<&omsi_sim::ai_traffic::TrafficSim>,
    world: &World,
    scenery: &mut omsi_sim::scenery::SceneryState,
    dt: f32,
) -> Option<&'static str> {
    let net = driven_on(p, traffic.map(|t| &t.net))?;
    if p.rail.is_none() {
        let unread =
            |tile| traffic.is_some_and(|t| !t.lane_tiles.contains(&tile)) && world.has_tile(tile);
        if waits_for_track(p, net, unread) {
            p.vehicle.set_rail_env(None);
            return None;
        }
        let from = p.vehicle.position.truncate();
        if let Some(mut r) = attach_or_off(p, net) {
            r.advance(p, net, world, scenery, dt, 0.0, 0, 0);
            p.rail = Some(r);
        }
        let far = p.rail.is_none() || p.vehicle.position.truncate().distance(from) > NEAR_TRACK;
        return (std::mem::take(&mut p.rail_place.moved) && far)
            .then_some("No track near that point");
    }
    // The track's grade and curve go to the vehicle's own dynamics (`omsi_sim::rail`): its
    // drive and brakes - the scripts', or a class's typical ones for a vehicle scripted for the
    // AI only - against the resistance of the rails, the weight on the slope and the adhesion
    // of wheel on rail. The speed they make is the distance covered below.
    if let Some(r) = p.rail.as_ref() {
        // where the current is, when the map's `transport` folder says (a pantograph under the
        // vehicle's middle, a shoe at its side)
        let at = p.vehicle.position;
        let place = [at.x, at.y, at.z];
        let supply = (
            world
                .transit
                .catenary
                .as_ref()
                .and_then(|e| e.supply_at(place)),
            world
                .transit
                .third_rail
                .as_ref()
                .and_then(|e| e.supply_at(place)),
        );
        let env = r.env(net, supply);
        p.vehicle.set_rail_env(Some(env));
        if omsi_sim::rail::realistic() {
            let wire = r.catenary(net, &p.vehicle);
            p.vehicle.set_catenary(wire);
        }
    }
    let ds = p.vehicle.physics.speed * dt;
    let blinker = blinker_of(&p.vehicle);
    let back_blinker = p
        .vehicle
        .active_cab
        .and_then(|k| p.vehicle.trailers.get(k))
        .and_then(|t| t.run_var("lights_sw_blinker"))
        .filter(|s| (0.5..2.5).contains(s))
        .map_or(0, |s| s.round() as u8);
    if let Some(mut r) = p.rail.take() {
        r.advance(p, net, world, scenery, dt, ds, blinker, back_blinker);
        p.rail = Some(r);
    }
    None
}

#[cfg(test)]
#[path = "rail_drive_tests.rs"]
mod backing_tests;

#[cfg(test)]
mod points_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn shape(top: f32) -> omsi_trolley::PantoShape {
        omsi_trolley::PantoShape {
            heights: (0..=32)
                .map(|i| 3.3 + (top - 3.3) * i as f32 / 32.0)
                .collect(),
            head: [0.0, 0.0],
            half_width: 0.5,
        }
    }

    /// A keyed lane whose switch object is not in the scenery (or has no `[switchdir]`) is
    /// points that cannot be set, not points that moved.
    #[test]
    fn points_without_a_switch_cannot_be_set() {
        let scenery = omsi_sim::scenery::SceneryState::default();
        assert_eq!(Thrown::from(scenery.switch_set_to(7, 0)), Thrown::NoSwitch);
        assert_eq!(Thrown::from(Some(false)), Thrown::Stuck);
        assert_eq!(Thrown::from(Some(true)), Thrown::Moved);
    }

    #[test]
    fn the_wire_is_the_standard_height_where_the_pantograph_reaches_it() {
        use omsi_sim::rail::RailClass;
        assert_eq!(wire_height(Some(RailClass::Tram), &shape(6.5)), 5.7);
        assert_eq!(wire_height(Some(RailClass::Train), &shape(6.5)), 5.6);
    }

    #[test]
    fn a_wire_beyond_the_reach_is_brought_within_it() {
        use omsi_sim::rail::RailClass;
        let s = shape(4.6);
        let h = wire_height(Some(RailClass::Tram), &s);
        assert!(h <= s.top() && h >= s.bottom(), "{h}");
    }

    #[test]
    fn the_wire_is_rougher_in_the_wet_and_in_frost() {
        let dry = wire_roughness(0.0, 15.0);
        assert!(wire_roughness(1.0, 15.0) > dry);
        assert!(wire_roughness(1.0, -5.0) > wire_roughness(1.0, 15.0));
        assert_eq!(wire_roughness(0.0, -5.0), dry, "dry frost is not ice");
    }

    #[test]
    fn the_leading_end_is_the_one_the_train_moves_towards() {
        assert!(
            !leads_from_rear(false, 5.0),
            "driving on from the front cab"
        );
        assert!(leads_from_rear(false, -2.0), "backing from the front cab");
        assert!(leads_from_rear(true, -5.0), "driving on from the rear cab");
        assert!(
            !leads_from_rear(true, 2.0),
            "backing from the rear cab: the front end leads"
        );
        assert!(leads_from_rear(true, 0.0), "standing: the rear cab's end");
        assert!(
            !leads_from_rear(false, 0.05),
            "standing: the front cab's end"
        );
    }

    #[test]
    fn angle_diff_wraps_correctly() {
        assert!((angle_diff(10.0, 0.0) - 10.0).abs() < 1e-4);
        assert!((angle_diff(350.0, 10.0) - (-20.0)).abs() < 1e-4);
        assert!((angle_diff(10.0, 350.0) - 20.0).abs() < 1e-4);
        assert!(
            (angle_diff(180.0, 0.0) - 180.0).abs() < 1e-4
                || (angle_diff(180.0, 0.0) - (-180.0)).abs() < 1e-4
        );
    }

    #[test]
    fn dual_bogie_heading_aligned_forward_for_both_lane_directions() {
        use omsi_sim::traffic::LaneBuilder;

        // Lane going North (+Y) from (0, 0, 0) to (0, 100, 0)
        let lane = LaneBuilder::polyline(
            vec![DVec3::new(0.0, 0.0, 0.0), DVec3::new(0.0, 100.0, 0.0)],
            LaneKind::Rail,
            1.435,
        );
        let net = Network {
            lanes: vec![lane],
            ..Default::default()
        };

        let l = 5.9; // bogie half-span

        // 1. Vehicle facing North (along == true)
        let r_north = RailDrive {
            lane: 0,
            s: 50.0,
            along: true,
            trail: Default::default(),
            u: 0.0,
            body: Default::default(),
            last_heading: None,
        };
        let mut f_north = r_north.clone();
        f_north.step(&net, None, l, 0);
        let mut b_north = r_north.clone();
        b_north.step(&net, None, -l, 0);
        let pos_fn = net.lanes[f_north.lane].at(f_north.s).0;
        let pos_rn = net.lanes[b_north.lane].at(b_north.s).0;
        let diff_n = pos_fn - pos_rn;
        let h_north = diff_n.x.atan2(diff_n.y).to_degrees().rem_euclid(360.0);
        assert!(
            (h_north - 0.0).abs() < 1e-4,
            "North-bound heading must be 0°, got {h_north}"
        );

        // 2. Vehicle facing South (along == false)
        let r_south = RailDrive {
            lane: 0,
            s: 50.0,
            along: false,
            trail: Default::default(),
            u: 0.0,
            body: Default::default(),
            last_heading: None,
        };
        let mut f_south = r_south.clone();
        f_south.step(&net, None, l, 0);
        let mut b_south = r_south.clone();
        b_south.step(&net, None, -l, 0);
        let pos_fs = net.lanes[f_south.lane].at(f_south.s).0;
        let pos_rs = net.lanes[b_south.lane].at(b_south.s).0;
        let diff_s = pos_fs - pos_rs;
        let h_south = diff_s.x.atan2(diff_s.y).to_degrees().rem_euclid(360.0);
        assert!(
            (h_south - 180.0).abs() < 1e-4,
            "South-bound heading must be 180°, got {h_south}"
        );
    }

    /// The two tracks of a tram street are both `LaneKind::Rail` and a metre or two apart.
    /// A vehicle put on the one going the other way drives the whole consist backwards, so
    /// the lane is chosen by which way it runs, not by which is nearest.
    #[test]
    fn a_rail_vehicle_is_put_on_the_track_running_its_own_way() {
        use omsi_sim::traffic::LaneBuilder;
        // lane 0 runs north, lane 1 the same street southwards beside it
        let net = Network {
            lanes: vec![
                LaneBuilder::polyline(
                    vec![DVec3::new(0.0, 0.0, 0.0), DVec3::new(0.0, 100.0, 0.0)],
                    LaneKind::Rail,
                    1.435,
                ),
                LaneBuilder::polyline(
                    vec![DVec3::new(-1.5, 100.0, 0.0), DVec3::new(-1.5, 0.0, 0.0)],
                    LaneKind::Rail,
                    1.435,
                ),
            ],
            ..Default::default()
        };
        let here = DVec3::new(0.0, 50.0, 0.0);

        // the vehicle stands on lane 0, but faces south: lane 1 runs south and lane 0 runs
        // north, and the way the track runs beats the metre and a half between them
        let (lane, ..) = track_for(&net, here, 180.0, 100.0).unwrap();
        assert_eq!(
            lane, 1,
            "a vehicle facing south belongs on the southbound track"
        );
        // and the other way about
        let (lane, ..) = track_for(&net, here, 0.0, 100.0).unwrap();
        assert_eq!(
            lane, 0,
            "a vehicle facing north belongs on the northbound track"
        );

        // both tracks run the wrong way: the nearest one still takes it, off the rails
        // rather than nowhere
        let (lane, ..) = track_for(&net, here, 90.0, 100.0).unwrap();
        assert_eq!(
            lane, 0,
            "with neither track the right way, the nearest one takes it"
        );
        // out of reach: nothing, rather than the nearest lane anywhere on the map
        assert!(track_for(&net, DVec3::new(500.0, 50.0, 0.0), 0.0, 0.5).is_none());
    }

    #[test]
    fn the_track_is_looked_for_at_the_height_the_vehicle_was_placed_at() {
        use omsi_sim::traffic::LaneBuilder;
        let level = |z: f64| {
            LaneBuilder::polyline(
                vec![DVec3::new(0.0, 0.0, z), DVec3::new(0.0, 100.0, z)],
                LaneKind::Rail,
                1.435,
            )
        };
        let net = Network {
            lanes: vec![level(0.0), level(20.0)],
            ..Default::default()
        };
        let lifted = DVec3::new(0.0, 50.0, 50005.0);
        assert!(track_for(&net, lifted, 0.0, 3000.0).is_none());
        let (lane, ..) = track_for(&net, search_point(lifted, 0.0), 0.0, 3000.0).unwrap();
        assert_eq!(lane, 0);
        let (lane, ..) = track_for(&net, search_point(lifted, 20.0), 0.0, 3000.0).unwrap();
        assert_eq!(lane, 1);
    }
}

#[cfg(test)]
#[path = "rail_drive/travelled_tests.rs"]
mod travelled_tests;
