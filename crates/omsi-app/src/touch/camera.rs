//! Held mobile camera arrows. The momentary yaw is separate from the dragged view.
use super::{Btn, Role, Touch};

impl Touch {
    pub(crate) fn clear_camera_arrows(&mut self) {
        self.camera_offset = 0.0;
        self.fingers
            .retain(|f| !matches!(f.role, Role::Button(_, Btn::LookLeft | Btn::LookRight)));
    }

    /// (Persistent yaw delta, temporary yaw offset), in degrees.
    pub(crate) fn camera_step(
        &mut self,
        dt: f32,
        arrows: bool,
        auto_return: bool,
        active: bool,
    ) -> (f32, f32) {
        if !self.enabled {
            // Disabling touch must not leave a stale temporary angle behind.
            self.clear_camera_arrows();
            return (0.0, 0.0);
        }
        if !arrows || !active || self.hidden {
            self.clear_camera_arrows();
            return (0.0, 0.0);
        }
        let held = |btn| {
            self.fingers
                .iter()
                .any(|f| matches!(f.role, Role::Button(_, b) if b == btn))
        };
        let direction = (held(Btn::LookRight) as i32 - held(Btn::LookLeft) as i32) as f32;
        let (delta, offset) = arrow_step(self.camera_offset, direction, dt, auto_return);
        self.camera_offset = offset;
        (delta, offset)
    }
}

fn arrow_step(offset: f32, direction: f32, dt: f32, auto_return: bool) -> (f32, f32) {
    let dt = dt.clamp(0.0, 0.25);
    let turn = direction * 100.0 * dt;
    if !auto_return {
        return (turn, 0.0);
    }
    let next = if direction == 0.0 {
        offset.signum() * (offset.abs() - 180.0 * dt).max(0.0)
    } else {
        (offset + turn).clamp(-90.0, 90.0)
    };
    (0.0, next)
}

#[cfg(test)]
#[path = "camera_tests.rs"]
mod tests;
