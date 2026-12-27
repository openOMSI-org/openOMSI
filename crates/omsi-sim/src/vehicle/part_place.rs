//! Where a coupled part is put: behind the part in front, in a bend, on a track, or where
//! another game has it.

use super::trailer::TrailerPart;
use super::*;

impl TrailerPart {
    /// Put this part where another source says it is (a LAN player's rear section): the
    /// pivot is set so that the next follow step keeps this heading.
    pub fn set_pose(&mut self, position: DVec3, heading: f64) {
        self.drop_body();
        self.heading = heading;
        let rot = self.body_rotation();
        let c = position + rot.transform_point3(self.coupling_front).as_dvec3();
        let h = heading.to_radians();
        self.pivot = Some(c - DVec3::new(h.sin(), h.cos(), 0.0) * self.length as f64);
        self.position = position;
        // (its wheels straight again: the bend it was in is no longer known)
        self.kappa = 0.0;
    }

    /// `set_pose` for a part another game drives (LAN), which sends where the part is and
    /// its heading but not how it leans: tilted so that its front coupling meets the leading
    /// part's at `coupling` (`coupling_point`). Drawn level, an articulated bus's rear
    /// section climbing a slope sank into the road in the other players' games (#1702).
    pub fn set_remote_pose(&mut self, position: DVec3, heading: f64, coupling: DVec3) {
        let ahead = self.coupling_front.y.abs().max(0.5) as f64;
        let rise = coupling.z - (position.z + self.coupling_front.z as f64);
        self.pitch = (rise.atan2(ahead).to_degrees() as f32).clamp(-20.0, 20.0);
        self.set_pose(position, heading);
        self.remote = true;
    }

    /// Forget where this part was: the next step puts it straight behind the leading part
    /// (after the vehicle was moved somewhere else).
    pub fn realign(&mut self) {
        self.drop_body();
        self.pivot = None;
        self.track = None;
        self.kappa = 0.0;
        // (its springs at rest again: a swing kept from where it stood would jolt the joint
        // on level road at the new place)
        self.joint_jolt = 0.0;
        (self.drive_spin, self.drive_slipping) = (0.0, false);
    }

    /// Put the part's turning axle at `pivot` (a point on the road behind the coupling):
    /// a bus placed on a bend stands with its rear section following the bend rather than
    /// straight behind it.
    pub fn place_pivot(&mut self, pivot: DVec3) {
        self.drop_body();
        self.pivot = Some(pivot);
    }

    /// Put the part's turning axle on a track at `p` (a rail vehicle's coupled car or
    /// section): it also takes the track's height there.
    pub fn place_on_track(&mut self, p: DVec3) {
        self.pivot = Some(p);
        self.track = Some(p);
    }
}
