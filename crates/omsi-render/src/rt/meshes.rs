//! What the rays keep of a mesh: its structure, and the records of its ranges.

use super::*;

/// What a traced geometry looks like (rt.wgsl `Record`).
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(super) struct Record {
    pub(super) tex: u32,
    pub(super) trans: u32,
    pub(super) flags: u32,
    pub(super) uvs: u32,
    pub(super) color: [f32; 4],
    pub(super) uvt: [f32; 4],
}

/// Bitset of mesh range indices: stack-only `u64` for up to 64 ranges, compact heap slice for
/// larger meshes so complex mod buses and stations with > 64 sub-meshes are never truncated.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) enum RangeBits {
    Small(u64),
    Large(Box<[u64]>),
}

impl RangeBits {
    #[inline]
    pub(super) fn empty() -> Self {
        Self::Small(0)
    }

    #[inline]
    pub(super) fn is_empty(&self) -> bool {
        match self {
            Self::Small(b) => *b == 0,
            Self::Large(v) => v.iter().all(|&w| w == 0),
        }
    }

    #[inline]
    pub(super) fn set(&mut self, ri: usize) {
        if ri < 64 {
            match self {
                Self::Small(b) => *b |= 1u64 << ri,
                Self::Large(v) => v[0] |= 1u64 << ri,
            }
            return;
        }
        let word = ri / 64;
        let bit = 1u64 << (ri % 64);
        match self {
            Self::Small(b) => {
                let mut v = vec![0u64; word + 1];
                v[0] = *b;
                v[word] |= bit;
                *self = Self::Large(v.into_boxed_slice());
            }
            Self::Large(v) => {
                if v.len() <= word {
                    let mut grown = Vec::with_capacity(word + 1);
                    grown.extend_from_slice(v);
                    grown.resize(word + 1, 0);
                    grown[word] |= bit;
                    *v = grown.into_boxed_slice();
                } else {
                    v[word] |= bit;
                }
            }
        }
    }

    #[cfg(test)]
    #[inline]
    pub(super) fn contains(&self, ri: usize) -> bool {
        match self {
            Self::Small(b) => ri < 64 && (*b & (1u64 << ri)) != 0,
            Self::Large(v) => v
                .get(ri / 64)
                .is_some_and(|w| (*w & (1u64 << (ri % 64))) != 0),
        }
    }

    /// Visit every set range index in ascending order in O(popcount) using `trailing_zeros`.
    #[inline]
    pub(super) fn for_each_set(&self, mut f: impl FnMut(usize)) {
        match self {
            Self::Small(bits) => {
                let mut rem = *bits;
                while rem != 0 {
                    let ri = rem.trailing_zeros() as usize;
                    rem &= rem - 1;
                    f(ri);
                }
            }
            Self::Large(words) => {
                for (wi, &word) in words.iter().enumerate() {
                    let mut rem = word;
                    let base = wi * 64;
                    while rem != 0 {
                        let ri = base + rem.trailing_zeros() as usize;
                        rem &= rem - 1;
                        f(ri);
                    }
                }
            }
        }
    }
}

/// Which of an instance's mesh ranges are traced, solid, cut out or glass panes (a bit per
/// range), using a stack-only `u64` fast path for standard meshes with `<= 64` ranges.
pub(super) fn traced_ranges(scene: &Scene, inst: &Instance) -> (RangeBits, RangeBits, RangeBits) {
    let m = &scene.meshes[inst.mesh];
    if m.ranges.len() <= 64 {
        let (mut solid, mut cut, mut glass) = (0u64, 0u64, 0u64);
        for (ri, &(_, count, slot)) in m.far_ranges().iter().enumerate() {
            if count < 3 {
                continue;
            }
            let Some(mat) = inst
                .materials
                .get(slot as usize)
                .and_then(|&id| scene.materials.get(id))
            else {
                continue;
            };
            if mat.no_z_check
                || inst
                    .slot_alpha
                    .get(slot as usize)
                    .is_some_and(|a| *a < 0.01)
            {
                continue;
            }
            match mat.alpha {
                AlphaMode::Opaque => solid |= 1u64 << ri,
                AlphaMode::Test => cut |= 1u64 << ri,
                AlphaMode::Blend if mat.transmap.is_some() && !mat.no_z_write => {
                    cut |= 1u64 << ri;
                }
                AlphaMode::Blend => glass |= 1u64 << ri,
            }
        }
        return (
            RangeBits::Small(solid),
            RangeBits::Small(cut),
            RangeBits::Small(glass),
        );
    }
    let (mut solid, mut cut, mut glass) =
        (RangeBits::empty(), RangeBits::empty(), RangeBits::empty());
    for (ri, &(_, count, slot)) in m.far_ranges().iter().enumerate() {
        if count < 3 {
            continue;
        }
        let Some(mat) = inst
            .materials
            .get(slot as usize)
            .and_then(|&id| scene.materials.get(id))
        else {
            continue;
        };
        if mat.no_z_check
            || inst
                .slot_alpha
                .get(slot as usize)
                .is_some_and(|a| *a < 0.01)
        {
            continue;
        }
        match mat.alpha {
            AlphaMode::Opaque => solid.set(ri),
            AlphaMode::Test => cut.set(ri),
            // a body whose paint is cut by its transmap writes depth: cut out as well
            AlphaMode::Blend if mat.transmap.is_some() && !mat.no_z_write => cut.set(ri),
            // a pane (any other blended layer): the shadow rays' tint
            AlphaMode::Blend => glass.set(ri),
        }
    }
    (solid, cut, glass)
}

/// The structure of a mesh's ranges in `bits`, not built yet.
pub(super) fn new_blas(
    device: &wgpu::Device,
    m: &GpuMesh,
    mesh: MeshId,
    bits: &RangeBits,
    vertex_count: u32,
    frame: u64,
    epoch: u32,
) -> BlasEntry {
    let mut sizes = Vec::new();
    let mut spans = Vec::new();
    bits.for_each_set(|ri| {
        if let Some(&(first, count, _)) = m.ranges.get(ri) {
            let count = count / 3 * 3;
            sizes.push(wgpu::BlasTriangleGeometrySizeDescriptor {
                vertex_format: wgpu::VertexFormat::Float32x3,
                vertex_count,
                index_format: Some(wgpu::IndexFormat::Uint32),
                index_count: Some(count),
                flags: wgpu::AccelerationStructureGeometryFlags::OPAQUE,
            });
            spans.push((first, count));
        }
    });
    let blas = device.create_blas(
        &wgpu::CreateBlasDescriptor {
            label: None,
            flags: wgpu::AccelerationStructureFlags::PREFER_FAST_TRACE,
            update_mode: wgpu::AccelerationStructureUpdateMode::Build,
        },
        wgpu::BlasGeometrySizeDescriptors::Triangles {
            descriptors: sizes.clone(),
        },
    );
    BlasEntry {
        epoch,
        blas,
        vb: m.vertex_buf.clone(),
        ib: m.index_buf.clone(),
        first_vertex: m.base_vertex.max(0) as u32,
        first_index: m.first_index,
        sizes,
        spans,
        mesh,
        built: false,
        used: frame,
    }
}

/// What the rays read of a mesh range (`kind`: 0 solid, 1 cut-out, 2 a pane).
pub(super) fn geometry_record(
    inst: &Instance,
    mat: &Material,
    slot: u32,
    first: u32,
    kind: u8,
    uvs: Option<u32>,
    night: f32,
) -> Record {
    let tex = mat.texture.map_or(NO_TEX, |t| t as u32);
    let (mut trans, from_trans) = match mat.transmap {
        Some((t, true)) => (t as u32, true),
        _ => (NO_TEX, false),
    };
    let mut flags = 0u32;
    if kind == 1 {
        flags |= 1;
    }
    if mat.unlit {
        flags |= 2;
    }
    if from_trans {
        flags |= 4;
    }
    flags |= rt_tex::address_mode(mat.address) << 3;
    // (a [matl_transmap] whose alpha is not taken: the slot is opaque, see the
    // main pass)
    if mat.uniform.params[2] > 0.5 && mat.uniform.params[3] < 0.5 {
        flags |= 32;
    }
    if kind == 2 {
        flags |= 64;
    }
    // Off-screen self-illumination (`[matl_emissive]`, `[matl_glow]`, `[matl_nightmap]`,
    // `[matl_lightmap]`, `[matl_allcolor]` emissive) so lit windows, signs and displays glow
    // in off-screen RT reflections and RTGI without enlarging `Record`.
    let terrain = mat.uniform.extra[0] > 0.5;
    let mut emit_k = 0.0f32;
    let may_emit = kind != 2
        && !mat.unlit
        && (mat.uniform.emission[3] > 0.5
            || mat.uniform.glow[0] > 0.0
            || (!terrain && (mat.uniform.extra[3] > 0.5 || mat.uniform.params2[0] > 0.5))
            || (mat.emissive[0] + mat.emissive[1] + mat.emissive[2]) > 0.01);
    if may_emit {
        let slot_light = inst.slot_light.get(slot as usize).copied().unwrap_or(1.0);
        let slot_night = inst
            .slot_night
            .get(slot as usize)
            .copied()
            .unwrap_or(1.0)
            .clamp(0.0, 1.0);
        let mut emit_tex: Option<TextureId> = None;
        let mut mod_diffuse = false;
        let mut physical = false;
        if mat.uniform.emission[3] > 0.5 {
            let bits = (mat.uniform.emission[3] + 0.5) as u32;
            let level = if (bits & 8) != 0 {
                if (bits & 16) != 0 && slot_light < 0.0 {
                    ((-slot_light).fract() / 0.999).min(1.0)
                } else {
                    slot_light.clamp(0.0, 1.0)
                }
            } else {
                1.0
            };
            let ec = mat.uniform.emission;
            let col_s =
                (0.2126 * ec[0] + 0.7152 * ec[1] + 0.0722 * ec[2]).max(ec[0].max(ec[1]).max(ec[2]));
            emit_k = level * mat.uniform.glow[2] * col_s;
            if (bits & 2) != 0 {
                emit_tex = mat.lightmap;
            } else {
                mod_diffuse = true;
            }
            physical = (bits & 4) != 0;
        } else if mat.uniform.glow[0] > 0.0 {
            emit_k = mat.uniform.glow[0];
            emit_tex = mat.lightmap;
            mod_diffuse = true;
        } else if mat.uniform.extra[3] > 0.5 && !terrain {
            let switched = mat.uniform.extra[3] > 1.5;
            let active = if switched { 1.0 } else { night * slot_night };
            if active > 0.01 {
                emit_k = active * if switched { 1.0 } else { 0.85 };
                emit_tex = mat.nightmap;
            }
        } else if mat.uniform.params2[0] > 0.5 && !terrain {
            let active = slot_light.clamp(0.0, 1.0) * (0.12 + 0.88 * night);
            if active > 0.05 {
                emit_k = active * 0.6;
                emit_tex = mat.lightmap;
                mod_diffuse = true;
            }
        } else {
            let e = mat.emissive;
            let luma = 0.2126 * e[0] + 0.7152 * e[1] + 0.0722 * e[2];
            if luma > 0.01 {
                emit_k = luma.clamp(0.0, 2.0);
                mod_diffuse = true;
            }
        }
        if emit_k > 0.005 {
            if let Some(et) = emit_tex.filter(|_| !from_trans) {
                trans = et as u32;
                flags |= 128;
            }
            if mod_diffuse {
                flags |= 256;
            }
            if physical {
                flags |= 512;
            }
        } else {
            emit_k = 0.0;
        }
    }
    // (a range's triangles are the mesh's from its first on: a range that
    // starts within a triangle has none)
    let uvs = uvs
        .filter(|_| first % 3 == 0)
        .map_or(rt_tex::NO_UV, |b| b + first / 3);
    let off = inst.slot_uv.get(slot as usize).copied().unwrap_or([0.0; 2]);
    let repeat = if mat.uniform.extra[0] > 0.5 {
        mat.uniform.extra[2]
    } else {
        1.0
    };
    Record {
        tex,
        trans,
        flags,
        uvs,
        color: mat.color,
        uvt: [repeat, off[0], off[1], emit_k],
    }
}

impl RayTracer {
    pub(super) fn set_top_level(&mut self, device: &wgpu::Device) {
        let len = self.chosen_buf.len();
        // the top level: grown when the instances outnumber it
        if len as u32 > self.tlas_cap {
            self.tlas_cap = (len as u32).next_power_of_two();
            self.tlas = Self::make_tlas(device, self.tlas_cap);
            self.tlas_used = 0;
            self.tlas_built = false;
            self.bind_gen += 1;
        }
        // (the same instances where they were, and no structure built again: the top level
        // is kept - a bus standing at a stop with the traffic parked round it)
        let unchanged =
            self.tlas_built && self.to_build.is_empty() && self.chosen_buf == self.tlas_last;
        if !unchanged {
            // Only rewrite slots whose `(blas_idx, blas_gen, transform, base, mask)` changed;
            // static scenery keeps its existing `TlasInstance` without cloning/dropping `Blas`.
            for (i, &key) in self.chosen_buf.iter().enumerate() {
                if i < self.tlas_used && self.tlas_last.get(i) == Some(&key) {
                    continue;
                }
                let (blas_idx, _gen, row_bits, base, mask) = key;
                let blas = &self.blas_pool[blas_idx as usize]
                    .as_ref()
                    .expect("live blas")
                    .blas;
                let rows = row_bits.map(f32::from_bits);
                self.tlas[i] = Some(wgpu::TlasInstance::new(blas, rows, base, mask));
            }
            for i in len..self.tlas_used {
                self.tlas[i] = None;
            }
            self.tlas_used = len;
            self.tlas_built = false;
        }
        self.instances = len;
        std::mem::swap(&mut self.tlas_last, &mut self.chosen_buf);
    }

    pub(super) fn send_records(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        const _: () = assert!(std::mem::size_of::<Record>() == 48);
        // the records, in a buffer grown as needed; only from the first that changed to the last
        let bytes: &[u8] = bytemuck::cast_slice(&self.records);
        if bytes.len() as u64 > self.records_buf.size() {
            self.records_buf =
                Self::make_records(device, (self.records.len() as u64).next_power_of_two());
            self.records_sent.clear();
            self.bind_gen += 1;
        }
        let len = self.records.len();
        let cur_words: &[[u32; 12]] = bytemuck::cast_slice(&self.records);
        let sent_words: &[[u32; 12]] = bytemuck::cast_slice(&self.records_sent);
        let common = len.min(sent_words.len());
        let first_diff = (0..common)
            .find(|&k| cur_words[k] != sent_words[k])
            .or_else(|| (len > common).then_some(common));
        if let Some(first) = first_diff {
            let last = if len > common {
                len - 1
            } else {
                (first..common)
                    .rev()
                    .find(|&k| cur_words[k] != sent_words[k])
                    .unwrap_or(first)
            };
            let unit = std::mem::size_of::<Record>();
            queue.write_buffer(
                &self.records_buf,
                (first * unit) as u64,
                &bytes[first * unit..(last + 1) * unit],
            );
            if self.records_sent.len() < len {
                let old_len = self.records_sent.len();
                let copy_end = (last + 1).min(old_len);
                if first < copy_end {
                    self.records_sent[first..copy_end]
                        .copy_from_slice(&self.records[first..copy_end]);
                }
                self.records_sent
                    .extend_from_slice(&self.records[old_len..len]);
            } else {
                self.records_sent[first..=last].copy_from_slice(&self.records[first..=last]);
                self.records_sent.truncate(len);
            }
        } else if self.records_sent.len() > len {
            self.records_sent.truncate(len);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::RangeBits;

    #[test]
    fn range_bits_handles_more_than_64_ranges() {
        let mut bits = RangeBits::empty();
        assert!(bits.is_empty());
        bits.set(0);
        bits.set(63);
        assert!(matches!(bits, RangeBits::Small(_)));
        assert!(bits.contains(0));
        assert!(bits.contains(63));
        assert!(!bits.contains(64));

        // Setting range >= 64 promotes to heap-backed storage without losing low bits.
        bits.set(64);
        bits.set(70);
        bits.set(130);
        assert!(matches!(bits, RangeBits::Large(_)));
        assert!(!bits.is_empty());
        for expected in [0, 63, 64, 70, 130] {
            assert!(bits.contains(expected), "missing range {expected}");
        }
        for absent in [1, 62, 65, 69, 129, 200] {
            assert!(!bits.contains(absent), "unexpected range {absent}");
        }
    }
}
