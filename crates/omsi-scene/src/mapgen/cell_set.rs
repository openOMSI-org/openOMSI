//! The cells of a map a paving or a carriageway covers.

use glam::Vec2;
use hashbrown::HashMap;

/// A set of the cells of a square grid, `cell` metres across, kept as blocks of 64 x 64 bits (512
/// bytes a block): the paving of a whole map is a few megabytes of it where a hash set of its
/// cells would be hundreds.
pub(super) struct CellSet {
    cell: f32,
    blocks: HashMap<(i32, i32), Box<[u64; 64]>>,
}

impl CellSet {
    pub(super) fn new(cell: f32) -> CellSet {
        CellSet {
            cell,
            blocks: HashMap::new(),
        }
    }

    pub(super) fn cell_of(&self, p: Vec2) -> (i32, i32) {
        (
            (p.x / self.cell).floor() as i32,
            (p.y / self.cell).floor() as i32,
        )
    }

    pub(super) fn insert(&mut self, x: i32, y: i32) {
        let block = self
            .blocks
            .entry((x.div_euclid(64), y.div_euclid(64)))
            .or_insert_with(|| Box::new([0; 64]));
        block[y.rem_euclid(64) as usize] |= 1u64 << x.rem_euclid(64);
    }

    pub(super) fn contains(&self, x: i32, y: i32) -> bool {
        self.blocks
            .get(&(x.div_euclid(64), y.div_euclid(64)))
            .is_some_and(|b| b[y.rem_euclid(64) as usize] >> x.rem_euclid(64) & 1 == 1)
    }

    /// Every cell whose middle lies in the triangle `t` (not a hair-thin one, nor one over 400 m).
    pub(super) fn fill_triangle(&mut self, t: &[Vec2]) {
        let (lo, hi) = (t[0].min(t[1]).min(t[2]), t[0].max(t[1]).max(t[2]));
        let a = (t[1] - t[0]).perp_dot(t[2] - t[0]);
        if !(a.abs() > 1e-5) || !(hi.x - lo.x <= 400.0) || !(hi.y - lo.y <= 400.0) {
            return;
        }
        let s = a.signum();
        let (c0, c1) = (self.cell_of(lo), self.cell_of(hi));
        for y in c0.1..=c1.1 {
            for x in c0.0..=c1.0 {
                let q = Vec2::new((x as f32 + 0.5) * self.cell, (y as f32 + 0.5) * self.cell);
                if (t[1] - t[0]).perp_dot(q - t[0]) * s >= 0.0
                    && (t[2] - t[1]).perp_dot(q - t[1]) * s >= 0.0
                    && (t[0] - t[2]).perp_dot(q - t[2]) * s >= 0.0
                {
                    self.insert(x, y);
                }
            }
        }
    }
}
