//! The breath of the people drawn near the eye (`omsi_scene::breath`).

use super::*;
use omsi_scene::breath::{self, Mouth};

impl PeopleView {
    /// The people's breath `dt` seconds on, in air of `temp` °C; `on`: the setting.
    pub(crate) fn breathe(&mut self, on: bool, dt: f32, temp: f32, wind: Vec3, eye: DVec3) {
        let cold = on && breath::strength(temp) > 0.0;
        if !cold && self.breath.is_empty() {
            return;
        }
        let (people, heads) = (&self.people, &mut self.kit.heads);
        let mut measured = false;
        let mouths = self.frame.people.iter().filter_map(|p| {
            let near = (p.position - eye).length_squared() < breath::RANGE * breath::RANGE;
            if !cold || !near || p.hidden == Some(true) || !matches!(p.place, Place::Ground) {
                return None;
            }
            let st = people.get(&p.id)?;
            let bones = st.skin_bones.as_ref().filter(|_| !st.meshes.is_empty())?;
            let ty = st.avatar.as_ref().unwrap_or(&p.ty);
            let key = Arc::as_ptr(ty) as usize;
            if !heads.contains_key(&key) {
                // (one new figure a frame: each is a look through its whole mesh)
                if std::mem::replace(&mut measured, true) {
                    return None;
                }
                heads.insert(key, things::head_of(ty));
            }
            let (mouth, forward) = things::mouth(heads[&key].as_ref(), ty, bones);
            let xf = Mat4::from_rotation_z((-p.heading).to_radians() as f32);
            let at = p.position + st.glide_world + st.on_seat(p, xf);
            Some(Mouth {
                id: p.id,
                at: at + xf.transform_vector3(mouth).as_dvec3(),
                forward: xf.transform_vector3(forward),
                vel: p.vel.extend(0.0).as_vec3(),
            })
        });
        self.breath.step(dt, temp, wind, mouths);
    }
}
