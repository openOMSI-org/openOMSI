//! What the player's vehicle runs into: each section that is a body of its own meets the
//! obstacles around it, posts break off, cars are pushed, and the scripts and the driver's
//! record are told of the crashes.

use super::*;
use crate::rigid::{CRASH_SPEED, Impact, RigidBody};

/// The section of the vehicle that meets the obstacles.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Section {
    Front,
    /// The rear section of an articulated bus (`rear_body`). It takes no dents or scratches:
    /// those lie on the front's meshes.
    Rear,
}

/// The crashes of one section in one step.
#[derive(Default)]
pub(super) struct Crashes {
    /// What they destroyed (J).
    energy: f32,
    /// The worst of them.
    worst: Option<Impact>,
    /// The moving obstacles the section touches, crash or not.
    touching: Vec<i64>,
}

impl Crashes {
    fn add(&mut self, hit: &Impact) {
        self.energy += hit.energy;
        if self.worst.is_none_or(|worst| hit.energy > worst.energy) {
            self.worst = Some(*hit);
        }
    }

    /// The crashes of the parts that follow (`part_hits`), in the front's frame.
    pub(super) fn add_followers(&mut self, followers: super::part_hits::Crash) {
        self.energy += followers.energy;
        if let Some(hit) = followers.worst {
            if self.worst.is_none_or(|worst| hit.energy > worst.energy) {
                self.worst = Some(hit);
            }
        }
        self.touching.extend(followers.touching);
    }

    /// Wheels stopped by a face they cannot climb (a platform, a step in the road).
    pub(super) fn add_wheels(&mut self, wheel_impacts: &[Impact]) {
        for hit in wheel_impacts {
            if hit.speed >= CRASH_SPEED && hit.energy >= 1000.0 {
                self.add(hit);
            }
        }
    }
}

impl VehicleInstance {
    /// `body` meets the static boxes around it and the moving ones, answered with impulses.
    /// The old answer - put the bus back where it was and take its speed - held it against
    /// whatever it touched: it could not slide along a wall or turn away, and every frame of
    /// pushing counted as another crash.
    pub(super) fn meet_obstacles(
        &mut self,
        body: &mut RigidBody,
        bounding_box: [f32; 6],
        section: Section,
        dt: f32,
        crashes: &mut Crashes,
    ) {
        let mut obstacles: Vec<crate::collision::Obb> = Vec::new();
        if let Some(collision_world) = &self.collision {
            let mut probe_box = body.body_box(bounding_box);
            probe_box.half += glam::DVec2::splat(1.0);
            // the faces of collision meshes only where they are in the body as it stands:
            // pitched on a ramp, the plan-view box reaches down to its lowest corner all along
            // its length and ran into the ramp it drove on
            let solid = body.body_solid(bounding_box, 0.05);
            obstacles.extend(collision_world.obstacles_near_solid(&probe_box, Some(&solid)));
        }
        obstacles.extend(self.dynamic_boxes.iter().copied());
        let knocked = self.knocked.clone();
        let impacts = body.collide(
            bounding_box,
            &obstacles,
            &|index| obstacles[index].id >= 0 && knocked.contains(&obstacles[index].id),
            dt,
        );
        for hit in &impacts {
            let obstacle = &obstacles[hit.obstacle];
            if obstacle.mass > 0.0 {
                crashes.touching.push(obstacle.id);
            }
            if hit.broke && obstacle.id >= 0 && !self.knocked.contains(&obstacle.id) {
                self.knocked.push(obstacle.id);
                self.knocked_now.push((obstacle.id, hit.push.as_dvec3()));
            }
            self.answer_hit(body, obstacle, hit, section, crashes);
        }
    }

    /// One hit of `body`: the body's dents and scratches, the push for the car it struck, and
    /// whether it counts as a crash.
    fn answer_hit(
        &mut self,
        body: &RigidBody,
        obstacle: &crate::collision::Obb,
        hit: &Impact,
        section: Section,
        crashes: &mut Crashes,
    ) {
        if hit.speed >= CRASH_SPEED && omsi_cfg::flags::OMSI_DEBUG_PHYSICS.is_set() {
            log::info!(
                "  hit obstacle {} at ({:.1}, {:.1}) z {:.2}..{:.2} half {:.2}x{:.2} heading {:.0}, {:.1} km/h",
                obstacle.id,
                obstacle.center.x,
                obstacle.center.y,
                obstacle.z0,
                obstacle.z1,
                obstacle.half.x,
                obstacle.half.y,
                obstacle.heading.to_degrees(),
                hit.speed * 3.6
            );
        }
        let striking_mass = match section {
            Section::Front => self.physics.mass_kg,
            Section::Rear => body.mass,
        };
        // into the body (against the way the obstacle was pushed) and how the body slid past
        // it, in the body's frame: for its dents and scratches
        let to_body = body.orientation.inverse();
        let into = to_body.mul_vec3(-hit.push).normalize_or_zero();
        let past = obstacle.velocity.as_vec2().extend(0.0);
        let slide = to_body.mul_vec3(body.velocity - past);
        let at = body.origin() + body.orientation.mul_vec3(hit.point).as_dvec3();
        // a brush that takes less than a kilojoule is no accident (a broken post is), and a car
        // still inside the bus from the frame before is the same accident
        if hit.speed < CRASH_SPEED
            || (hit.energy < 1000.0 && !hit.broke)
            || (obstacle.mass > 0.0 && self.touching.contains(&obstacle.id))
        {
            if section == Section::Front {
                self.scrape(hit.point, into, slide);
            }
            // a car the bus leans on is still pushed: handed the push with no energy, it moves
            // off at the speed the two close at, with no accident, dent or script. Kept back, a
            // car the bus was pushing stood as a wall once its first blow had set it sliding at
            // the bus's own speed - the bus froze against it or was thrown back.
            if hit.speed > 0.0 {
                self.hand_on(at, striking_mass, obstacle, hit, 0.0);
            }
            return;
        }
        if section == Section::Front {
            self.take_hit(hit.point, into, hit.speed, hit.energy, slide);
        }
        self.hand_on(at, striking_mass, obstacle, hit, hit.energy);
        crashes.add(hit);
    }

    /// The step's crashes told to the driver's record and to the scripts: each section's to
    /// those it runs on, at the place on that section (`coll_pos_*` in its own frame). A rear
    /// section with `[scriptshare]` runs on the front's, one without on its own
    /// (`tell_own_scripts`).
    pub(super) fn report_crashes(&mut self, front: Crashes, rear: Crashes) {
        self.touching = front.touching;
        self.touching.extend(rear.touching);
        if front.worst.is_none() && rear.worst.is_none() {
            return;
        }
        let energy = front.energy + rear.energy;
        let (mut worst, mut told_energy) = (front.worst, front.energy);
        if let Some(hit) = rear.worst {
            let part = &mut self.trailers[0];
            if !part.ty.def.script_share {
                let before = part.crash.map_or(0.0, |(_, energy)| energy);
                part.crash = Some((hit.point, before + rear.energy));
            } else {
                told_energy = energy;
                if worst.is_none_or(|worst| hit.energy > worst.energy) {
                    worst = Some(hit);
                }
            }
        }
        if let Some(hit) = worst {
            if omsi_cfg::flags::OMSI_DEBUG_PHYSICS.is_set() {
                log::info!(
                    "impact at {:.1} km/h, {:.1} kJ, body point ({:.2}, {:.2}, {:.2}){}",
                    hit.speed * 3.6,
                    told_energy / 1000.0,
                    hit.point.x,
                    hit.point.y,
                    hit.point.z,
                    if hit.broke { ", a post broke off" } else { "" }
                );
            }
            // `coll_energy` is in kJ: the stock and mod collision scripts compare it with
            // 100-1000 for the electrics and 1-10 for a lamp - in joules a bump at walking pace
            // took the electrics out
            self.host.coll_pos = hit.point.to_array();
            self.host.coll_energy += told_energy / 1000.0;
            self.collided = true;
        }
        self.last_crash += energy;
        self.last_impact = energy;
        self.crashes += 1;
    }
}

impl super::trailer::TrailerPart {
    /// The step's crash told to the scripts of a rear section that runs its own.
    pub(super) fn tell_own_scripts(&mut self, main: &mut VehicleInstance) {
        let Some((point, energy)) = self.crash.take() else {
            return;
        };
        if let Some(run) = self.run.as_deref_mut() {
            let of_the_front = (main.host.coll_pos, main.host.coll_energy);
            main.host.coll_pos = point.to_array();
            main.host.coll_energy = energy / 1000.0;
            run.trigger(main, "collision", &mut self.script_textures);
            (main.host.coll_pos, main.host.coll_energy) = of_the_front;
        }
    }
}
