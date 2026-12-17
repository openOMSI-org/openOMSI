//! What the simulation did that the renderer has to follow.
//!
//! The simulation does not touch the renderer. What it does that the renderer has to
//! follow - somebody appearing, somebody going, coins put on the desk - it writes down as
//! [`BodyOp`]s, and omsi-app's view replays them in the order they happened, right after
//! the call that made them (`view_sync::apply_people`): the renderer sees the very calls,
//! in the very order, it saw when the simulation made them itself. (The traffic's are
//! `crate::view_events::TrafficEvent`s.)

use super::*;

/// Something the simulation did that the renderer has to follow.
pub enum BodyOp {
    /// Somebody appeared: the meshes of their type and clothes, at `position`.
    Spawn {
        id: u32,
        ty: Arc<HumanType>,
        variant: usize,
        position: DVec3,
    },
    /// Somebody went: hidden, and their meshes kept for the next person of the type
    /// (`tkey`: the type's key, `Arc::as_ptr` of it; `variant`: their clothes).
    Retire {
        id: u32,
        tkey: usize,
        variant: usize,
    },
    /// Somebody already about is called `to` from now on (a LAN client's own people,
    /// numbered anew when the host's come): the view keeps their meshes under the new id.
    Renamed { from: u32, to: u32 },
    /// Coins on a point of the player's cabin (`Money::place`).
    Coins {
        coins: Vec<usize>,
        point: Vec3,
        var: [f32; 2],
        change: bool,
        parent: Option<String>,
    },
}

impl BodyOp {
    /// Whether replaying it needs the world (textures, the money's meshes).
    pub fn needs_world(&self) -> bool {
        !matches!(self, BodyOp::Retire { .. } | BodyOp::Renamed { .. })
    }
}

/// The simulation's side of the people's bodies: what the view has to catch up with.
#[derive(Default)]
pub struct BodyOps {
    /// What the simulation did since the view last caught up, oldest first.
    pub ops: Vec<BodyOp>,
}

impl BodyOps {
    /// Somebody not yet drawn is now called `to` (a LAN host's person takes the host's id).
    pub fn renamed(&mut self, from: u32, to: u32) {
        for op in self.ops.iter_mut() {
            if let BodyOp::Spawn { id, .. } = op {
                if *id == from {
                    *id = to;
                }
            }
        }
    }
}

/// How long (s) new weather has to last before people change their clothing for it.
pub const CLOTHING_SETTLE: f64 = 20.0;
/// How many people change their clothing at one call at most.
pub const CLOTHING_CHANGES_PER_CALL: usize = 12;

impl PeopleSim {
    /// Change weather clothing on existing people and queue the corresponding view updates.
    /// New conditions count once they have lasted `CLOTHING_SETTLE` seconds; then at most
    /// `CLOTHING_CHANGES_PER_CALL` people change at a call (each a retire and a spawn for the
    /// view), the rest on the calls after, so a large crowd is not rebuilt in one frame.
    pub fn set_clothing_conditions(&mut self, conditions: ClothingConditions) {
        let first = !self.clothing_known;
        self.clothing_known = true;
        if first {
            // (the first conditions of a session are taken at once)
            self.clothing_conditions = conditions;
            self.clothing_wanted = None;
            self.clothing_dirty = true;
        } else if conditions == self.clothing_conditions {
            self.clothing_wanted = None;
        } else {
            let since = match self.clothing_wanted {
                Some((wanted, since)) if wanted == conditions => since,
                _ => {
                    self.clothing_wanted = Some((conditions, self.time));
                    self.time
                }
            };
            if self.time - since >= CLOTHING_SETTLE {
                self.clothing_conditions = conditions;
                self.clothing_wanted = None;
                self.clothing_dirty = true;
            }
        }
        if !self.clothing_dirty {
            return;
        }
        let conditions = self.clothing_conditions;
        let mut changed = Vec::new();
        for person in &mut self.people {
            if person.remote || person.puppet.is_some() {
                continue;
            }
            let variant = person
                .ty
                .weather_variant(conditions)
                .unwrap_or(person.base_variant);
            if variant != person.variant {
                if changed.len() == CLOTHING_CHANGES_PER_CALL {
                    // (more to change: the next call goes on)
                    break;
                }
                let old = person.variant;
                person.variant = variant;
                changed.push((
                    person.id,
                    Arc::as_ptr(&person.ty) as usize,
                    old,
                    person.ty.clone(),
                    variant,
                    person.position,
                ));
            }
        }
        self.clothing_dirty = changed.len() == CLOTHING_CHANGES_PER_CALL;
        for (id, tkey, old, ty, variant, position) in changed {
            self.bodies.ops.push(BodyOp::Retire {
                id,
                tkey,
                variant: old,
            });
            self.bodies.ops.push(BodyOp::Spawn {
                id,
                ty,
                variant,
                position,
            });
        }
    }

    /// Somebody has gone: hidden, and their meshes kept for the next person of the type.
    pub fn retire(&mut self, p: &Person) {
        let tkey = Arc::as_ptr(&p.ty) as usize;
        self.bodies.ops.push(BodyOp::Retire {
            id: p.id,
            tkey,
            variant: p.variant,
        });
    }
}

#[cfg(test)]
mod clothing_settle_tests {
    use super::*;

    /// New weather counts once it has lasted `CLOTHING_SETTLE`; rain that stops before
    /// that changes nothing.
    #[test]
    fn new_conditions_wait_for_the_settle_time() {
        let mut p = PeopleSim::new(std::path::Path::new("/nonexistent"), 200);
        let cold = ClothingConditions::new(0.0, false, false);
        let cold_rain = ClothingConditions::new(0.0, true, false);
        // (the session's first conditions are taken at once)
        p.set_clothing_conditions(cold);
        assert_eq!(p.clothing_conditions, cold);
        p.set_clothing_conditions(cold_rain);
        p.time += CLOTHING_SETTLE / 2.0;
        p.set_clothing_conditions(cold_rain);
        assert_eq!(p.clothing_conditions, cold, "not yet");
        // (the rain stops: what was asked for is forgotten)
        p.set_clothing_conditions(cold);
        p.time += CLOTHING_SETTLE;
        p.set_clothing_conditions(cold_rain);
        assert_eq!(p.clothing_conditions, cold, "the wait starts again");
        p.time += CLOTHING_SETTLE;
        p.set_clothing_conditions(cold_rain);
        assert_eq!(p.clothing_conditions, cold_rain);
    }

    /// The first reading is taken as it is, even at the default's band edge: a steady 14 C
    /// from the start is warm, not held at the default mild.
    #[test]
    fn the_first_reading_is_taken_as_it_is() {
        let mut p = PeopleSim::new(std::path::Path::new("/nonexistent"), 200);
        assert!(!p.clothing_known);
        let warm = ClothingConditions::new(14.0, false, false);
        assert!(warm != ClothingConditions::default());
        p.set_clothing_conditions(warm);
        assert!(p.clothing_known);
        assert_eq!(p.clothing_conditions, warm);
    }
}
