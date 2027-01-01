//! Meshes on the GPU: their vertex and index buffers, the shared pages they are placed in,
//! uploads prepared off the main thread, and changed vertices written at the next frame.

use crate::*;

pub struct GpuMesh {
    pub(crate) vertex_buf: wgpu::Buffer,
    pub(crate) index_buf: wgpu::Buffer,
    /// Where the mesh lies in its page's buffers (pages hold many meshes); `page` is its
    /// page in the scene's list, `u32::MAX` for a page of its own.
    pub(crate) page: u32,
    pub(crate) base_vertex: i32,
    pub(crate) first_index: u32,
    pub(crate) index_format: wgpu::IndexFormat,
    pub(crate) vertex_offset: u64,
    /// Where the mesh lies in its page's vertex buffer while `skin` draws it from its own
    /// posed buffer (`vertex_offset` is 0 then).
    pub(crate) skin_offset: u64,
    pub(crate) vertex_bytes: u64,
    pub(crate) index_bytes: u64,
    /// Which mesh this is (a page's range handed to another mesh is another): what the ray
    /// tracer's structures are kept by, with the mesh's place.
    pub(crate) generation: u64,
    /// Counts the vertices' rewrites (`update_mesh`, a skinned human's poses): a street
    /// lamp's shadow tile kept from an earlier frame is drawn anew when it changes.
    pub(crate) pose: u32,
    pub ranges: Vec<(u32, u32, u32)>,
    pub(crate) range_bounds: Box<[RangeBounds]>,
    /// How many ranges are drawn from afar, and how close (in the instance's heights) the
    /// rest join them (see `Renderer::set_near_ranges`).
    pub(crate) near: Option<(usize, f32)>,
    pub bounds_center: Vec3,
    pub bounds_radius: f32,
    /// Half the size of the mesh's box about `bounds_center`.
    pub(crate) bounds_half: Vec3,
    /// Back faces are culled (a content mesh, see `MeshData::one_sided`).
    pub one_sided: bool,
    /// Source asset for the optional draw-cost audit.
    pub source: Option<String>,
    /// Ground: the faces that can cast a sun shadow (`None`: any face of the mesh).
    pub steep: Option<omsi_geometry::SteepFaces>,
    /// Its flat surfaces by material slot, for the draw order's depth step of a surface
    /// lying on another of its object (`scene::overlay`).
    /// Earlier slots with a later coplanar duplicate, calculated once at mesh upload.
    pub(crate) flats: Vec<crate::scene::overlay::Flat>,
    pub(crate) duplicate_surface_slots: Vec<usize>,
    pub(crate) depth_normals: Vec<Vec3>,
    /// This mesh's rest vertices, bone weights and bones, when it is skinned on the GPU
    /// (see `Renderer::set_mesh_skin`): its `vertex_buf` is then the posed copy.
    pub(crate) skin: Option<SkinMesh>,
}

/// One vertex's bones and weights as the skinning compute pass reads them.
#[derive(Debug, Clone, Copy)]
pub struct SkinVertex {
    pub bones: [u8; 4],
    pub weights: [f32; 4],
}

/// Bone matrices a skinned mesh's palette buffer holds (`omsi_sim::human::SLOTS` is 25;
/// the room is rounded up to a matrix boundary).
const SKIN_BONES: usize = 32;

/// What a mesh skinned on the GPU keeps (see `Renderer::set_mesh_skin`).
#[allow(dead_code)]
pub(crate) struct SkinMesh {
    rest: wgpu::Buffer,
    influences: wgpu::Buffer,
    bones: wgpu::Buffer,
    pose: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    /// Vertices the dispatch covers.
    vertices: u32,
    /// The sphere of the mesh's modelled pose: what every pose's bounds are built from
    /// (never the pose before: an enclosing box's half diagonal is √3 of the sphere it
    /// holds, so seeding from the last pose grew the radius by 1.73 a pose, into `inf`
    /// and a `NaN` bound - people blinked in and out of the picture).
    rest_center: Vec3,
    rest_radius: f32,
}

/// The bounds of a mesh in `bones`' pose: each bone's copy of the rest sphere (`center`,
/// `radius`, in the mesh's frame) boxed and taken as one sphere, or the rest sphere itself
/// when the bones make no sense. It must always be fed the *rest* sphere: fed its own result
/// the radius grows by √3 a pose (an enclosing box's half diagonal against the sphere it
/// holds) - `inf` in a couple of seconds, then `NaN` from `inf - inf`, and the cull judged
/// every skinned person by a `NaN` sphere (they blinked in and out of the picture).
pub(crate) fn posed_bounds(center: Vec3, radius: f32, bones: &[glam::Affine3A]) -> (Vec3, f32) {
    if !(radius > 0.0) {
        return (center, radius.max(0.0));
    }
    let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    for b in bones {
        let c = b.transform_point3(center);
        let f = b.matrix3.to_cols_array();
        let scale = ((f[0] * f[0] + f[3] * f[3] + f[6] * f[6])
            .max(f[1] * f[1] + f[4] * f[4] + f[7] * f[7])
            .max(f[2] * f[2] + f[5] * f[5] + f[8] * f[8]))
        .sqrt();
        let r = radius * scale;
        lo = lo.min(c - r);
        hi = hi.max(c + r);
    }
    if lo.x <= hi.x {
        let centre = (lo + hi) * 0.5;
        let r = (hi - centre).length();
        if centre.is_finite() && r.is_finite() {
            return (centre, r);
        }
    }
    (center, radius)
}

/// The layout and pipeline of the skinning pass, made once per renderer.
pub(crate) struct SkinPipelines {
    pub(crate) layout: wgpu::BindGroupLayout,
    pub(crate) pipeline: wgpu::ComputePipeline,
}

/// A buffer holding `contents` - what `create_buffer_init` makes, but written through the
/// queue instead of mapped at its creation. When the device refuses the memory (an
/// integrated chip that shares a small heap: "Out of Memory"), the buffer is invalid, and
/// mapping it ended the game - "Error in Buffer::get_mapped_range: Validation Error"
/// (#107, #109) - where writing to it is an error that is logged and the game goes on from.
pub(crate) fn buffer_init(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: Option<&str>,
    contents: &[u8],
    usage: wgpu::BufferUsages,
) -> wgpu::Buffer {
    let align = wgpu::COPY_BUFFER_ALIGNMENT as usize;
    let size = contents.len().next_multiple_of(align).max(align);
    let buf = device.create_buffer(&wgpu::BufferDescriptor {
        label,
        size: size as u64,
        usage: usage | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    if !contents.is_empty() {
        if contents.len() == size {
            queue.write_buffer(&buf, 0, contents);
        } else {
            let mut padded = contents.to_vec();
            padded.resize(size, 0);
            queue.write_buffer(&buf, 0, &padded);
        }
    }
    buf
}

/// Meshes are made for the ray tracer's acceleration structures as well (Enhanced+ on a
/// device with ray queries: their buffers are its geometry input).
pub(crate) static RT_BUFFERS: crate::AdapterBool = crate::AdapterBool::new(7);

/// Is `device` wgpu's no-op device (a dedicated server, which draws nothing)? Meshes take
/// their place in the pages there, but their bytes are not written: that device keeps every
/// buffer in memory, a second copy of every mesh of the map that nothing ever reads (about
/// 430 MB of a dedicated server on Brasil Viagem Xtreme). Nor are the vehicles' pictures
/// read for it (`omsi_scene`), nor the map's trees placed: nobody looks at them there.
pub fn no_device(device: &wgpu::Device) -> bool {
    device.adapter_info().backend == wgpu::Backend::Noop
}

/// Vertex and index buffers holding several meshes; the space a freed mesh leaves is
/// handed to the next that fits.
pub(crate) struct MeshPage {
    pub(crate) vertex: wgpu::Buffer,
    pub(crate) index: wgpu::Buffer,
    /// 16 bits but for a mesh of more vertices than they count, and for the ray tracer,
    /// whose shaders read 32.
    pub(crate) index_format: wgpu::IndexFormat,
    /// The pages' room (their buffers' sizes, but on no device: those are a token there).
    pub(crate) vertex_cap: u64,
    pub(crate) index_cap: u64,
    /// On a real device: the meshes' bytes are written (see [`no_device`]).
    pub(crate) real: bool,
    pub(crate) vertex_top: u64,
    pub(crate) index_top: u64,
    pub(crate) vertex_free: Vec<(u64, u64)>,
    pub(crate) index_free: Vec<(u64, u64)>,
}

pub(crate) const MESH_PAGE_VERTEX_BYTES: u64 = 32 << 20;
pub(crate) const MESH_PAGE_INDICES: u64 = 4 << 20;

/// First fit of `len` bytes in `free` (offset, length) or at `top` under `cap`.
pub(crate) fn page_take(
    free: &mut Vec<(u64, u64)>,
    top: &mut u64,
    cap: u64,
    len: u64,
) -> Option<u64> {
    if len == 0 {
        return Some(0);
    }
    if let Some(k) = free.iter().position(|&(_, l)| l >= len) {
        let (o, l) = free[k];
        if l == len {
            free.remove(k);
        } else {
            free[k] = (o + len, l - len);
        }
        return Some(o);
    }
    (*top + len <= cap).then(|| {
        *top += len;
        *top - len
    })
}

/// Give `len` bytes at `at` back, joined to the free space beside them.
pub(crate) fn page_give(free: &mut Vec<(u64, u64)>, top: &mut u64, at: u64, len: u64) {
    if len == 0 {
        return;
    }
    let k = free.partition_point(|&(o, _)| o < at);
    free.insert(k, (at, len));
    if k + 1 < free.len() && free[k].0 + free[k].1 == free[k + 1].0 {
        free[k].1 += free[k + 1].1;
        free.remove(k + 1);
    }
    if k > 0 && free[k - 1].0 + free[k - 1].1 == free[k].0 {
        free[k - 1].1 += free[k].1;
        free.remove(k);
    }
    if let Some(&(o, l)) = free.last() {
        if o + l == *top {
            *top = o;
            free.pop();
        }
    }
}

pub(crate) static MESH_OUT_OF_MEMORY: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

pub(crate) fn try_create_buffer(
    device: &wgpu::Device,
    desc: &wgpu::BufferDescriptor,
) -> Option<wgpu::Buffer> {
    let memory = device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let buffer = device.create_buffer(desc);
    let invalid = pollster::block_on(validation.pop());
    let out_of_memory = pollster::block_on(memory.pop());
    if out_of_memory.is_some() {
        MESH_OUT_OF_MEMORY.store(true, std::sync::atomic::Ordering::Relaxed);
        crate::pipelines::errors::note_out_of_memory();
    }
    let Some(e) = out_of_memory.or(invalid) else {
        return Some(buffer);
    };
    static FAILED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = FAILED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    if n < 5 || n.is_multiple_of(1000) {
        log::warn!(
            "mesh buffer of {:.1} MB could not be made, its meshes go into smaller ones or are left out (#{}): {}",
            desc.size as f64 / 1e6,
            n + 1,
            crate::gpu_error_text(&e)
        );
    }
    None
}

#[cfg(test)]
thread_local! {
    pub(crate) static REFUSE_MESH_PAGES_OVER: std::cell::Cell<u64> = const { std::cell::Cell::new(u64::MAX) };
}

fn page_refused(real: bool, bytes: u64) -> bool {
    let _ = (real, bytes);
    #[cfg(test)]
    if bytes > REFUSE_MESH_PAGES_OVER.with(std::cell::Cell::get) {
        return true;
    }
    #[cfg(feature = "test-hooks")]
    if real && omsi_cfg::flags::OMSI_FAKE_GPU_ERROR.var() == Some("mesh") {
        return true;
    }
    false
}

pub(crate) fn mesh_blas_usage(features: wgpu::Features) -> wgpu::BufferUsages {
    if RT_BUFFERS.load(std::sync::atomic::Ordering::Relaxed)
        && features.contains(wgpu::Features::EXPERIMENTAL_RAY_QUERY)
    {
        wgpu::BufferUsages::BLAS_INPUT | wgpu::BufferUsages::STORAGE
    } else {
        wgpu::BufferUsages::empty()
    }
}

impl MeshPage {
    pub(crate) fn new(
        device: &wgpu::Device,
        vertex_bytes: u64,
        index_bytes: u64,
        index_format: wgpu::IndexFormat,
    ) -> Option<MeshPage> {
        // The device guards auxiliary uploads; the flag also honors runtime RT fallback.
        let blas = mesh_blas_usage(device.features());
        let real = !no_device(device);
        let size = |bytes: u64| {
            if page_refused(real, bytes) {
                device.limits().max_buffer_size + wgpu::COPY_BUFFER_ALIGNMENT
            } else if real {
                bytes.max(32)
            } else {
                32
            }
        };
        let buffer = |bytes: u64, usage| {
            try_create_buffer(
                device,
                &wgpu::BufferDescriptor {
                    label: Some("mesh page"),
                    size: size(bytes),
                    usage: usage | wgpu::BufferUsages::COPY_DST | blas,
                    mapped_at_creation: false,
                },
            )
        };
        Some(MeshPage {
            vertex: buffer(vertex_bytes, wgpu::BufferUsages::VERTEX)?,
            index: buffer(index_bytes, wgpu::BufferUsages::INDEX)?,
            index_format,
            vertex_cap: vertex_bytes.max(32),
            index_cap: index_bytes.max(32),
            real,
            vertex_top: 0,
            index_top: 0,
            vertex_free: Vec::new(),
            index_free: Vec::new(),
        })
    }

    /// Room for a mesh of these sizes: its vertex and index offsets.
    pub(crate) fn take(&mut self, vertex_bytes: u64, index_bytes: u64) -> Option<(u64, u64)> {
        let v = page_take(
            &mut self.vertex_free,
            &mut self.vertex_top,
            self.vertex_cap,
            vertex_bytes,
        )?;
        match page_take(
            &mut self.index_free,
            &mut self.index_top,
            self.index_cap,
            index_bytes,
        ) {
            Some(i) => Some((v, i)),
            None => {
                page_give(&mut self.vertex_free, &mut self.vertex_top, v, vertex_bytes);
                None
            }
        }
    }

    pub(crate) fn give(&mut self, m: &GpuMesh) {
        let at = if m.skin.is_some() {
            m.skin_offset
        } else {
            m.vertex_offset
        };
        page_give(
            &mut self.vertex_free,
            &mut self.vertex_top,
            at,
            m.vertex_bytes,
        );
        page_give(
            &mut self.index_free,
            &mut self.index_top,
            m.index_offset(),
            m.index_bytes,
        );
    }

    /// Write the mesh at these offsets.
    pub(crate) fn place(
        &self,
        queue: &wgpu::Queue,
        data: &MeshData,
        page: u32,
        at: (u64, u64),
    ) -> GpuMesh {
        let verts = mesh_vertices(data);
        let short: Vec<u16>;
        let vb: &[u8] = bytemuck::cast_slice(&verts);
        let ib: &[u8] = if self.index_format == wgpu::IndexFormat::Uint16 {
            // (padded to a whole word, which a write must be)
            let pad = data.indices.len() % 2;
            let all = data.indices.iter().map(|i| *i as u16);
            short = all.chain(std::iter::repeat_n(0, pad)).collect();
            bytemuck::cast_slice(&short)
        } else {
            bytemuck::cast_slice(&data.indices)
        };
        if !vb.is_empty() && self.real {
            queue.write_buffer(&self.vertex, at.0, vb);
        }
        if !ib.is_empty() && self.real {
            queue.write_buffer(&self.index, at.1, ib);
        }
        let flats = crate::scene::overlay::mesh_flats(data);
        let duplicate_surface_slots = crate::scene::overlay::duplicate_support_slots(data, &flats);
        let (center, half) = mesh_bounds(data);
        GpuMesh {
            vertex_buf: self.vertex.clone(),
            index_buf: self.index.clone(),
            page,
            base_vertex: (at.0 / std::mem::size_of::<Vertex>() as u64) as i32,
            first_index: (at.1 / self.index_format.byte_size() as u64) as u32,
            index_format: self.index_format,
            vertex_offset: at.0,
            skin_offset: 0,
            vertex_bytes: vb.len() as u64,
            index_bytes: ib.len() as u64,
            generation: next_gen(),
            pose: 0,
            ranges: data.ranges.clone(),
            range_bounds: range_bounds(data),
            near: None,
            bounds_center: center,
            bounds_radius: half.length(),
            bounds_half: half,
            one_sided: data.one_sided,
            source: None,
            steep: None,
            flats,
            duplicate_surface_slots,
            depth_normals: crate::scene::depth_plane::normals(data),
            skin: None,
        }
    }
}

impl GpuMesh {
    pub(crate) fn index_offset(&self) -> u64 {
        self.first_index as u64 * self.index_format.byte_size() as u64
    }

    /// The ranges seen from everywhere: what shadows, rays and the roof map take.
    pub(crate) fn far_ranges(&self) -> &[(u32, u32, u32)] {
        &self.ranges[..self
            .near
            .map_or(self.ranges.len(), |n| n.0.min(self.ranges.len()))]
    }

    pub(crate) fn left_out(vertex_buf: wgpu::Buffer, index_buf: wgpu::Buffer) -> GpuMesh {
        GpuMesh {
            vertex_buf,
            index_buf,
            page: u32::MAX,
            base_vertex: 0,
            first_index: 0,
            index_format: wgpu::IndexFormat::Uint32,
            vertex_offset: 0,
            skin_offset: 0,
            vertex_bytes: 0,
            index_bytes: 0,
            generation: next_gen(),
            pose: 0,
            ranges: Vec::new(),
            range_bounds: Box::default(),
            near: None,
            bounds_center: Vec3::ZERO,
            bounds_radius: 0.0,
            bounds_half: Vec3::ZERO,
            one_sided: false,
            duplicate_surface_slots: Vec::new(),
            source: None,
            steep: None,
            flats: Vec::new(),
            depth_normals: Vec::new(),
            skin: None,
        }
    }
}

pub(crate) fn mesh_vertices(data: &MeshData) -> Vec<Vertex> {
    data.positions
        .iter()
        .zip(&data.normals)
        .zip(&data.uvs)
        .map(|((p, n), uv)| Vertex {
            pos: p.to_array(),
            normal: n.to_array(),
            uv: uv.to_array(),
        })
        .collect()
}

/// The indices `data` can be drawn with on `device`.
pub(crate) fn index_format(device: &wgpu::Device, data: &MeshData) -> wgpu::IndexFormat {
    let wide = !mesh_blas_usage(device.features()).is_empty()
        || data.indices.iter().any(|i| *i >= u16::MAX as u32);
    if wide {
        wgpu::IndexFormat::Uint32
    } else {
        wgpu::IndexFormat::Uint16
    }
}

pub(crate) fn mesh_page_bytes(data: &MeshData, index: wgpu::IndexFormat) -> (u64, u64) {
    let v = data
        .positions
        .len()
        .min(data.normals.len())
        .min(data.uvs.len());
    (
        (v * std::mem::size_of::<Vertex>()) as u64,
        (data.indices.len() * index.byte_size()).next_multiple_of(4) as u64,
    )
}

/// Mesh-local box for a draw range. Retain its index span as the public
/// range list can change independently of the uploaded buffers.
pub(crate) struct RangeBounds {
    pub span: (u32, u32),
    pub center: Vec3,
    pub half: Vec3,
}

fn range_bounds(data: &MeshData) -> Box<[RangeBounds]> {
    if data.ranges.len() < 2
        || data.positions.len() > data.normals.len()
        || data.positions.len() > data.uvs.len()
    {
        return Box::default();
    }
    let mut boxes = Vec::with_capacity(data.ranges.len());
    for &(first, count, _) in &data.ranges {
        let start = first as usize;
        let Some(indices) = data
            .indices
            .get(start..start.saturating_add(count as usize))
        else {
            return Box::default();
        };
        if indices.is_empty() {
            return Box::default();
        }
        let mut lo = Vec3::splat(f32::MAX);
        let mut hi = Vec3::splat(f32::MIN);
        for &index in indices {
            let Some(&v) = data.positions.get(index as usize) else {
                return Box::default();
            };
            if !v.is_finite() {
                return Box::default();
            }
            lo = lo.min(v);
            hi = hi.max(v);
        }
        boxes.push(RangeBounds {
            span: (first, count),
            center: (lo + hi) * 0.5,
            half: (hi - lo) * 0.5,
        });
    }
    boxes.into_boxed_slice()
}

pub(crate) fn mesh_bounds(data: &MeshData) -> (Vec3, Vec3) {
    let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    for p in &data.positions {
        lo = lo.min(*p);
        hi = hi.max(*p);
    }
    if data.positions.is_empty() {
        lo = Vec3::ZERO;
        hi = Vec3::ZERO;
    }
    let center = (lo + hi) * 0.5;
    (center, hi - center)
}

/// The meshes in one page of their own, sized to them (each in a page of its own where the
/// adapter cannot draw with a base vertex: `paged` false).
pub(crate) fn make_meshes(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    data: &[&MeshData],
    paged: bool,
) -> Vec<GpuMesh> {
    if data.is_empty() {
        return Vec::new();
    }
    if !paged {
        return data
            .iter()
            .map(|d| {
                make_meshes(device, queue, &[d], true)
                    .pop()
                    .expect("one mesh")
            })
            .collect();
    }
    let mut formats = data.iter().map(|d| index_format(device, d));
    let format =
        (formats.find(|f| *f == wgpu::IndexFormat::Uint32)).unwrap_or(wgpu::IndexFormat::Uint16);
    let sizes: Vec<(u64, u64)> = data.iter().map(|d| mesh_page_bytes(d, format)).collect();
    let Some(page) = MeshPage::new(
        device,
        sizes.iter().map(|s| s.0).sum(),
        sizes.iter().map(|s| s.1).sum(),
        format,
    ) else {
        if data.len() > 1 {
            return data
                .iter()
                .map(|d| {
                    make_meshes(device, queue, &[d], true)
                        .pop()
                        .expect("one mesh")
                })
                .collect();
        }
        let stand_in = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("left out mesh"),
            size: 32,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::INDEX,
            mapped_at_creation: false,
        });
        return vec![GpuMesh::left_out(stand_in.clone(), stand_in)];
    };
    let mut at = (0, 0);
    data.iter()
        .zip(&sizes)
        .map(|(d, s)| {
            let m = page.place(queue, d, u32::MAX, at);
            at = (at.0 + s.0, at.1 + s.1);
            m
        })
        .collect()
}

/// A mesh on the GPU, made on a worker thread; [`Renderer::add_prepared_mesh`] puts it into
/// a scene.
pub struct PreparedMesh(GpuMesh);

/// Make a mesh's GPU buffers on any thread (the device takes calls from all of them).
pub fn prepare_mesh(device: &wgpu::Device, queue: &wgpu::Queue, data: &MeshData) -> PreparedMesh {
    prepare_meshes(device, queue, &[data], false)
        .pop()
        .expect("one mesh")
}

/// [`prepare_mesh`] for several meshes at once, which share one page of buffers.
/// `paged`: [`Renderer::mesh_pages`] of the renderer the meshes are for.
pub fn prepare_meshes(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    data: &[&MeshData],
    paged: bool,
) -> Vec<PreparedMesh> {
    let _turn = gl_worker_turn();
    make_meshes(device, queue, data, paged)
        .into_iter()
        .map(PreparedMesh)
        .collect()
}

impl Renderer {
    /// Draw instance `instance` with mesh `mesh` from now on (a vehicle's skinned mesh gets
    /// a copy of its own).
    pub fn set_instance_mesh(&self, scene: &mut Scene, instance: usize, mesh: MeshId) {
        if scene.instances[instance].mesh != mesh {
            scene.instances[instance].mesh = mesh;
            scene.bounds_users_stale = true;
            Self::mark_changed(scene, instance);
        }
    }

    /// Overwrite the vertices of a mesh (skinned humans); the vertex count must not grow.
    pub fn update_mesh(
        &self,
        scene: &mut Scene,
        id: MeshId,
        positions: &[Vec3],
        normals: &[Vec3],
        uvs: &[glam::Vec2],
    ) {
        let verts: Vec<Vertex> = positions
            .iter()
            .zip(normals)
            .zip(uvs)
            .map(|((p, n), uv)| Vertex {
                pos: p.to_array(),
                normal: n.to_array(),
                uv: uv.to_array(),
            })
            .collect();
        let m = &mut scene.meshes[id];
        if (m.vertex_bytes as usize) < std::mem::size_of_val(verts.as_slice()) {
            return;
        }
        m.pose = m.pose.wrapping_add(1);
        let had_depth_planes = m.depth_normals.iter().any(|normal| *normal != Vec3::ZERO);
        m.depth_normals.clear();
        {
            // (a newer pose of the same mesh replaces one still waiting)
            let mut pending = self.pending_meshes.borrow_mut();
            match pending.iter_mut().find(|(mid, _)| *mid == id) {
                Some(e) => e.1 = verts,
                None => pending.push((id, verts)),
            }
        }
        // (a CPU pose supersedes a GPU pose queued earlier this frame: after a partial GPU
        // attempt, the fallback writes the CPU vertices here, and the pending compute would
        // otherwise overwrite them before the pass draws the mesh)
        self.pending_skin
            .borrow_mut()
            .retain(|queued| *queued != id);
        let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
        for p in positions {
            lo = lo.min(*p);
            hi = hi.max(*p);
        }
        if !positions.is_empty() {
            let (was_center, was_radius) = (m.bounds_center, m.bounds_radius);
            let was_half = m.bounds_half;
            m.bounds_center = (lo + hi) * 0.5;
            m.bounds_half = hi - m.bounds_center;
            m.bounds_radius = m.bounds_half.length();
            // (a pose the simulation made nonsense of - an infinite bone: the mesh is broken
            // anyway, but the cull must not be handed a `NaN` sphere)
            if !(m.bounds_center.is_finite() && m.bounds_radius.is_finite()) {
                if was_radius.is_finite() {
                    let bad = positions.iter().filter(|p| !p.is_finite()).count();
                    log::warn!(
                        "mesh {id} (src {:?}): the posed vertices give bounds {:?} r {} ({bad} of {} not finite)",
                        m.source,
                        m.bounds_center,
                        m.bounds_radius,
                        positions.len(),
                    );
                }
                m.bounds_center = was_center;
                m.bounds_radius = was_radius;
                m.bounds_half = was_half;
            }
            Self::mesh_bounds_changed(scene, id);
        }
        if had_depth_planes && !scene.dirty {
            for instance in 0..scene.uploaded_instances {
                if scene.instances[instance].mesh == id {
                    Self::mark_changed(scene, instance);
                }
            }
        }
    }

    /// Copy the vertex data `update_mesh` collected into the meshes. Written through the
    /// queue, mesh by mesh (the writes land before the frame's commands run): one staging
    /// buffer for the whole frame outgrew the device's buffer limit on big maps, its
    /// creation failed validation and mapping it panicked (Windows, Vulkan).
    pub(crate) fn flush_pending_meshes(&self, scene: &Scene, _encoder: &mut wgpu::CommandEncoder) {
        let pending = std::mem::take(&mut *self.pending_meshes.borrow_mut());
        if no_device(&self.device) {
            self.pending_skin.borrow_mut().clear();
            return;
        }
        if !pending.is_empty() {
            if let Some(rt) = self.rt.as_ref() {
                rt.meshes_changed(pending.iter().map(|(id, _)| *id));
            }
            for (id, b) in &pending {
                let Some(m) = scene.meshes.get(*id) else {
                    continue;
                };
                let bytes = bytemuck::cast_slice(b);
                if bytes.is_empty() || m.vertex_bytes < bytes.len() as u64 {
                    continue;
                }
                self.queue
                    .write_buffer(&m.vertex_buf, m.vertex_offset, bytes);
            }
        }
        self.encode_pending_skins(scene, _encoder);
    }

    fn skin_pipelines(&self) -> &SkinPipelines {
        self.skin_pipelines.get_or_init(|| {
            let module = self
                .device
                .create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("skin"),
                    source: wgpu::ShaderSource::Wgsl(crate::shaders::SKIN.into()),
                });
            let binding = |read_only| wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            };
            let mut entries: [wgpu::BindGroupLayoutEntry; 4] =
                std::array::from_fn(|_| binding(true));
            for (k, e) in entries.iter_mut().enumerate() {
                e.binding = k as u32;
                if k == 3 {
                    e.ty = wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    };
                }
            }
            let layout = self
                .device
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("skin"),
                    entries: &entries,
                });
            let pipeline_layout =
                self.device
                    .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                        label: Some("skin"),
                        bind_group_layouts: &[Some(&layout)],
                        immediate_size: 0,
                    });
            let pipeline = self
                .device
                .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                    label: Some("skin"),
                    layout: Some(&pipeline_layout),
                    module: &module,
                    entry_point: Some("skin_vertices"),
                    compilation_options: Default::default(),
                    cache: None,
                });
            SkinPipelines { layout, pipeline }
        })
    }

    /// Make a mesh skinnable on the GPU: `rest` is the mesh in its modelled pose and `skin`
    /// the bones and weights of each of its vertices. The mesh's vertex buffer becomes a
    /// copy of its own, which [`Self::pose_skinned_mesh`] writes; false when the mesh cannot
    /// be skinned that way (an empty or mismatched mesh, a device that draws nothing).
    pub fn set_mesh_skin(
        &self,
        scene: &mut Scene,
        id: MeshId,
        rest: &MeshData,
        skin: &[SkinVertex],
    ) -> bool {
        // (OpenGL may lack compute shaders; the CPU path is the one it has always used)
        if no_device(&self.device) || crate::gl_backend() {
            return false;
        }
        let Some(m) = scene.meshes.get(id) else {
            return false;
        };
        let verts = mesh_vertices(rest);
        if verts.len() == 0
            || skin.len() < verts.len()
            || m.vertex_bytes < (verts.len() * std::mem::size_of::<Vertex>()) as u64
        {
            return false;
        }
        let pipelines = self.skin_pipelines();
        let bytes: &[u8] = bytemuck::cast_slice(&verts);
        let blas = mesh_blas_usage(self.device.features());
        let usage = wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::STORAGE | blas;
        let rest_buf = buffer_init(&self.device, &self.queue, Some("skin rest"), bytes, usage);
        let pose = buffer_init(
            &self.device,
            &self.queue,
            Some("skin pose"),
            bytes,
            usage | wgpu::BufferUsages::COPY_SRC,
        );
        let mut influences = Vec::with_capacity(verts.len() * 8);
        for inf in &skin[..verts.len()] {
            for k in 0..4 {
                influences.push(inf.bones[k] as u32);
            }
            for k in 0..4 {
                influences.push(inf.weights[k].to_bits());
            }
        }
        let inf_bytes: &[u8] = bytemuck::cast_slice(&influences);
        let influences = buffer_init(
            &self.device,
            &self.queue,
            Some("skin weights"),
            inf_bytes,
            wgpu::BufferUsages::STORAGE,
        );
        let bones = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("skin bones"),
            size: (SKIN_BONES * std::mem::size_of::<[[f32; 4]; 4]>()) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("skin"),
            layout: &pipelines.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: rest_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: influences.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: bones.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: pose.as_entire_binding(),
                },
            ],
        });
        let m = &mut scene.meshes[id];
        // (the pose's bounds are built from this sphere; the mesh's own bounds may already
        // hold a pose - a reused mesh, a CPU fallback - and must not feed them)
        let (rest_center, rest_half) = mesh_bounds(rest);
        if m.skin.is_none() {
            m.skin_offset = m.vertex_offset;
        }
        m.skin = Some(SkinMesh {
            rest: rest_buf,
            influences,
            bones,
            pose: pose.clone(),
            bind_group,
            vertices: verts.len() as u32,
            rest_center,
            rest_radius: rest_half.length(),
        });
        m.vertex_buf = pose;
        m.base_vertex = 0;
        m.vertex_offset = 0;
        true
    }

    /// The posed vertices as they lie on the GPU (a test's check of the skinning pass).
    #[cfg(test)]
    pub(crate) fn skinned_pose(&self, scene: &Scene, id: MeshId) -> Vec<f32> {
        let Some(skin) = scene.meshes[id].skin.as_ref() else {
            return Vec::new();
        };
        let size = skin.vertices as u64 * std::mem::size_of::<Vertex>() as u64;
        let read = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("skin readback"),
            size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = self.device.create_command_encoder(&Default::default());
        enc.copy_buffer_to_buffer(&skin.pose, 0, &read, 0, size);
        self.queue.submit([enc.finish()]);
        read.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .unwrap();
        let data = read.slice(..).get_mapped_range();
        let out = bytemuck::cast_slice(&data).to_vec();
        drop(data);
        read.unmap();
        out
    }

    /// Whether `mesh` is skinned on the GPU (`set_mesh_skin`).
    pub fn mesh_skinned(&self, scene: &Scene, id: MeshId) -> bool {
        scene.meshes.get(id).is_some_and(|m| m.skin.is_some())
    }

    /// Put the mesh in `bones`' pose (the transforms of `omsi_sim::human::skin`, in the
    /// mesh's frame): its vertices are written on the GPU at the next picture. False when
    /// the mesh is not skinned that way. The first `body` bones bound it: a bent finger's
    /// would swing the whole body's sphere away.
    pub fn pose_skinned_mesh(
        &self,
        scene: &mut Scene,
        id: MeshId,
        bones: &[glam::Affine3A],
        body: usize,
    ) -> bool {
        let Some(m) = scene.meshes.get_mut(id) else {
            return false;
        };
        let Some(skin) = m.skin.as_ref() else {
            return false;
        };
        if bones.is_empty() || bones.len() > SKIN_BONES {
            return false;
        }
        let palette: Vec<[[f32; 4]; 4]> = bones
            .iter()
            .map(|b| {
                glam::Mat4::from_cols(
                    b.matrix3.x_axis.extend(0.0),
                    b.matrix3.y_axis.extend(0.0),
                    b.matrix3.z_axis.extend(0.0),
                    b.translation.extend(1.0),
                )
                .to_cols_array_2d()
            })
            .collect();
        self.queue
            .write_buffer(&skin.bones, 0, bytemuck::cast_slice(&palette));
        // the bound of the pose, from the rest sphere (see `posed_bounds`)
        if skin.rest_radius > 0.0 {
            let (centre, r) = posed_bounds(
                skin.rest_center,
                skin.rest_radius,
                &bones[..body.min(bones.len())],
            );
            m.bounds_center = centre;
            m.bounds_radius = r;
            m.bounds_half = Vec3::splat(r);
        }
        m.pose = m.pose.wrapping_add(1);
        let had_depth_planes = m.depth_normals.iter().any(|n| *n != Vec3::ZERO);
        m.depth_normals.clear();
        if skin.rest_radius > 0.0 {
            Self::mesh_bounds_changed(scene, id);
        }
        if had_depth_planes && !scene.dirty {
            for instance in 0..scene.uploaded_instances {
                if scene.instances[instance].mesh == id {
                    Self::mark_changed(scene, instance);
                }
            }
        }
        self.pending_skin.borrow_mut().push(id);
        true
    }

    /// Dispatch the skinning of every mesh posed this frame, into `encoder` (before the
    /// passes that draw them).
    fn encode_pending_skins(&self, scene: &Scene, encoder: &mut wgpu::CommandEncoder) {
        let pending = std::mem::take(&mut *self.pending_skin.borrow_mut());
        if pending.is_empty() || no_device(&self.device) {
            return;
        }
        if let Some(rt) = self.rt.as_ref() {
            rt.meshes_changed(pending.iter().copied());
        }
        let pipelines = self.skin_pipelines();
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("skin"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&pipelines.pipeline);
        for id in pending {
            let Some(m) = scene.meshes.get(id) else {
                continue;
            };
            let Some(skin) = m.skin.as_ref() else {
                continue;
            };
            pass.set_bind_group(0, &skin.bind_group, &[]);
            pass.dispatch_workgroups(skin.vertices.div_ceil(64), 1, 1);
        }
    }

    pub fn add_mesh(&self, scene: &mut Scene, data: &MeshData) -> MeshId {
        let format = index_format(&self.device, data);
        let (vb, ib) = mesh_page_bytes(data, format);
        let page_indices = MESH_PAGE_INDICES * format.byte_size() as u64;
        let mesh = if vb > MESH_PAGE_VERTEX_BYTES / 4 || ib > page_indices / 4 || !self.mesh_pages {
            make_meshes(&self.device, &self.queue, &[data], true)
                .pop()
                .expect("one mesh")
        } else {
            let found = scene
                .mesh_pages
                .iter_mut()
                .enumerate()
                .filter(|(_, p)| p.index_format == format)
                .find_map(|(k, p)| p.take(vb, ib).map(|at| (k, at)));
            let placed = found.or_else(|| {
                let mut page =
                    MeshPage::new(&self.device, MESH_PAGE_VERTEX_BYTES, page_indices, format)?;
                let at = page
                    .take(vb, ib)
                    .expect("a new page holds a mesh a quarter its size");
                scene.mesh_pages.push(page);
                Some((scene.mesh_pages.len() - 1, at))
            });
            match placed {
                Some((k, at)) => scene.mesh_pages[k].place(&self.queue, data, k as u32, at),
                None => make_meshes(&self.device, &self.queue, &[data], true)
                    .pop()
                    .expect("one mesh"),
            }
        };
        scene.meshes.push(mesh);
        scene.meshes.len() - 1
    }

    /// Whether this renderer's adapter draws meshes from shared pages (it can draw with a
    /// base vertex); [`prepare_meshes`] is told it.
    pub fn mesh_pages(&self) -> bool {
        self.mesh_pages
    }

    /// Put a mesh made on another thread ([`prepare_mesh`]) into the scene.
    pub fn add_prepared_mesh(&self, scene: &mut Scene, mesh: PreparedMesh) -> MeshId {
        scene.meshes.push(mesh.0);
        scene.meshes.len() - 1
    }
}
