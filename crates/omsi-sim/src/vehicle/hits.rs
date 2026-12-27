//! What the player's vehicle runs into: each section that is a rigid body of its own meets
//! the obstacles around it, and the scripts and the driver's record are told of the crashes.
//! (What a hit does to the section, the posts and the cars: `part_hits`.)

use super::part_hits::Crash;
use super::*;
use crate::collision::Obb;
use crate::rigid::{CRASH_SPEED, Impact, RigidBody, joined::Joined};

impl Crash {
    /// Wheels stopped by a face they cannot climb (a platform, a step in the road), of a body
    /// that stands `behind` the front (`Struck::behind`).
    pub(super) fn add_wheels(&mut self, wheel_impacts: &[Impact], behind: Vec3) {
        for hit in wheel_impacts {
            if hit.speed >= CRASH_SPEED && hit.energy >= 1000.0 {
                self.add(Impact {
                    point: hit.point + behind,
                    ..*hit
                });
            }
        }
    }
}

impl VehicleInstance {
    /// `body` meets the static boxes around it and the moving ones, answered with impulses,
    /// `hung_on` it the bus's other section (with the joint's points on `body` and on that
    /// one, and `Joined::swings`): the hits, and the obstacles they are numbered by.
    /// The old answer - put the bus back where it was and take its speed - held it against
    /// whatever it touched: it could not slide along a wall or turn away, and every frame of
    /// pushing counted as another crash.
    pub(super) fn meet_obstacles(
        &self,
        body: &mut RigidBody,
        hung_on: Option<(&mut RigidBody, [Vec3; 2], bool)>,
        bounding_box: [f32; 6],
        dt: f32,
    ) -> (Vec<Impact>, Vec<Obb>) {
        let mut obstacles: Vec<Obb> = Vec::new();
        if let Some(collision_world) = &self.collision {
            let mut probe_box = body.body_box(bounding_box);
            probe_box.half += glam::DVec2::splat(1.0);
            // the faces of collision meshes only where they are in the body as it stands:
            // pitched on a ramp, the plan-view box reaches down to its lowest corner all along
            // its length and ran into the ramp it drove on
            let solid = body.body_solid(bounding_box, 0.05);
            obstacles.extend(collision_world.obstacles_near_solid(&probe_box, Some(&solid)));
        }
        obstacles.extend(self.dynamic_boxes.iter().chain(&self.peers.boxes).copied());
        let knocked_over =
            |index: usize| obstacles[index].id >= 0 && self.knocked.contains(&obstacles[index].id);
        let impacts = match hung_on {
            None => body.collide(bounding_box, &obstacles, &knocked_over, dt),
            Some((other, [struck_point, other_point], swings)) => Joined {
                struck: body,
                struck_point,
                other,
                other_point,
                swings,
            }
            .collide(bounding_box, &obstacles, &knocked_over, dt),
        };
        (impacts, obstacles)
    }

    /// The step's crashes told to the driver's record and to the scripts: the worst of them to
    /// the front's, its place in the front's frame (`Crash::worst`). A rear section without
    /// `[scriptshare]` runs on scripts of its own: those are told of its crash, at the place
    /// on it (`tell_own_scripts`).
    pub(super) fn report_crashes(&mut self, front: Crash, rear: Crash) {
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
                let on_it = hit.point - part.behind_the_front();
                part.crash = Some((on_it, before + rear.energy));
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
