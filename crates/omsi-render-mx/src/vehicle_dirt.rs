//! The road dirt on the vehicles near the camera (openOMSI, #1386, the `procedural_dirt`
//! setting): what each has gathered where (`omsi_sim::vehicle::RoadDirt`) and the shape it
//! is laid out on - its box and its wheels - which the enhanced picture's scene shader
//! (enhanced/03_surface.wgsl `road_dirt`) lays over the vehicle's outside. It goes in the
//! frame's enhanced uniform: the vehicles' meshes need nothing of their own, and every bus
//! takes it, however it was made. The classic pictures (Vanilla, Vanilla+) lay it too
//! (scene/09_vanilla.wgsl), from the same rows of the same uniform, which their frames write
//! alone (`Renderer::write_vehicle_dirt`).

use crate::{EnhancedUniform, Lighting, Renderer};
use glam::{DVec3, Vec3};

/// How many bodies carry their road dirt in a frame (the nearest the camera, whole vehicles
/// only, as `omsi_scene::road_dirt` lists them); the vehicles past them keep their own dirt
/// overlays.
pub const DIRT_VEHICLES: usize = 64;
/// How many bodies carry it in a classic picture (Vanilla, Vanilla+; the shader's
/// `DIRT_CLASSIC`): its shader looks for the body round every vehicle fragment, so the list
/// is kept short there; the vehicles past them keep their own dirt overlays.
pub const DIRT_VEHICLES_CLASSIC: usize = 8;
/// The uniform's vectors per vehicle (see `VehicleDirt::pack`).
pub(crate) const DIRT_ROWS: usize = 8;

/// The renderer's road dirt: the bodies the scene handed over for the next frames, nearest
/// first (`Renderer::set_vehicle_dirt`).
#[derive(Default)]
pub(crate) struct DirtState {
    pub(crate) list: std::cell::RefCell<Vec<VehicleDirt>>,
}

/// How many bodies a picture lays road dirt on: `DIRT_VEHICLES` in the enhanced one,
/// `DIRT_VEHICLES_CLASSIC` in Vanilla and Vanilla+.
pub(crate) fn dirt_room(enhanced: bool) -> usize {
    if enhanced {
        DIRT_VEHICLES
    } else {
        DIRT_VEHICLES_CLASSIC
    }
}

/// One vehicle's road dirt as the picture lays it out.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct VehicleDirt {
    /// Its model origin in the world, and the model's x (right) and y (forward) axes there.
    pub origin: DVec3,
    pub right: Vec3,
    pub forward: Vec3,
    /// Its outside in the model frame (the `.bus`'s `[boundingbox]`).
    pub min: Vec3,
    pub max: Vec3,
    /// Its axles along the model's y (front first, up to four), the wheels' radius and how
    /// far out from the middle they stand.
    pub axles: [f32; 4],
    pub axle_count: u32,
    pub wheel_radius: f32,
    pub half_track: f32,
    /// How much of each kind lies on it, 0..1: wheel spray, road film, dust; how wet it is;
    /// the shares of slush and salt and of mud in it.
    pub spray: f32,
    pub film: f32,
    pub dust: f32,
    pub wet: f32,
    pub slush: f32,
    pub mud: f32,
}

impl VehicleDirt {
    /// The uniform's vectors for this vehicle, relative to the render origin `ro`: origin
    /// (w the axles), right (w the wheel radius), forward (w the half track), the box's
    /// min and max, the axles, the amounts (spray, film, dust, wet) and the kind (slush,
    /// mud).
    pub(crate) fn pack(&self, ro: DVec3) -> [[f32; 4]; DIRT_ROWS] {
        let o = (self.origin - ro).as_vec3();
        let r = self.right.normalize_or_zero();
        let f = self.forward.normalize_or_zero();
        [
            [o.x, o.y, o.z, self.axle_count.min(4) as f32],
            [r.x, r.y, r.z, self.wheel_radius.max(0.1)],
            [f.x, f.y, f.z, self.half_track.max(0.3)],
            self.min.extend(0.0).to_array(),
            self.max.extend(0.0).to_array(),
            self.axles,
            [self.spray, self.film, self.dust, self.wet].map(|x| x.clamp(0.0, 1.0)),
            [self.slush, self.mud, 0.0, 0.0].map(|x| x.clamp(0.0, 1.0)),
        ]
    }

    /// Whether there is anything to draw.
    pub fn any(&self) -> bool {
        self.spray + self.film + self.dust + self.wet > 1e-3
    }
}

/// The uniform's fields for `list` (the first `DIRT_VEHICLES` with dirt on them): how many
/// and the weather they are in now (`dirt_weather`), and their vectors.
pub(crate) fn pack_all(
    list: &[VehicleDirt],
    ro: DVec3,
    weather: [f32; 3],
) -> ([f32; 4], [[f32; 4]; DIRT_VEHICLES * DIRT_ROWS]) {
    let mut rows = [[0.0; 4]; DIRT_VEHICLES * DIRT_ROWS];
    let mut n = 0;
    for v in list.iter().filter(|v| v.any()).take(DIRT_VEHICLES) {
        rows[n * DIRT_ROWS..(n + 1) * DIRT_ROWS].copy_from_slice(&v.pack(ro));
        n += 1;
    }
    let [rain, snow, frost] = weather.map(|x| {
        if x.is_finite() {
            x.clamp(0.0, 1.0)
        } else {
            0.0
        }
    });
    ([n as f32, rain, snow, frost], rows)
}

/// The weather the road dirt is shown in (`road_dirt`'s `enh.dirt_n` yzw): how hard it rains
/// (not while it snows), how hard it snows, and the frost (0 from 2 degC up, 1 from -4 down;
/// full while it snows) - it freezes the slush in the arches and the flakes stick to the spray.
pub(crate) fn dirt_weather(l: &Lighting) -> [f32; 3] {
    let snow = l.snowfall.clamp(0.0, 1.0);
    let rain = if snow > 0.01 {
        0.0
    } else {
        l.rain.clamp(0.0, 1.0)
    };
    let cold = ((2.0 - l.air_temp) / 6.0).clamp(0.0, 1.0);
    [rain, snow, if snow > 0.01 { 1.0 } else { cold }]
}

impl Renderer {
    /// The vehicles' road dirt for the next frames (nearest the camera first); empty: none
    /// drawn (the setting off, or the classic picture).
    pub fn set_vehicle_dirt(&self, list: &[VehicleDirt]) {
        let mut d = self.vehicle_dirt.list.borrow_mut();
        d.clear();
        d.extend_from_slice(list);
    }

    /// How many bodies the picture lays road dirt on (`DIRT_VEHICLES`, or
    /// `DIRT_VEHICLES_CLASSIC` while the window's picture is a classic one): the scene hands
    /// over the nearest that many (`omsi_scene::road_dirt::frame`). It goes by the picture
    /// the window is set to now, as the frame about to be drawn does (`frame_uniforms`),
    /// not by what the last frame drew: on the first Vanilla frame, or the one after a
    /// switch, the scene got the other picture's room.
    pub fn vehicle_dirt_room(&self) -> usize {
        dirt_room(
            !self.options.no_enhanced
                && self.hdr_pass.is_some()
                && !omsi_cfg::flags::OMSI_NO_ENHANCED.is_set(),
        )
    }

    /// One view's road dirt (`frame_uniforms`): the classic pictures lay it too
    /// (`road_dirt_of`), so each plain view writes the enhanced uniform's dirt rows alone - a
    /// mirror as well, which has no lead view and otherwise read the rows (and their origin)
    /// the last frame left.
    pub(crate) fn vehicle_dirt_for_view(&self, lighting: &Lighting, ro: DVec3, enhanced: bool) {
        if !enhanced {
            self.write_vehicle_dirt(lighting, ro);
        }
    }

    /// A plain view's road dirt (Vanilla, Vanilla+, and a mirror's plain picture): the
    /// enhanced uniform's dirt rows, which the vanilla shader reads (the first
    /// `DIRT_VEHICLES_CLASSIC` of them); the rest of the uniform is the enhanced picture's.
    pub(crate) fn write_vehicle_dirt(&self, lighting: &Lighting, ro: DVec3) {
        let (n, rows) = pack_all(&self.vehicle_dirt.list.borrow(), ro, dirt_weather(lighting));
        let mut bytes = Vec::with_capacity(16 * (1 + rows.len()));
        bytes.extend_from_slice(bytemuck::bytes_of(&n));
        bytes.extend_from_slice(bytemuck::cast_slice(&rows));
        let at = std::mem::offset_of!(EnhancedUniform, dirt_n) as u64;
        self.queue
            .write_buffer(&self.tone.enh_buf, at, &bytes)
            .expect("mX: a queue write");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_dirty_vehicles_up_to_the_limit() {
        let dirty = VehicleDirt {
            spray: 0.5,
            origin: DVec3::new(100.0, 50.0, 2.0),
            right: Vec3::X,
            forward: Vec3::Y,
            ..Default::default()
        };
        let clean = VehicleDirt::default();
        // (a clean one, left out, and more dirty ones than the uniform holds)
        let list: Vec<VehicleDirt> = std::iter::once(clean)
            .chain(std::iter::repeat_n(dirty, DIRT_VEHICLES + 2))
            .collect();
        let (n, rows) = pack_all(&list, DVec3::new(100.0, 0.0, 0.0), [0.0; 3]);
        assert_eq!(n[0], DIRT_VEHICLES as f32);
        assert_eq!(rows[0][..3], [0.0, 50.0, 2.0]);
        assert_eq!(rows[6][0], 0.5);
        assert_eq!(pack_all(&[clean], DVec3::ZERO, [0.0; 3]).0[0], 0.0);
    }

    #[test]
    fn the_weather_it_is_shown_in() {
        let mut l = Lighting {
            rain: 0.7,
            air_temp: 15.0,
            ..Default::default()
        };
        assert_eq!(dirt_weather(&l), [0.7, 0.0, 0.0]);
        // (snow: no rain, and the frost full)
        l.snowfall = 0.5;
        assert_eq!(dirt_weather(&l), [0.0, 0.5, 1.0]);
        l.snowfall = 0.0;
        l.air_temp = -1.0;
        assert_eq!(dirt_weather(&l)[2], 0.5);
    }

    #[test]
    fn the_classic_shader_looks_through_the_nearest_bodies_alone() {
        let cap = format!("const DIRT_CLASSIC: i32 = {DIRT_VEHICLES_CLASSIC};");
        assert!(crate::shaders::ENHANCED.contains(&cap), "{cap}");
        assert!(
            crate::shaders::SCENE.contains("road_dirt_of(in.world, n, dirt_pane, DIRT_CLASSIC)")
        );
        assert!(DIRT_VEHICLES_CLASSIC < DIRT_VEHICLES);
    }

    /// The room goes by the picture asked for, the same for every frame of it: the scene
    /// hands over its list before the view that draws it (it was read from what the last
    /// frame drew, the other picture's room on the first frame after a switch).
    #[test]
    fn the_room_follows_the_picture_asked_for() {
        assert_eq!(dirt_room(true), DIRT_VEHICLES);
        assert_eq!(dirt_room(false), DIRT_VEHICLES_CLASSIC);
    }

    #[test]
    fn clean_vehicle_in_rain_is_marked_for_wet_exterior() {
        let wet_clean = VehicleDirt {
            wet: 0.6,
            ..Default::default()
        };
        assert!(wet_clean.any());
        let (n, _) = pack_all(&[wet_clean], DVec3::ZERO, [0.3, 0.0, f32::NAN]);
        assert_eq!(n, [1.0, 0.3, 0.0, 0.0]);
    }
}
