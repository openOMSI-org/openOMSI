//! What the rays keep of a mesh: its structure, and the records of its ranges.

use super::*;

/// The structure of a mesh's ranges in `bits`, not built yet.
pub(super) fn new_blas(
    device: &wgpu::Device,
    m: &GpuMesh,
    mesh: MeshId,
    bits: u64,
    vertex_count: u32,
    frame: u64,
) -> BlasEntry {
    let mut sizes = Vec::new();
    let mut spans = Vec::new();
    for (ri, (first, count, _)) in m.ranges.iter().enumerate().take(64) {
        if bits & (1 << ri) == 0 {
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
