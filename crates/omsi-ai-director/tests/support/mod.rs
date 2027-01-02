#![allow(dead_code)]

use glam::{DVec2, DVec3, Mat4, Vec3};
use omsi_ai::AiError;
use omsi_ai::config::Config;
use omsi_ai::engine::Engine;
use omsi_ai::provider::{Provider, Reply, Request};
use omsi_ai_director::{Director, Scene};
use omsi_sim::ai_traffic::TrafficSim;
use omsi_sim::ai_traffic::setup::RandomTypes;
use omsi_sim::human::Activity;
use omsi_sim::people::cabin::{BusNow, Cabin};
use omsi_sim::people::model::State;
use omsi_sim::people::pax::{Pax, Takes, Task};
use omsi_sim::people::{BusId, PeopleSim, Person, Place};
use omsi_sim::traffic::{LaneBuilder, LaneKind, Network};
use omsi_sim::{VehicleInstance, VehicleType};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

type Say = dyn Fn(&Request) -> Result<String, AiError> + Send + Sync;

pub struct Fake {
    say: Box<Say>,
    now: AtomicUsize,
    pub most: AtomicUsize,
    pub asked: Mutex<Vec<(String, String)>>,
}

pub fn fake(
    say: impl Fn(&Request) -> Result<String, AiError> + Send + Sync + 'static,
) -> Arc<Fake> {
    Arc::new(Fake {
        say: Box::new(say),
        now: AtomicUsize::new(0),
        most: AtomicUsize::new(0),
        asked: Mutex::default(),
    })
}

impl Fake {
    pub fn count(&self) -> usize {
        self.asked.lock().unwrap().len()
    }
}

impl Provider for Fake {
    fn complete(&self, request: &Request) -> Result<Reply, AiError> {
        let now = self.now.fetch_add(1, Ordering::SeqCst) + 1;
        self.most.fetch_max(now, Ordering::SeqCst);
        (self.asked.lock().unwrap()).push((request.schema_name.into(), request.user.clone()));
        let text = (self.say)(request);
        self.now.fetch_sub(1, Ordering::SeqCst);
        Ok(Reply {
            text: text?,
            ..Reply::default()
        })
    }

    fn models(&self) -> Result<Vec<String>, AiError> {
        Ok(Vec::new())
    }
}

pub fn config(drives: bool, talks: bool) -> Config {
    let mut c = Config::default();
    c.enabled = true;
    c.vehicles.enabled = drives;
    c.passengers.enabled = talks;
    c
}

pub fn director(config: &Config, provider: &Arc<Fake>) -> Director {
    let provider: Arc<dyn Provider> = provider.clone();
    let vehicles = (config.drives()).then(|| (provider.clone(), config.vehicles.max_requests));
    let passengers = (config.talks()).then(|| (provider, config.passengers.max_requests));
    Director::with_engine(
        config.clone(),
        |t| t.into(),
        Engine::new(vehicles, passengers),
    )
}

pub const DT: f32 = 0.02;

pub struct Road {
    dir: PathBuf,
    pub traffic: TrafficSim,
}

impl Drop for Road {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn folder(tag: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir =
        std::env::temp_dir().join(format!("omsi-ai-director-{tag}-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// `cars` cars behind each other on a road of 3 km.
pub fn road(cars: usize) -> Road {
    let dir = folder("road");
    std::fs::write(dir.join("car.bus"), "[model]\nmodel.cfg\n[mass]\n7\n").unwrap();
    std::fs::write(dir.join("model.cfg"), "").unwrap();
    let ty = Arc::new(VehicleType::load_ai(&dir, &dir.join("car.bus")).unwrap());
    let lane = LaneBuilder::arc(DVec3::ZERO, 0.0, 3000.0, 0.0, 0.0, LaneKind::Street, 3.0);
    let mut net = Network {
        lanes: vec![lane],
        ..Default::default()
    };
    net.link(1.5);
    net.build_grid();
    net.compute_reach();
    let random = RandomTypes {
        types: Vec::new(),
        groups: Vec::new(),
        group_curves: false,
        group_uvg: Vec::new(),
        uvg_defaults: Vec::new(),
    };
    let none = (Vec::new(), Vec::new());
    let mut traffic = TrafficSim::assemble(
        &dir,
        net,
        random,
        Vec::new(),
        Default::default(),
        none,
        Vec::new(),
        (1.0, 0),
        0,
    );
    for k in 0..cars {
        let host = omsi_sim::VehicleHost::new(omsi_sim::SimClock::default());
        let vehicle = VehicleInstance::new(ty.clone(), host);
        let (at, seed) = (60.0 + 30.0 * k as f32, 7 + k as u64);
        traffic.place_car(
            vehicle,
            LaneKind::Street,
            0,
            at,
            ty.clone(),
            seed,
            None,
            None,
            Some(9.0),
            None,
        );
    }
    Road { dir, traffic }
}

impl Road {
    /// `secs` of the game, faster than real time but slow enough for answers to arrive.
    pub fn drive(&mut self, director: &mut Director, secs: f32) {
        for k in 0..(secs / DT) as usize {
            self.traffic.tick(DT, None);
            let player = self.traffic.cars.first().map(|c| c.vehicle.position);
            director.step(Scene {
                dt: DT,
                traffic: Some(&mut self.traffic),
                people: None,
                player,
                language: "en",
                aloud: false,
            });
            if k % 10 == 0 {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    }

    pub fn places(&self) -> Vec<(u64, DVec3, f32)> {
        let cars = self.traffic.cars.iter();
        cars.map(|c| (c.id, c.vehicle.position, c.state.speed))
            .collect()
    }
}

pub struct Ride {
    pub people: PeopleSim,
    pub bus: BusNow,
    pub language: &'static str,
    pub aloud: bool,
    /// What 0.1 s of the game takes.
    pub pace: Duration,
}

/// The player's bus on its way with `n` passengers close to each other.
pub fn ride(n: u32) -> Ride {
    let dir = folder("ride");
    for (name, text) in [
        ("person.hum", "[model]\nmodel.cfg\n"),
        ("model.cfg", ""),
        (
            "test.bus",
            "[boundingbox]\n2.5\n12\n3\n0\n0\n1.5\n\n[passengercabin]\ncabin.cfg\n\n[paths]\npaths.cfg\n",
        ),
        (
            "paths.cfg",
            "[pathpnt]\n1.1\n4\n0.4\n\n[pathpnt]\n0\n4\n0.5\n\n[pathlink]\n0\n1\n",
        ),
        (
            "cabin.cfg",
            "[entry]\n0\n\n[exit]\n0\n\n[passpos]\n-0.5\n0\n0.9\n0.45\n0\n\n[drivpos]\n-0.6\n5\n0.9\n0.45\n0\n",
        ),
    ] {
        std::fs::write(dir.join(name), text).unwrap();
    }
    let ty = Arc::new(omsi_sim::human::HumanType::load(&dir.join("person.hum")).unwrap());
    let def = omsi_vehicle::Vehicle::load(&dir.join("test.bus")).unwrap();
    let parts = [(&def, Vec3::ZERO, f32::INFINITY, false)];
    let cabin = Arc::new(Cabin::load_train(&parts).unwrap());
    std::fs::remove_dir_all(&dir).unwrap();
    let mut people = PeopleSim::new(Path::new("/nonexistent"), 200);
    people.time = 10.0;
    people.people = (0..n)
        .map(|id| {
            let mut pax = Pax::new(1.1, 0.5);
            (pax.bus, pax.inside) = (Some(BusId::Player), Some(BusId::Player));
            pax.task = Task::SittingInBus;
            Person {
                id,
                ty: ty.clone(),
                variant: 0,
                base_variant: 0,
                position: DVec3::new(0.0, id as f64, 0.0),
                heading: 0.0,
                lheading: 0.0,
                place: Place::Bus(BusId::Player, Vec3::ZERO),
                vel: DVec2::ZERO,
                pace: 1.1,
                activity: Activity::Stand,
                anim: Default::default(),
                state: State::Pax(Box::new(pax)),
                t_state: 0.0,
                interior: 0.0,
                tilt: Mat4::IDENTITY,
                age: 40.0,
                stuck: 0.0,
                ghost: 0.0,
                stuck_total: 0.0,
                car_wait: 0.0,
                detour: 0.0,
                detour_side: 0.0,
                why: "",
                puppet: None,
                remote: false,
                carry: Default::default(),
            }
        })
        .collect();
    let bus = BusNow {
        id: BusId::Player,
        next_stop: None,
        cabin,
        pos: DVec3::ZERO,
        rot: Mat4::IDENTITY,
        heading: 0.0,
        speed: 8.0,
        entry_open: vec![false],
        exit_open: vec![false],
        ramp_ready: true,
        ramp_doors_ready: Vec::new(),
        ramp_anchor: None,
        lift_at: None,
        walk_open: None,
        interior: 1.0,
        air: Default::default(),
        half: DVec2::new(1.25, 6.0),
        centre: DVec2::ZERO,
        accel: DVec2::ZERO,
        trailers: Vec::new(),
        terminus: None,
        takes: Takes::Terminus,
        served: None,
        route: None,
        places_off: Vec::new(),
    };
    Ride {
        people,
        bus,
        language: "fr",
        aloud: true,
        pace: Duration::from_millis(1),
    }
}

impl Ride {
    /// Rider 0 has the one seat, at the back; the driver is at the front.
    pub fn take_seats(&mut self) {
        for id in 0..self.people.people.len() as u32 {
            let pax = self.people.pax_mut(id as usize).unwrap();
            (pax.seat, pax.ride_km) = ((id == 0).then_some(0), 50.0);
            pax.pos = DVec3::new(-0.5, 0.0, 0.45);
        }
        self.people.seats.insert(BusId::Player, vec![true]);
    }

    /// Like `go`, with everybody on their feet.
    pub fn walk(&mut self, director: &mut Director, secs: f32) -> Vec<(u32, String, bool)> {
        let world = omsi_sim::world_data::WorldData::default();
        let buses = std::slice::from_ref(&self.bus);
        let ix = [(BusId::Player, 0)].into_iter().collect();
        let mut heard = Vec::new();
        for _ in 0..(secs / 0.05) as usize {
            self.people.time += 0.05;
            let (mut taken, mut gone) = (false, Vec::new());
            let nobody = Default::default();
            self.people.pax_frame(
                0.05, &world, buses, &ix, &nobody, None, &mut taken, &mut gone,
            );
            director.step(Scene {
                dt: 0.05,
                traffic: None,
                people: Some(&mut self.people),
                player: Some(DVec3::ZERO),
                language: self.language,
                aloud: self.aloud,
            });
            while let Some(l) = self.people.talk.take_line() {
                heard.push((l.who, l.text, l.to_driver));
            }
            std::thread::sleep(self.pace);
        }
        heard
    }

    pub fn go(&mut self, director: &mut Director, secs: f32) -> Vec<(u32, String, bool)> {
        let mut heard = Vec::new();
        for _ in 0..(secs / 0.1) as usize {
            self.people.time += 0.1;
            self.people.talk_tick(Some(&self.bus));
            director.step(Scene {
                dt: 0.1,
                traffic: None,
                people: Some(&mut self.people),
                player: Some(DVec3::ZERO),
                language: self.language,
                aloud: self.aloud,
            });
            while let Some(l) = self.people.talk.take_line() {
                heard.push((l.who, l.text, l.to_driver));
            }
            std::thread::sleep(self.pace);
        }
        heard
    }
}
