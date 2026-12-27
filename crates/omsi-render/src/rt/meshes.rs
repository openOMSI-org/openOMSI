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
