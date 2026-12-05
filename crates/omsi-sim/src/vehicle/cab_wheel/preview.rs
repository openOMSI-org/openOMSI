//! Draw-time steering wheel pose, separate from the simulated mesh and script state.

use crate::anim::{animation_transform, apply_parents};
use glam::Mat4;
use omsi_model::AnimKind;
use std::collections::HashMap;

use super::VehicleInstance;

const HANDOVER_SECONDS: f32 = 0.12;

#[derive(Default)]
pub(in crate::vehicle) struct CabWheelPreview {
    has_markers: Option<bool>,
    source: Option<u64>,
    seen: bool,
    remaining: f32,
    shown: HashMap<(usize, usize), f32>,
    from: HashMap<(usize, usize), f32>,
    transforms: Vec<Option<Mat4>>,
}

impl VehicleInstance {
    /// Override only explicitly marked rotations for drawing the local driver's vehicle.
    pub fn preview_cab_wheel(&mut self, wheel: Option<(u64, f32)>, dt: f32) {
        let lock = self.physics.max_steer_deg.to_radians();
        let wheel =
            wheel.filter(|&(_, position)| position.is_finite() && lock.is_finite() && lock > 0.0);
        let preview = &mut self.cab_wheel_preview;
        if !*preview.has_markers.get_or_insert_with(|| {
            self.animators.iter().any(|mesh| {
                mesh.anims.iter().any(|(animation, _, _)| {
                    animation.cab_wheel && animation.kind == Some(AnimKind::Rot)
                })
            })
        }) {
            return;
        }
        let source = wheel.map(|(id, _)| id);
        if preview.seen && source != preview.source {
            preview.from.clone_from(&preview.shown);
            preview.remaining = HANDOVER_SECONDS;
        }
        preview.seen = true;
        preview.source = source;
        let mix = (preview.remaining / HANDOVER_SECONDS).clamp(0.0, 1.0);
        preview.remaining = (preview.remaining - dt.max(0.0)).max(0.0);
        preview.shown.clear();
        preview.transforms.clear();
        if wheel.is_none() && mix == 0.0 {
            return;
        }

        // Recompose both parent chains so [animparent] children follow the wheel.
        // Apply just the difference, preserving post-animation adjustments on the mesh.
        let mut simulated = Vec::with_capacity(self.animators.len());
        let mut drawn = Vec::with_capacity(self.animators.len());
        for (mesh, animator) in self.animators.iter().enumerate() {
            let mut base = Mat4::IDENTITY;
            let mut render = Mat4::IDENTITY;
            for (index, (animation, origin, state)) in animator.anims.iter().enumerate() {
                let key = (mesh, index);
                let mut angle = state.value;
                if animation.cab_wheel && animation.kind == Some(AnimKind::Rot) {
                    let target = wheel.map_or(angle, |(_, position)| {
                        position.clamp(-1.0, 1.0) * lock * animation.factor + animation.offset
                    });
                    let previous = preview.from.get(&key).copied().unwrap_or(angle);
                    angle = target + (previous - target) * mix;
                    preview.shown.insert(key, angle);
                }
                base = animation_transform(animation.kind, *origin, state.value) * base;
                render = animation_transform(animation.kind, *origin, angle) * render;
            }
            simulated.push(base);
            drawn.push(render);
        }
        if preview.shown.is_empty() {
            return;
        }
        apply_parents(&self.animators, &mut simulated);
        apply_parents(&self.animators, &mut drawn);
        preview.transforms.extend(
            simulated
                .into_iter()
                .zip(drawn)
                .map(|(base, draw)| (base != draw).then(|| base.inverse() * draw)),
        );
    }

    /// The rendered placement. Physics, scripts and picking still see the simulated pose.
    pub fn mesh_draw_transform(&self, mesh: usize) -> Mat4 {
        let simulated = self.mesh_local_transform(mesh);
        self.cab_wheel_preview
            .transforms
            .get(mesh)
            .copied()
            .flatten()
            .map_or(simulated, |delta| simulated * delta)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vehicle::cab_wheel::tests::bus;

    #[test]
    fn only_a_marked_rotation_follows_the_wheel_between_ticks() {
        let mut v = bus(true);
        v.set_cab_wheel_rotation(1080);
        v.set_var("Axle_Steering_0_L", 0.1);
        v.update_visuals(1.0 / 60.0);
        let before = v.mesh_local_transform(0);

        v.preview_cab_wheel(Some((1, 0.25)), 0.0);
        assert!((v.cab_wheel_preview.shown[&(0, 0)] - 135.0).abs() < 0.01);
        assert_ne!(v.mesh_draw_transform(0), before);
        v.preview_cab_wheel(Some((1, 0.5)), 0.0);
        assert!((v.cab_wheel_preview.shown[&(0, 0)] - 270.0).abs() < 0.01);
        assert_eq!(v.mesh_local_transform(0), before);
        assert_eq!(v.mesh_draw_transform(1), v.mesh_local_transform(1));
        assert_eq!(v.mesh_draw_transform(2), v.mesh_local_transform(2));
        assert_eq!(v.var("Axle_Steering_0_L"), Some(0.1));
    }

    #[test]
    fn a_switch_and_disconnect_blend_back_without_leaving_a_stale_wheel_pose() {
        let mut v = bus(true);
        v.update_visuals(1.0 / 60.0);
        v.preview_cab_wheel(Some((1, 0.5)), 0.0);
        let from = v.mesh_draw_transform(0);
        v.preview_cab_wheel(Some((2, -0.5)), HANDOVER_SECONDS);
        assert!(v.mesh_draw_transform(0).abs_diff_eq(from, 1e-5));
        v.preview_cab_wheel(Some((2, -0.5)), 0.0);
        let switched = v.mesh_draw_transform(0);
        assert!(!switched.abs_diff_eq(from, 1e-5));
        v.preview_cab_wheel(None, HANDOVER_SECONDS);
        assert!(v.mesh_draw_transform(0).abs_diff_eq(switched, 1e-5));
        v.preview_cab_wheel(None, 0.0);
        assert_eq!(v.mesh_draw_transform(0), v.mesh_local_transform(0));
    }

    #[test]
    fn a_legacy_model_and_a_marked_model_without_wheel_use_the_simulated_pose() {
        for (marked, sample) in [(false, Some((1, 0.5))), (true, None)] {
            let mut v = bus(marked);
            v.set_var("Axle_Steering_0_L", 0.1);
            v.update_visuals(1.0 / 60.0);
            v.preview_cab_wheel(sample, 1.0 / 60.0);
            assert_eq!(v.mesh_draw_transform(0), v.mesh_local_transform(0));
        }
    }
}
