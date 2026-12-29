//! The parking aid in the game (the `parking_aid` setting): the beeps, and the picture of the
//! reversing camera in a corner while the reverse gear is in. What it hears and where the
//! camera sits is `omsi_sim::parking_aid`'s.

use crate::App;
use omsi_render::{Lighting, Scene};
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
}

/// The camera's picture and the guide lines, made when a bus first reverses.
struct Picture {
    scene: u64,
    bus: u64,
    view: usize,
    lines: usize,
}

impl App {
    /// One frame of the parking aid: `dt` seconds on. Without the setting it costs nothing.
    pub(crate) fn parking_aid(&mut self, dt: f32, lighting: &Lighting) {
        self.gfx.mirror_hud.parking.shown = false;
        let aid = Aid::from_setting(&self.settings.parking_aid);
        if aid == Aid::default() || self.clock.paused {
            return;
        }
        let Some(p) = self.player.as_ref().filter(|p| !p.vehicle.ty.def.is_rail()) else {
            return;
        };
        let state = &mut self.gfx.mirror_hud.parking;
        let own = match state.bus {
            Some((uid, own)) if uid == p.uid => own,
            _ => {
                let own = parking_aid::own(&p.vehicle);
                state.bus = Some((p.uid, own));
                own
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
        if !reversing || !aid.camera || !self.cam.in_cab {
            return;
        }
        let (Some(r), Some(scene)) = (self.renderer.as_mut(), self.scene.as_mut()) else {
            return;
        };
        let v = &p.vehicle;
        let Some(cam) = parking_aid::camera(v) else {
            return;
        };
        let kept = (state.picture.take()).filter(|x| x.scene == scene.serial && x.bus == p.uid);
        let picture = match kept {
            Some(x) => x,
            None => {
                let Some(rgba) = parking_aid::guide_lines(v, SIZE.0, SIZE.1) else {
                    return;
                };
                let image = omsi_texture::Image {
                    width: SIZE.0,
                    height: SIZE.1,
                    rgba,
                    has_alpha: true,
                };
                Picture {
                    scene: scene.serial,
                    bus: p.uid,
                    view: r.add_render_texture(scene, SIZE.0, SIZE.1),
                    lines: r.add_texture(scene, &image, false),
                }
            }
        };
        let at = match v.trailers.last() {
            Some(t) => t.camera_world_full(&cam),
            None => v.camera_world_full(&cam),
        };
        let camera = crate::camera_util::mirror_camera(at, &cam, r);
        let lighting = crate::camera_util::small_picture(r, lighting, SIZE.1 as f32);
        let aspect = SIZE.0 as f32 / SIZE.1 as f32;
        r.render_to_texture(scene, picture.view, &camera, &lighting, aspect);
        state.picture = Some(picture);
        state.shown = true;
    }
}

impl ParkingAid {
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
