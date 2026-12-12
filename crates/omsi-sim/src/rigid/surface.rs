//! What the surface under each tyre does to it: its grip and, in the realistic model, the
//! road's unevenness under it.

use super::*;

impl RigidBody {
    /// Bring each tyre's surface up to date after the body went `ds` metres along the road:
    /// OMSI's grip for the surface under it in the OMSI 2 model (as a share of `friction`,
    /// the body's own, which the coupled parts roll on), the surface's grip and roughness
    /// eased over a metre from the old surface's in the realistic one.
    pub(super) fn roll_over_surfaces(&mut self, ds: f64) {
        for w in self.wheels.iter_mut() {
            w.surface_mix = (w.surface_mix + ds.abs() as f32).min(1.0);
            if w.surface != w.surface_now {
                (w.surface_was, w.surface_now, w.surface_mix) = (w.surface_now, w.surface, 0.0);
            }
            if !self.realistic {
                // OMSI's grip for the surface under the tyre, as a share of `friction`
                // (the body's own, which the coupled parts roll on)
                w.mu_scale = match &self.ground {
                    Some(g) if self.friction > 1e-3 => {
                        let byte = w.surface_now.wrapping_add(w.surface_flags);
                        crate::vehicle::weather::omsi_tyre_mu(
                            byte,
                            crate::vehicle::weather::NO_PUDDLE,
                            g,
                        ) / self.friction
                    }
                    _ => 1.0,
                };
                w.rough = 0.0;
                continue;
            }
            w.mu_scale = realism::grip_scale(w.surface_now, self.wetness);
            // the road under each tyre, eased from the old surface's over a metre
            let side = (w.attach.x > 0.0) as u8;
            let at = self.road_s + w.attach.y as f64;
            let now = realism::roughness(w.surface_now, at, side);
            w.rough = if w.surface_mix < 1.0 {
                realism::roughness(w.surface_was, at, side) * (1.0 - w.surface_mix)
                    + now * w.surface_mix
            } else {
                now
            };
        }
    }
}
