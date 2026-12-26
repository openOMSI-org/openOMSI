//! What the rays keep of a mesh: its structure, and the records of its ranges.

use super::*;

/// Bitset of mesh range indices: stack-only `u64` for up to 64 ranges, heap-backed for larger
/// meshes so complex mod buses and stations with > 64 sub-meshes are never silently truncated.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) enum RangeBits {
    Small(u64),
    Large(Vec<u64>),
}

impl RangeBits {
    pub(super) fn empty() -> Self {
        Self::Small(0)
    }

    pub(super) fn is_empty(&self) -> bool {
        match self {
            Self::Small(b) => *b == 0,
            Self::Large(v) => v.iter().all(|&w| w == 0),
        }
    }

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
        let v = match self {
            Self::Small(b) => {
                let mut v = vec![0u64; word + 1];
                v[0] = *b;
                *self = Self::Large(v);
                match self {
                    Self::Large(v) => v,
                    _ => unreachable!(),
                }
            }
            Self::Large(v) => {
                if v.len() <= word {
                    v.resize(word + 1, 0);
                }
                v
            }
        };
        v[word] |= bit;
    }

    pub(super) fn contains(&self, ri: usize) -> bool {
        match self {
            Self::Small(b) => ri < 64 && (*b & (1u64 << ri)) != 0,
            Self::Large(v) => v
                .get(ri / 64)
                .is_some_and(|w| (*w & (1u64 << (ri % 64))) != 0),
        }
    }
}

/// The structure of a mesh's ranges in `bits`, not built yet.
pub(super) fn new_blas(
    device: &wgpu::Device,
    m: &GpuMesh,
    mesh: MeshId,
    bits: &RangeBits,
    vertex_count: u32,
    frame: u64,
    id: u64,
) -> BlasEntry {
    let mut sizes = Vec::new();
    let mut spans = Vec::new();
    for (ri, (first, count, _)) in m.ranges.iter().enumerate() {
        if !bits.contains(ri) {
            continue;
        }
        let count = count / 3 * 3;
        sizes.push(wgpu::BlasTriangleGeometrySizeDescriptor {
            vertex_format: wgpu::VertexFormat::Float32x3,
            vertex_count,
            index_format: Some(wgpu::IndexFormat::Uint32),
            index_count: Some(count),
            flags: wgpu::AccelerationStructureGeometryFlags::OPAQUE,
        });
        spans.push((*first, count));
    }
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
        id,
        blas,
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
) -> Record {
    let tex = mat.texture.map_or(NO_TEX, |t| t as u32);
    let (trans, from_trans) = match mat.transmap {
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
        uvt: [repeat, off[0], off[1], 0.0],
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
            for (i, &(blas_id, row_bits, base, mask)) in self.chosen_buf.iter().enumerate() {
                let blas = &self.blas_by_id[&blas_id];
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
        // the records, in a buffer grown as needed; only from the first that changed to the last
        let bytes: &[u8] = bytemuck::cast_slice(&self.records);
        if bytes.len() as u64 > self.records_buf.size() {
            self.records_buf =
                Self::make_records(device, (self.records.len() as u64).next_power_of_two());
            self.records_sent.clear();
            self.bind_gen += 1;
        }
        let differs = |k: &usize| {
            self.records_sent
                .get(*k)
                .is_none_or(|r| bytemuck::bytes_of(r) != bytemuck::bytes_of(&self.records[*k]))
        };
        if let Some(first) = (0..self.records.len()).find(differs) {
            let last = (first..self.records.len())
                .rev()
                .find(differs)
                .unwrap_or(first);
            let unit = std::mem::size_of::<Record>();
            queue.write_buffer(
                &self.records_buf,
                (first * unit) as u64,
                &bytes[first * unit..(last + 1) * unit],
            );
        }
        self.records_sent.clone_from(&self.records);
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
