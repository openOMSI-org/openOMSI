//! Vanilla and Vanilla+: the sun's glow (OMSI 2's *Sun glow*, options.cfg `[sunglow]`).
//!
//! Omsi.exe draws it as a lamp of its own 10 m from the eye towards the sun, without the
//! depth test, over the whole picture (`THimmel.RenderSonnenEffekt`, 0x5d9968; the scene
//! lays out its two sprites, `lights::sun_glow`). It draws it only while a line from the eye
//! to the sun passes no object and no vehicle (0x6f0e44), and weakens it by the cloud
//! picture's cover where the sun stands (0x754e44). Here the GPU answers both: after the
//! scene and the cab the main pass draws the dome round the sun once more, writing nothing,
//! and two occlusion queries count the samples of the sun's disc that no scenery covers (as
//! many of them kept as the classic cloud layer lets the sun through) and the samples of the
//! whole disc on the screen (sky.wgsl `fs_sun_probe`). Their ratio, read back a frame or two
//! later, scales the glow's sprites: a lamp that goes as the sun goes behind a house, and
//! fades through the leaves of a tree or behind a cloud.

use crate::*;

/// OpenGL reads a query's count at once and waits for its picture: asked for this many pictures
/// later, the count is there.
const GL_PICTURES_LATER: u8 = 4;

/// The answer of the queries: how much of the sun is in sight, read back.
pub(crate) struct SunSight {
    set: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    read: wgpu::Buffer,
    /// The main pass counted this frame (set while encoding it).
    pub(crate) counted: std::cell::Cell<bool>,
    /// The counts are in the query set, not yet resolved (see `collect`).
    unresolved: bool,
    /// The pictures left before they are resolved.
    pictures_left: u8,
    /// `read` is being mapped: whether it has arrived, or failed.
    waiting: bool,
    ready: Arc<std::sync::atomic::AtomicBool>,
    failed: Arc<std::sync::atomic::AtomicBool>,
    /// How much of the sun is in sight (0..1) as last read; the sun behind the eye keeps it.
    pub(crate) seen: f32,
}

impl SunSight {
    pub(crate) fn new(device: &wgpu::Device) -> Option<SunSight> {
        // (OpenGL counts whether any sample passed, not how many: the sun is then in sight
        // or not, as Omsi.exe's line to it is)
        let set = device.create_query_set(&wgpu::QuerySetDescriptor {
            label: Some("sun sight"),
            ty: wgpu::QueryType::Occlusion,
            count: 2,
        });
        let size = 16u64.div_ceil(wgpu::QUERY_RESOLVE_BUFFER_ALIGNMENT)
            * wgpu::QUERY_RESOLVE_BUFFER_ALIGNMENT;
        let resolve = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("sun sight"),
            size,
            usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let read = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("sun sight read"),
            size,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Some(SunSight {
            set,
            resolve,
            read,
            counted: std::cell::Cell::new(false),
            unresolved: false,
            pictures_left: 0,
            waiting: false,
            ready: Default::default(),
            failed: Default::default(),
            seen: 0.0,
        })
    }

    /// Whether this frame's main pass may count (the last counts are taken in).
    pub(crate) fn free(&self) -> bool {
        !self.unresolved && !self.waiting
    }

    /// The query set for a main pass that counts.
    pub(crate) fn set(&self) -> &wgpu::QuerySet {
        &self.set
    }

    /// Take in the last counts once they have arrived, and send the copy of the ones the
    /// frame before counted (in a command buffer of its own after that frame's, as the pass
    /// timers do).
    pub(crate) fn collect(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        use std::sync::atomic::Ordering::Relaxed;
        if self.waiting && self.failed.swap(false, Relaxed) {
            self.waiting = false;
        }
        if self.waiting && self.ready.swap(false, Relaxed) {
            if let Some(view) = crate::mapped(self.read.slice(0..16)) {
                let counts: &[u64] = bytemuck::cast_slice(&view[..16]);
                if counts[1] > 0 {
                    self.seen = (counts[0] as f32 / counts[1] as f32).clamp(0.0, 1.0);
                }
            }
            crate::unmap(&self.read);
            self.waiting = false;
        }
        if self.counted.replace(false) {
            self.unresolved = true;
            self.pictures_left = if gl_backend() { GL_PICTURES_LATER } else { 0 };
        }
        if self.unresolved && self.pictures_left > 0 {
            self.pictures_left -= 1;
        } else if self.unresolved && !self.waiting {
            self.unresolved = false;
            let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("sun sight"),
            });
            enc.resolve_query_set(&self.set, 0..2, &self.resolve, 0);
            enc.copy_buffer_to_buffer(&self.resolve, 0, &self.read, 0, 16);
            queue.submit([enc.finish()]);
            let (ready, failed) = (self.ready.clone(), self.failed.clone());
            self.read.map_async(wgpu::MapMode::Read, 0..16, move |r| {
                let flag = if r.is_ok() { &ready } else { &failed };
                flag.store(true, std::sync::atomic::Ordering::Relaxed)
            });
            self.waiting = true;
        }
    }
}

impl Renderer {
    /// Whether this picture draws the sun's glow and counts its sight: the classic pictures'
    /// window only, as Omsi.exe draws it in its main view alone.
    pub(crate) fn sun_glow_frame(
        &self,
        enhanced: bool,
        window: bool,
        exclude_texture: Option<TextureId>,
    ) -> bool {
        !enhanced
            && window
            && exclude_texture.is_none()
            && self.options.sun_glow
            && self.sun_sight.is_some()
    }
}

/// The sprites of the sun's glow (`Corona::flags` bit 32, the scene's `lights::SUN_GLOW`).
pub const SUN_GLOW_FLAG: u8 = 32;

/// A sun glow sprite as this frame draws it: none outside the classic pictures' window or
/// with the setting off, else its size and strength times how much of the sun is in sight.
pub(crate) fn sun_glow_sprite(c: &Corona, drawn: bool, seen: f32) -> Option<Corona> {
    if c.flags & SUN_GLOW_FLAG == 0 {
        return Some(*c);
    }
    (drawn && seen > 0.001).then(|| Corona {
        size: c.size * seen,
        brightness: c.brightness * seen,
        ..*c
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_glow_goes_with_the_sun_in_sight() {
        let lamp = Corona {
            brightness: 1.0,
            ..Default::default()
        };
        assert_eq!(sun_glow_sprite(&lamp, false, 0.0).unwrap().brightness, 1.0);
        let sun = Corona {
            size: 0.75,
            brightness: 15.0,
            flags: SUN_GLOW_FLAG,
            ..Default::default()
        };
        assert!(sun_glow_sprite(&sun, false, 1.0).is_none());
        assert!(sun_glow_sprite(&sun, true, 0.0).is_none());
        let half = sun_glow_sprite(&sun, true, 0.5).unwrap();
        assert!((half.size - 0.375).abs() < 1e-6 && (half.brightness - 7.5).abs() < 1e-6);
    }
}
