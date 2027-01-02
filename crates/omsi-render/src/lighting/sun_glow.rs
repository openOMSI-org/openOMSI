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

/// OpenGL's answers take several pictures: as many counts under way, this many pictures apart,
/// keep the glow close behind the sun.
const GL_COUNTS: usize = 3;
const GL_PICTURES_APART: u8 = 2;

/// The answer of the queries: how much of the sun is in sight, read back.
pub(crate) struct SunSight {
    counts: Vec<Count>,
    /// The one of `counts` the next picture that counts takes.
    next: usize,
    later: u8,
    apart: u8,
    /// The pictures since the last one that counted.
    since: u8,
    /// The main pass counted this frame (set while encoding it).
    pub(crate) counted: std::cell::Cell<bool>,
    /// How much of the sun is in sight (0..1) as last read; the sun behind the eye keeps it.
    pub(crate) seen: f32,
}

struct Count {
    set: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    read: wgpu::Buffer,
    /// The counts are in the query set, not yet resolved (see `collect`).
    unresolved: bool,
    /// The pictures left before they are resolved.
    pictures_left: u8,
    /// `read` is being mapped: whether it has arrived, or failed.
    waiting: bool,
    ready: Arc<std::sync::atomic::AtomicBool>,
    failed: Arc<std::sync::atomic::AtomicBool>,
}

impl Count {
    fn new(device: &wgpu::Device) -> Count {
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
        Count {
            set,
            resolve,
            read,
            unresolved: false,
            pictures_left: 0,
            waiting: false,
            ready: Default::default(),
            failed: Default::default(),
        }
    }

    /// The samples of the sun in sight and of all of it, once they have arrived.
    fn take(&mut self) -> Option<[u64; 2]> {
        use std::sync::atomic::Ordering::Relaxed;
        if self.waiting && self.failed.swap(false, Relaxed) {
            self.waiting = false;
        }
        if !self.waiting || !self.ready.swap(false, Relaxed) {
            return None;
        }
        let counts = crate::mapped(self.read.slice(0..16)).map(|view| {
            let counts: &[u64] = bytemuck::cast_slice(&view[..16]);
            [counts[0], counts[1]]
        });
        crate::unmap(&self.read);
        self.waiting = false;
        counts
    }

    fn resolve_when_due(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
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

impl SunSight {
    pub(crate) fn new(device: &wgpu::Device) -> Option<SunSight> {
        Some(if gl_backend() {
            Self::with(device, GL_COUNTS, GL_PICTURES_LATER, GL_PICTURES_APART)
        } else {
            Self::with(device, 1, 0, 0)
        })
    }

    fn with(device: &wgpu::Device, counts: usize, later: u8, apart: u8) -> SunSight {
        SunSight {
            counts: (0..counts).map(|_| Count::new(device)).collect(),
            next: 0,
            later,
            apart,
            since: apart,
            counted: std::cell::Cell::new(false),
            seen: 0.0,
        }
    }

    /// Whether this frame's main pass may count.
    pub(crate) fn free(&self) -> bool {
        let c = &self.counts[self.next];
        !c.unresolved && !c.waiting && self.since >= self.apart
    }

    /// The query set for a main pass that counts.
    pub(crate) fn set(&self) -> &wgpu::QuerySet {
        &self.counts[self.next].set
    }

    /// Take in the last counts once they have arrived, and send the copy of the ones the
    /// frame before counted (in a command buffer of its own after that frame's, as the pass
    /// timers do).
    pub(crate) fn collect(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        // (the oldest first: the last one read is the newest)
        for k in 0..self.counts.len() {
            let at = (self.next + k) % self.counts.len();
            if let Some([seen, all]) = self.counts[at].take().filter(|c| c[1] > 0) {
                self.seen = (seen as f32 / all as f32).clamp(0.0, 1.0);
            }
        }
        self.since = self.since.saturating_add(1);
        if self.counted.replace(false) {
            let c = &mut self.counts[self.next];
            (c.unresolved, c.pictures_left) = (true, self.later);
            self.next = (self.next + 1) % self.counts.len();
            self.since = 1;
        }
        for c in &mut self.counts {
            c.resolve_when_due(device, queue);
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
    fn several_counts_are_under_way_on_opengl() {
        let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
        descriptor.backends = wgpu::Backends::NOOP;
        descriptor.backend_options.noop = wgpu::NoopBackendOptions { enable: true };
        let instance = wgpu::Instance::new(descriptor);
        let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
        let (device, queue) =
            pollster::block_on(adapter.request_device(&Default::default())).unwrap();
        let counted = |counts, later, apart| {
            let mut sight = SunSight::with(&device, counts, later, apart);
            (0..24)
                .filter(|_| {
                    sight.collect(&device, &queue);
                    let _ = device.poll(wgpu::PollType::Poll);
                    let free = sight.free();
                    sight.counted.set(free);
                    free
                })
                .collect::<Vec<i32>>()
        };
        let gaps = |at: Vec<i32>| at.windows(2).map(|w| w[1] - w[0]).max().unwrap();
        assert!(gaps(counted(1, GL_PICTURES_LATER, 0)) > 4);
        assert_eq!(
            gaps(counted(GL_COUNTS, GL_PICTURES_LATER, GL_PICTURES_APART)),
            2
        );
    }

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
