//! Meshes the plugins make in the world (`omsi.mesh`): any triangles, lit and shaded as the
//! scene round them - signs, markers, a whole model built in code. A plugin sets a mesh again
//! whenever it changes; the game draws what is there each frame.

use std::collections::{BTreeMap, BTreeSet, HashMap};

/// What the positions are measured from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MeshFrame {
    /// The map's own coordinates (x east, y north, z up, metres), from `origin`.
    World,
    /// The player's bus: its model's frame (x right, y forward, z up), so that the mesh moves
    /// with the bus as drawn.
    Bus,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PluginMesh {
    /// Vertex positions relative to `origin`, metres.
    pub positions: Vec<[f32; 3]>,
    /// One per vertex, or none (the game works them out from the faces).
    pub normals: Vec<[f32; 3]>,
    /// One per vertex, or none.
    pub uvs: Vec<[f32; 2]>,
    /// Three per triangle.
    pub indices: Vec<u32>,
    /// Linear RGB and alpha, 0 to 1.
    pub color: [f32; 4],
    pub frame: MeshFrame,
    /// Where its positions start from: map coordinates, or the bus's model frame.
    pub origin: [f64; 3],
    /// Turned about its origin: pitch, roll and heading in degrees (heading clockwise from
    /// north, as the game's headings).
    pub rotation: [f32; 3],
    /// Seen from both sides (else only from the side its triangles face, counter-clockwise).
    pub two_sided: bool,
    /// One of the plugin's own textures (`omsi.texture`), drawn with the mesh's uvs and
    /// tinted by `color`.
    pub texture: Option<String>,
    /// Shown in its own colours whatever the light round it: a screen, a lamp.
    pub glow: bool,
}

/// At most this many vertices a mesh, and in all of a plugin's meshes (about 48 MB).
pub const MAX_VERTICES: usize = 262_144;
pub const MAX_PLUGIN_VERTICES: usize = 1_048_576;
/// At most this many meshes a plugin.
pub const MAX_MESHES: usize = 4096;

/// Every plugin's meshes, by owner and the plugin's own id for each.
#[derive(Debug, Default)]
pub struct Meshes {
    by: BTreeMap<(u64, String), PluginMesh>,
    pub generation: u64,
    changed: BTreeSet<(u64, String)>,
    per_owner: HashMap<u64, (usize, usize)>,
}

impl Meshes {
    /// Makes mesh `id` of `owner`, or changes it; false (and nothing changes) past the limits.
    pub fn set(&mut self, owner: u64, id: &str, mesh: PluginMesh) -> bool {
        let key = (owner, id.to_string());
        let (count, verts) = self.per_owner.get(&owner).copied().unwrap_or_default();
        let old = self.by.get(&key).map(|m| m.positions.len());
        let verts = verts - old.unwrap_or(0) + mesh.positions.len();
        let count = count + usize::from(old.is_none());
        if verts > MAX_PLUGIN_VERTICES || count > MAX_MESHES {
            return false;
        }
        if self.by.get(&key) == Some(&mesh) {
            return true;
        }
        self.per_owner.insert(owner, (count, verts));
        self.by.insert(key.clone(), mesh);
        self.changed.insert(key);
        self.generation += 1;
        true
    }

    pub fn remove(&mut self, owner: u64, id: &str) -> bool {
        let key = (owner, id.to_string());
        let Some(old) = self.by.remove(&key) else {
            return false;
        };
        if let Some((count, verts)) = self.per_owner.get_mut(&owner) {
            *count = count.saturating_sub(1);
            *verts = verts.saturating_sub(old.positions.len());
        }
        self.changed.insert(key);
        self.generation += 1;
        true
    }

    /// Every mesh of `owner` goes (it stopped, or cleared them).
    pub fn remove_owner(&mut self, owner: u64) -> usize {
        let keys: Vec<(u64, String)> = self
            .by
            .keys()
            .filter(|(o, _)| *o == owner)
            .cloned()
            .collect();
        for k in &keys {
            self.by.remove(k);
        }
        if !keys.is_empty() {
            self.per_owner.remove(&owner);
            self.generation += 1;
        }
        let n = keys.len();
        self.changed.extend(keys);
        n
    }

    /// The meshes changed since the last call, each with what it is now (`None`: taken away);
    /// with `all`, every mesh there is.
    pub fn changes(&mut self, all: bool) -> Vec<((u64, String), Option<PluginMesh>)> {
        let changed = std::mem::take(&mut self.changed);
        if all {
            return self
                .by
                .iter()
                .map(|(k, m)| (k.clone(), Some(m.clone())))
                .collect();
        }
        changed
            .into_iter()
            .map(|k| {
                let m = self.by.get(&k).cloned();
                (k, m)
            })
            .collect()
    }

    pub fn ids(&self, owner: u64) -> Vec<String> {
        self.by
            .keys()
            .filter(|(o, _)| *o == owner)
            .map(|(_, id)| id.clone())
            .collect()
    }
}
