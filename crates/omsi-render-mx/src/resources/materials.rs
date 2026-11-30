//! Materials: their uniform, maps and bind groups, the many ways the scene adds them, and
//! the bind group a material's textures and parameters make.

use crate::*;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct MaterialUniform {
    pub(crate) color: [f32; 4],
    pub(crate) params: [f32; 4],
    pub(crate) extra: [f32; 4],
    pub(crate) params2: [f32; 4],
    /// rgb: emissive colour; w: an explicitly identified transparent glass layer
    pub(crate) emissive: [f32; 4],
    pub(crate) specular: [f32; 4],
    /// x: `[matl_bumpmap]` factor, y: has a bump map, z/w: noZwrite/noZcheck
    pub(crate) bump: [f32; 4],
    /// The PBR maps beside the diffuse texture (`Scene::pbr_maps`): x has a normal map,
    /// y an occlusion, z a roughness, w a metalness channel.
    pub(crate) pbr: [f32; 4],
    /// x: a screen (`MaterialExtra::screen`); y: 1 `[matl_texadress_border]`, 2
    /// `[matl_texadress_mirroronce]`; z the border colour's rgb packed as r * 65536 + g * 256 + b (bytes), w its alpha.
    pub(crate) flags: [f32; 4],
    /// rgb: the D3D material's ambient colour, which takes the ambient light (C); w: 1 for
    /// a texture that is a season's snow picture (no snow laid over it), 2 the map's water,
    /// -1 a slot without a texture
    pub(crate) ambient: [f32; 4],
    /// `MaterialExtra::sway`: x 1 for foliage the wind moves, y its pivot's and z its top's
    /// height (mesh units), w how much it gives to the wind
    pub(crate) sway: [f32; 4],
    /// Window mask: mesh X/Z origin and inverse size; zero disables it.
    pub(crate) wipe_bounds: [f32; 4],
    /// x: `[matl_glow]` strength (`MaterialExtra::glow`); 0 = the keyword is not there.
    /// y: an LED panel's share of its glow; z: `[matl_emissive]`'s scale
    /// (`EmissionLight::scale`); w free.
    pub(crate) glow: [f32; 4],
    /// The PBR factors (`PbrFactors`): x metalness, y roughness, z the normal map's
    /// strength, w the occlusion map's; each counts only where `base_color.w` says so.
    pub(crate) pbr_factor: [f32; 4],
    /// rgb: `[matl_basecolor]` (linear), the texture's factor; w: bits of what the
    /// material's commands set - 1 the base colour, 2 the metalness, 4 the roughness,
    /// 8 the normal strength, 16 the occlusion strength (0: none, as OMSI's materials).
    pub(crate) base_color: [f32; 4],
    /// `[matl_emissive]` (`EmissionLight`): rgb its colour (linear); w bits - 1 it shines,
    /// 2 its texture is bound in the light map's slot, 4 physical units, 8 the instance's
    /// slot value scales it, 16 that value carries its temperature (0: not emissive).
    pub(crate) emission: [f32; 4],
}

/// A material's own light (openOMSI `[matl_emissive]`, see `omsi_model::Emission`), as the
/// enhanced picture draws it: in HDR, so that it blooms by its brightness and keeps its
/// colour however bright. The plain pictures lay it on as a light map, held at white
/// (09_vanilla.wgsl `own_light`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct EmissionLight {
    /// Its colour (linear rgb): the temperature's where the material gives one.
    pub color: [f32; 3],
    /// How bright: the artist's strength (1 as a lit display), or with `physical` the
    /// luminance in the renderer's radiance units (1 = 10 000 cd/m²).
    pub scale: f32,
    pub physical: bool,
    /// Its texture (`[matl_emissive_texture]`) rides in the light map's slot (a slot with a
    /// light map or a `[matl_glow]` keeps those, and the texture is left out).
    pub textured: bool,
    /// The instance's slot value (`Instance::slot_light`, see `omsi_model::slot_value`)
    /// scales it, 0..1 ...
    pub dimmed: bool,
    /// ... and carries its temperature, whose colour takes the place of `color`.
    pub tinted: bool,
}

impl EmissionLight {
    /// The material uniform's vector (`MaterialUniform::emission`); the light map's slot
    /// holds its texture where `bound`.
    pub(crate) fn uniform(&self, bound: bool) -> [f32; 4] {
        let bit = |set: bool, b: f32| if set { b } else { 0.0 };
        [
            self.color[0].max(0.0),
            self.color[1].max(0.0),
            self.color[2].max(0.0),
            1.0 + bit(self.textured && bound, 2.0)
                + bit(self.physical, 4.0)
                + bit(self.dimmed, 8.0)
                + bit(self.tinted, 16.0),
        ]
    }
}

/// The PBR factors of a material (openOMSI `[matl_basecolor]`, `[matl_metallic]`,
/// `[matl_roughness]`, `[matl_normal_strength]`, `[matl_occlusion_strength]`, and a glTF
/// material's factors): what the enhanced picture takes in place of, or times, a PBR map
/// as glTF does - a factor alone is the value, with a map the map is scaled by it. None of
/// them set: the material is as it was (see docs/PBR.md).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PbrFactors {
    /// The base colour (linear rgb) the texture is multiplied with.
    pub base_color: Option<[f32; 3]>,
    pub metallic: Option<f32>,
    pub roughness: Option<f32>,
    pub normal_strength: Option<f32>,
    pub occlusion_strength: Option<f32>,
}

impl PbrFactors {
    /// The two vectors of the material's uniform (`MaterialUniform::pbr_factor` and
    /// `base_color`).
    pub(crate) fn uniform(&self) -> ([f32; 4], [f32; 4]) {
        let c = self.base_color.unwrap_or([1.0; 3]);
        let bit = |set: bool, b: f32| if set { b } else { 0.0 };
        let flags = bit(self.base_color.is_some(), 1.0)
            + bit(self.metallic.is_some(), 2.0)
            + bit(self.roughness.is_some(), 4.0)
            + bit(self.normal_strength.is_some(), 8.0)
            + bit(self.occlusion_strength.is_some(), 16.0);
        (
            [
                self.metallic.unwrap_or(0.0).clamp(0.0, 1.0),
                self.roughness.unwrap_or(1.0).clamp(0.0, 1.0),
                self.normal_strength.unwrap_or(1.0).max(0.0),
                self.occlusion_strength.unwrap_or(1.0).clamp(0.0, 1.0),
            ],
            [c[0].max(0.0), c[1].max(0.0), c[2].max(0.0), flags],
        )
    }

    /// Whether the material's commands set any of them.
    pub fn any(&self) -> bool {
        *self != PbrFactors::default()
    }
}

/// The maps of a PBR set found beside a diffuse texture (`foo_n.png` and the rest, see
/// `omsi_texture::pbr`): a tangent-space normal map, and occlusion / roughness / metalness
/// packed into the red, green and blue of one texture.
#[derive(Debug, Clone, Copy)]
pub struct PbrMaps {
    pub normal: Option<TextureId>,
    pub orm: Option<TextureId>,
    /// x normal, y occlusion, z roughness, w metalness (1 = present)
    pub flags: [f32; 4],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AlphaMode {
    Opaque,
    Test,
    Blend,
}

/// How a material's textures read outside [0, 1]: Omsi.exe sets the material's
/// `[matl_texadress_*]` mode as ADDRESSU/ADDRESSV of all eight sampler stages (0x7fff70).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TexAddressing {
    /// Repeating, Direct3D's default.
    #[default]
    Wrap,
    /// `[matl_texadress_mirror]`: every other repeat mirrored.
    Mirror,
    /// `[matl_texadress_clamp]`, and `[matl_texadress_border]` (whose colour the shader
    /// puts outside, `MaterialExtra::border`).
    Clamp,
    /// `[matl_texadress_mirroronce]`: mirrored once about 0, then clamped (the shader takes
    /// the coordinates' absolute value under the clamping sampler).
    MirrorOnce,
}

/// What a material's bind group is made of: its textures (slot and generation), the
/// sampler and the uniform values.
/// The immediates of a draw with a material (the scene shader's `mx_mat`): its row in the
/// scene's material table, then its textures' and samplers' places in mX's bindless heap.
/// No bind group per material: a draw sets these and the shader reads the textures as
/// `mx_tex2d[..]`, the values from the table.
pub(crate) const MATERIAL_SLOTS: usize = 12;

/// A material's binding: its row and heap places (`slots`, in the order of the scene shader's
/// `MxMaterial`), and what keeps them valid - the views (their heap places stay theirs while
/// they live) and the row (given back to the table when the last material using it goes).
/// Cheap to clone; equal when it is the same binding.
#[derive(Clone)]
pub(crate) struct MaterialBinding {
    pub(crate) slots: [u32; MATERIAL_SLOTS],
    pub(crate) row: Arc<MaterialRow>,
    _views: Arc<Vec<mx::TextureView>>,
}

impl std::fmt::Debug for MaterialBinding {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "MaterialBinding(row {}, {:?})",
            self.row.index,
            &self.slots[1..]
        )
    }
}

impl PartialEq for MaterialBinding {
    fn eq(&self, o: &Self) -> bool {
        Arc::ptr_eq(&self.row, &o.row) && self.slots == o.slots
    }
}

/// The frame's places in the heap the scene shader reads, after a material's in the
/// immediates (`mx_mat` in the scene shader): set once at the start of every pass and
/// bundle that draws with it (`encode_batches_keyed`).
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct FrameHeap {
    /// the ground albedo picture (`fs_ground`), the white texture without one; in the
    /// puddles' vehicle pass the vehicle reflection's uniform (`vehicle_reflection`)
    pub(crate) ground: u32,
    pub(crate) shadow: u32,
    pub(crate) shadow_far: u32,
    pub(crate) ao: u32,
    pub(crate) probe: u32,
    pub(crate) sky_lut: u32,
    pub(crate) lmap_tex: u32,
    pub(crate) s_shadow: u32,
    pub(crate) s_ao: u32,
    pub(crate) s_lin: u32,
    pub(crate) camera: u32,
    pub(crate) models: u32,
    pub(crate) inst_params: u32,
    pub(crate) draw_list: u32,
    pub(crate) lights: u32,
    pub(crate) grid: u32,
    pub(crate) enh: u32,
    pub(crate) lmap: u32,
    pub(crate) snow_px: u32,
    pub(crate) snow: u32,
    /// the traced global illumination at the picture's size (rt/gi.rs; the black texture
    /// without it)
    pub(crate) gi: u32,
    /// Enhanced's dry map (`passes::precip_map::DRY_RANGE`)
    pub(crate) dry: u32,
}

impl FrameHeap {
    /// Where it lies in the immediates: after the material's slots.
    pub(crate) const OFFSET: u32 = (MATERIAL_SLOTS * 4) as u32;
}

impl MaterialBinding {
    /// The immediates of a draw with it.
    pub(crate) fn immediates(&self) -> &[u8] {
        bytemuck::cast_slice(&self.slots)
    }
}

/// A row of a scene's material table, given back when dropped.
pub(crate) struct MaterialRow {
    pub(crate) index: u32,
    rows: Arc<std::sync::Mutex<MaterialRows>>,
}

impl Drop for MaterialRow {
    fn drop(&mut self) {
        let mut r = self.rows.lock().unwrap_or_else(|e| e.into_inner());
        let frame = r.frame;
        r.retired.push((frame, self.index));
    }
}

/// The rows of a scene's material table: handed out, and taken back a few pictures after the
/// last material using one went (a picture still on the GPU may read it).
#[derive(Default)]
pub(crate) struct MaterialRows {
    next: u32,
    retired: Vec<(u64, u32)>,
    /// Pictures uploaded so far (`Renderer::upload_draw_list`).
    pub(crate) frame: u64,
}

/// Pictures a retired row waits before it is handed out again.
const ROW_REUSE_AFTER: u64 = 4;

impl MaterialRows {
    fn take(&mut self) -> u32 {
        let frame = self.frame;
        if let Some(k) = self
            .retired
            .iter()
            .position(|(at, _)| frame >= at + ROW_REUSE_AFTER)
        {
            return self.retired.swap_remove(k).1;
        }
        self.next += 1;
        self.next - 1
    }
}

/// A scene's material table: every material's `MaterialUniform`, a row of
/// `MATERIAL_ROW_BYTES` each, in one uniform buffer. Its bind group (the scene shader's
/// `@group(1)`) is set once a pass; a draw reads its material's row at its own offset
/// (`RenderPass::set_buffer_offset`). The rows are kept on the CPU too, to fill a larger
/// table when it grows.
///
/// The rows are deliberately *not* buffer views in mX's bindless heap: there is one view
/// per row, the table grows in powers of two, and the device's buffer slots are finite
/// (a few thousand on some drivers). With a large map and many AI vehicle types the
/// table outgrew the heap and making the next table panicked (#4379). A dynamic uniform
/// offset needs no heap slot at all, and keeps the material in constant memory.
pub(crate) struct MaterialTable {
    pub(crate) buffer: mx::Buffer,
    /// `@group(1)`: the table, read at each draw's dynamic offset
    pub(crate) group: mx::BindGroup,
    pub(crate) rows: Arc<std::sync::Mutex<MaterialRows>>,
    pub(crate) stride: u64,
    data: Vec<u8>,
}

/// Minimum row stride of the material table; larger device `min_uniform_buffer_offset_alignment`
/// values round up from this via `MaterialTable::row_stride_for`.
pub(crate) const MATERIAL_ROW_BYTES: u64 = 256;

impl MaterialTable {
    pub(crate) fn row_stride_for(min_alignment: u64) -> u64 {
        let min_bytes = (std::mem::size_of::<MaterialUniform>() as u64).max(MATERIAL_ROW_BYTES);
        let align = min_alignment.max(1);
        min_bytes.div_ceil(align) * align
    }

    pub(crate) fn new(device: &mx::Device, rows: u64) -> MaterialTable {
        let stride =
            Self::row_stride_for(device.limits().min_uniform_buffer_offset_alignment as u64);
        assert!(std::mem::size_of::<MaterialUniform>() as u64 <= stride);
        let (buffer, group) = Self::make(device, rows * stride, stride);
        MaterialTable {
            buffer,
            group,
            rows: Default::default(),
            stride,
            data: Vec::new(),
        }
    }

    fn make(device: &mx::Device, size: u64, stride: u64) -> (mx::Buffer, mx::BindGroup) {
        let buffer = device
            .create_buffer(&mx::BufferDescriptor {
                label: Some("material table"),
                size,
                usage: mx::BufferUsages::UNIFORM | mx::BufferUsages::COPY_DST,
            })
            .expect("mX: a buffer");
        let group = device.create_bind_group(&mx::BindGroupDescriptor {
            label: Some("materials"),
            entries: &[mx::BindGroupEntry {
                binding: 2,
                resource: mx::BindingResource::Buffer(mx::BufferBinding {
                    buffer: &buffer,
                    offset: 0,
                    size: Some(stride),
                }),
            }],
        });
        (buffer, group)
    }

    /// A draw's immediates with `binding`: the material's textures' and samplers' places
    /// in the heap. The material's own values come from `@group(1)` at the row's dynamic
    /// offset (slot 0 is kept as the row for the draw's state tracking).
    pub(crate) fn immediates(&self, binding: &MaterialBinding) -> [u32; MATERIAL_SLOTS] {
        binding.slots
    }

    /// A row for a new material.
    pub(crate) fn take_row(&self) -> Arc<MaterialRow> {
        let index = self.rows.lock().unwrap_or_else(|e| e.into_inner()).take();
        Arc::new(MaterialRow {
            index,
            rows: self.rows.clone(),
        })
    }

    /// Where row `row` starts (the draw's `set_buffer_offset`).
    pub(crate) fn offset(&self, row: u32) -> u64 {
        row as u64 * self.stride
    }

    /// Write `uniform` at `row`, growing the table (true: it is a new buffer and bind group).
    pub(crate) fn write(
        &mut self,
        device: &mx::Device,
        queue: &mx::Queue,
        row: u32,
        uniform: &MaterialUniform,
    ) -> bool {
        let at = self.offset(row) as usize;
        let stride = self.stride as usize;
        let bytes = bytemuck::bytes_of(uniform);
        if self.data.len() < at + stride {
            self.data.resize(at + stride, 0);
        }
        self.data[at..at + bytes.len()].copy_from_slice(bytes);
        if self.data.len() as u64 > self.buffer.size() {
            (self.buffer, self.group) = Self::make(
                device,
                (self.data.len() as u64 * 2).max(1 << 18),
                self.stride,
            );
            queue
                .write_buffer(&self.buffer, 0, &self.data)
                .expect("mX: a queue write");
            return true;
        }
        queue
            .write_buffer(&self.buffer, at as u64, bytes)
            .expect("mX: a queue write");
        false
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) struct BindKey {
    pub(crate) textures: [(usize, u64); 7],
    pub(crate) address: TexAddressing,
    // 16 vec4: the MaterialUniform's own fields (see the count in
    // `shaders_validate_and_match_the_uniforms`)
    pub(crate) uniform: [u32; 64],
}

pub struct Material {
    pub texture: Option<TextureId>,
    pub alpha: AlphaMode,
    pub color: [f32; 4],
    pub unlit: bool,
    /// `[matl_noZwrite]`: a blended surface (glass, rain film, dirt) that must not write
    /// depth, or everything blended behind it is thrown away - which is what punched holes
    /// into the world seen through a window or a mirror.
    pub no_z_write: bool,
    /// See [`MaterialExtra::writes_depth`].
    pub writes_depth: bool,
    /// `[matl_noZcheck]`: a decal drawn over the surface it lies on - blended, without
    /// depth write, with the surfaces' depth bias (see the blended draw items).
    pub no_z_check: bool,
    /// `[matl_Zbias]`: a positive bias pulls a decal in front of the coplanar surface
    /// under it (drawn with the depth bias of the road surfaces).
    pub z_bias: i32,
    pub nightmap: Option<TextureId>,
    pub lightmap: Option<TextureId>,
    pub envmap: Option<(TextureId, f32)>,
    /// `[matl_envmap_mask]`: the reflection mask is this texture's alpha instead of the
    /// diffuse texture's.
    pub env_mask: Option<TextureId>,
    /// `[matl_bumpmap]` height map and factor.
    pub bump: Option<(TextureId, f32)>,
    pub emissive: [f32; 3],
    /// `[matl_transmap]` (texture, its alpha channel is used).
    pub transmap: Option<(TextureId, bool)>,
    /// Its textures' addressing (`[matl_texadress_*]`).
    pub(crate) address: TexAddressing,
    /// Keep the exact material parameters so a CTC texture swap can change only the diffuse
    /// map without losing map lighting, moisture, screen, or other renderer flags.
    pub(crate) uniform: MaterialUniform,
    /// Its row in the material table and its textures' places in the heap.
    pub(crate) binding: MaterialBinding,
    /// Materials that draw alike (same textures, sampler and values) share this number.
    pub(crate) look: u32,
}

impl Material {
    /// Whether the material samples texture `id`.
    pub fn uses_texture(&self, id: TextureId) -> bool {
        self.texture == Some(id)
            || self.nightmap == Some(id)
            || self.lightmap == Some(id)
            || self.envmap.map(|e| e.0) == Some(id)
            || self.transmap.map(|t| t.0) == Some(id)
            || self.env_mask == Some(id)
            || self.bump.map(|b| b.0) == Some(id)
    }

    /// `[matl_transmap]` was given, its file there or not (the shader's
    /// `has_transmap_declared`).
    pub fn transmap_declared(&self) -> bool {
        (self.uniform.params2[3] + 0.5) as u32 & 2 != 0
    }
}

/// The material manager's settings beyond the maps of `add_material_all`: depth handling,
/// the reflection mask and the o3d material's specular term.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MaterialExtra {
    /// `[matl_envmap_mask]`
    pub env_mask: Option<TextureId>,
    /// `[matl_noZwrite]`
    pub no_z_write: bool,
    /// A slot `no_z_write` marks as a see-through layer (a pane, a dirt film, a sticker
    /// on a window - for the glass shading and the shadow map) that the model.cfg does not
    /// give `[matl_noZwrite]`: Omsi.exe draws it with its depth written (0x7fd6c4 sets
    /// ZWRITEENABLE from that flag alone), and so is it drawn here. Stacked panes of a
    /// door or a window then hide each other in model order as in the original, instead
    /// of all being blended over each other whichever is in front (#211).
    pub writes_depth: bool,
    /// `[matl_noZcheck]`
    pub no_z_check: bool,
    /// `[matl_Zbias]`
    pub z_bias: i32,
    /// The D3D material's ambient colour, its share of the ambient light (C); None: the
    /// diffuse colour's.
    pub ambient: Option<[f32; 3]>,
    /// Specular colour (rgb) and power (w) of the D3D material; black = no highlight.
    pub specular: [f32; 4],
    /// `[matl_bumpmap]`: a height map (in its alpha, `Image::bump_height_map`) whose slope
    /// shifts the `[matl_envmap]` lookup, times the factor.
    pub bump: Option<(TextureId, f32)>,
    /// A named transparent window layer. This is separate from envmap/transmap because
    /// stock and add-on buses often use a plain alpha-blended window texture.
    pub glass: bool,
    /// The night map is switched by something other than the time of day - a `[matl_item]`'s
    /// variable, a vehicle mesh's `[visible]`: it glows by day as well (warning lamps,
    /// dashboard displays), not only at night.
    pub night_switched: bool,
    /// A blended lamp with a completely clear diffuse placeholder takes its coverage
    /// from the active night texture. The unpowered material keeps its own alpha.
    pub night_alpha: bool,
    /// A display's text (`[useTextTexture]`): in the enhanced picture it glows a little
    /// by itself, as a lit matrix does, instead of taking only the light that reaches it
    /// under the bus's front overhang, where it was hardly readable by day.
    pub display: bool,
    /// A screen the bus draws itself - a `[useTextTexture]` or `[useScriptTexture]` slot:
    /// the IBIS, the matrix displays, the dashboard's LCDs. The enhanced picture's glow
    /// and FXAA leave it alone (see `MASK_FORMAT`): FXAA took half the contrast out of
    /// their letters and they read as blurred.
    /// Its mask remains identifiable through a clear pane so it cannot be blurred as mist.
    pub screen: bool,
    /// An LED matrix - a display whose lit dots are the `\S:n` script texture's
    /// (`[matl_transmap]`), the Krueger and K++ destination panels: the dots are the
    /// panel's own light, so the enhanced picture lets them burn in HDR and blooms them
    /// (the glow's source keeps them, where the other screens are left out of it -
    /// something no Direct3D 9 without shaders of its own could do). `MASK_FORMAT`'s g.
    /// (Only a panel whose `[matl_lightmap]` is white all over: a flipdot carries the same
    /// mask, but its light map is a picture of the lamps over it, and it does not glow.)
    pub led: bool,
    /// An LED panel drawn by a page (`[useHtmlTexture]`): a destination sign, made to be read
    /// from the street, so it keeps its brightness at night even where it sits in the cab
    /// (behind a coach's windscreen) - the cab's dimming at night is for the dashboard's LCDs.
    pub led_sign: bool,
    /// The film of water on a window (`[alphascale] Rain_Window_…`): drawn as drops that sit,
    /// gather and run down the glass instead of the texture sliding down as a whole.
    pub rain_film: bool,
    /// The map's water (`texture/water.tga`): Enhanced draws it as water - a smooth surface
    /// mirroring the sky more the flatter it is seen, rippled by small waves.
    pub water: bool,
    /// `[nomaplighting]`: the map's lamps (`[maplight]`) do not light it - a street lamp
    /// is not lit by its own light.
    pub no_map_lights: bool,
    /// A `[tree]`'s leaf cards: the vanilla picture leaves the map's lamps off them, as
    /// OMSI 2 shows a tree standing right under a street lamp dark; Vanilla+ and Enhanced
    /// still light them.
    pub tree: bool,
    /// 1 when the texture's `.cfg` sidecar carries `[moisture]`/`[puddles]`: the road of a
    /// junction or crossing object gets wet and collects puddles like a spline's.
    pub moisture: f32,
    /// `[matl_transmap]` was given, whether or not its file is there: Omsi.exe raises the
    /// material's transmap flag before it reads the name (0x7fbbf4), and with it the
    /// `[matl_envmap]` reflection goes by the texture's alpha instead of the factor.
    pub transmap_declared: bool,
    /// `[matl_texadress_border]`: its colour (RGBA, 0..1). Where the (scrolled) texture
    /// coordinates leave [0, 1] the diffuse texture reads this colour instead of its edge,
    /// as Direct3D's border addressing does: a roller blind's band that has scrolled away
    /// vanishes in a transparent border.
    pub border: Option<[f32; 4]>,
    /// An opaque, sphere-mapped part of a vehicle that is not its body (a handrail, a
    /// bumper, a wheel trim): the enhanced picture may make it metal by its `[matl_envmap]`
    /// factor alone, as the vanilla one shows the sphere map on it - chrome read as a
    /// faint clear coat there. A body needs a mask of its own for that (a Golf's bonnet).
    pub metal_ok: bool,
    /// A body - a person's skin, clothes and hair - whose cut-out alpha is no foliage: the
    /// enhanced picture lights it by its normals, not as leaves lit from every side and
    /// glowing with the sun through them (people shone in the sun).
    pub solid: bool,
    /// A blended slot that also keeps Omsi.exe's alpha test: `[matl_alpha] 1` sets
    /// ALPHATESTENABLE with ALPHAREF 0x80 and leaves ALPHABLENDENABLE as the draw before
    /// left it (0x7ffd6c), so a livery's tinted window glass (alpha 129 to 254) is blended
    /// and its clear glass (128 and less) cut away. Drawn solid, the tinted panes were black
    /// (#2609, #2624); blended without the cut, the clear glass was a grey film.
    pub alpha_cut: bool,
    /// Windy trees: foliage the wind moves - the height (mesh units) of the pivot where the
    /// crown leaves the trunk (nothing below it moves), of the crown's top, and how much the
    /// tree gives to the wind (1 a broadleaf). `None`: not foliage.
    pub sway: Option<[f32; 3]>,
    /// `[matl_glow] <texture> <value>` (an openOMSI extension): the material is its own
    /// light. The named picture - a greyscale mask of how much shines where - is bound in
    /// the light map's slot (the shaders sample it as `t_light`) and the light is the
    /// material's own colour; this is its strength in the shader's terms (the .cfg value
    /// x0.25, the LED panels' `Lighting::led_glow` scale; 0 = the keyword is not there).
    /// The enhanced picture draws it as an emission like an LED panel's dots; its halo comes
    /// from its brightness as any light's does. `params2.x` is left off, so the plain
    /// pictures do not take the mask for a light map: they add the glow themselves
    /// (09_vanilla.wgsl `own_light`).
    pub glow: f32,
    /// `[led_glow_effect]` (an openOMSI extension): the share (0..1) of the `Led glow`
    /// setting an LED panel's dots burn with; `None` the whole of it. With the keyword
    /// the modeller has said whether the slot is an LED panel at all (`led` follows it),
    /// so this is only read where `led` is set.
    pub led_glow: Option<f32>,
    /// The PBR factors of the slot (openOMSI, see `PbrFactors`); the enhanced picture alone
    /// draws them.
    pub pbr: PbrFactors,
    /// `[matl_emissive]` (openOMSI, see `EmissionLight`); None: the slot gives off no light
    /// of its own beyond OMSI's.
    pub emission: Option<EmissionLight>,
    /// `[matl_nodirt]` (openOMSI): the slot takes none of the road dirt (`params2.w` bit 32,
    /// see enhanced/04_shade.wgsl).
    pub no_dirt: bool,
}

/// The textures a material's bind group samples.
#[derive(Clone, Copy)]
pub(crate) struct MaterialMaps {
    pub(crate) texture: Option<TextureId>,
    pub(crate) transmap: Option<(TextureId, bool)>,
    pub(crate) nightmap: Option<TextureId>,
    pub(crate) lightmap: Option<TextureId>,
    pub(crate) envmap: Option<(TextureId, f32)>,
    pub(crate) env_mask: Option<TextureId>,
    pub(crate) bump: Option<(TextureId, f32)>,
    pub(crate) pbr: Option<PbrMaps>,
}

impl Renderer {
    /// `[matl_noZwrite]` for a material that is already in the scene.
    pub fn set_no_z_write(&self, scene: &mut Scene, id: MaterialId, on: bool) {
        if let Some(m) = scene.materials.get_mut(id) {
            m.no_z_write = on;
        }
    }

    pub fn add_material(
        &self,
        scene: &mut Scene,
        texture: Option<TextureId>,
        alpha: AlphaMode,
        color: [f32; 4],
        unlit: bool,
    ) -> MaterialId {
        self.add_material_ex(scene, texture, alpha, color, unlit, None)
    }

    /// Material with an optional transparency map `(texture, use_alpha_channel)`.
    pub fn add_material_ex(
        &self,
        scene: &mut Scene,
        texture: Option<TextureId>,
        alpha: AlphaMode,
        color: [f32; 4],
        unlit: bool,
        transmap: Option<(TextureId, bool)>,
    ) -> MaterialId {
        self.add_material_full(
            scene, texture, alpha, color, unlit, transmap, None, None, None, None, [0.0; 3],
        )
    }

    /// Material with transparency map and `[matl_nightmap]` self-illumination texture.
    pub fn add_material_night(
        &self,
        scene: &mut Scene,
        texture: Option<TextureId>,
        alpha: AlphaMode,
        color: [f32; 4],
        unlit: bool,
        transmap: Option<(TextureId, bool)>,
        nightmap: Option<TextureId>,
    ) -> MaterialId {
        self.add_material_full(
            scene, texture, alpha, color, unlit, transmap, None, nightmap, None, None, [0.0; 3],
        )
    }

    /// Material with a `[matl_lightmap]` texture whose strength comes from the per-slot
    /// instance value (illuminated displays).
    pub fn add_material_lit(
        &self,
        scene: &mut Scene,
        texture: Option<TextureId>,
        alpha: AlphaMode,
        color: [f32; 4],
        unlit: bool,
        transmap: Option<(TextureId, bool)>,
        nightmap: Option<TextureId>,
        lightmap: Option<TextureId>,
    ) -> MaterialId {
        self.add_material_full(
            scene, texture, alpha, color, unlit, transmap, None, nightmap, lightmap, None, [0.0; 3],
        )
    }

    /// Full vehicle material: also a `[matl_envmap]` sphere map with its strength factor
    /// (masked by the diffuse alpha channel like the original).
    pub fn add_material_env(
        &self,
        scene: &mut Scene,
        texture: Option<TextureId>,
        alpha: AlphaMode,
        color: [f32; 4],
        unlit: bool,
        transmap: Option<(TextureId, bool)>,
        nightmap: Option<TextureId>,
        lightmap: Option<TextureId>,
        envmap: Option<(TextureId, f32)>,
    ) -> MaterialId {
        self.add_material_full(
            scene, texture, alpha, color, unlit, transmap, None, nightmap, lightmap, envmap,
            [0.0; 3],
        )
    }

    /// Like `add_material_env` with an emissive colour (`[matl_allcolor]`).
    pub fn add_material_all(
        &self,
        scene: &mut Scene,
        texture: Option<TextureId>,
        alpha: AlphaMode,
        color: [f32; 4],
        unlit: bool,
        transmap: Option<(TextureId, bool)>,
        nightmap: Option<TextureId>,
        lightmap: Option<TextureId>,
        envmap: Option<(TextureId, f32)>,
        emissive: [f32; 3],
    ) -> MaterialId {
        self.add_material_full(
            scene, texture, alpha, color, unlit, transmap, None, nightmap, lightmap, envmap,
            emissive,
        )
    }

    /// Like `add_material_all` with the rest of the material manager's settings
    /// (reflection mask, depth handling, specular term).
    #[allow(clippy::too_many_arguments)]
    pub fn add_material_extra(
        &self,
        scene: &mut Scene,
        texture: Option<TextureId>,
        alpha: AlphaMode,
        color: [f32; 4],
        unlit: bool,
        transmap: Option<(TextureId, bool)>,
        nightmap: Option<TextureId>,
        lightmap: Option<TextureId>,
        envmap: Option<(TextureId, f32)>,
        emissive: [f32; 3],
        extra: MaterialExtra,
    ) -> MaterialId {
        self.add_material_inner(
            scene,
            texture,
            alpha,
            color,
            unlit,
            transmap,
            None,
            nightmap,
            lightmap,
            envmap,
            emissive,
            extra.moisture,
            extra,
        )
    }

    /// Swap the material of one slot of an instance (material variants).
    pub fn set_material(
        &self,
        scene: &mut Scene,
        instance: usize,
        slot: usize,
        material: MaterialId,
    ) {
        if let Some(m) = scene.instances[instance].materials.get_mut(slot) {
            *m = material;
            scene.update_active_film(instance);
        }
    }

    /// Make a copy of a material with a different diffuse texture. Used by scenery CTC and
    /// `[texchanges]` selectors: the slot's alpha, lighting, reflection, and depth settings
    /// stay as they were, while the replacement texture may bring its own PBR maps.
    pub fn add_material_retextured(
        &self,
        scene: &mut Scene,
        base: MaterialId,
        texture: Option<TextureId>,
    ) -> Option<MaterialId> {
        self.copy_material(scene, base, texture, None)
    }

    /// A vehicle's precipitation layer with wetness and collector-drop maps.
    /// Reuses the transmap binding without changing the layer's authored texture alpha.
    pub fn add_window_wetness_material(
        &self,
        scene: &mut Scene,
        base: MaterialId,
        mask: TextureId,
        drops: TextureId,
        bounds: [f32; 4],
        snow: bool,
    ) -> Option<MaterialId> {
        let texture = scene.materials.get(base)?.texture;
        // The shader reads the inverse pane height only as a magnitude (`abs(wipe_bounds.zw)`),
        // so its sign is free: negative marks the variant that shows settled snow, which
        // the shader draws itself from the mask (`glass_snow_with`) instead of water drops.
        let mut bounds = bounds;
        bounds[3] = if snow {
            -bounds[3].abs()
        } else {
            bounds[3].abs()
        };
        self.copy_material(scene, base, texture, Some((Some((mask, drops)), bounds)))
    }

    /// The snow variant of a rain film's layer on a pane without a wiper mask of its own (a
    /// door, an opening window, a side window away from the wipers): the pane of glass that
    /// shows settled snow while it snows, as `add_window_wetness_material`'s snow variant
    /// does, its cover the layer's own wetness (`window_wetness` without a mask). Without it
    /// such a pane kept drawing the rain film's water drops in a snowfall.
    pub fn add_window_snow_material(
        &self,
        scene: &mut Scene,
        base: MaterialId,
    ) -> Option<MaterialId> {
        let texture = scene.materials.get(base)?.texture;
        // (no mask: `wipe_bounds.z` 0, the vertex stage lays no `wipe_uv`; `w` below zero
        // marks the snow variant, `is_snow_pane`)
        self.copy_material(scene, base, texture, Some((None, [0.0, 0.0, 0.0, -1.0])))
    }

    pub(crate) fn copy_material(
        &self,
        scene: &mut Scene,
        base: MaterialId,
        texture: Option<TextureId>,
        wetness: Option<(Option<(TextureId, TextureId)>, [f32; 4])>,
    ) -> Option<MaterialId> {
        let (
            alpha,
            color,
            unlit,
            no_z_write,
            writes_depth,
            no_z_check,
            z_bias,
            nightmap,
            lightmap,
            envmap,
            env_mask,
            mut bump,
            emissive,
            mut transmap,
            address,
            mut uniform,
        ) = {
            let src = scene.materials.get(base)?;
            (
                src.alpha,
                src.color,
                src.unlit,
                src.no_z_write,
                src.writes_depth,
                src.no_z_check,
                src.z_bias,
                src.nightmap,
                src.lightmap,
                src.envmap,
                src.env_mask,
                src.bump,
                src.emissive,
                src.transmap,
                src.address,
                src.uniform,
            )
        };
        if let Some((maps, bounds)) = wetness {
            if let Some((mask, drops)) = maps {
                transmap = Some((mask, true));
                bump = Some((drops, 0.0));
                uniform.params[2] = 0.0;
            }
            uniform.wipe_bounds = bounds;
            // the snow variant is a pane of glass, not the film of water (`emissive.w` 2)
            if bounds[3] < 0.0 && uniform.emissive[3] > 1.5 {
                uniform.emissive[3] = 1.0;
            }
        }
        uniform.pbr = texture
            .and_then(|id| scene.pbr_maps.get(&id))
            .map(|maps| maps.flags)
            .unwrap_or([0.0; 4]);
        if uniform.ambient[3] < 1.5 {
            uniform.ambient[3] = if texture.is_none() {
                -1.0
            } else {
                snow_texture_flag(scene, texture)
            };
        }
        let slot = |t: Option<TextureId>| {
            t.and_then(|t| scene.textures.get(t).map(|g| (t, g.generation)))
                .unwrap_or((usize::MAX, 0))
        };
        let key = BindKey {
            textures: [
                slot(texture),
                slot(transmap.map(|t| t.0)),
                slot(nightmap),
                slot(lightmap),
                slot(envmap.map(|e| e.0)),
                slot(env_mask),
                slot(bump.map(|b| b.0)),
            ],
            address,
            uniform: bytemuck::cast(uniform),
        };
        let look = scene.look(&key);
        let binding = match scene.bind_groups.get(&key) {
            Some(b) => b.clone(),
            None => {
                let row = scene.material_table.take_row();
                if scene
                    .material_table
                    .write(&self.device, &self.queue, row.index, &uniform)
                {
                    // (a larger table is a new bind group: the kept render bundles hold the old
                    // one, and are recorded again with the camera group made anew)
                    scene.camera_heaps = None;
                }
                let binding = self.material_binding(
                    &scene.textures,
                    MaterialMaps {
                        texture,
                        transmap,
                        nightmap,
                        lightmap,
                        envmap,
                        env_mask,
                        bump,
                        pbr: texture.and_then(|id| scene.pbr_maps.get(&id)).copied(),
                    },
                    address,
                    row,
                );
                scene.bind_groups.insert(key, binding.clone());
                binding
            }
        };
        scene.materials.push(Material {
            texture,
            alpha,
            color,
            unlit,
            no_z_write,
            writes_depth,
            no_z_check,
            z_bias,
            nightmap,
            lightmap,
            envmap,
            env_mask,
            bump,
            emissive,
            transmap,
            address,
            uniform,
            binding,
            look,
        });
        Some(scene.materials.len() - 1)
    }

    /// Terrain material: uv is tile space, the ground texture repeats `repeats` times per
    /// tile, its detail texture `detail` times, and the optional mask (alpha 0 = cut) is
    /// sampled in tile space.
    /// `nightmap`: the tile's `.map.LM.bmp` (street lamp light pools), added at night.
    /// `moisture`: 1 when this layer's `<texture>.cfg` sidecar carries `[moisture]` or
    /// `[puddles]` (the map's base ground layer wets in the rain just like a painted one).
    #[allow(clippy::too_many_arguments)]
    pub fn add_terrain_material(
        &self,
        scene: &mut Scene,
        texture: Option<TextureId>,
        mask: Option<TextureId>,
        detail: Option<(TextureId, f32)>,
        repeats: f32,
        nightmap: Option<TextureId>,
        moisture: f32,
    ) -> MaterialId {
        self.add_material_wet(
            scene,
            texture,
            if mask.is_some() {
                AlphaMode::Test
            } else {
                AlphaMode::Opaque
            },
            [1.0; 4],
            false,
            mask.map(|m| (m, true)),
            Some((detail.map(|d| d.1).unwrap_or(0.0), repeats)),
            nightmap,
            detail.map(|d| d.0),
            None,
            [0.0; 3],
            moisture,
        )
    }

    /// A painted ground layer: the tile mesh drawn again with one of the map's other
    /// `[groundtex]` textures, blended in wherever the layer's painting mask (the alpha
    /// DDS the editor's brush writes to `texture/map/tile_x_y.map.<n>.dds`) says so.
    #[allow(clippy::too_many_arguments)]
    pub fn add_terrain_layer_material(
        &self,
        scene: &mut Scene,
        texture: Option<TextureId>,
        mask: TextureId,
        detail: Option<(TextureId, f32)>,
        repeats: f32,
        nightmap: Option<TextureId>,
        moisture: f32,
    ) -> MaterialId {
        // The brush mask includes fully transparent road cutouts. Those fragments must
        // never write biased terrain depth over the splines drawn in the next phase:
        // they contribute no colour, but would reject the road and expose the sky.
        // The C++ handler likewise draws painted terrain with depth writes disabled.
        self.add_material_inner(
            scene,
            texture,
            AlphaMode::Blend,
            [1.0; 4],
            false,
            Some((mask, true)),
            Some((detail.map(|d| d.1).unwrap_or(0.0), repeats)),
            nightmap,
            detail.map(|d| d.0),
            None,
            [0.0; 3],
            moisture,
            MaterialExtra {
                no_z_write: true,
                ..MaterialExtra::default()
            },
        )
    }

    pub(crate) fn add_material_full(
        &self,
        scene: &mut Scene,
        texture: Option<TextureId>,
        alpha: AlphaMode,
        color: [f32; 4],
        unlit: bool,
        transmap: Option<(TextureId, bool)>,
        terrain: Option<(f32, f32)>,
        nightmap: Option<TextureId>,
        lightmap: Option<TextureId>,
        envmap: Option<(TextureId, f32)>,
        emissive: [f32; 3],
    ) -> MaterialId {
        self.add_material_wet(
            scene, texture, alpha, color, unlit, transmap, terrain, nightmap, lightmap, envmap,
            emissive, 0.0,
        )
    }

    /// `moisture`: 1 when the `<texture>.cfg` sidecar marks this surface as one that
    /// darkens and starts to mirror the sky while the rain is on it.
    #[allow(clippy::too_many_arguments)]
    pub fn add_material_wet(
        &self,
        scene: &mut Scene,
        texture: Option<TextureId>,
        alpha: AlphaMode,
        color: [f32; 4],
        unlit: bool,
        transmap: Option<(TextureId, bool)>,
        terrain: Option<(f32, f32)>,
        nightmap: Option<TextureId>,
        lightmap: Option<TextureId>,
        envmap: Option<(TextureId, f32)>,
        emissive: [f32; 3],
        moisture: f32,
    ) -> MaterialId {
        self.add_material_inner(
            scene,
            texture,
            alpha,
            color,
            unlit,
            transmap,
            terrain,
            nightmap,
            lightmap,
            envmap,
            emissive,
            moisture,
            MaterialExtra::default(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn add_material_inner(
        &self,
        scene: &mut Scene,
        texture: Option<TextureId>,
        alpha: AlphaMode,
        color: [f32; 4],
        unlit: bool,
        transmap: Option<(TextureId, bool)>,
        terrain: Option<(f32, f32)>,
        nightmap: Option<TextureId>,
        lightmap: Option<TextureId>,
        envmap: Option<(TextureId, f32)>,
        emissive: [f32; 3],
        moisture: f32,
        extra: MaterialExtra,
    ) -> MaterialId {
        // (the reflection maps switched off: as a material without one)
        let envmap = envmap.filter(|_| self.options.reflections);
        // the mask and the bump map only ever change the reflection
        let env_mask = extra.env_mask.filter(|_| envmap.is_some());
        let bump = extra.bump.filter(|_| envmap.is_some());
        // a rain film's reflection slot holds the picture behind the glass: its drops show
        // the street through themselves, bent and upside down, as real drops do
        let envmap = if extra.rain_film {
            Some((self.glass_slot(scene), 0.0))
        } else {
            envmap
        };
        let address = self.address_next.replace(TexAddressing::Wrap);
        let lm_mapped = self.light_map_next.replace(false);
        let mode = match alpha {
            AlphaMode::Opaque => 0.0,
            AlphaMode::Test => 1.0,
            AlphaMode::Blend if extra.alpha_cut => 3.0,
            AlphaMode::Blend => 2.0,
        };
        // a mirror's glass shows a picture this renderer drew (`add_render_texture`): the
        // enhanced shader must not brighten it as it does a display (see enhanced.wgsl)
        let mirror = unlit
            && texture
                .and_then(|t| scene.textures.get(t))
                .is_some_and(|t| {
                    t.texture
                        .usage()
                        .contains(mx::TextureUsages::RENDER_ATTACHMENT)
                });
        let uniform = MaterialUniform {
            wipe_bounds: [0.0; 4],
            color,
            params: [
                mode,
                // 1 unlit (0.9 a mirror's own picture); 0.25 lit by everything but the map's
                // lamps; 0.15 a tree, not lit by the map's lamps in the vanilla picture
                if mirror {
                    0.9
                } else if unlit {
                    1.0
                } else if lm_mapped {
                    0.35
                } else if extra.no_map_lights {
                    0.25
                } else if extra.tree {
                    0.15
                } else {
                    0.0
                },
                // a [matl_transmap] whose file is missing still takes the alpha stage: Omsi.exe
                // sets a NULL texture there, which D3D9 samples as alpha 1, so the slot is as
                // opaque as its transmap says - not as see-through as the diffuse texture's
                // alpha, a reflection mask on car bodies (traffic half transparent)
                if transmap.is_some() || extra.transmap_declared {
                    1.0
                } else {
                    0.0
                },
                if transmap.map(|t| t.1).unwrap_or(false) {
                    1.0
                } else {
                    0.0
                },
            ],
            extra: [
                if terrain.is_some() { 1.0 } else { 0.0 },
                terrain.map(|t| t.0).unwrap_or(1.0),
                terrain.map(|t| t.1).unwrap_or(1.0),
                match (nightmap.is_some(), extra.night_switched) {
                    (false, _) => 0.0,
                    (true, false) => 1.0,
                    (true, true) => 2.0,
                },
            ],
            params2: [
                // ([matl_glow]'s mask rides in the light map's slot, but the material is
                // not a light-mapped one: `params2.x` stays off - both pictures draw the glow
                // from `glow` instead, see `MaterialExtra::glow`)
                // (nor is one whose emission texture rides there, `EmissionLight::textured`)
                if lightmap.is_some()
                    && extra.glow <= 0.0
                    && !extra.emission.is_some_and(|e| e.textured)
                {
                    1.0
                } else {
                    0.0
                },
                envmap.map(|e| e.1).unwrap_or(0.0),
                moisture,
                // bit 1: a [matl_envmap_mask]; bit 2: a [matl_transmap]; bit 4: a vehicle's
                // part that may be metal; bit 8: a body, never foliage; bit 16: the active
                // night texture supplies a clear vehicle material's coverage; bit 32: no road
                // dirt (`[matl_nodirt]`)
                (if env_mask.is_some() { 1.0 } else { 0.0 })
                    + if extra.transmap_declared || transmap.is_some() {
                        2.0
                    } else {
                        0.0
                    }
                    + if extra.metal_ok { 4.0 } else { 0.0 }
                    + if extra.solid { 8.0 } else { 0.0 }
                    + if extra.no_dirt { 32.0 } else { 0.0 }
                    + if extra.night_alpha
                        && alpha == AlphaMode::Blend
                        && nightmap.is_some()
                        && !extra.transmap_declared
                        && transmap.is_none()
                    {
                        16.0
                    } else {
                        0.0
                    },
            ],
            emissive: [
                emissive[0],
                emissive[1],
                emissive[2],
                if extra.rain_film {
                    2.0
                } else if extra.glass {
                    1.0
                } else if extra.led && extra.led_sign {
                    -3.0
                } else if extra.led {
                    -2.0
                } else if extra.display {
                    -1.0
                } else {
                    0.0
                },
            ],
            specular: extra.specular,
            bump: [
                bump.map(|b| b.1).unwrap_or(0.0),
                if bump.is_some() { 1.0 } else { 0.0 },
                if extra.no_z_write { 1.0 } else { 0.0 },
                if extra.no_z_check { 1.0 } else { 0.0 },
            ],
            pbr: texture
                .and_then(|t| scene.pbr_maps.get(&t))
                .map(|m| m.flags)
                .unwrap_or([0.0; 4]),
            flags: {
                let b = extra
                    .border
                    .unwrap_or([0.0; 4])
                    .map(|c| (c.clamp(0.0, 1.0) * 255.0).round());
                [
                    if extra.screen { 1.0 } else { 0.0 },
                    if extra.border.is_some() {
                        1.0
                    } else if address == TexAddressing::MirrorOnce {
                        2.0
                    } else {
                        0.0
                    },
                    b[0] * 65536.0 + b[1] * 256.0 + b[2],
                    b[3] / 255.0,
                ]
            },
            ambient: {
                let a = extra.ambient.unwrap_or([color[0], color[1], color[2]]);
                // (w -1: no texture - the Enhanced shading lights it by its diffuse colour)
                [
                    a[0],
                    a[1],
                    a[2],
                    if extra.water {
                        2.0
                    } else if texture.is_none() {
                        -1.0
                    } else {
                        snow_texture_flag(scene, texture)
                    },
                ]
            },
            sway: extra.sway.map_or([0.0; 4], |s| [1.0, s[0], s[1], s[2]]),
            // (no mask bound - its file missing - no glow: the slot would shine all over)
            // (y: an LED panel's share of its glow, see `MaterialExtra::led_glow`)
            glow: [
                if lightmap.is_some() {
                    extra.glow.max(0.0)
                } else {
                    0.0
                },
                extra.led_glow.map_or(1.0, |g| g.clamp(0.0, 1.0)),
                extra.emission.map_or(0.0, |e| e.scale.max(0.0)),
                0.0,
            ],
            pbr_factor: extra.pbr.uniform().0,
            base_color: extra.pbr.uniform().1,
            emission: extra
                .emission
                .map_or([0.0; 4], |e| e.uniform(lightmap.is_some())),
        };
        let slot = |t: Option<TextureId>| {
            t.and_then(|t| scene.textures.get(t).map(|g| (t, g.generation)))
                .unwrap_or((usize::MAX, 0))
        };
        let key = BindKey {
            textures: [
                slot(texture),
                slot(transmap.map(|t| t.0)),
                slot(nightmap),
                slot(lightmap),
                slot(envmap.map(|e| e.0)),
                slot(env_mask),
                slot(bump.map(|b| b.0)),
            ],
            address,
            uniform: bytemuck::cast(uniform),
        };
        let look = scene.look(&key);
        let binding = match scene.bind_groups.get(&key) {
            Some(b) => b.clone(),
            None => {
                let row = scene.material_table.take_row();
                if scene
                    .material_table
                    .write(&self.device, &self.queue, row.index, &uniform)
                {
                    // (a larger table is a new bind group: the kept render bundles hold the old
                    // one, and are recorded again with the camera group made anew)
                    scene.camera_heaps = None;
                }
                let binding = self.material_binding(
                    &scene.textures,
                    MaterialMaps {
                        texture,
                        transmap,
                        nightmap,
                        lightmap,
                        envmap,
                        env_mask,
                        bump,
                        pbr: texture.and_then(|t| scene.pbr_maps.get(&t)).copied(),
                    },
                    address,
                    row,
                );
                scene.bind_groups.insert(key, binding.clone());
                binding
            }
        };
        scene.materials.push(Material {
            texture,
            alpha,
            color,
            unlit,
            no_z_write: extra.no_z_write,
            writes_depth: extra.writes_depth && extra.no_z_write,
            no_z_check: extra.no_z_check,
            z_bias: extra.z_bias,
            nightmap,
            lightmap,
            envmap,
            env_mask,
            bump,
            emissive,
            transmap,
            address,
            uniform,
            binding,
            look,
        });
        scene.materials.len() - 1
    }

    /// The binding of a material: its table `row`, and its textures (or the plain white/black
    /// ones) and samplers by their places in the heap.
    pub(crate) fn material_binding(
        &self,
        textures: &[GpuTexture],
        maps: MaterialMaps,
        address: TexAddressing,
        row: Arc<MaterialRow>,
    ) -> MaterialBinding {
        let view = |t: Option<TextureId>, or: &'_ GpuTexture| -> mx::TextureView {
            t.and_then(|t| textures.get(t))
                .map(|t| t.view.clone())
                .unwrap_or_else(|| or.view.clone())
        };
        let env_view = view(maps.envmap.map(|e| e.0), &self.black_texture);
        let night_view = view(maps.nightmap, &self.black_texture);
        let light_view = view(maps.lightmap, &self.black_texture);
        let diffuse_view = view(maps.texture, &self.white_texture);
        let trans_view = view(maps.transmap.map(|t| t.0), &self.white_texture);
        // a mask or bump map without its own texture reads white (full mask, flat)
        let mask_view = view(maps.env_mask, &self.white_texture);
        let bump_view = view(maps.bump.map(|b| b.0), &self.white_texture);
        // (without a PBR set: a flat normal, and full occlusion/roughness/metal channels the
        // shader leaves unread by its flags)
        let normal_view = view(maps.pbr.and_then(|p| p.normal), &self.flat_normal_texture);
        let orm_view = view(maps.pbr.and_then(|p| p.orm), &self.white_texture);
        let sampler = match address {
            TexAddressing::Wrap => &self.sampler,
            TexAddressing::Mirror => &self.mirror_sampler,
            TexAddressing::Clamp | TexAddressing::MirrorOnce => &self.clamp_sampler,
        };
        // (the order of the scene shader's `MxMaterial`)
        let slots = [
            row.index,
            diffuse_view.index(),
            sampler.index(),
            trans_view.index(),
            night_view.index(),
            light_view.index(),
            env_view.index(),
            mask_view.index(),
            bump_view.index(),
            normal_view.index(),
            orm_view.index(),
            self.clamp_sampler.index(),
        ];
        MaterialBinding {
            slots,
            row,
            _views: Arc::new(vec![
                diffuse_view,
                trans_view,
                night_view,
                light_view,
                env_view,
                mask_view,
                bump_view,
                normal_view,
                orm_view,
            ]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The material table used to take one buffer-view slot for every row it could ever
    /// hold; growing it next to a map full of AI vehicle types ran out of the heap and
    /// panicked (#4379). With only one buffer slot on the device, adding hundreds of
    /// materials must still work: the table is read through one bind group, at a dynamic
    /// offset, not through views in the heap.
    #[test]
    fn material_table_grows_with_a_full_buffer_heap() {
        // Vulkan enforces the heap limit: there one slot is full as soon as the table has
        // made its first view. The noop device cannot enforce it, but still exercises the
        // growth on machines without a Vulkan adapter.
        let full_heap = mx::Instance::with_backends(mx::Backends::VULKAN)
            .default_adapter()
            .ok()
            .and_then(|a| {
                a.request_device(&mx::DeviceDescriptor {
                    bindless_buffers: 1,
                    ..Default::default()
                })
                .ok()
            });
        let (device, queue) = match full_heap {
            Some(d) => d,
            None => {
                let adapter = mx::Instance::with_backends(mx::Backends::NOOP)
                    .default_adapter()
                    .unwrap();
                adapter
                    .request_device(&mx::DeviceDescriptor {
                        bindless_buffers: 1,
                        ..Default::default()
                    })
                    .unwrap()
            }
        };
        let mut table = MaterialTable::new(&device, 1);
        let start = table.buffer.size();
        for row in 0..300 {
            let mut uniform = <MaterialUniform as bytemuck::Zeroable>::zeroed();
            uniform.color = [row as f32, 0.0, 0.0, 1.0];
            table.write(&device, &queue, row, &uniform);
        }
        assert!(table.buffer.size() > start);
        // (not one slot of the heap is spent on the table or its growth)
        assert_eq!(device.bindless_buffers_in_use(), 0);
    }
}
