//! Doors that open: what a map object stops, switched while the game runs.
use super::*;

/// How far under the ground the collision of an open door waits (m).
const SUNK: f64 = 20_000.0;

/// Takes a height range under the ground or back; false when it is there already.
fn sink(solid: bool, range: [&mut f64; 2]) -> bool {
    if solid != (*range[1] < -0.5 * SUNK) {
        return false;
    }
    for z in range {
        *z += if solid { SUNK } else { -SUNK };
    }
    true
}

impl World {
    /// Lets vehicles and people through map object `id` (a door that opens), or stops them again
    /// unless one of `bodies` is in the way; whether the object is now as asked.
    pub fn set_solid(&self, id: i64, solid: bool, bodies: &[omsi_sim::collision::Obb]) -> bool {
        let (mut changed, mut found) = (false, false);
        let mut tiles = self.tile_state.lock();
        let all = |st: &TileState| {
            (st.obstacles.iter().filter(|b| b.id == id).cloned())
                .chain((st.mesh_obstacles.iter().filter(|m| m.id == id)).map(|m| m.bounds.clone()))
                .collect::<Vec<_>>()
        };
        for mut b in tiles.values().flat_map(all) {
            found = true;
            if solid && sink(true, [&mut b.z0, &mut b.z1]) && bodies.iter().any(|o| o.overlaps(&b))
            {
                return false;
            }
        }
        for st in tiles.values_mut() {
            let boxes = (st.obstacles.iter_mut())
                .filter(|b| b.id == id)
                .map(|b| (&mut b.z0, &mut b.z1));
            let meshes = (st.mesh_obstacles.iter_mut())
                .filter(|m| m.id == id)
                .map(|m| (&mut m.bounds.z0, &mut m.bounds.z1, &mut m.pos.z));
            for (z0, z1) in boxes {
                changed |= sink(solid, [z0, z1]);
            }
            for (z0, z1, z) in meshes {
                if sink(solid, [z0, z1]) {
                    *z += if solid { SUNK } else { -SUNK };
                    changed = true;
                }
            }
        }
        drop(tiles);
        if changed {
            self.refresh_tile_lists();
        }
        found
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_door_opens_once_and_closes_where_it_was() {
        let (mut z0, mut z1) = (0.1, 5.1);
        assert!(!super::sink(true, [&mut z0, &mut z1]), "it is closed");
        assert!(super::sink(false, [&mut z0, &mut z1]));
        assert!(z1 < -1000.0);
        assert!(!super::sink(false, [&mut z0, &mut z1]), "it is open");
        assert!(super::sink(true, [&mut z0, &mut z1]));
        assert!((z0 - 0.1).abs() < 1e-6 && (z1 - 5.1).abs() < 1e-6);
    }
}
