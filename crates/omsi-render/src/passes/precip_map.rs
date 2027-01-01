//! The rain's and the snow's roof: a map of what stands over the ground round the camera,
//! seen from straight above (the shadow casters' depth, as a sun at the zenith would draw
//! it). A drop or a flake under anything solid - a bus's roof, a car's, a shelter, a bridge,
//! the eaves of a house - is not drawn (rain.wgsl, snow.wgsl `under_roof`): before it, the
//! weather was kept out of the player's own bus alone, and only by its box, and from the
//! outside view it rained and snowed in every saloon, under every bridge and shelter.

use super::*;

/// How far the map reaches either side of the camera (m), and its texels a side: 8 cm.
pub(crate) const PRECIP_RANGE: f32 = 40.0;
pub(crate) const PRECIP_TEXELS: u32 = 1024;

/// The map's matrix round `cam_rel`: an orthographic box looking straight down from 150 m
/// above the camera to 150 m below it, its centre moved in whole texels (a still roof stays
/// on its texels while the camera moves).
pub(crate) fn precip_matrix(cam_rel: Vec3) -> Mat4 {
    let texel = PRECIP_RANGE * 2.0 / PRECIP_TEXELS as f32;
    let c = glam::Vec2::new(
        (cam_rel.x / texel).round() * texel,
        (cam_rel.y / texel).round() * texel,
    );
    let view = Mat4::look_at_rh(
        Vec3::new(c.x, c.y, cam_rel.z + 150.0),
        Vec3::new(c.x, c.y, cam_rel.z),
        Vec3::Y,
    );
    Mat4::orthographic_rh(
        -PRECIP_RANGE,
        PRECIP_RANGE,
        -PRECIP_RANGE,
        PRECIP_RANGE,
        0.0,
        300.0,
    ) * view
}

/// The map's texture, the camera the casters are drawn with (the frame's own with the close
/// cascade's matrix swapped for the map's, so that the close cascade's pipelines draw it),
/// and the matrix it was last drawn with (`None` while nothing falls).
pub(crate) struct PrecipMap {
    pub(crate) view: wgpu::TextureView,
    pub(crate) camera_buf: wgpu::Buffer,
    pub(crate) matrix: std::cell::Cell<Option<Mat4>>,
    pub(crate) drift: crate::precip_field::Drift,
    kept: std::cell::Cell<Option<KeptRoof>>,
}

/// What the map's texture holds.
#[derive(Clone, Copy)]
struct KeptRoof {
    matrix: Mat4,
    camera: DVec3,
    origin: DVec3,
    frames: u32,
}

/// How many frames in a row take one drawing of the map, and how far (m) the camera may go in them.
const ROOF_FRAMES: u32 = 6;
const ROOF_DRIFT: f64 = 3.0;

/// The roof map of a frame.
#[derive(Clone, Copy)]
pub(crate) enum RoofMap {
    Draw(Mat4),
    Keep(Mat4),
}

impl RoofMap {
    pub(crate) fn drawn(self) -> Option<Mat4> {
        match self {
            RoofMap::Draw(m) => Some(m),
            RoofMap::Keep(_) => None,
        }
    }
}

impl PrecipMap {
    /// Whether the frame at `cam_rel` draws the map or takes the last one.
    pub(crate) fn plan(&self, cam_rel: Vec3, origin: DVec3) -> RoofMap {
        let camera = origin + cam_rel.as_dvec3();
        if let Some(k) = self.kept.get()
            && k.frames < ROOF_FRAMES
            && k.origin == origin
            && k.camera.distance_squared(camera) < ROOF_DRIFT * ROOF_DRIFT
        {
            self.kept.set(Some(KeptRoof {
                frames: k.frames + 1,
                ..k
            }));
            return RoofMap::Keep(k.matrix);
        }
        let matrix = precip_matrix(cam_rel);
        self.kept.set(Some(KeptRoof {
            matrix,
            camera,
            origin,
            frames: 1,
        }));
        RoofMap::Draw(matrix)
    }

    pub(crate) fn new(device: &wgpu::Device) -> PrecipMap {
        let tex = device.tracked_texture(&wgpu::TextureDescriptor {
            label: Some("precipitation roof map"),
            size: wgpu::Extent3d {
                width: PRECIP_TEXELS,
                height: PRECIP_TEXELS,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let camera_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("precipitation roof camera"),
            size: std::mem::size_of::<CameraUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        PrecipMap {
            view: tex.create_view(&Default::default()),
            camera_buf,
            matrix: std::cell::Cell::new(None),
            drift: Default::default(),
            kept: std::cell::Cell::new(None),
        }
    }

    /// What the rain's and the snow's shaders take of it: the matrix (identity) and whether
    /// there is a map to go by (0 none).
    pub(crate) fn uniform(&self) -> ([[f32; 4]; 4], f32) {
        match self.matrix.get() {
            Some(m) => (m.to_cols_array_2d(), 1.0),
            None => (Mat4::IDENTITY.to_cols_array_2d(), 0.0),
        }
    }
}

impl Renderer {
    /// The camera the map's casters are drawn with: the frame's, the close cascade's matrix
    /// the map's, and no sun to push a raised spline's shadow away from.
    pub(crate) fn write_precip_camera(&self, cu: &CameraUniform, m: Mat4) {
        let mut c = *cu;
        c.light_view_proj_close = m.to_cols_array_2d();
        c.sun_dir = [0.0; 4];
        self.queue
            .write_buffer(&self.shadows.precip.camera_buf, 0, bytemuck::bytes_of(&c));
    }

    /// Draw the map (when the frame has one: see `ShadowPlan::precip`).
    pub(crate) fn encode_precip_map(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        scene: &Scene,
        sh: &ShadowPlan,
        shadow_batches: &[Vec<Batch>; SHADOW_LISTS],
        timers: &mut PassTimers,
    ) {
        let (m, bg) = match (sh.precip, scene.precip_bind_group.as_ref()) {
            (Some(RoofMap::Draw(m)), Some(bg)) => (m, bg),
            (Some(RoofMap::Keep(m)), Some(_)) => {
                self.shadows.precip.matrix.set(Some(m));
                return;
            }
            (Some(_), None) => {
                self.shadows.precip.kept.set(None);
                self.shadows.precip.matrix.set(None);
                return;
            }
            (None, _) => {
                self.shadows.precip.matrix.set(None);
                return;
            }
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("precipitation roof"),
            color_attachments: &[],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &self.shadows.precip.view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: pass_timer(
                timers.set.as_ref(),
                &mut timers.timed,
                "precipitation roof",
            ),
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_bind_group(0, bg, &[]);
        encode_batches(&mut pass, scene, &shadow_batches[PRECIP_LIST], |pipe| {
            &self.shadows.shadow_pipelines[4 + pipe as usize]
        });
        drop(pass);
        self.shadows.precip.matrix.set(Some(m));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drawing_of_the_roof_map_serves_three_frames_near_by() {
        let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
        descriptor.backends = wgpu::Backends::NOOP;
        descriptor.backend_options.noop = wgpu::NoopBackendOptions { enable: true };
        let renderer = pollster::block_on(Renderer::new_with(
            &wgpu::Instance::new(descriptor),
            None,
            Some(wgpu::TextureFormat::Rgba8UnormSrgb),
            RenderOptions::default(),
        ))
        .expect("noop renderer");
        let map = &renderer.shadows.precip;
        let drawn = |x: f32, origin: f64| {
            let origin = DVec3::new(origin, 0.0, 0.0);
            map.plan(Vec3::new(x, 0.0, 2.0), origin).drawn().is_some()
        };
        assert_eq!(
            [0.0, 0.2, 0.4, 0.6, 0.8, 1.0, 1.2].map(|x| drawn(x, 0.0)),
            [true, false, false, false, false, false, true]
        );
        assert!(drawn(9.0, 0.0), "the camera left the map's middle");
        assert!(
            !drawn(9.0, 0.0) && drawn(9.0, 500.0),
            "the world's origin moved"
        );
    }

    /// The map looks straight down: what is higher lies nearer (a smaller depth), and a
    /// still point keeps its texel while the camera moves by fractions of one.
    #[test]
    fn the_roof_map_looks_down_and_moves_by_whole_texels() {
        let m = precip_matrix(Vec3::new(3.0, 4.0, 1.5));
        let roof = m.project_point3(Vec3::new(5.0, 6.0, 4.0));
        let floor = m.project_point3(Vec3::new(5.0, 6.0, 1.0));
        assert!(
            roof.z < floor.z && roof.z > 0.0 && floor.z < 1.0,
            "{roof:?} {floor:?}"
        );
        assert!((roof.x - floor.x).abs() < 1e-6 && (roof.y - floor.y).abs() < 1e-6);
        let p = Vec3::new(10.3, -7.7, 0.0);
        let frac = |cam: Vec3| {
            let q = precip_matrix(cam).project_point3(p);
            let t = (glam::Vec2::new(q.x, q.y) * 0.5 + 0.5) * PRECIP_TEXELS as f32;
            t - t.round()
        };
        let f0 = frac(Vec3::ZERO);
        for k in 1..30 {
            assert!(
                (frac(Vec3::new(0.011 * k as f32, -0.017 * k as f32, 0.0)) - f0)
                    .abs()
                    .max_element()
                    < 0.02
            );
        }
    }
}
