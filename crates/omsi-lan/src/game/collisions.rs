//! Collisions between the players' buses (`player_collisions`): only between two players who
//! both want them. Each game moves its own bus: it runs into its copy of the other's as into
//! an AI vehicle and tells the other game, which takes the same blow (`bump`).

use super::{LanGame, RemoteVehicle};
use glam::{DVec2, DVec3};
use omsi_net::{LanSession, Pose};
use omsi_sim::VehicleInstance;
use omsi_sim::ai_traffic::model::vehicle_bodies;
use omsi_sim::collision::Obb;
use omsi_sim::rigid::CRASH_SPEED;
use omsi_sim::vehicle::{Blow, crash_energy, crash_toll, peer_box};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// No collisions for so long (s) after a spawn, a teleport or switching them on.
const GRACE: f32 = 10.0;
const NEAR: f64 = 80.0;
/// Two buses inside each other (a spawn, a lag) meet again once this far apart (m).
const APART: f64 = 0.5;
/// Another blow between the same two within this time (s) is the same accident.
const SETTLE: f32 = 1.5;
const STALE: Duration = Duration::from_secs(1);
const MOMENT: Duration = Duration::from_millis(250);
const MAX_SPEED: f32 = 40.0;
/// A speed kept for a blow still on its way wears off by this (m/s²).
const FADE: f32 = 5.0;
/// A command may be lost on its way: sent again after these times (s).
const RESEND: [f32; 2] = [0.15, 0.3];

#[derive(Default)]
struct Pair {
    solid: bool,
    settled: f32,
    thrown: bool,
    /// Still near and willing this frame.
    near: bool,
    /// How fast (m/s) our bus went lately, and the other as it moved here.
    own: f32,
    seen: f32,
}

#[derive(Default)]
pub struct Collisions {
    /// Our bus may be run into now; the others are told (`Pose::collisions`).
    ready: bool,
    grace: f32,
    /// The bus the grace was given to (its type, the session's welcome) and where it was.
    seen: Option<((usize, u32), DVec3)>,
    pairs: hashbrown::HashMap<u32, Pair>,
    resend: Vec<(f32, u32, String)>,
    began: bool,
    hurt: bool,
}

impl Collisions {
    fn tell(&mut self, lan: &mut LanSession, to: u32, text: &str) {
        lan.command(to, text);
        self.resend
            .extend(RESEND.map(|wait| (wait, to, text.to_string())));
    }

    /// The grace of a new, moved or just switched on bus; whether it is over.
    pub(super) fn guard(
        &mut self,
        on: bool,
        bus: Option<&VehicleInstance>,
        welcomes: u32,
        dt: f32,
    ) -> bool {
        let Some(v) = bus.filter(|_| on) else {
            self.seen = None;
            self.ready = false;
            return false;
        };
        let key = (std::sync::Arc::as_ptr(&v.ty) as usize, welcomes);
        let stride = 5.0 + (v.physics.speed.abs() * dt * 2.0) as f64;
        let same = self
            .seen
            .is_some_and(|(k, at)| k == key && at.distance(v.position) <= stride);
        self.seen = Some((key, v.position));
        self.grace = if same {
            (self.grace - dt).max(0.0)
        } else {
            GRACE
        };
        let ready = self.grace <= 0.0;
        self.began |= ready && !self.ready;
        self.ready = ready;
        ready
    }

    /// The grace has just ended (told once).
    pub fn take_began(&mut self) -> bool {
        std::mem::take(&mut self.began)
    }
}

fn bodies_of(v: &VehicleInstance) -> Vec<Obb> {
    #[cfg(test)]
    tests::BODIES_BUILT.with(|n| n.set(n.get() + 1));
    vehicle_bodies(v)
}

fn gap(a: &[Obb], b: &[Obb]) -> f64 {
    a.iter()
        .flat_map(|a| b.iter().map(|b| a.separation(b)))
        .fold(f64::MAX, f64::min)
}

fn velocity_of(rv: &RemoteVehicle) -> DVec2 {
    let h = rv.vehicle.heading.to_radians();
    DVec2::new(h.sin(), h.cos()) * (rv.last.speed_kmh as f64 / 3.6)
}

/// How fast (m/s) the other bus really moved by its last places: those of a moment only, a
/// standing bus sends few and all of them together hide that it has started.
fn moved(history: &VecDeque<(Instant, Pose)>) -> f32 {
    let Some((t1, b)) = history.back() else {
        return 0.0;
    };
    let before = history.iter().rev().find(|(t, _)| *t1 - *t >= MOMENT);
    let Some((t0, a)) = before.or(history.front()) else {
        return 0.0;
    };
    let way = DVec3::new(b.x - a.x, b.y - a.y, b.z - a.z).length();
    (way / (*t1 - *t0).as_secs_f64().max(0.001)) as f32
}

/// The most another game may say of a speed we saw as `v`: it was a little later there.
fn at_most(v: f32) -> f32 {
    v * 1.2 + 0.5
}

impl Pair {
    fn watch(&mut self, own: f32, told: f32, moved: f32, dt: f32) {
        for (kept, now) in [(&mut self.own, own), (&mut self.seen, told.min(moved))] {
            *kept = now.max(*kept - FADE * dt);
        }
    }

    fn step(&mut self, gap: f64, closing: f64, dt: f32) {
        if gap > APART {
            self.solid = true;
            self.settled -= dt;
            if self.settled <= 0.0 {
                self.thrown = false;
            }
        } else if self.settled <= 0.0 && -gap > APART + closing * dt as f64 * 2.0 {
            // (what the physics takes for a box the bus stands in, not one it ran into; after
            // a crash the delay leaves them this deep in each other, and they must part)
            self.solid = false;
        }
    }
}

/// Tell of our bus's hits. Before its new place goes out: the other game would have it run
/// into a bus that has already stopped.
pub(super) fn tell_hits(
    lan: &mut LanSession,
    game: &mut LanGame,
    player: Option<&mut VehicleInstance>,
    dt: f32,
) {
    let c = &mut game.collisions;
    c.resend.retain_mut(|(wait, to, text)| {
        *wait -= dt;
        if *wait <= 0.0 {
            lan.command(*to, text);
        }
        *wait > 0.0
    });
    let Some(p) = player else {
        return;
    };
    for (id, hit) in p.take_peer_hits() {
        let (Some(rv), Some(pair)) = (game.remotes.get_mut(&id), c.pairs.get_mut(&id)) else {
            continue;
        };
        pair.settled = SETTLE;
        let bump = Bump {
            point: hit.point,
            push: hit.push,
            speed: hit.speed,
            before: velocity_of(rv).dot(hit.push.truncate()) as f32,
            energy: hit.energy.min(crash_energy(
                hit.speed,
                p.physics.mass_kg,
                rv.vehicle.physics.mass_kg,
            )),
        };
        let text = bump.command(&rv.vehicle);
        let (_, struck) = bump.tolls();
        rv.vehicle
            .dented_by(hit.point, hit.push, hit.speed, bump.energy * struck);
        c.tell(lan, id, &text);
        log::info!(
            "LAN: ran into player {id} '{}' at {:.0} km/h",
            rv.name,
            hit.speed * 3.6
        );
    }
    // (our bus mended: their copies of it lose the dents too)
    if std::mem::replace(&mut c.hurt, p.has_damage()) && !c.hurt {
        for id in game.remotes.keys().filter(|id| !omsi_net::is_parked(**id)) {
            c.tell(lan, *id, "bump mended");
        }
    }
}

/// With the others' buses in place: what our bus may run into until the next frame.
pub(super) fn step(
    lan: &LanSession,
    game: &mut LanGame,
    player: Option<&mut VehicleInstance>,
    dt: f32,
) {
    let c = &mut game.collisions;
    let Some(p) = player else {
        c.pairs.clear();
        return;
    };
    p.peers.boxes.clear();
    p.peers.settled.clear();
    if !c.ready {
        c.pairs.clear();
        return;
    }
    for pair in c.pairs.values_mut() {
        pair.near = false;
    }
    let mut mine = None;
    for peer in lan.peers() {
        let id = peer.pose.id;
        let willing = peer.pose.collisions
            && !omsi_net::is_parked(id)
            && peer
                .history
                .back()
                .is_some_and(|(at, _)| at.elapsed() < STALE);
        let Some(rv) = game
            .remotes
            .get(&id)
            .filter(|rv| willing && rv.vehicle.position.distance(p.position) < NEAR)
        else {
            continue;
        };
        let mine = mine.get_or_insert_with(|| bodies_of(p));
        let velocity = velocity_of(rv);
        let bodies = bodies_of(&rv.vehicle);
        let pair = c.pairs.entry(id).or_default();
        pair.near = true;
        pair.watch(
            p.physics.speed.abs(),
            velocity.length() as f32,
            moved(&peer.history),
            dt,
        );
        pair.step(
            gap(mine, &bodies),
            velocity.length() + p.physics.speed.abs() as f64,
            dt,
        );
        if pair.solid {
            let mass = rv.vehicle.physics.mass_kg;
            p.peers
                .boxes
                .extend(bodies.into_iter().map(|b| peer_box(b, velocity, mass, id)));
        }
        if pair.settled > 0.0 {
            p.peers.settled.push(id);
        }
    }
    c.pairs.retain(|_, pair| pair.near);
}

/// One player's bus ran into another's: where and which way (world frame), how fast they
/// closed, how fast the struck one went along the push, and what the crash destroyed (J).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Bump {
    point: DVec3,
    push: DVec3,
    speed: f32,
    before: f32,
    energy: f32,
}

impl Bump {
    /// The part of the closing speed the struck bus brought.
    fn own(&self) -> f32 {
        (-self.before / self.speed).clamp(0.0, 1.0)
    }

    /// What the striking and the struck bus take of the crash.
    fn tolls(&self) -> (f32, f32) {
        let own = self.own();
        (crash_toll(own), crash_toll(1.0 - own))
    }

    /// In the struck bus's own frame: its driver has it a little further on.
    fn command(&self, struck: &VehicleInstance) -> String {
        let inverse = struck.body_rotation().inverse();
        let at = inverse.transform_point3((self.point - struck.position).as_vec3());
        let push = inverse.transform_vector3(self.push.as_vec3());
        format!(
            "bump {:.2} {:.2} {:.2} {:.3} {:.3} {:.2} {:.2} {:.0}",
            at.x, at.y, at.z, push.x, push.y, self.speed, self.before, self.energy
        )
    }

    fn parse(args: &str, struck: &VehicleInstance) -> Option<Bump> {
        let n: Vec<f32> = args
            .split(' ')
            .map(|w| w.parse().ok().filter(|v: &f32| v.is_finite()))
            .collect::<Option<_>>()?;
        let [x, y, z, dx, dy, speed, before, energy] = n[..] else {
            return None;
        };
        let turn = struck.body_rotation();
        let push = turn
            .transform_vector3(glam::Vec3::new(dx, dy, 0.0))
            .with_z(0.0)
            .try_normalize()?;
        ((CRASH_SPEED..=MAX_SPEED).contains(&speed) && before.abs() <= MAX_SPEED).then(|| Bump {
            point: struck.position + turn.transform_point3(glam::Vec3::new(x, y, z)).as_dvec3(),
            push: push.as_dvec3(),
            speed,
            before,
            energy,
        })
    }
}

/// Another player's command, when it is one of these: their bus ran into ours. Only one that
/// can have, as we see it: both want collisions and the two stand close enough.
pub fn on_command(
    game: &mut LanGame,
    player: Option<&mut VehicleInstance>,
    from: u32,
    text: &str,
) -> bool {
    let Some(args) = text.strip_prefix("bump ") else {
        return false;
    };
    if args == "mended" {
        if let Some(rv) = game.remotes.get_mut(&from)
            && rv.vehicle.has_damage()
        {
            rv.vehicle.repair_damage();
        }
        return true;
    }
    let (Some(p), Some(rv), Some(pair)) = (
        player,
        game.remotes.get_mut(&from),
        game.collisions.pairs.get_mut(&from),
    ) else {
        return true;
    };
    let Some(mut bump) = Bump::parse(args, p).filter(|_| pair.solid || pair.settled > 0.0) else {
        return true;
    };
    bump.speed = bump.speed.min(at_most(pair.own + pair.seen));
    let own = at_most(pair.own);
    bump.before = bump.before.clamp(-own, own);
    let mass = rv.vehicle.physics.mass_kg;
    let most = crash_energy(bump.speed, p.physics.mass_kg, mass);
    let energy = bump.energy.min(most);
    let reach = 2.0 + bump.speed as f64 * 0.5;
    if bump.speed < CRASH_SPEED
        || energy < 1000.0
        || gap(&bodies_of(p), &bodies_of(&rv.vehicle)) > reach
    {
        return true;
    }
    if !std::mem::replace(&mut pair.thrown, true) {
        p.thrown_by(&Blow {
            point: bump.point,
            push: bump.push,
            speed: bump.speed,
            before: bump.before,
            mass,
        });
    }
    if pair.settled <= 0.0 {
        let (striker, struck) = bump.tolls();
        p.dented_by(bump.point, bump.push, bump.speed, energy * struck);
        p.run_into_by_player(1.0 - bump.own());
        rv.vehicle
            .dented_by(bump.point, -bump.push, bump.speed, energy * striker);
        log::info!(
            "LAN: player {from} '{}' ran into us at {:.0} km/h",
            rv.name,
            bump.speed * 3.6
        );
    }
    pair.settled = SETTLE;
    p.peers.settled.push(from);
    true
}

#[cfg(test)]
#[path = "collisions_tests.rs"]
mod tests;
