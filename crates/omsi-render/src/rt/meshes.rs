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
