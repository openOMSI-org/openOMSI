//! A visible mesh may straddle an edge of the picture. Test its individual
//! draws against the four side planes, after LOD and blend order are known.

use super::*;
use glam::Vec4;

pub(super) struct RangeView {
    vp: Mat4,
    sides: [Vec4; 4],
}

pub(super) struct RangeClip<'a> {
    mesh: &'a GpuMesh,
    planes: Mat4,
}

impl<'a> RangeClip<'a> {
    pub(super) fn view(f: &FrameCtx) -> Option<RangeView> {
        // Reflections can use draws outside the camera. Temporal and XR
        // views have their own projections. Keep those lists intact.
        ((f.with_overlays || f.exclude_texture.is_some() && !f.xr_view)
            && f.projection.is_none()
            && !f.temporal_frame
            && !f.masked_frame
            && !f.puddles_wanted
            && !f.enhanced
            && !omsi_cfg::flags::OMSI_NO_CULL.is_set())
        .then(|| {
            let vp = f.camera.view_proj(f.aspect, f.ro);
            RangeView {
                vp,
                sides: crate::lighting::picture_sides(vp),
            }
        })
    }

    pub(super) fn for_instance(
        view: Option<&RangeView>,
        scene: &'a Scene,
        inst_idx: usize,
        inst: &Instance,
    ) -> Option<Self> {
        let view = view?;
        let mesh = &scene.meshes[inst.mesh];
        if mesh.range_bounds.is_empty()
            || mesh.pose != 0
            || mesh.skin.is_some()
            || inst.ground_layer
            || inst.presurface
            || inst.blob
        {
            return None;
        }
        // A mesh whose bounding sphere lies wholly inside all four side planes
        // cannot have any sub-range box wholly outside the frustum.
        if scene.cache_bounds && inst_idx < scene.view_spheres.len() {
            let (c, r) = scene.view_spheres[inst_idx];
            if r > 0.0 && view.sides.iter().all(|p| p.dot(c.extend(1.0)) >= r) {
                return None;
            }
        }
        let model =
            Mat4::from_translation((inst.origin - scene.render_origin).as_vec3()) * inst.transform;
        let planes = side_planes(view.vp * model);
        Some(Self { mesh, planes })
    }

    pub(super) fn outside(&self, ri: usize, mat: &Material) -> bool {
        let Some(bounds) = self.mesh.range_bounds.get(ri) else {
            return false;
        };
        let (first, count, _) = self.mesh.ranges[ri];
        mat.uniform.sway[0] < 0.5
            && bounds.span == (first, count)
            && outside(&self.planes, bounds.center, bounds.half)
    }
}

// x+w, w-x, y+w and w-y in mesh space. No division by w, so a box
// crossing the eye plane works just like a box in front of the camera.
fn side_planes(m: Mat4) -> Mat4 {
    let column = |v: Vec4| Vec4::new(v.w + v.x, v.w - v.x, v.w + v.y, v.w - v.y);
    Mat4::from_cols(
        column(m.x_axis),
        column(m.y_axis),
        column(m.z_axis),
        column(m.w_axis),
    )
}

fn outside(p: &Mat4, center: Vec3, half: Vec3) -> bool {
    let extent = p.x_axis.abs() * half.x + p.y_axis.abs() * half.y + p.z_axis.abs() * half.z;
    // Leave a margin for rounding in the shader's separate model and camera transforms.
    let high = *p * center.extend(1.0) + extent;
    high.cmplt(Vec4::splat(-0.05)).any()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_drop_boxes_wholly_across_a_side_plane() {
        let proj = Mat4::perspective_rh(90f32.to_radians(), 1., 500., 0.1);
        let p = side_planes(proj);
        for side in [Vec3::X, -Vec3::X, Vec3::Y, -Vec3::Y] {
            assert!(outside(&p, side * 8. - Vec3::Z * 5., Vec3::ONE));
            assert!(!outside(&p, side * 7. - Vec3::Z * 5., Vec3::ONE));
        }
        assert!(!outside(&p, Vec3::ZERO, Vec3::ONE));
        assert!(outside(&p, Vec3::Z * 3., Vec3::ONE));
    }
}
