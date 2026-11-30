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
/// The uniform's vectors per vehicle (see `VehicleDirt::pack`).
pub(crate) const DIRT_ROWS: usize = 8;
/// How many wiper fields the frame's vehicles have between them (the nearest first), how
/// many a body brings at most, and at how many places along its blade's travel each is
/// known (`omsi_sim::vehicle::WiperSweep`).
pub const WIPE_FIELDS: usize = 8;
pub const WIPERS_PER_BODY: usize = 3;
pub const WIPER_PLACES: usize = 10;
/// The uniform's vectors per wiper field (see `WiperField::pack`).
pub(crate) const WIPE_ROWS: usize = 2 + 2 * WIPER_PLACES;

/// The glass one of a vehicle's wiper blades has swept, which its road dirt is wiped off:
/// the blade's two ends at places along its travel (model frame, in order from one end of
/// it to the other, the first `count`), the glass between two of them swept, and how much
/// of the dirt is off it (0..1).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct WiperField {
    pub places: [[Vec3; 2]; WIPER_PLACES],
    pub count: u32,
    pub clear: f32,
}

impl WiperField {
    /// Whether it wipes anything off.
    pub fn any(&self) -> bool {
        self.count >= 2 && self.clear > 1e-3
    }

    /// The uniform's vectors: a sphere round the field (model frame, the radius in w), then
    /// how many places and how clear, then each place's two ends.
    fn pack(&self) -> [[f32; 4]; WIPE_ROWS] {
        let n = (self.count as usize).min(WIPER_PLACES);
        let pts = self.places[..n].iter().flatten();
        let centre = pts.clone().copied().sum::<Vec3>() / (2 * n.max(1)) as f32;
        let radius = pts.map(|p| p.distance(centre)).fold(0.0f32, f32::max) + 0.1;
        let mut rows = [[0.0; 4]; WIPE_ROWS];
        rows[0] = centre.extend(radius).to_array();
        rows[1] = [n as f32, self.clear.clamp(0.0, 1.0), 0.0, 0.0];
        for (k, [a, b]) in self.places[..n].iter().enumerate() {
            rows[2 + 2 * k] = a.extend(0.0).to_array();
            rows[3 + 2 * k] = b.extend(0.0).to_array();
        }
        rows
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
    /// What its wiper blades have swept (the first `wiper_count`).
    pub wipers: [WiperField; WIPERS_PER_BODY],
    pub wiper_count: u32,
}

impl VehicleDirt {
    /// The uniform's vectors for this vehicle, relative to the render origin `ro`: origin
    /// (w the axles), right (w the wheel radius), forward (w the half track), the box's
    /// min and max, the axles, the amounts (spray, film, dust, wet) and the kind (slush,
    /// mud; zw its wiper fields, see `pack_all`).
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

/// The uniform's road dirt (`pack_all`).
pub(crate) struct Packed {
    /// How many vehicles, and the weather they are in now (`dirt_weather`).
    pub(crate) n: [f32; 4],
    pub(crate) rows: [[f32; 4]; DIRT_VEHICLES * DIRT_ROWS],
    pub(crate) wipe: [[f32; 4]; WIPE_FIELDS * WIPE_ROWS],
}

/// The uniform's fields for `list` (the first `DIRT_VEHICLES` with dirt on them): how many
/// and the weather they are in now, their vectors, and the wiper fields of the first of
/// them that have any (up to `WIPE_FIELDS`): a vehicle's kind row says in z the first of
/// its fields and in w how many.
pub(crate) fn pack_all(list: &[VehicleDirt], ro: DVec3, weather: [f32; 3]) -> Packed {
    let mut rows = [[0.0; 4]; DIRT_VEHICLES * DIRT_ROWS];
    let mut wipe = [[0.0; 4]; WIPE_FIELDS * WIPE_ROWS];
    let mut n = 0;
    let mut fields = 0;
    for v in list.iter().filter(|v| v.any()).take(DIRT_VEHICLES) {
        let mut packed = v.pack(ro);
        let first = fields;
        for w in v.wipers[..(v.wiper_count as usize).min(WIPERS_PER_BODY)]
            .iter()
            .filter(|w| w.any())
        {
            if fields == WIPE_FIELDS {
                break;
            }
            wipe[fields * WIPE_ROWS..(fields + 1) * WIPE_ROWS].copy_from_slice(&w.pack());
            fields += 1;
        }
        packed[7][2] = first as f32;
        packed[7][3] = (fields - first) as f32;
        rows[n * DIRT_ROWS..(n + 1) * DIRT_ROWS].copy_from_slice(&packed);
        n += 1;
    }
    let [rain, snow, frost] = weather.map(|x| {
        if x.is_finite() {
            x.clamp(0.0, 1.0)
        } else {
            0.0
        }
    });
    Packed {
        n: [n as f32, rain, snow, frost],
        rows,
        wipe,
    }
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
        let mut d = self.vehicle_dirt.borrow_mut();
        d.clear();
        d.extend_from_slice(list);
    }

    /// A classic frame's road dirt (Vanilla, Vanilla+): the enhanced uniform's dirt rows,
    /// which the vanilla shader reads; the rest of the uniform is the enhanced picture's.
    pub(crate) fn write_vehicle_dirt(&self, lighting: &Lighting, ro: DVec3) {
        let p = pack_all(&self.vehicle_dirt.borrow(), ro, dirt_weather(lighting));
        let mut bytes = Vec::with_capacity(16 * (1 + p.rows.len() + p.wipe.len()));
        bytes.extend_from_slice(bytemuck::bytes_of(&p.n));
        bytes.extend_from_slice(bytemuck::cast_slice(&p.rows));
        bytes.extend_from_slice(bytemuck::cast_slice(&p.wipe));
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
        let p = pack_all(&list, DVec3::new(100.0, 0.0, 0.0), [0.0; 3]);
        assert_eq!(p.n[0], DIRT_VEHICLES as f32);
        assert_eq!(p.rows[0][..3], [0.0, 50.0, 2.0]);
        assert_eq!(p.rows[6][0], 0.5);
        assert_eq!(pack_all(&[clean], DVec3::ZERO, [0.0; 3]).n[0], 0.0);
    }

    #[test]
    fn wiper_fields_go_with_their_vehicle_up_to_the_limit() {
        let mut field = WiperField {
            count: 3,
            clear: 0.9,
            ..Default::default()
        };
        for k in 0..3 {
            let x = k as f32 * 0.4;
            field.places[k] = [Vec3::new(x, 5.0, 1.2), Vec3::new(x, 5.0, 2.0)];
        }
        let unswept = WiperField {
            count: 1,
            clear: 1.0,
            ..Default::default()
        };
        let bus = VehicleDirt {
            spray: 0.5,
            wipers: [field, unswept, field],
            wiper_count: 3,
            ..Default::default()
        };
        let p = pack_all(&[bus; 5], DVec3::ZERO, [0.0; 3]);
        // (the unswept blade brings none; four buses fill the eight fields, the fifth gets none)
        assert_eq!(p.rows[7][2..], [0.0, 2.0]);
        assert_eq!(p.rows[DIRT_ROWS + 7][2..], [2.0, 2.0]);
        assert_eq!(p.rows[4 * DIRT_ROWS + 7][2..], [8.0, 0.0]);
        assert_eq!(p.wipe[1][..2], [3.0, 0.9]);
        assert_eq!(p.wipe[2][..3], [0.0, 5.0, 1.2]);
        assert_eq!(p.wipe[7][..3], [0.8, 5.0, 2.0]);
        let r = p.wipe[0];
        assert!((r[0] - 0.4).abs() < 1e-5 && (r[2] - 1.6).abs() < 1e-5 && r[3] > 0.5);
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
    fn clean_vehicle_in_rain_is_marked_for_wet_exterior() {
        let wet_clean = VehicleDirt {
            wet: 0.6,
            ..Default::default()
        };
        assert!(wet_clean.any());
        let p = pack_all(&[wet_clean], DVec3::ZERO, [0.3, 0.0, f32::NAN]);
        assert_eq!(p.n, [1.0, 0.3, 0.0, 0.0]);
    }
}
