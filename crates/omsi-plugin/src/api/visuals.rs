//! Lights and textures the plugins put into the world (`omsi.light`, `omsi.texture`): kept
//! here per plugin, drawn by the game each frame. A texture is a picture file of the
//! plugin's folder or pixels the plugin made; its meshes (`omsi.mesh`) are drawn with it.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;

/// What a light's position is measured from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LightFrame {
    World,
    /// The player's bus's model frame (x right, y forward, z up).
    Bus,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PluginLight {
    pub pos: [f64; 3],
    /// Metres it reaches.
    pub radius: f32,
    /// Linear RGB.
    pub color: [f32; 3],
    pub intensity: f32,
    /// A spot light's direction (zero: a point light) and its cone's half angles, degrees.
    pub direction: [f32; 3],
    pub cone: [f32; 2],
    pub frame: LightFrame,
}

/// A camera whose picture a texture shows (`omsi.texture.camera`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PluginCamera {
    pub frame: LightFrame,
    /// With the bus's frame: 0 the bus, 1, 2, ... the sections behind it.
    pub section: usize,
    pub pos: [f64; 3],
    /// Degrees: yaw clockwise from north (the bus's front), pitch up.
    pub yaw: f32,
    pub pitch: f32,
    pub fov: f32,
    /// Pictures a second; 0 keeps the last one.
    pub rate: f32,
    /// The least light in the picture, 0 to 1.
    pub light: f32,
}

/// The camera whose turn it is: the one waiting longest of those that can be drawn now, so that
/// one that cannot does not hold up the others.
pub fn next_camera<'a, T>(
    cameras: impl Iterator<Item = (&'a (u64, String), &'a PluginCamera)>,
    waited: impl Fn(&(u64, String)) -> f32,
    ready: impl Fn(&(u64, String), &PluginCamera) -> Option<T>,
) -> Option<(&'a (u64, String), &'a PluginCamera, T)> {
    cameras
        .filter(|(k, c)| c.rate > 0.0 && waited(k) >= 1.0 / c.rate)
        .filter_map(|(k, c)| Some((k, c, ready(k, c)?)))
        .max_by(|a, b| waited(a.0).total_cmp(&waited(b.0)))
}

/// Where a texture's picture comes from.
#[derive(Debug, Clone, PartialEq)]
pub enum TextureSource {
    Camera {
        width: u32,
        height: u32,
        camera: PluginCamera,
    },
    /// A picture file (png, jpg, bmp, tga, dds) the game reads.
    File(PathBuf),
    /// RGBA8 pixels, row by row from the top.
    Pixels {
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    },
}

pub const MAX_LIGHTS: usize = 256;
pub const MAX_TEXTURES: usize = 256;
/// At most this many pixels in all of a plugin's own textures (64 MB of RGBA).
pub const MAX_PLUGIN_PIXELS: usize = 16 << 20;
pub const MAX_SIDE: u32 = 4096;
/// Each camera draws the scene once more.
pub const MAX_CAMERAS: usize = 2;
pub const MAX_CAMERA_SIDE: u32 = 1024;

/// Every plugin's lights and textures.
#[derive(Debug, Default)]
pub struct Visuals {
    pub lights: BTreeMap<(u64, String), PluginLight>,
    textures: BTreeMap<(u64, String), (TextureSource, u64)>,
    changed: BTreeSet<(u64, String)>,
    pixels: HashMap<u64, usize>,
    next: u64,
}

fn pixels_of(s: &TextureSource) -> usize {
    match s {
        TextureSource::File(_) => 0,
        TextureSource::Pixels { width, height, .. }
        | TextureSource::Camera { width, height, .. } => (*width as usize) * (*height as usize),
    }
}

impl Visuals {
    pub fn set_light(&mut self, owner: u64, id: &str, l: PluginLight) -> bool {
        let key = (owner, id.to_string());
        if !self.lights.contains_key(&key)
            && self.lights.keys().filter(|(o, _)| *o == owner).count() >= MAX_LIGHTS
        {
            return false;
        }
        self.lights.insert(key, l);
        true
    }

    pub fn remove_light(&mut self, owner: u64, id: &str) -> bool {
        self.lights.remove(&(owner, id.to_string())).is_some()
    }

    /// Makes texture `id` of `owner`, or gives it another picture; false past the limits.
    pub fn set_texture(&mut self, owner: u64, id: &str, s: TextureSource) -> bool {
        let key = (owner, id.to_string());
        if let TextureSource::Camera {
            width,
            height,
            camera,
        } = &s
        {
            // (a camera that moves keeps its texture)
            if let Some((
                TextureSource::Camera {
                    width: w,
                    height: h,
                    camera: now,
                },
                _,
            )) = self.textures.get_mut(&key)
                && (*w, *h) == (*width, *height)
            {
                *now = *camera;
                return true;
            }
            let others = self
                .cameras()
                .filter(|(k, _)| k.0 == owner && **k != key)
                .count();
            if others >= MAX_CAMERAS {
                return false;
            }
        }
        let old = self
            .textures
            .get(&key)
            .map(|t| pixels_of(&t.0))
            .unwrap_or(0);
        let used = self.pixels.get(&owner).copied().unwrap_or(0) - old + pixels_of(&s);
        let count = self.textures.keys().filter(|(o, _)| *o == owner).count();
        if used > MAX_PLUGIN_PIXELS
            || (old == 0 && !self.textures.contains_key(&key) && count >= MAX_TEXTURES)
        {
            return false;
        }
        self.pixels.insert(owner, used);
        self.next += 1;
        self.textures.insert(key.clone(), (s, self.next));
        self.changed.insert(key);
        true
    }

    pub fn remove_texture(&mut self, owner: u64, id: &str) -> bool {
        let key = (owner, id.to_string());
        let Some((s, _)) = self.textures.remove(&key) else {
            return false;
        };
        if let Some(p) = self.pixels.get_mut(&owner) {
            *p = p.saturating_sub(pixels_of(&s));
        }
        self.changed.insert(key);
        true
    }

    /// The textures that show a camera's picture.
    pub fn cameras(&self) -> impl Iterator<Item = (&(u64, String), &PluginCamera)> {
        self.textures.iter().filter_map(|(k, (s, _))| match s {
            TextureSource::Camera { camera, .. } => Some((k, camera)),
            _ => None,
        })
    }

    pub fn has_texture(&self, owner: u64, id: &str) -> bool {
        self.textures.contains_key(&(owner, id.to_string()))
    }

    /// Textures changed since the last call (`None`: taken away), with a stamp that changes
    /// with each picture; with `all`, every texture.
    pub fn texture_changes(
        &mut self,
        all: bool,
    ) -> Vec<((u64, String), Option<(TextureSource, u64)>)> {
        let changed = std::mem::take(&mut self.changed);
        if all {
            return self
                .textures
                .iter()
                .map(|(k, t)| (k.clone(), Some(t.clone())))
                .collect();
        }
        changed
            .into_iter()
            .map(|k| {
                let t = self.textures.get(&k).cloned();
                (k, t)
            })
            .collect()
    }

    /// Everything of `owner` goes (it stopped).
    pub fn remove_owner(&mut self, owner: u64) {
        self.lights.retain(|(o, _), _| *o != owner);
        let gone: Vec<(u64, String)> = self
            .textures
            .keys()
            .filter(|(o, _)| *o == owner)
            .cloned()
            .collect();
        for k in gone {
            self.textures.remove(&k);
            self.changed.insert(k);
        }
        self.pixels.remove(&owner);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_camera_that_cannot_be_drawn_does_not_hold_up_the_others() {
        let camera = |section, rate| PluginCamera {
            frame: LightFrame::Bus,
            section,
            pos: [0.0; 3],
            yaw: 0.0,
            pitch: 0.0,
            fov: 60.0,
            rate,
            light: 0.0,
        };
        let key = |n: u64| (n, "camera".to_owned());
        let all = [
            (key(1), camera(1, 25.0)),
            (key(2), camera(0, 25.0)),
            (key(3), camera(0, 25.0)),
            (key(4), camera(0, 0.0)),
        ];
        let waited = |k: &(u64, String)| [f32::MAX, 0.1, 0.2, 9.0][k.0 as usize - 1];
        // (no section behind the bus)
        let ready = |_: &(u64, String), c: &PluginCamera| (c.section == 0).then_some(());
        let turn = next_camera(all.iter().map(|(k, c)| (k, c)), waited, ready);
        assert_eq!(turn.unwrap().0.0, 3);
        assert!(next_camera(all.iter().take(1).map(|(k, c)| (k, c)), waited, ready).is_none());
    }
}
