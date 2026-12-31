//! The parking aid in the game (the `parking_aid` setting): the beeps, and the picture of the
//! reversing camera in a corner while the reverse gear is in. What it hears and where the
//! camera sits is `omsi_sim::parking_aid`'s.

use crate::App;
use crate::app_events::{MIRROR_MAX_HZ_ECO, MIRROR_MAX_HZ_FULL};
use omsi_render::{Lighting, Renderer, Scene};
use omsi_sim::parking_aid::{self, Aid, Beeper, Own};
use std::sync::{Arc, LazyLock};

/// The picture's size in pixels.
const SIZE: (u32, u32) = (480, 300);
/// Its height on the screen, and its distance from the edges, as parts of the screen's.
const HIGH: f32 = 0.24;
const MARGIN: f32 = 0.015;

static BEEP: LazyLock<Arc<omsi_audio::Clip>> = LazyLock::new(|| {
    Arc::new(omsi_audio::Clip {
        sample_rate: 44_100,
        channels: 1,
        samples: parking_aid::beep(44_100),
    })
});

#[derive(Default)]
pub(crate) struct ParkingAid {
    beeper: Beeper,
    /// The bus it was last on, and what that one has of its own.
    bus: Option<(u64, Own)>,
    picture: Option<Picture>,
    /// The picture was drawn this frame.
    shown: bool,
    /// Seconds since the camera picture was last rendered (for `mirror_refresh`).
    since: f32,
}

/// The camera's picture and the guide lines, made when a bus first reverses.
struct Picture {
    scene: u64,
    bus: u64,
    view: usize,
    lines: usize,
}

impl Picture {
    /// Release both textures from the scene they were created in. When `scene` is already a
    /// newer one (`scene.serial != self.scene`), the old scene dropped its own textures.
    fn free(self, r: &Renderer, scene: &mut Scene) {
        if self.scene == scene.serial {
            scene
                .overlays
                .retain(|(id, _)| *id != self.view && *id != self.lines);
            r.free_texture(scene, self.view);
            r.free_texture(scene, self.lines);
        }
    }
}

/// Whether the reversing camera picture should be rendered this frame, following
/// `mirror_refresh` (`every`: always, `full`: 30 Hz, otherwise — including `eco` and
/// `off` — 15 Hz so reversing never shows a frozen picture).
fn camera_due(since: &mut f32, refresh: &str, dt: f32, force: bool) -> bool {
    if force {
        *since = 0.0;
        return true;
    }
    let next = *since + dt.clamp(0.0, 0.1);
    match refresh {
        "every" => {
            *since = 0.0;
            true
        }
        mode => {
            let hz = if mode == "full" {
                MIRROR_MAX_HZ_FULL
            } else {
                MIRROR_MAX_HZ_ECO
            };
            let period = 1.0 / hz;
            if next >= period {
                *since = (next - period).min(period);
                true
            } else {
                *since = next;
                false
            }
        }
    }
}

impl App {
    /// One frame of the parking aid: `dt` seconds on. Without the setting it costs nothing.
    pub(crate) fn parking_aid(&mut self, dt: f32, lighting: &Lighting) {
        let was_shown = std::mem::replace(&mut self.gfx.mirror_hud.parking.shown, false);
        let vr_active = self.vr_active();
        let aid = Aid::from_setting(&self.settings.parking_aid);
        if aid == Aid::default() {
            self.clear_parking_picture();
            return;
        }
        if self.clock.paused {
            return;
        }
        let Some(p) = self.player.as_ref().filter(|p| !p.vehicle.ty.def.is_rail()) else {
            self.clear_parking_picture();
            return;
        };
        let state = &mut self.gfx.mirror_hud.parking;
        let (own, bus_changed) = match state.bus {
            Some((uid, own)) if uid == p.uid => (own, false),
            _ => {
                let own = parking_aid::own(&p.vehicle);
                state.bus = Some((p.uid, own));
                (own, true)
            }
        };
        let aid = aid.without(own);
        let reversing = parking_aid::reversing(&p.vehicle);
        let heard = parking_aid::heard(&p.vehicle, aid, reversing);
        if state.beeper.step(dt, heard.map(|(d, _)| d))
            && let (Some(a), Some((_, ahead))) = (self.sound.audio.as_ref(), heard)
        {
            // (a higher tone for the front, as the cars have it)
            let params = omsi_audio::VoiceParams {
                gain: self.settings.vol_own_bus,
                pitch: if ahead { 1.3 } else { 1.0 },
                ..Default::default()
            };
            a.play(BEEP.clone(), params);
        }
        if !reversing || !aid.camera || !self.cam.in_cab || vr_active {
            if (!aid.camera || bus_changed)
                && let (Some(r), Some(scene)) = (self.renderer.as_ref(), self.scene.as_mut())
            {
                state.clear_picture(r, scene);
            }
            return;
        }
        let (Some(r), Some(scene)) = (self.renderer.as_mut(), self.scene.as_mut()) else {
            return;
        };
        let v = &p.vehicle;
        let Some(cam) = parking_aid::camera(v) else {
            state.clear_picture(r, scene);
            return;
        };
        let (picture, fresh) = match state.picture.take() {
            Some(x) if x.scene == scene.serial && x.bus == p.uid => (x, false),
            other => {
                if let Some(old) = other {
                    old.free(r, scene);
                }
                let Some(rgba) = parking_aid::guide_lines(v, SIZE.0, SIZE.1) else {
                    state.since = 0.0;
                    return;
                };
                let image = omsi_texture::Image {
                    width: SIZE.0,
                    height: SIZE.1,
                    rgba,
                    has_alpha: true,
                };
                (
                    Picture {
                        scene: scene.serial,
                        bus: p.uid,
                        view: r.add_render_texture(scene, SIZE.0, SIZE.1),
                        lines: r.add_texture(scene, &image, false),
                    },
                    true,
                )
            }
        };
        if camera_due(
            &mut state.since,
            &self.settings.mirror_refresh,
            dt,
            fresh || !was_shown,
        ) {
            let at = match v.trailers.last() {
                Some(t) => t.camera_world_full(&cam),
                None => v.camera_world_full(&cam),
            };
            let camera = crate::camera_util::mirror_camera(at, &cam, r);
            let lighting = crate::camera_util::small_picture(r, lighting, SIZE.1 as f32);
            let aspect = SIZE.0 as f32 / SIZE.1 as f32;
            r.render_to_texture(scene, picture.view, &camera, &lighting, aspect);
        }
        state.picture = Some(picture);
        state.shown = true;
    }

    fn clear_parking_picture(&mut self) {
        if self.gfx.mirror_hud.parking.picture.is_some()
            && let (Some(r), Some(scene)) = (self.renderer.as_ref(), self.scene.as_mut())
        {
            self.gfx.mirror_hud.parking.clear_picture(r, scene);
        }
    }
}

impl ParkingAid {
    fn clear_picture(&mut self, r: &Renderer, scene: &mut Scene) {
        self.since = 0.0;
        if let Some(old) = self.picture.take() {
            old.free(r, scene);
        }
    }

    /// The picture into the frame's overlays, in the top corner of `hud` away from the
    /// navigator's side; left and right as in a mirror, as such cameras show it.
    pub(crate) fn push(&self, scene: &mut Scene, hud: [f32; 4], navigator_corner: &str) {
        let Some(x) = self.picture.as_ref().filter(|_| self.shown) else {
            return;
        };
        let (h, margin) = (hud[3] * HIGH, hud[3] * MARGIN);
        let w = h * SIZE.0 as f32 / SIZE.1 as f32;
        let left = if navigator_corner.ends_with("right") {
            hud[0] + margin
        } else {
            hud[0] + hud[2] - margin - w
        };
        let top = hud[1] + margin;
        (scene.overlays).push((x.view, [left + w, top, left, top + h]));
        (scene.overlays).push((x.lines, [left, top, left + w, top + h]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_due_keeps_off_at_eco_rate() {
        let mut since = 0.0;
        assert!(camera_due(&mut since, "off", 0.0, true));
        // Advance past the old 2 s mirror freeze redraw window; camera must keep updating at 15 Hz.
        let mut draws = 0;
        for _ in 0..300 {
            if camera_due(&mut since, "off", 0.01, false) {
                draws += 1;
            }
        }
        assert!(
            (40..=50).contains(&draws),
            "expected ~45 draws in 3 s, got {draws}"
        );
    }

    #[test]
    fn camera_due_respects_full_and_every() {
        let mut since = 0.0;
        assert!(camera_due(&mut since, "every", 0.001, false));
        assert!(!camera_due(&mut since, "full", 0.01, false));
        assert!(camera_due(&mut since, "full", 0.03, false));
    }
}
