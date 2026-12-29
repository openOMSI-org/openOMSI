//! Collisions and damage of the coupled parts: a road part (the rear section of an
//! articulated bus, a trailer) meets the obstacles with its own `[boundingbox]`, and every
//! part takes the blows, dents and scratches that land on it.

use super::*;
use crate::collision::Obb;
use crate::rigid::{Impact, RigidBody, towed::TowedPart};

/// The hits of one physics step on the whole train.
#[derive(Default)]
pub(super) struct Crash {
    /// What they destroyed (J), and the worst of them (in the leading body's frame).
    pub energy: f32,
    pub worst: Option<Impact>,
    /// The moving obstacles in contact.
    pub touching: Vec<i64>,
}

impl Crash {
    pub fn add(&mut self, hit: Impact) {
        self.energy += hit.energy;
        if self.worst.is_none_or(|w| hit.energy > w.energy) {
            self.worst = Some(hit);
        }
    }
}

/// The body that was hit, as it stands and moves in the world.
#[derive(Clone, Copy)]
pub(super) struct Struck {
    pub origin: DVec3,
    pub orientation: Quat,
    pub velocity: Vec3,
    /// From its frame to the leading body's, the train taken as straight.
    pub behind: Vec3,
    /// What strikes a car with it (kg).
    pub mass: f32,
}

impl Struck {
    /// A rigid body of the train, `behind` the leading one.
    pub fn body(body: &RigidBody, mass: f32, behind: Vec3) -> Self {
        Struck {
            origin: body.origin(),
            orientation: body.orientation,
            velocity: body.velocity,
            behind,
            mass,
        }
    }
}

impl VehicleInstance {
    /// Dents, scratches, posts knocked over and hits handed to the traffic for the `impacts`
    /// on the leading body, or on the coupled `part` (taken out of `trailers`).
    pub(super) fn take_impacts(
        &mut self,
        body: Struck,
        mut part: Option<&mut TrailerPart>,
        impacts: &[Impact],
        obstacles: &[Obb],
        crash: &mut Crash,
    ) {
        for hit in impacts {
            let o = &obstacles[hit.obstacle];
            if o.mass > 0.0 {
                crash.touching.push(o.id);
            }
            if hit.broke && o.id >= 0 && !self.knocked.contains(&o.id) {
                self.knocked.push(o.id);
                self.knocked_now.push((o.id, hit.push.as_dvec3()));
            }
            // a brush that takes less than a kilojoule is no accident (a broken post is), and
            // a car still inside the bus from the frame before is the same accident
            if hit.speed >= crate::rigid::CRASH_SPEED
                && omsi_cfg::flags::OMSI_DEBUG_PHYSICS.is_set()
            {
                log::info!(
                    "  {} hit obstacle {} at ({:.1}, {:.1}) z {:.2}..{:.2} half {:.2}x{:.2} heading {:.0}, {:.1} km/h",
                    if part.is_some() { "rear" } else { "front" },
                    o.id,
                    o.center.x,
                    o.center.y,
                    o.z0,
                    o.z1,
                    o.half.x,
                    o.half.y,
                    o.heading.to_degrees(),
                    hit.speed * 3.6
                );
            }
            // into the body (against the way the obstacle was pushed) and how the body
            // slid past it, in the body's frame: for its dents and scratches
            let to_body = body.orientation.inverse();
            let into = to_body.mul_vec3(-hit.push).normalize_or_zero();
            let past = o.velocity.as_vec2().extend(0.0);
            let slide = to_body.mul_vec3(body.velocity - past);
            let at = body.origin + body.orientation.mul_vec3(hit.point).as_dvec3();
            if hit.speed < crate::rigid::CRASH_SPEED
                || (hit.energy < 1000.0 && !hit.broke)
                || (o.mass > 0.0 && self.touching.contains(&o.id))
                || self.told_by(o, hit.push.truncate(), hit.speed)
            {
                self.on_body(part.as_deref_mut(), |v| v.scrape(hit.point, into, slide));
                // a car the bus leans on is still pushed: handed the push with no energy,
                // it moves off at the speed the two close at, with no accident, dent or
                // script. Kept back, a car the bus was pushing stood as a wall once its
                // first blow had set it sliding at the bus's own speed - the bus froze
                // against it or was thrown back.
                if hit.speed > 0.0 {
                    self.hand_on(at, body.mass, o, hit, 0.0);
                }
                continue;
            }
            let taken = self.taken_of(hit.energy, o, hit.push.truncate(), hit.speed);
            self.on_body(part.as_deref_mut(), |v| {
                v.take_hit(hit.point, into, hit.speed, taken, slide)
            });
            self.hand_on(at, body.mass, o, hit, hit.energy);
            crash.add(Impact {
                point: hit.point + body.behind,
                energy: taken,
                ..*hit
            });
        }
    }

    /// Keep the coupled road parts out of the obstacles, behind the body `rb` as this step
    /// left it. (A rail vehicle's cars: `scenery_boxes`; a rear section that is a body of its
    /// own, always the only part, collides as that body: `rear_body`.)
    pub(super) fn collide_parts(&mut self, rb: &mut RigidBody, dt: f32, crash: &mut Crash) {
        let thrown = self.peers.thrown.take();
        if self.on_rails() || self.trailers.iter().all(|part| part.body.is_some()) {
            return;
        }
        let mut parts = std::mem::take(&mut self.trailers);
        let mut lead = (rb.origin(), Mat4::from_quat(rb.orientation));
        let mut behind = Vec3::ZERO;
        let mut obstacles = Vec::new();
        for (k, t) in parts.iter_mut().enumerate() {
            behind += t.coupling_back - t.coupling_front;
            let joint = t.coupling_point(lead.0, lead.1);
            let Some(pivot) = t.pivot.filter(|p| p.is_finite()) else {
                // (put down afresh: it stands behind the front from its next update on)
                t.spawned_inside = None;
                break;
            };
            let dir = (joint - pivot).truncate();
            let mut heading = if dir.length() > 1e-3 {
                dir.x.atan2(dir.y).to_degrees()
            } else {
                t.heading
            };
            let reversed = body_reversed(&t.ty.def, t.reversed);
            let mut rot = body_rotation(heading, t.pitch, t.bank, reversed);
            let mut origin = joint - rot.transform_point3(t.coupling_front).as_dvec3();
            if let Some(bb) = t.ty.def.crash_box() {
                let (mass, inertia) = t.mass_and_yaw_inertia();
                // (the swing turns clockwise, as headings do)
                let rate = t.swing.map(|s| -s.rate as f32).filter(|r| r.is_finite());
                let mut body = TowedPart {
                    joint,
                    origin,
                    orientation: Quat::from_mat4(&rot),
                    cog: Vec3::from(t.ty.def.cog.unwrap_or_default()),
                    mass: mass as f32,
                    inertia: inertia as f32,
                    rate: rate.unwrap_or(0.0),
                };
                let mut near = body.body_box(bb);
                near.half += glam::DVec2::splat(1.0);
                obstacles.clear();
                if let Some(cw) = &self.collision {
                    let solid = body.body_solid(bb, 0.05);
                    obstacles.extend(cw.obstacles_near_solid(&near, Some(&solid)));
                }
                let moving = self.dynamic_boxes.iter().chain(&self.peers.boxes).copied();
                obstacles.extend(moving.filter(|o| near.overlaps_plan(o)));
                let joint_speed = |rb: &RigidBody| {
                    let r = (joint - rb.position).as_vec3();
                    rb.velocity + rb.orientation.mul_vec3(rb.omega).cross(r)
                };
                let v0 = joint_speed(rb);
                let thrown = thrown.as_ref().filter(|(part, _)| *part == k);
                if let Some((_, blow)) = thrown {
                    body.thrown(rb, blow.point, blow.push.as_vec3(), |m| blow.leaves(m));
                }
                let impacts = body.collide(
                    rb,
                    bb,
                    &mut t.spawned_inside,
                    &obstacles,
                    &|i| obstacles[i].id >= 0 && self.knocked.contains(&obstacles[i].id),
                    dt,
                );
                let moved = body.joint - joint;
                let forward = body.orientation.mul_vec3(Vec3::Y);
                let turned = f64::from(forward.x)
                    .atan2(f64::from(forward.y))
                    .to_degrees()
                    - if reversed { 180.0 } else { 0.0 };
                let turned = (turned - heading + 540.0).rem_euclid(360.0) - 180.0;
                if turned.abs() > 1e-4
                    || moved != DVec3::ZERO
                    || !impacts.is_empty()
                    || thrown.is_some()
                {
                    heading += turned;
                    t.heading += turned;
                    let h = heading.to_radians();
                    let pivot =
                        body.joint - DVec3::new(h.sin(), h.cos(), 0.0) * f64::from(t.length);
                    t.pivot = Some(pivot);
                    if let Some(s) = t.swing.as_mut() {
                        // (the jolt at the joint is in the part's turning already: seen as
                        // the front pulling at it, it would turn it a second time)
                        s.pivot = pivot;
                        s.coupling += moved.truncate();
                        if let Some(v) = s.coupling_v.as_mut() {
                            *v += (joint_speed(rb) - v0).truncate().as_dvec2();
                        }
                        if s.rate.is_finite() {
                            s.rate = f64::from(-body.rate);
                        }
                    }
                    rot = body_rotation(heading, t.pitch, t.bank, reversed);
                    origin = body.joint - rot.transform_point3(t.coupling_front).as_dvec3();
                }
                let struck = Struck {
                    origin,
                    orientation: Quat::from_mat4(&rot),
                    velocity: rb.velocity,
                    behind,
                    mass: self.physics.mass_kg,
                };
                self.take_impacts(struck, Some(t), &impacts, &obstacles, crash);
            }
            lead = (origin, rot);
        }
        self.trailers = parts;
    }

    /// A blow given in the leading body's frame, taken by the body of the train it lands on.
    pub(super) fn take_hit_on_train(
        &mut self,
        point: Vec3,
        into: Vec3,
        speed: f32,
        energy: f32,
        slide: Vec3,
    ) {
        let off = |p: Vec3, bb: [f32; 6]| {
            let half = Vec3::new(bb[0], bb[1], bb[2]) * 0.5;
            let mid = Vec3::new(bb[3], bb[4], bb[5]);
            p.distance(p.clamp(mid - half, mid + half))
        };
        let mut nearest = off(point, self.damage_box());
        let mut found = None;
        for (k, t) in self.trailers.iter().enumerate() {
            let to_part = t.body_rotation().inverse()
                * Mat4::from_translation((self.position - t.position).as_vec3())
                * self.body_rotation();
            let d =
                t.ty.body_box()
                    .map_or(f32::MAX, |bb| off(to_part.transform_point3(point), bb));
            if d < nearest {
                nearest = d;
                found = Some((k, to_part));
            }
        }
        let Some((k, to_part)) = found else {
            return self.take_hit(point, into, speed, energy, slide);
        };
        let mut parts = std::mem::take(&mut self.trailers);
        self.on_body(Some(&mut parts[k]), |v| {
            v.take_hit(
                to_part.transform_point3(point),
                to_part.transform_vector3(into),
                speed,
                energy,
                to_part.transform_vector3(slide),
            )
        });
        self.trailers = parts;
    }

    /// Run `f`, the damage code, on `part` (taken out of `trailers`): its body stands in for
    /// the vehicle's own meanwhile. None: on the vehicle itself.
    fn on_body(&mut self, mut part: Option<&mut TrailerPart>, f: impl FnOnce(&mut Self)) {
        if let Some(t) = part.as_deref_mut() {
            self.swap_body(t);
        }
        f(self);
        if let Some(t) = part {
            self.swap_body(t);
        }
    }

    fn swap_body(&mut self, t: &mut TrailerPart) {
        use std::mem::swap;
        swap(&mut self.ty, &mut t.ty);
        swap(&mut self.mesh_transforms, &mut t.mesh_transforms);
        swap(&mut self.particles, &mut t.particles);
        swap(&mut self.damage, &mut t.damage);
        swap(&mut self.marks, &mut t.marks);
        swap(&mut self.broken_glass, &mut t.broken_glass);
    }

    /// Run `f`, the damage code, on every coupled part.
    pub(super) fn each_part(&mut self, f: impl Fn(&mut Self)) {
        let mut parts = std::mem::take(&mut self.trailers);
        for t in &mut parts {
            self.on_body(Some(t), &f);
        }
        self.trailers = parts;
    }

    /// The frame is over: the glass its blows reached breaks at the next step.
    pub fn frame_drawn(&mut self) {
        self.damage.frame_drawn();
        (self.trailers.iter_mut()).for_each(|t| t.damage.frame_drawn());
    }

    /// The oldest broken pane the view has not drawn, taken off its list: the part it is on
    /// (0: the vehicle itself, then its coupled parts) and the pane.
    pub fn next_broken_glass(&mut self) -> Option<(usize, BrokenGlass)> {
        self.frame_drawn();
        std::iter::once(&mut self.broken_glass)
            .chain(self.trailers.iter_mut().map(|t| &mut t.broken_glass))
            .enumerate()
            .find_map(|(part, panes)| Some((part, panes.pop_front()?)))
    }

    /// The oldest dent, scratch or fallen pane the view has not drawn, taken off its list,
    /// with its part as [`Self::next_broken_glass`] gives it.
    pub fn next_body_mark(&mut self) -> Option<(usize, BodyMark)> {
        // (none goes ahead of the glass the same blow breaks)
        if self.damage.looks_for_glass() || self.trailers.iter().any(|t| t.damage.looks_for_glass())
        {
            return None;
        }
        std::iter::once(&mut self.marks)
            .chain(self.trailers.iter_mut().map(|t| &mut t.marks))
            .enumerate()
            .find_map(|(part, marks)| Some((part, marks.pop_front()?)))
    }

    /// The damage the view draws in one frame, off the lists: one pane at most, for its cracks
    /// or its fall take a few milliseconds. No mark goes ahead of a pane broken before it.
    pub fn next_damage(&mut self) -> (Option<(usize, BrokenGlass)>, Vec<(usize, BodyMark)>) {
        let glass = self.next_broken_glass();
        let mut marks = Vec::new();
        while glass.is_none()
            && !matches!(marks.last(), Some((_, BodyMark::PaneLost { .. })))
            && let Some(mark) = self.next_body_mark()
        {
            marks.push(mark);
        }
        (glass, marks)
    }

    /// The type and the position of part `part` (0: the vehicle itself).
    pub fn part_body(&self, part: usize) -> (&Arc<VehicleType>, DVec3) {
        match part.checked_sub(1) {
            None => (&self.ty, self.position),
            Some(k) => (&self.trailers[k].ty, self.trailers[k].position),
        }
    }

    /// `mesh_local_transform` of part `part` (0: the vehicle itself).
    pub fn part_mesh_transform(&self, part: usize, mesh: usize) -> Mat4 {
        match part.checked_sub(1) {
            None => self.mesh_local_transform(mesh),
            Some(k) => self.trailers[k].mesh_local_transform(mesh),
        }
    }
}

#[cfg(test)]
mod tests;
