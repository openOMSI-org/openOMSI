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
/// How many wiper fields the frame's vehicles have between them (the nearest first), how
/// many a body brings at most, and at how many places along its blade's travel each is
/// known (`omsi_sim::vehicle::WiperSweep`).
pub const WIPE_FIELDS: usize = 8;
pub const WIPERS_PER_BODY: usize = 3;
pub const WIPER_PLACES: usize = 10;
/// The uniform's vectors per wiper field (see `WiperField::pack`).
pub(crate) const WIPE_ROWS: usize = 2 + 2 * WIPER_PLACES;
/// The cells a side of the grid over the frame's dirty bodies (`DirtGrid`).
pub(crate) const GRID_CELLS: usize = 16;
/// How far round its box a body's dirt reaches (m): `road_dirt` takes a point that far
/// outside the box as still on it: an open door slides past the side by more than a hand.
const BOX_MARGIN: f32 = 0.3;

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

/// The renderer's road dirt: the bodies the scene handed over for the next frames, nearest
/// first (`Renderer::set_vehicle_dirt`), and whether the window's picture is a classic one
/// (Vanilla, Vanilla+: fewer bodies take it, `Renderer::vehicle_dirt_room`).
#[derive(Default)]
pub(crate) struct DirtState {
    pub(crate) list: std::cell::RefCell<Vec<VehicleDirt>>,
    classic: std::cell::Cell<bool>,
    /// The dirt's bytes the enhanced uniform holds: each view's are the same as a rule.
    sent: std::cell::RefCell<Vec<u8>>,
}

impl DirtState {
    /// The whole enhanced uniform was written, its dirt with it.
    pub(crate) fn sent_whole(&self, u: &EnhancedUniform) {
        let mut sent = self.sent.borrow_mut();
        sent.clear();
        sent.extend_from_slice(&bytemuck::bytes_of(u)[DIRT_AT..]);
    }
}

/// Where the dirt starts in the enhanced uniform: it is the uniform's last part.
const DIRT_AT: usize = std::mem::offset_of!(EnhancedUniform, dirt_n);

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
    /// What other traffic threw on its front and its two sides, 0..1.
    pub front: f32,
    pub left_side: f32,
    pub right_side: f32,
    pub wet: f32,
    pub slush: f32,
    pub mud: f32,
    /// The snow clinging to its sides, ends and glass (0..1), and the share of it that its
    /// windscreen takes (0 where the wiper films carry the windscreen's own).
    pub snow: f32,
    pub snow_ahead: f32,
    /// What its wiper blades have swept (the first `wiper_count`).
    pub wipers: [WiperField; WIPERS_PER_BODY],
    pub wiper_count: u32,
}

impl VehicleDirt {
    /// The uniform's vectors for this vehicle, relative to the render origin `ro`: origin
    /// (w the axles), right (w the wheel radius), forward (w the half track), the box's
    /// min and max (w the snow and the windscreen's share of it), the axles, the amounts
    /// (spray, film, dust, wet) and the kind (slush, mud; zw its wiper fields, see `pack_all`).
    pub(crate) fn pack(&self, ro: DVec3) -> [[f32; 4]; DIRT_ROWS] {
        let o = (self.origin - ro).as_vec3();
        let r = self.right.normalize_or_zero();
        let f = self.forward.normalize_or_zero();
        [
            [o.x, o.y, o.z, self.axle_count.min(4) as f32],
            [r.x, r.y, r.z, self.wheel_radius.max(0.1)],
            [f.x, f.y, f.z, self.half_track.max(0.3)],
            self.min.extend(self.snow.clamp(0.0, 1.0)).to_array(),
            self.max.extend(self.snow_ahead).to_array(),
            self.axles,
            [self.spray, self.film, self.dust, self.wet].map(|x| x.clamp(0.0, 1.0)),
            [self.slush, self.mud, 0.0, 0.0].map(|x| x.clamp(0.0, 1.0)),
        ]
    }

    /// Its box in the plan (least and greatest corner, relative to `ro`), as far as
    /// `road_dirt` takes a point to be on it.
    fn plan_box(&self, ro: DVec3) -> ([f32; 2], [f32; 2]) {
        let o = (self.origin - ro).as_vec3();
        let r = self.right.normalize_or_zero();
        let f = self.forward.normalize_or_zero();
        let u = r.cross(f).normalize_or_zero();
        let (lo, hi) = (self.min - BOX_MARGIN, self.max + BOX_MARGIN);
        let (mut a, mut b) = ([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]);
        for k in 0..8 {
            let c = Vec3::new(
                if k & 1 == 0 { lo.x } else { hi.x },
                if k & 2 == 0 { lo.y } else { hi.y },
                if k & 4 == 0 { lo.z } else { hi.z },
            );
            let w = o + r * c.x + f * c.y + u * c.z;
            a = [a[0].min(w.x), a[1].min(w.y)];
            b = [b[0].max(w.x), b[1].max(w.y)];
        }
        // (a tiny margin for the rounding between this sum and the shader's)
        ([a[0] - 0.01, a[1] - 0.01], [b[0] + 0.01, b[1] + 0.01])
    }

    /// Whether there is anything to draw.
    pub fn any(&self) -> bool {
        let thrown: f32 = [self.front, self.left_side, self.right_side]
            .iter()
            .map(|x| x.max(0.0))
            .sum();
        self.spray + self.film + self.dust + thrown + self.wet + self.snow > 1e-3
    }
}

/// Which vehicles the frame's road dirt can lie on: one dirty bus down the street must not put
/// every other vehicle, the cab round the camera first, through the shading with the dirt.
pub(crate) struct DirtReach {
    /// The roads are wet: every body has the rain's drops.
    wet: bool,
    /// The dirty bodies: where, and how far from there their dirt reaches.
    bodies: Vec<(DVec3, f64)>,
}

impl DirtReach {
    pub(crate) fn new(list: &[VehicleDirt], wet: bool) -> DirtReach {
        let far = |v: &VehicleDirt| v.min.abs().max(v.max.abs()).length() + 2.0 * BOX_MARGIN;
        DirtReach {
            wet,
            bodies: (list.iter().filter(|v| v.any()))
                .map(|v| (v.origin, far(v) as f64))
                .collect(),
        }
    }

    /// Whether any may lie on the instance.
    pub(crate) fn on(&self, inst: &crate::Instance) -> bool {
        inst.vehicle_part() && (self.wet || self.reaches(inst.origin, inst.object_radius))
    }

    /// Whether a dirty body reaches an object of `radius` metres about `origin` (0: unknown).
    fn reaches(&self, origin: DVec3, radius: f32) -> bool {
        self.bodies.iter().any(|(at, far)| {
            let r = far + radius as f64;
            radius <= 0.0 || at.distance_squared(origin) < r * r
        })
    }
}

/// The uniform's road dirt (`pack_all`).
pub(crate) struct Packed {
    /// How many vehicles, and the weather they are in now (`dirt_weather`).
    pub(crate) n: [f32; 4],
    pub(crate) rows: [[f32; 4]; DIRT_VEHICLES * DIRT_ROWS],
    pub(crate) wipe: [[f32; 4]; WIPE_FIELDS * WIPE_ROWS],
    pub(crate) grid: DirtGrid,
    pub(crate) dir: [[f32; 4]; DIRT_VEHICLES],
}

/// Which bodies' boxes reach each cell of a grid laid over all of them (in the plan, relative
/// to the render origin): a fragment of a vehicle looks only at the bodies of its own cell,
/// in the order of the list, not at every one of the 64 in turn.
#[derive(Clone, Copy)]
pub(crate) struct DirtGrid {
    /// xy the grid's corner, z the side of a cell, w the cells a side (0: no grid, no dirt).
    pub(crate) at: [f32; 4],
    /// Per cell two 32-bit masks of the bodies (bit i of the first: body i, of the second:
    /// body 32 + i), two cells to a row.
    pub(crate) cells: [[u32; 4]; GRID_CELLS * GRID_CELLS / 2],
}

impl DirtGrid {
    /// The grid over the boxes (least and greatest corner in the plan) of the bodies.
    fn over(boxes: &[([f32; 2], [f32; 2])]) -> DirtGrid {
        let mut g = DirtGrid {
            at: [0.0; 4],
            cells: [[0; 4]; GRID_CELLS * GRID_CELLS / 2],
        };
        let (mut lo, mut hi) = ([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]);
        for (a, b) in boxes {
            for k in 0..2 {
                lo[k] = lo[k].min(a[k]);
                hi[k] = hi[k].max(b[k]);
            }
        }
        if boxes.is_empty() || !(lo[0].is_finite() && lo[1].is_finite()) {
            return g;
        }
        // (a little over the boxes' extent, so the farthest edge falls inside the last cell)
        let side = ((hi[0] - lo[0]).max(hi[1] - lo[1]) / GRID_CELLS as f32 * 1.001).max(0.5);
        g.at = [lo[0], lo[1], side, GRID_CELLS as f32];
        let cell = |x: f32, k: usize| {
            (((x - lo[k]) / side).floor() as i64).clamp(0, GRID_CELLS as i64 - 1) as usize
        };
        for (i, (a, b)) in boxes.iter().enumerate().take(64) {
            for y in cell(a[1], 1)..=cell(b[1], 1) {
                for x in cell(a[0], 0)..=cell(b[0], 0) {
                    let at = y * GRID_CELLS + x;
                    g.cells[at / 2][2 * (at % 2) + i / 32] |= 1 << (i % 32);
                }
            }
        }
        g
    }
}

/// The uniform's fields for `list` (the first `DIRT_VEHICLES` with dirt on them): how many
/// and the weather they are in now, their vectors, and the wiper fields of the first of
/// them that have any (up to `WIPE_FIELDS`): a vehicle's kind row says in z the first of
/// its fields and in w how many.
pub(crate) fn pack_all(list: &[VehicleDirt], ro: DVec3, weather: [f32; 3]) -> Packed {
    let mut rows = [[0.0; 4]; DIRT_VEHICLES * DIRT_ROWS];
    let mut wipe = [[0.0; 4]; WIPE_FIELDS * WIPE_ROWS];
    let mut dir = [[0.0; 4]; DIRT_VEHICLES];
    let mut n = 0;
    let mut fields = 0;
    let mut boxes = Vec::with_capacity(DIRT_VEHICLES);
    for v in list.iter().filter(|v| v.any()).take(DIRT_VEHICLES) {
        boxes.push(v.plan_box(ro));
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
        dir[n] = [v.front, v.left_side, v.right_side, 0.0].map(|x| {
            if x.is_finite() {
                x.clamp(0.0, 1.0)
            } else {
                0.0
            }
        });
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
        grid: DirtGrid::over(&boxes),
        dir,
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
        let mut d = self.vehicle_dirt.list.borrow_mut();
        d.clear();
        d.extend_from_slice(list);
    }

    /// How many bodies the picture lays road dirt on (`DIRT_VEHICLES`, or
    /// `DIRT_VEHICLES_CLASSIC` while the window's picture is a classic one): the scene hands
    /// over the nearest that many (`omsi_scene::road_dirt::frame`).
    pub fn vehicle_dirt_room(&self) -> usize {
        if self.vehicle_dirt.classic.get() {
            DIRT_VEHICLES_CLASSIC
        } else {
            DIRT_VEHICLES
        }
    }

    /// One view's road dirt (`frame_uniforms`): every view whose enhanced uniform is not
    /// written `whole` (the classic pictures, `road_dirt_of`, and the mirrors, Enhanced ones
    /// too) writes the uniform's dirt rows alone - a mirror has no lead view and otherwise read
    /// the rows, the wiper fields and their origin the last frame left. The window's own view
    /// (`lead`) says whether the picture is a `classic` one, and so how many bodies the scene
    /// hands over (`vehicle_dirt_room`).
    pub(crate) fn vehicle_dirt_for_view(
        &self,
        lighting: &Lighting,
        ro: DVec3,
        whole: bool,
        classic: bool,
        lead: bool,
    ) {
        if !whole {
            self.write_vehicle_dirt(lighting, ro);
        }
        if lead {
            self.vehicle_dirt.classic.set(classic);
        }
    }

    /// A plain view's road dirt (Vanilla, Vanilla+, and a mirror's plain picture): the
    /// enhanced uniform's dirt rows, which the vanilla shader reads (the first
    /// `DIRT_VEHICLES_CLASSIC` of them); the rest of the uniform is the enhanced picture's.
    pub(crate) fn write_vehicle_dirt(&self, lighting: &Lighting, ro: DVec3) {
        let p = pack_all(&self.vehicle_dirt.list.borrow(), ro, dirt_weather(lighting));
        let mut bytes = Vec::with_capacity(size_of::<EnhancedUniform>() - DIRT_AT);
        bytes.extend_from_slice(bytemuck::bytes_of(&p.n));
        bytes.extend_from_slice(bytemuck::cast_slice(&p.rows));
        bytes.extend_from_slice(bytemuck::cast_slice(&p.wipe));
        bytes.extend_from_slice(bytemuck::bytes_of(&p.grid.at));
        bytes.extend_from_slice(bytemuck::cast_slice(&p.grid.cells));
        bytes.extend_from_slice(bytemuck::cast_slice(&p.dir));
        let sent = &self.vehicle_dirt.sent;
        self.write_changed(&self.tone.enh_buf, DIRT_AT as u64, &bytes, sent);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dirty_bus_down_the_street_leaves_the_others_their_plain_shading() {
        let bus = |dust, y| VehicleDirt {
            origin: DVec3::new(0.0, y, 0.0),
            min: Vec3::new(-1.25, -6.0, 0.0),
            max: Vec3::new(1.25, 6.0, 3.0),
            dust,
            ..Default::default()
        };
        let reach = DirtReach::new(&[bus(0.5, 100.0), bus(0.0, 0.0)], false);
        let at = |y| DVec3::new(0.0, y, 0.0);
        assert!(reach.reaches(at(100.0), 7.0), "itself");
        assert!(reach.reaches(at(88.0), 7.0), "the one right behind it");
        assert!(!reach.reaches(at(0.0), 7.0), "the clean one far off");
        assert!(reach.reaches(at(0.0), 0.0), "one of unknown size");
        assert!(!DirtReach::new(&[bus(0.0, 0.0)], false).reaches(at(0.0), 0.0));
    }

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
    fn snow_alone_is_drawn_and_the_windscreen_takes_its_share() {
        let snowy = VehicleDirt {
            snow: 0.7,
            snow_ahead: 0.25,
            ..Default::default()
        };
        let p = pack_all(&[snowy], DVec3::ZERO, [0.0; 3]);
        assert_eq!(p.n[0], 1.0);
        assert_eq!([p.rows[3][3], p.rows[4][3]], [0.7, 0.25]);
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

    /// Bit `i` of a cell's masks: whether body `i` is listed there.
    fn listed(g: &DirtGrid, x: usize, y: usize, i: usize) -> bool {
        let at = y * GRID_CELLS + x;
        g.cells[at / 2][2 * (at % 2) + i / 32] & (1 << (i % 32)) != 0
    }

    #[test]
    fn a_body_is_listed_in_the_cells_its_box_reaches() {
        // a bus 12 m long and 2.5 m wide heading north-east, one far away to the east, and
        // more bodies than a 32-bit mask holds
        let bus = |x: f64, heading: f32| VehicleDirt {
            spray: 0.5,
            origin: DVec3::new(x, 0.0, 0.0),
            right: Vec3::new(heading.cos(), -heading.sin(), 0.0),
            forward: Vec3::new(heading.sin(), heading.cos(), 0.0),
            min: Vec3::new(-1.25, -6.0, 0.0),
            max: Vec3::new(1.25, 6.0, 3.2),
            ..Default::default()
        };
        let mut list = vec![bus(0.0, 0.785), bus(200.0, 0.0)];
        list.extend(std::iter::repeat_n(bus(100.0, 0.0), 40));
        let p = pack_all(&list, DVec3::ZERO, [0.0; 3]);
        let g = p.grid;
        assert_eq!(g.at[3], GRID_CELLS as f32);
        let cell = |x: f32, y: f32| {
            (
                ((x - g.at[0]) / g.at[2]).floor() as usize,
                ((y - g.at[1]) / g.at[2]).floor() as usize,
            )
        };
        // every point of the first bus's outside lies in a cell that lists it, and none of
        // the cells round the far one does
        for k in 0..=20 {
            let t = k as f32 / 20.0;
            let local = Vec3::new(-1.39 + 2.78 * t, -6.14 + 12.28 * t, 1.0);
            let w = list[0].right * local.x + list[0].forward * local.y;
            let (x, y) = cell(w.x, w.y);
            assert!(listed(&g, x, y, 0), "{w}");
            assert!(!listed(&g, x, y, 1));
        }
        let (x, y) = cell(200.0, 0.0);
        assert!(listed(&g, x, y, 1) && !listed(&g, x, y, 0));
        // (body 33 in the second mask)
        let (x, y) = cell(100.0, 0.0);
        assert!(listed(&g, x, y, 33) && listed(&g, x, y, 2));
        // nothing dirty: no grid
        assert_eq!(pack_all(&[], DVec3::ZERO, [0.0; 3]).grid.at[3], 0.0);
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

    #[test]
    fn directional_traffic_dirt_is_packed_and_counted() {
        let hit = VehicleDirt {
            front: 0.7,
            left_side: 1.4,
            right_side: f32::NAN,
            ..Default::default()
        };
        assert!(hit.any());
        let p = pack_all(&[hit], DVec3::ZERO, [0.0; 3]);
        assert_eq!(p.n[0], 1.0);
        assert_eq!(p.dir[0], [0.7, 1.0, 0.0, 0.0]);
    }
}
