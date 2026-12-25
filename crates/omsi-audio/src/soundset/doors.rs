//! Door sounds at the bus's doors.

use super::SoundSet;
use glam::Vec3;
use omsi_vehicle::SoundEntry;

/// A sound of a door by its file, trigger or curves.
fn is_door(def: &SoundEntry) -> bool {
    std::iter::once(&def.file)
        .chain(&def.triggers)
        .chain(def.vol_curves.iter().map(|c| &c.variable))
        .any(|n| {
            let n = n.to_lowercase();
            ["door", "tuer", "tür"].iter().any(|w| n.contains(w))
        })
}

impl SoundSet {
    /// The bus's doors, in its frame. The stock MANs' door sounds have their `[3d]` point on
    /// the bus's middle line: on headphones they come from the door instead.
    pub fn set_doors(&mut self, doors: &[Vec3]) {
        for s in &mut self.sounds {
            s.at_door = s
                .def
                .pos
                .filter(|p| p[0].abs() < 0.3 && is_door(&s.def))
                .and_then(|p| {
                    let off = |d: &Vec3| (d.y - p[1]).abs();
                    let near = doors.iter().filter(|d| off(d) < 4.0);
                    let door = near.min_by(|a, b| off(a).total_cmp(&off(b)))?;
                    Some(Vec3::new(door.x, door.y, p[2]))
                });
        }
    }
}
