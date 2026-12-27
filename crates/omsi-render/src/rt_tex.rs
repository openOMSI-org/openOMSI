//! Enhanced+: what a reflected ray sees of the textures where it hits, and which way the
//! surface faces there (rt.rs, rt_reflect.wgsl).
//!
//! The rays carry no texture bindings of their own (there are thousands of textures, and no
//! bindless arrays on every device), so each texture a traced geometry names gets a small
//! copy - a tile of 30 x 30 texels inside a texel of border that repeats the opposite edge, so
//! that filtering wraps - in one atlas, made with its mean colour (rt_avg.wgsl); and each
//! traced mesh gets its triangles' texture coordinates and corner normals in one buffer,
//! copied once from its page's vertices and indices when it is first traced (rt_uv.wgsl). A
//! hit's texel is then its
//! triangle's three coordinates mixed by the hit's barycentrics, addressed as its material
//! addresses them, read from the texture's tile. Until a texture's tile or a mesh's
//! coordinates are there, a hit shows the texture's mean colour, as all hits did before.

use super::*;
use crate::rt::AVG_BUDGET;

/// A tile's size in the atlas (texels, its border included).
const TILE: u32 = 32;
const ATLAS_W: u32 = 4096;
/// Tiles per row of the atlas; texture `t` has tile `t` (a texture past the atlas's
/// 128 x 128 tiles keeps its mean colour).
const PER_ROW: u32 = ATLAS_W / TILE;
const MAX_TILES: usize = (PER_ROW * PER_ROW) as usize;
/// Meshes whose coordinates are copied per frame at most (as many as structures are built).
pub(super) const UV_BUDGET: usize = 320;
/// Bytes per triangle in the coordinates' buffer (rt_uv.wgsl: its coordinates, its normals).
const UV_TRI: u64 = 32;
/// A record without coordinates.
pub(super) const NO_UV: u32 = u32::MAX;

/// A mesh's coordinates in the buffer (in triangles).
struct MeshUv {
    generation: u64,
    at: u64,
    tris: u64,
    used: u64,
}

#[derive(Default)]
struct MeshSlot {
    uv: Option<MeshUv>,
    /// True while this `MeshId` is present in `MeshUvTable::active`.
    tracked: bool,
}

/// Dense `MeshId`-indexed UV table that tracks each live/pending mesh at most once in `active`
/// even across generation replacements or budget-deferred retries.
struct MeshUvTable {
    slots: Vec<MeshSlot>,
    active: Vec<MeshId>,
}

impl MeshUvTable {
    fn new() -> Self {
        Self {
            slots: Vec::new(),
            active: Vec::new(),
        }
    }

    fn take_stale(
        &mut self,
        id: MeshId,
        generation: u64,
        frame: u64,
    ) -> Result<Option<u64>, MeshUv> {
        let Some(slot) = self.slots.get_mut(id) else {
            return Ok(None);
        };
        let Some(e) = slot.uv.as_mut() else {
            return Ok(None);
        };
        if e.generation == generation {
            e.used = frame;
            return Ok(Some(e.at));
        }
        Err(slot.uv.take().expect("there"))
    }

    fn insert(&mut self, id: MeshId, uv: MeshUv) {
        if id >= self.slots.len() {
            self.slots.resize_with(id + 1, MeshSlot::default);
        }
        if !self.slots[id].tracked {
            self.slots[id].tracked = true;
            self.active.push(id);
        }
        self.slots[id].uv = Some(uv);
    }

    fn retain(&mut self, frame: u64, mut on_evict: impl FnMut(MeshUv)) {
        let mut i = 0;
        while i < self.active.len() {
            let id = self.active[i];
            match self.slots[id].uv.as_ref() {
                Some(e) if frame.saturating_sub(e.used) < 1200 => i += 1,
                Some(_) => {
                    let e = self.slots[id].uv.take().expect("there");
                    on_evict(e);
                    self.slots[id].tracked = false;
                    self.active.swap_remove(i);
                }
                None => {
                    self.slots[id].tracked = false;
                    self.active.swap_remove(i);
                }
            }
        }
    }
}

/// One mesh's copy this frame.
struct UvJob {
    vb: wgpu::Buffer,
    ib: wgpu::Buffer,
    /// rt_uv.wgsl `Job`: first vertex, first index, triangles, where they go.
    job: [u32; 4],
}

/// Sentinel for a texture without an assigned atlas tile slot.
const NO_SLOT: u32 = u32::MAX;
/// Sentinel for a texture that fell back to mean colour while the atlas was full and should
/// have its `tex_gen` cleared to retry once LRU eviction frees a slot.
const PENDING_SLOT: u32 = u32::MAX - 1;

/// Packed free-list allocator for atlas tile slots with LRU eviction, backed by a dense table
/// indexed by texture ID so per-frame touches and eviction sweeps never hash.
struct TileSlots {
    /// Dense table indexed by `tex_id`: `(tile slot | PENDING_SLOT | NO_SLOT, last frame used as u32)`.
    slots: Vec<(u32, u32)>,
    /// Compact list of `tex_id`s currently holding a tile slot, for fast LRU sweeps.
    active: Vec<usize>,
    /// Textures that fell back to mean colour when the atlas was full; drained when slots free up.
    pending: Vec<usize>,
    top: u32,
    /// Recycled `(slot, previous_owner_tex_id)` pairs; `tex_avg` of `previous_owner` is only
    /// cleared when the slot is actually reassigned to a different texture.
    free: Vec<(u32, usize)>,
}

impl TileSlots {
    fn new() -> Self {
        Self {
            slots: Vec::new(),
            active: Vec::new(),
            pending: Vec::new(),
            top: 0,
            free: Vec::new(),
        }
    }

    #[inline]
    fn touch(&mut self, t: usize, frame: u64) {
        if let Some(entry) = self.slots.get_mut(t) {
            if entry.0 < PENDING_SLOT {
                entry.1 = frame as u32;
            }
        }
    }

    /// Allocate or reuse packed atlas tile slots for `wanted` textures.
    /// Returns `(assigned_slots, reassigned_prev_owners)` where `reassigned_prev_owners` lists
    /// previously evicted texture IDs whose freed tile slot was just overwritten by another
    /// texture (so their `tex_avg.tile` entry can be cleared cleanly).
    fn alloc(
        &mut self,
        wanted: &[usize],
        frame: u64,
        max_tiles: usize,
    ) -> (Vec<Option<u32>>, Vec<usize>) {
        let f32_frame = frame as u32;
        let mut out = Vec::with_capacity(wanted.len());
        let mut reassigned = Vec::new();
        for &t in wanted {
            if t < self.slots.len() && self.slots[t].0 < PENDING_SLOT {
                self.slots[t].1 = f32_frame;
                out.push(Some(self.slots[t].0));
                continue;
            }
            let slot = if let Some((s, prev_owner)) = self.free.pop() {
                if prev_owner != t {
                    reassigned.push(prev_owner);
                }
                Some(s)
            } else if (self.top as usize) < max_tiles {
                let s = self.top;
                self.top += 1;
                Some(s)
            } else {
                None
            };
            if t >= self.slots.len() {
                self.slots.resize(t + 1, (NO_SLOT, 0));
            }
            if let Some(s) = slot {
                self.slots[t] = (s, f32_frame);
                self.active.push(t);
            } else if self.slots[t].0 != PENDING_SLOT {
                self.slots[t] = (PENDING_SLOT, 0);
                self.pending.push(t);
            }
            out.push(slot);
        }
        // Only clear `tex_avg.tile` for previous owners that do not currently hold an active
        // atlas tile (e.g. if A and B were evicted, A reacquired B's slot, and C later reuses
        // A's old slot, A's `tex_avg.tile` already points to its new slot and must stay intact).
        reassigned.retain(|&owner| {
            !self
                .slots
                .get(owner)
                .is_some_and(|&(cur, _)| cur < PENDING_SLOT)
        });
        (out, reassigned)
    }

    /// Evict idle tile slots and return all texture IDs whose `tex_gen` should be reset:
    /// evicted textures plus any previously unassigned textures once at least one slot is free.
    fn retain(&mut self, frame: u64) -> Vec<usize> {
        let now = frame as u32;
        let mut reset_gens = Vec::new();
        let mut i = 0;
        while i < self.active.len() {
            let tex = self.active[i];
            let (slot, used) = self.slots[tex];
            if now.wrapping_sub(used) < 1200 {
                i += 1;
            } else {
                self.slots[tex] = (NO_SLOT, 0);
                self.free.push((slot, tex));
                reset_gens.push(tex);
                self.active.swap_remove(i);
            }
        }
        if !self.free.is_empty() && !self.pending.is_empty() {
            for tex in self.pending.drain(..) {
                if self.slots.get(tex).is_some_and(|&(s, _)| s == PENDING_SLOT) {
                    self.slots[tex] = (NO_SLOT, 0);
                    reset_gens.push(tex);
                }
            }
        }
        reset_gens
    }
}

pub(super) struct TexStore {
    atlas: wgpu::Texture,
    /// The atlas as the reflections sample it (sRGB, filtered in linear light) and as the
    /// texture means write it (the same bytes, encoded there).
    pub(super) atlas_view: wgpu::TextureView,
    atlas_store: wgpu::TextureView,
    pub(super) uvs: wgpu::Buffer,
    /// The buffer the coordinates were in before it last grew: copied over at the next encode.
    uvs_old: Option<wgpu::Buffer>,
    uv_cap: u64,
    uv_top: u64,
    uv_free: Vec<(u64, u64)>,
    /// Dense table indexed by `MeshId` so `gather` looks up mesh UVs in O(1) without hashing.
    meshes: MeshUvTable,
    tile_slots: TileSlots,
    jobs: Vec<UvJob>,
    /// Uniforms read with dynamic offsets: the copies' jobs and the texture means' tiles.
    job_buf: wgpu::Buffer,
    tile_buf: wgpu::Buffer,
    stride: u64,
    uv_layout: wgpu::BindGroupLayout,
    uv_pipeline: wgpu::ComputePipeline,
}

fn make_atlas(
    device: &wgpu::Device,
    h: u32,
) -> (wgpu::Texture, wgpu::TextureView, wgpu::TextureView) {
    let t = device.tracked_texture(&wgpu::TextureDescriptor {
        label: Some("rt texture atlas"),
        size: wgpu::Extent3d {
            width: ATLAS_W,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::STORAGE_BINDING
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::COPY_DST,
        view_formats: &[wgpu::TextureFormat::Rgba8UnormSrgb],
    });
    // (sampled only: an sRGB view cannot be a storage binding)
    let sampled = t.create_view(&wgpu::TextureViewDescriptor {
        format: Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        usage: Some(wgpu::TextureUsages::TEXTURE_BINDING),
        ..Default::default()
    });
    let store = t.create_view(&Default::default());
    (t, sampled, store)
}

fn make_uvs(device: &wgpu::Device, tris: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("rt texture coordinates"),
        size: tris * UV_TRI,
        usage: wgpu::BufferUsages::STORAGE
            | wgpu::BufferUsages::COPY_DST
            | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    })
}

fn uniform_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: true,
            min_binding_size: wgpu::BufferSize::new(16),
        },
        count: None,
    }
}

impl TexStore {
    pub(super) fn new(device: &wgpu::Device) -> TexStore {
        let (atlas, atlas_view, atlas_store) = make_atlas(device, 256);
        let stride = (device.limits().min_uniform_buffer_offset_alignment as u64).max(256);
        let uniforms = |label: &str, n: usize| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: n as u64 * stride,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let read = |binding: u32, read_only: bool| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let uv_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("rt texture coordinates"),
            entries: &[
                read(0, true),
                read(1, true),
                read(2, false),
                uniform_entry(3),
            ],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rt texture coordinates"),
            source: wgpu::ShaderSource::Wgsl(
                crate::shaders::hot_wgsl(include_str!("rt_uv.wgsl"), "rt_uv.wgsl").into(),
            ),
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("rt texture coordinates"),
            bind_group_layouts: &[Some(&uv_layout)],
            immediate_size: 0,
        });
        let uv_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("rt texture coordinates"),
            layout: Some(&pl),
            module: &module,
            entry_point: Some("cs_tri_uv"),
            compilation_options: Default::default(),
            cache: crate::pipeline_cache::get(device).as_ref(),
        });
        let uv_cap = 1 << 18;
        TexStore {
            atlas,
            atlas_view,
            atlas_store,
            uvs: make_uvs(device, uv_cap),
            uvs_old: None,
            uv_cap,
            uv_top: 0,
            uv_free: Vec::new(),
            meshes: MeshUvTable::new(),
            tile_slots: TileSlots::new(),
            jobs: Vec::new(),
            job_buf: uniforms("rt texture coordinates jobs", UV_BUDGET),
            tile_buf: uniforms("rt texture tiles", AVG_BUDGET),
            stride,
            uv_layout,
            uv_pipeline,
        }
    }

    /// The avg pass's layout entries for the atlas and its tile (bindings 3 and 4).
    pub(super) fn avg_entries() -> [wgpu::BindGroupLayoutEntry; 2] {
        [
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::StorageTexture {
                    access: wgpu::StorageTextureAccess::WriteOnly,
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    view_dimension: wgpu::TextureViewDimension::D2,
                },
                count: None,
            },
            uniform_entry(4),
        ]
    }

    /// Where mesh `id`'s triangles' coordinates are (in triangles), queued for a copy when it
    /// has none yet - at most `UV_BUDGET` a frame; None while it has none.
    pub(super) fn mesh_uvs(
        &mut self,
        device: &wgpu::Device,
        id: MeshId,
        m: &GpuMesh,
        frame: u64,
    ) -> Option<u32> {
        match self.meshes.take_stale(id, m.generation, frame) {
            Ok(Some(at)) => return Some(at as u32),
            Ok(None) => {}
            Err(old) => page_give(&mut self.uv_free, &mut self.uv_top, old.at, old.tris),
        }
        let tris = m.index_bytes / 12;
        let limits = device.limits();
        let max_binding = limits.max_storage_buffer_binding_size;
        if tris == 0
            || self.jobs.len() >= UV_BUDGET
            || m.vertex_buf.size() > max_binding
            || m.index_buf.size() > max_binding
        {
            return None;
        }
        let at = match page_take(&mut self.uv_free, &mut self.uv_top, self.uv_cap, tris) {
            Some(at) => at,
            None => {
                // (grown: what is there is copied over at the next encode)
                let most = max_binding.min(limits.max_buffer_size) / UV_TRI;
                let cap = (self.uv_top + tris).next_power_of_two().min(most);
                if cap <= self.uv_cap {
                    return None;
                }
                let old = std::mem::replace(&mut self.uvs, make_uvs(device, cap));
                self.uvs_old.get_or_insert(old);
                self.uv_cap = cap;
                page_take(&mut self.uv_free, &mut self.uv_top, self.uv_cap, tris)?
            }
        };
        if at + tris > u32::MAX as u64 {
            page_give(&mut self.uv_free, &mut self.uv_top, at, tris);
            return None;
        }
        self.meshes.insert(
            id,
            MeshUv {
                generation: m.generation,
                at,
                tris,
                used: frame,
            },
        );
        self.jobs.push(UvJob {
            vb: m.vertex_buf.clone(),
            ib: m.index_buf.clone(),
            job: [
                m.base_vertex.max(0) as u32,
                m.first_index,
                tris as u32,
                at as u32,
            ],
        });
        Some(at as u32)
    }

    /// Mark a texture's tile slot as used on this frame so LRU eviction keeps it alive.
    #[inline]
    pub(super) fn touch_tile(&mut self, t: usize, frame: u64) {
        self.tile_slots.touch(t, frame);
    }

    /// Allocate or reuse packed atlas tile slots for `wanted` textures, also returning any
    /// previously evicted texture IDs whose recycled slot was just reassigned to a new texture.
    pub(super) fn alloc_tiles(
        &mut self,
        wanted: &[usize],
        frame: u64,
    ) -> (Vec<Option<u32>>, Vec<usize>) {
        self.tile_slots.alloc(wanted, frame, MAX_TILES)
    }

    /// Let the coordinates and atlas tile slots of meshes/textures not traced for a while go,
    /// returning the texture IDs whose `tex_gen` should be reset (evicted tiles plus any
    /// previously unassigned full-atlas fallback textures now that slots are free).
    pub(super) fn retain(&mut self, frame: u64) -> Vec<usize> {
        self.meshes.retain(frame, |e| {
            page_give(&mut self.uv_free, &mut self.uv_top, e.at, e.tris);
        });
        self.tile_slots.retain(frame)
    }

    /// Whether the buffer was made anew since the bind groups were (then they are made again).
    pub(super) fn grown(&self) -> bool {
        self.uvs_old.is_some()
    }

    /// Copy this frame's meshes' coordinates (and what the buffer held, when it grew).
    pub(super) fn encode_uvs(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
    ) {
        if let Some(old) = self.uvs_old.take() {
            encoder.copy_buffer_to_buffer(&old, 0, &self.uvs, 0, old.size().min(self.uvs.size()));
        }
        if self.jobs.is_empty() {
            return;
        }
        let mut bytes = vec![0u8; self.jobs.len() * self.stride as usize];
        for (k, j) in self.jobs.iter().enumerate() {
            let at = k * self.stride as usize;
            bytes[at..at + 16].copy_from_slice(bytemuck::cast_slice(&j.job));
        }
        queue.write_buffer(&self.job_buf, 0, &bytes);
        let groups: Vec<wgpu::BindGroup> = self
            .jobs
            .iter()
            .map(|j| {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("rt texture coordinates"),
                    layout: &self.uv_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: j.vb.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: j.ib.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: self.uvs.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: &self.job_buf,
                                offset: 0,
                                size: wgpu::BufferSize::new(16),
                            }),
                        },
                    ],
                })
            })
            .collect();
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("rt texture coordinates"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.uv_pipeline);
        for (k, (j, bg)) in self.jobs.iter().zip(&groups).enumerate() {
            pass.set_bind_group(0, bg, &[(k as u64 * self.stride) as u32]);
            // (64 triangles a group; rows of 65535 groups for a mesh of more than 4 M)
            let groups = j.job[2].div_ceil(64);
            pass.dispatch_workgroups(groups.min(65535), groups.div_ceil(65535), 1);
        }
        drop(pass);
        self.jobs.clear();
    }

    /// The atlas tall enough for packed tile `slots` (grown: the tiles made so far copied over);
    /// true when it was made anew.
    pub(super) fn ensure_atlas(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        slots: &[Option<u32>],
    ) -> bool {
        let Some(last) = slots.iter().flatten().copied().max() else {
            return false;
        };
        let need = ((last / PER_ROW + 1) * TILE)
            .next_power_of_two()
            .min(ATLAS_W);
        let have = self.atlas.height();
        if need <= have {
            return false;
        }
        let (atlas, view, store) = make_atlas(device, need);
        encoder.copy_texture_to_texture(
            self.atlas.as_image_copy(),
            atlas.as_image_copy(),
            wgpu::Extent3d {
                width: ATLAS_W,
                height: have,
                depth_or_array_layers: 1,
            },
        );
        (self.atlas, self.atlas_view, self.atlas_store) = (atlas, view, store);
        true
    }

    /// Write the tiles' corners of packed `slots` for the texture means (rt_avg.wgsl
    /// `tile`: xy the corner, z 1 where the texture has a tile).
    pub(super) fn write_tiles(&self, queue: &wgpu::Queue, slots: &[Option<u32>]) {
        let mut bytes = vec![0u8; slots.len() * self.stride as usize];
        for (k, &slot) in slots.iter().enumerate() {
            let tile = match slot {
                Some(s) => [
                    (s % PER_ROW * TILE) as f32,
                    (s / PER_ROW * TILE) as f32,
                    1.0,
                    0.0,
                ],
                None => [0.0; 4],
            };
            let at = k * self.stride as usize;
            bytes[at..at + 16].copy_from_slice(bytemuck::cast_slice(&tile));
        }
        if !bytes.is_empty() {
            queue.write_buffer(&self.tile_buf, 0, &bytes);
        }
    }

    /// The texture means' bind group entries for the atlas and the `k`-th tile's uniform.
    pub(super) fn avg_bindings(&self) -> [wgpu::BindGroupEntry<'_>; 2] {
        [
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::TextureView(&self.atlas_store),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &self.tile_buf,
                    offset: 0,
                    size: wgpu::BufferSize::new(16),
                }),
            },
        ]
    }

    pub(super) fn tile_offset(&self, k: usize) -> u32 {
        (k as u64 * self.stride) as u32
    }
}

/// How a material addresses its textures, as rt_reflect.wgsl `tile_texel` takes it.
pub(super) fn address_mode(a: TexAddressing) -> u32 {
    match a {
        TexAddressing::Wrap => 0,
        TexAddressing::Mirror => 1,
        TexAddressing::Clamp => 2,
        TexAddressing::MirrorOnce => 3,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tile_slots_pack_sparse_ids_evict_lru_and_fallback_when_full() {
        let mut slots = TileSlots::new();
        // Sparse texture IDs far past MAX_TILES pack tightly into slots 0..3.
        let (assigned, reassigned) = slots.alloc(&[20_000, 50_000, 99_999], 10, 3);
        assert_eq!(assigned, vec![Some(0), Some(1), Some(2)]);
        assert!(reassigned.is_empty());
        // Existing ID returns its slot; a 4th texture past cap falls back to None (mean color).
        let (assigned, reassigned) = slots.alloc(&[50_000, 100_000], 20, 3);
        assert_eq!(assigned, vec![Some(1), None]);
        assert!(reassigned.is_empty());
        // Touch texture 20_000 later so only 50_000 and 99_999 expire at frame 1220;
        // pending full-atlas fallback texture 100_000 is also returned so its `tex_gen` resets.
        slots.touch(20_000, 500);
        let mut reset = slots.retain(1220);
        reset.sort_unstable();
        assert_eq!(reset, vec![50_000, 99_999, 100_000]);
        // Freed slots are recycled for new textures while active 20_000 keeps slot 0, and
        // both overwritten previous owners are reported so their `tex_avg.tile` gets cleared.
        let (reused, mut reassigned) = slots.alloc(&[20_000, 100_000, 100_001, 100_002], 1221, 3);
        assert_eq!(reused[0], Some(0));
        assert!(matches!(reused[1], Some(1) | Some(2)));
        assert!(matches!(reused[2], Some(1) | Some(2)));
        assert_ne!(reused[1], reused[2]);
        assert_eq!(reused[3], None);
        reassigned.sort_unstable();
        assert_eq!(reassigned, vec![50_000, 99_999]);
    }

    #[test]
    fn full_atlas_fallback_recovers_after_lru_eviction() {
        let mut slots = TileSlots::new();
        let scene_gen = [1u64; 5];
        let mut tex_gen = [0u64; 5];
        let wanted_for = |active: &[usize], tex_gen: &[u64]| -> Vec<usize> {
            active
                .iter()
                .copied()
                .filter(|&t| tex_gen[t] != scene_gen[t])
                .collect()
        };

        // Fill the 2-slot atlas with textures 0 and 1.
        let w = wanted_for(&[0, 1], &tex_gen);
        assert_eq!(w, vec![0, 1]);
        let (assigned, reassigned) = slots.alloc(&w, 10, 2);
        assert_eq!(assigned, vec![Some(0), Some(1)]);
        assert!(reassigned.is_empty());
        for t in w {
            tex_gen[t] = scene_gen[t];
        }

        // Textures 2 and 3 arrive while the atlas is full: both fall back to None (mean colour)
        // and record their generation so they do not re-dispatch every frame while full.
        let w = wanted_for(&[0, 1, 2, 3], &tex_gen);
        assert_eq!(w, vec![2, 3]);
        let (assigned, reassigned) = slots.alloc(&w, 20, 2);
        assert_eq!(assigned, vec![None, None]);
        assert!(reassigned.is_empty());
        for t in w {
            tex_gen[t] = scene_gen[t];
        }

        // While full and before any eviction, neither 2 nor 3 spins in `wanted`, and a no-op
        // retain leaves their generations intact.
        assert!(wanted_for(&[0, 1, 2, 3], &tex_gen).is_empty());
        assert!(slots.retain(240).is_empty());
        assert!(wanted_for(&[0, 1, 2, 3], &tex_gen).is_empty());

        // Keep texture 0 alive and let texture 1 expire at frame 1220 (1 slot freed).
        // Touching pending textures must not disturb their pending state.
        slots.touch(0, 500);
        slots.touch(2, 500);
        slots.touch(3, 500);
        let mut reset = slots.retain(1220);
        reset.sort_unstable();
        assert_eq!(reset, vec![1, 2, 3]);
        for t in reset {
            tex_gen[t] = 0;
        }

        // Texture 2 is promoted into freed slot 1; texture 3 still has no slot so it stays
        // queued as pending without spinning until another slot frees up.
        let w = wanted_for(&[0, 2, 3], &tex_gen);
        assert_eq!(w, vec![2, 3]);
        let (assigned, reassigned) = slots.alloc(&w, 1220, 2);
        assert_eq!(assigned, vec![Some(1), None]);
        assert_eq!(reassigned, vec![1]);
        for t in w {
            tex_gen[t] = scene_gen[t];
        }
        assert!(wanted_for(&[0, 2, 3], &tex_gen).is_empty());

        // Later texture 0 expires at frame 1700 while texture 2 stays active; texture 3 recovers
        // on the next eviction and is promoted into slot 0.
        slots.touch(2, 1600);
        let mut reset = slots.retain(1700);
        reset.sort_unstable();
        assert_eq!(reset, vec![0, 3]);
        for t in reset {
            tex_gen[t] = 0;
        }
        let w = wanted_for(&[2, 3], &tex_gen);
        assert_eq!(w, vec![3]);
        let (assigned, reassigned) = slots.alloc(&w, 1700, 2);
        assert_eq!(assigned, vec![Some(0)]);
        assert_eq!(reassigned, vec![0]);
    }

    #[test]
    fn reassigned_tile_clear_skips_prev_owner_holding_active_slot() {
        let mut slots = TileSlots::new();
        let (a, b, c, d) = (10, 20, 30, 40);
        // Allocate A -> slot 0 and B -> slot 1, then evict both so free list is [(0, A), (1, B)].
        let (assigned, reassigned) = slots.alloc(&[a, b], 10, 4);
        assert_eq!(assigned, vec![Some(0), Some(1)]);
        assert!(reassigned.is_empty());
        let mut evicted = slots.retain(1220);
        evicted.sort_unstable();
        assert_eq!(evicted, vec![a, b]);

        // Batch 1: A reacquires B's former slot (slot 1); B has no active tile so B is cleared.
        let (assigned, reassigned) = slots.alloc(&[a], 1221, 4);
        assert_eq!(assigned, vec![Some(1)]);
        assert_eq!(reassigned, vec![b]);

        // Batch 2: C reuses A's former slot (slot 0); A already owns active slot 1, so A must
        // NOT appear in `reassigned` (otherwise rt.rs would wipe A's active `tex_avg.tile`).
        let (assigned, reassigned) = slots.alloc(&[c], 1222, 4);
        assert_eq!(assigned, vec![Some(0)]);
        assert!(reassigned.is_empty());

        // Same-batch order check: evict C first, then A so `(1, A)` is on top of `free`; then
        // allocate `[D, A]` in one batch so D pops A's old slot before A acquires C's old slot.
        // A ends the batch holding an active slot and must still be omitted from `reassigned`.
        slots.touch(a, 1500);
        assert_eq!(slots.retain(2450), vec![c]);
        assert_eq!(slots.retain(2700), vec![a]);
        let (assigned, reassigned) = slots.alloc(&[d, a], 2701, 4);
        assert_eq!(assigned, vec![Some(1), Some(0)]);
        assert_eq!(reassigned, vec![c]);
    }

    #[test]
    fn mesh_uv_table_deduplicates_active_across_generation_replacements() {
        let mut table = MeshUvTable::new();
        let uv = |generation, at, used| MeshUv {
            generation,
            at,
            tris: 12,
            used,
        };
        table.insert(5, uv(1, 0, 10));
        assert_eq!(table.active, vec![5]);
        assert_eq!(table.take_stale(5, 1, 20).ok(), Some(Some(0)));

        // Replacing generation in-place keeps `active` free of duplicate IDs.
        assert!(table.take_stale(5, 2, 30).is_err());
        table.insert(5, uv(2, 12, 30));
        assert_eq!(table.active, vec![5]);

        // Even if a replacement is deferred (take_stale without immediate insert), a later
        // insert still must not duplicate the `active` entry.
        assert!(table.take_stale(5, 3, 40).is_err());
        assert_eq!(table.active, vec![5]);
        table.insert(5, uv(3, 24, 40));
        assert_eq!(table.active, vec![5]);

        // Eviction removes the single entry and clears tracking so future inserts work cleanly.
        let mut evicted = Vec::new();
        table.retain(1300, |e| evicted.push(e.generation));
        assert_eq!(evicted, vec![3]);
        assert!(table.active.is_empty());
        table.insert(5, uv(4, 36, 1301));
        assert_eq!(table.active, vec![5]);
    }
}
