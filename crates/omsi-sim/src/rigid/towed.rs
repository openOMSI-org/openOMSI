//! What an obstacle can strike: the body itself, or a part towed behind it (the rear section
//! of an articulated bus), which gives way by turning about its joint and pushes the body in
//! front through it.

use super::*;
use glam::Mat2;

/// A `[boundingbox]` in the world: its footprint turned with the heading, its height range
/// over all eight corners.
pub(super) fn footprint(bb: [f32; 6], origin: DVec3, orientation: Quat) -> Obb {
    let f = orientation.mul_vec3(Vec3::Y);
    let heading = (f.x.atan2(f.y) as f64).to_degrees().rem_euclid(360.0);
    let mut o = Obb::from_box(bb, origin, heading);
    let centre = origin
        + orientation
            .mul_vec3(Vec3::new(bb[3], bb[4], bb[5]))
            .as_dvec3();
    let (mut lo, mut hi) = (f64::MAX, f64::MIN);
    for sx in [-0.5f32, 0.5] {
        for sy in [-0.5f32, 0.5] {
            for sz in [-0.5f32, 0.5] {
                let z = centre.z
                    + orientation
                        .mul_vec3(Vec3::new(bb[0] * sx, bb[1] * sy, bb[2] * sz))
                        .z as f64;
                lo = lo.min(z);
                hi = hi.max(z);
            }
        }
    }
    o.z0 = lo;
    o.z1 = hi;
    o
}

/// A `[boundingbox]` as its body stands, turned, pitched and banked, grown by `margin`.
pub(super) fn solid(bb: [f32; 6], origin: DVec3, r: Quat, margin: f32) -> crate::collision::Box3 {
    crate::collision::Box3 {
        center: origin + r.mul_vec3(Vec3::new(bb[3], bb[4], bb[5])).as_dvec3(),
        axes: [
            r.mul_vec3(Vec3::X).as_dvec3(),
            r.mul_vec3(Vec3::Y).as_dvec3(),
            r.mul_vec3(Vec3::Z).as_dvec3(),
        ],
        half: (Vec3::new(bb[0], bb[1], bb[2]) * 0.5 + Vec3::splat(margin)).as_dvec3(),
    }
}

/// A body as [`RigidBody::answer`] meets it. Every `r` is a world offset from `centre`.
pub(super) trait Struck {
    fn footprint(&self, bb: [f32; 6]) -> Obb;
    fn centre(&self) -> DVec3;
    fn velocity_at(&self, r: Vec3) -> Vec3;
    /// Its turning rate about the vertical (rad/s).
    fn turning(&self) -> f32;
    fn inv_mass_at(&self, r: Vec3, n: Vec3) -> f32;
    fn apply_impulse(&mut self, r: Vec3, p: Vec3);
    /// Move the point at `r` by `out` along `n` (level).
    fn shift(&mut self, r: Vec3, n: Vec3, out: f32);
    fn kinetic_energy(&self) -> f32;
    /// A world point in the model's frame.
    fn own_frame(&self, p: DVec3) -> Vec3;
}

/// Strike `body` at the world point `at` along `n` (level), up to the speed there that `leaves`
/// gives for its inverse mass.
pub(super) fn throw(body: &mut impl Struck, at: DVec3, n: Vec3, leaves: impl Fn(f32) -> f32) {
    let r = (at - body.centre()).as_vec3().with_z(0.0);
    let k = body.inv_mass_at(r, n);
    let p = n * ((leaves(k) - body.velocity_at(r).dot(n)).max(0.0) / k);
    if p.is_finite() {
        body.apply_impulse(r, p);
    }
}

impl RigidBody {
    /// Struck by another vehicle, see [`throw`].
    pub fn thrown(&mut self, at: DVec3, n: Vec3, leaves: impl Fn(f32) -> f32) {
        throw(self, at, n, leaves);
        self.holding = false;
    }
}

impl Struck for RigidBody {
    fn footprint(&self, bb: [f32; 6]) -> Obb {
        self.body_box(bb)
    }
    fn centre(&self) -> DVec3 {
        self.position
    }
    fn velocity_at(&self, r: Vec3) -> Vec3 {
        self.velocity + self.orientation.mul_vec3(self.omega).cross(r)
    }
    fn turning(&self) -> f32 {
        self.omega.z
    }
    fn inv_mass_at(&self, r: Vec3, n: Vec3) -> f32 {
        RigidBody::inv_mass_at(self, r, n)
    }
    fn apply_impulse(&mut self, r: Vec3, p: Vec3) {
        RigidBody::apply_impulse(self, r, p)
    }
    fn shift(&mut self, _r: Vec3, n: Vec3, out: f32) {
        self.position += (n * out).as_dvec3();
    }
    fn kinetic_energy(&self) -> f32 {
        RigidBody::kinetic_energy(self)
    }
    fn own_frame(&self, p: DVec3) -> Vec3 {
        self.orientation
            .inverse()
            .mul_vec3((p - self.position).as_vec3())
            + self.cog
    }
}

/// A towed part as it stands and turns, before its obstacles are answered.
#[derive(Debug, Clone, Copy)]
pub struct TowedPart {
    /// Its joint with the part in front, its model origin (world) and its orientation.
    pub joint: DVec3,
    pub origin: DVec3,
    pub orientation: Quat,
    /// Its centre of gravity (model frame), mass (kg) and inertia about the vertical
    /// through it (kg m²).
    pub cog: Vec3,
    pub mass: f32,
    pub inertia: f32,
    /// Its turning rate about the vertical (rad/s, anticlockwise from above).
    pub rate: f32,
}

impl TowedPart {
    pub fn body_box(&self, bb: [f32; 6]) -> Obb {
        footprint(bb, self.origin, self.orientation)
    }

    pub fn body_solid(&self, bb: [f32; 6], margin: f32) -> crate::collision::Box3 {
        solid(bb, self.origin, self.orientation, margin)
    }

    /// Keep the part's `[boundingbox]` out of the obstacles, as [`RigidBody::collide`] does
    /// the body's: the part turns about its joint and `front` takes the rest through it.
    pub fn collide(
        &mut self,
        front: &mut RigidBody,
        bb: [f32; 6],
        spawned_inside: &mut Option<Vec<i64>>,
        obstacles: &[Obb],
        skip: &dyn Fn(usize) -> bool,
        dt: f32,
    ) -> Vec<Impact> {
        let before = (*self, front.position, front.velocity, front.omega);
        let mut towed = self.towed(front);
        let impacts = RigidBody::answer(&mut towed, bb, spawned_inside, obstacles, skip, dt);
        if !(front.position.is_finite()
            && front.velocity.is_finite()
            && front.omega.is_finite()
            && self.origin.is_finite()
            && self.rate.is_finite())
        {
            (*self, front.position, front.velocity, front.omega) = before;
            return Vec::new();
        }
        if impacts.iter().any(|m| m.speed >= CRASH_SPEED) {
            front.holding = false;
        }
        impacts
    }

    /// Struck by another vehicle, see [`throw`].
    pub fn thrown(
        &mut self,
        front: &mut RigidBody,
        at: DVec3,
        n: Vec3,
        leaves: impl Fn(f32) -> f32,
    ) {
        throw(&mut self.towed(front), at, n, leaves);
        front.holding = false;
    }

    fn towed<'a>(&'a mut self, front: &'a mut RigidBody) -> Towed<'a> {
        // (taken at the height of the front's centre of gravity, as a wall's blow is: at the
        // joint, low down, it tipped the body)
        let mut lever = (self.joint - front.position).as_vec3();
        lever.z = 0.0;
        let give = Mat2::from_cols_array_2d(&[Vec3::X, Vec3::Y].map(|e| {
            let turn = front.orientation.inverse().mul_vec3(lever.cross(e)) / front.inertia;
            let v = e / front.mass + front.orientation.mul_vec3(turn).cross(lever);
            [v.x, v.y]
        }));
        Towed {
            part: self,
            front,
            lever,
            give,
        }
    }
}

struct Towed<'a> {
    part: &'a mut TowedPart,
    front: &'a mut RigidBody,
    /// The joint from the front's centre of gravity (world, level).
    lever: Vec3,
    /// How the front's speed at the joint changes with an impulse there (level).
    give: Mat2,
}

impl Towed<'_> {
    /// From the part's centre of gravity to the joint (level).
    fn to_joint(&self) -> Vec2 {
        (self.part.joint - self.centre()).truncate().as_vec2()
    }

    /// What the impulse `p` at `r` does with the joint holding: the impulse the joint gives
    /// the part (the front takes its opposite) and the change of the part's turning rate.
    fn response(&self, r: Vec3, p: Vec3) -> (Vec2, f32) {
        let (m, i, j) = (self.part.mass, self.part.inertia, self.to_joint());
        let (r, p) = (r.truncate(), p.truncate());
        let turn = r.perp_dot(p) / i;
        let free = p / m + j.perp() * turn;
        let own = |e: Vec2| e / m + j.perp() * (j.perp_dot(e) / i);
        let both = self.give + Mat2::from_cols(own(Vec2::X), own(Vec2::Y));
        let held = both.inverse() * -free;
        (held, turn + j.perp_dot(held) / i)
    }
}

impl Struck for Towed<'_> {
    fn footprint(&self, bb: [f32; 6]) -> Obb {
        self.part.body_box(bb)
    }
    fn centre(&self) -> DVec3 {
        self.part.origin + self.part.orientation.mul_vec3(self.part.cog).as_dvec3()
    }
    fn velocity_at(&self, r: Vec3) -> Vec3 {
        let from_joint = (r.truncate() - self.to_joint()).extend(0.0);
        Struck::velocity_at(self.front, self.lever) + (Vec3::Z * self.part.rate).cross(from_joint)
    }
    fn turning(&self) -> f32 {
        self.part.rate
    }
    fn inv_mass_at(&self, r: Vec3, n: Vec3) -> f32 {
        let (held, turn) = self.response(r, n);
        let v = self.give * -held + (r.truncate() - self.to_joint()).perp() * turn;
        v.dot(n.truncate())
    }
    fn apply_impulse(&mut self, r: Vec3, p: Vec3) {
        let (held, turn) = self.response(r, p);
        self.front.apply_impulse(self.lever, -held.extend(0.0));
        self.part.rate += turn;
    }
    /// Shared as the two give way to a blow there: the part turns about the joint, and the
    /// front moves along with the rest.
    fn shift(&mut self, r: Vec3, n: Vec3, out: f32) {
        let (_, turn) = self.response(r, n);
        let swing = (r.truncate() - self.to_joint()).perp().dot(n.truncate());
        let share = (turn * swing / self.inv_mass_at(r, n)).clamp(0.0, 1.0);
        let angle = if share > 0.0 {
            out * share / swing
        } else {
            0.0
        };
        let moved = (n * (out * (1.0 - share))).as_dvec3();
        self.front.position += moved;
        let about = glam::DQuat::from_rotation_z(angle as f64);
        let from_joint = about * (self.part.origin - self.part.joint);
        self.part.joint += moved;
        self.part.origin = self.part.joint + from_joint;
        self.part.orientation = (Quat::from_rotation_z(angle) * self.part.orientation).normalize();
    }
    fn kinetic_energy(&self) -> f32 {
        let v = self.velocity_at(Vec3::ZERO);
        self.front.kinetic_energy()
            + 0.5 * self.part.mass * v.length_squared()
            + 0.5 * self.part.inertia * self.part.rate * self.part.rate
    }
    fn own_frame(&self, p: DVec3) -> Vec3 {
        self.part
            .orientation
            .inverse()
            .mul_vec3((p - self.part.origin).as_vec3())
    }
}
