//! The check of the bus before a duty: what a driver goes through before leaving, each item
//! ticked once it was really operated or looked at. What the bus does not have is not asked.

use crate::VehicleInstance;
use glam::{DVec3, Vec2, Vec3};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    Lights,
    Indicators,
    Doors,
    Display,
    Mirrors,
    Dirt,
    Damage,
}

impl Item {
    /// Its name as the interface has it (a key of the locale).
    pub fn name(self) -> &'static str {
        match self {
            Item::Lights => "Headlights",
            Item::Indicators => "Indicators",
            Item::Doors => "Doors",
            Item::Display => "Destination display",
            Item::Mirrors => "Mirrors",
            Item::Dirt => "Dirt",
            Item::Damage => "Damage",
        }
    }
}

/// The bus is dirty enough to be washed from here (0 clean, 1 as dirty as it gets).
const DIRTY: f32 = 0.5;
/// Faster than this the bus has left, checked or not (m/s).
const LEFT: f32 = 2.0;
/// From how far off the bus is still looked at (m).
const SIGHT: f32 = 25.0;
/// A mirror is looked at within this of the middle of the view (cosine), and this long (s).
const TOWARDS: f32 = 0.93;
const LOOK: f32 = 0.4;

/// The four sides of a bus, one bit each.
const FRONT: u8 = 1;
const ALL_ROUND: u8 = 15;

/// What the check goes by, this frame.
pub struct Now<'a> {
    pub bus: &'a VehicleInstance,
    /// The view: where from and which way.
    pub eye: DVec3,
    pub towards: Vec3,
    pub in_cab: bool,
    /// The indicators: 0 off, 1 left, 2 right, 3 both.
    pub indicator: u8,
    pub dt: f32,
}

/// One check under way.
#[derive(Clone, Debug, Default)]
pub struct Check {
    items: Vec<(Item, bool)>,
    lights_were: Option<bool>,
    doors_opened: bool,
    /// The indicators and the mirrors done so far: 1 left, 2 right.
    flashed: u8,
    mirrors: u8,
    looked: [f32; 2],
    /// The sides seen from outside.
    round: u8,
    ticked: Vec<Item>,
}

fn on(v: &VehicleInstance, name: &str) -> bool {
    v.var(name).unwrap_or(0.0) > 0.5
}

/// The dipped or high beam is on (nothing for a bus whose scripts name neither).
fn lights(v: &VehicleInstance) -> Option<bool> {
    let known = ["lights_abbl", "lights_main", "lights_fern"];
    let any = known.iter().any(|n| v.var(n).is_some());
    any.then(|| known.iter().any(|n| on(v, n)))
}

/// Any door is open (nothing for a bus without doors that open).
fn doors(v: &VehicleInstance) -> Option<bool> {
    let pantograph = v.pantograph_var();
    (0..32)
        .map_while(|n| {
            let name = format!("door_{n}");
            v.var(&name).map(|x| (name, x))
        })
        .filter(|(name, _)| pantograph.is_none_or(|p| !p.eq_ignore_ascii_case(name)))
        .fold(None, |open, (_, x)| Some(open.unwrap_or(false) || x > 0.05))
}

/// The bus's side mirrors: which of them it has (1 left, 2 right).
fn side_of(c: &omsi_vehicle::Camera) -> u8 {
    match c.pos[0] {
        x if x < -0.3 => 1,
        x if x > 0.3 => 2,
        _ => 0,
    }
}

/// The bus needs washing.
pub fn dirty(v: &VehicleInstance) -> bool {
    v.dirt > DIRTY
}

impl Check {
    /// The check of `v`, everything still to do.
    pub fn new(v: &VehicleInstance) -> Check {
        let sides =
            v.ty.def
                .cameras_reflexion
                .iter()
                .fold(0, |s, c| s | side_of(c));
        let has = [
            (Item::Lights, lights(v).is_some()),
            (
                Item::Indicators,
                v.var("lights_blinker_l").is_some() || v.var("lights_sw_blinker").is_some(),
            ),
            (Item::Doors, doors(v).is_some()),
            (Item::Display, v.host.hof.is_some()),
            (Item::Mirrors, sides != 0),
            (Item::Dirt, true),
            (Item::Damage, true),
        ];
        Check {
            items: (has.into_iter().filter(|x| x.1).map(|x| (x.0, false))).collect(),
            // (a mirror the bus does not have need not be looked at)
            mirrors: 3 & !sides,
            ..Default::default()
        }
    }

    pub fn items(&self) -> &[(Item, bool)] {
        &self.items
    }

    /// How many are still to be done.
    pub fn left(&self) -> usize {
        self.items.iter().filter(|x| !x.1).count()
    }

    /// One frame: the items ticked in it. Nothing at all once the bus has driven off.
    pub fn step(&mut self, now: &Now) -> Option<Vec<Item>> {
        let v = now.bus;
        if v.physics.speed.abs() > LEFT {
            return None;
        }
        if let Some(lit) = lights(v) {
            // (lit already as the check began: put out and on again, or looked at)
            if lit && self.lights_were == Some(false) || lit && self.round & FRONT != 0 {
                self.tick(Item::Lights);
            }
            self.lights_were = Some(lit);
        }
        self.flashed |= now.indicator & 3;
        match doors(v) {
            Some(true) => self.doors_opened = true,
            Some(false) if self.doors_opened => self.tick(Item::Doors),
            _ => {}
        }
        if now.in_cab {
            self.look_in_mirrors(now);
        } else {
            self.look_round(now);
        }
        for (item, done) in [
            (Item::Indicators, self.flashed == 3),
            (Item::Mirrors, self.mirrors == 3),
            (Item::Display, self.round & FRONT != 0),
            (Item::Dirt, self.round == ALL_ROUND),
            (Item::Damage, self.round == ALL_ROUND),
        ] {
            if done {
                self.tick(item);
            }
        }
        Some(self.take_ticked())
    }

    fn look_in_mirrors(&mut self, now: &Now) {
        let rotation = now.bus.body_rotation();
        for (k, side) in [1u8, 2].into_iter().enumerate() {
            let seen = now.bus.ty.def.cameras_reflexion.iter().any(|c| {
                let at = now.bus.position + rotation.transform_point3(c.pos.into()).as_dvec3();
                let way = (at - now.eye).as_vec3().normalize_or_zero();
                side_of(c) == side && way.dot(now.towards) > TOWARDS
            });
            self.looked[k] = if seen { self.looked[k] + now.dt } else { 0.0 };
            if self.looked[k] >= LOOK {
                self.mirrors |= side;
            }
        }
    }

    /// Which side of the bus the view is on, when it looks at the bus.
    fn look_round(&mut self, now: &Now) {
        let v = now.bus;
        let bb = (v.ty.body_box()).unwrap_or([2.5, 12.0, 3.0, 0.0, 0.0, 1.5]);
        let (s, c) = v.heading.to_radians().sin_cos();
        let d = now.eye - v.position;
        let at = Vec2::new((d.x * c - d.y * s) as f32, (d.x * s + d.y * c) as f32);
        let to_bus = (-d.as_vec3() + Vec3::Z * bb[5]).normalize_or_zero();
        self.round |= side_seen(at, bb, to_bus.dot(now.towards));
    }

    fn tick(&mut self, item: Item) {
        if let Some(x) = self.items.iter_mut().find(|x| *x == &(item, false)) {
            x.1 = true;
            self.ticked.push(item);
        }
    }

    fn take_ticked(&mut self) -> Vec<Item> {
        std::mem::take(&mut self.ticked)
    }
}

/// The side of a body `bb` that is looked at from `at` (its own frame: x right, y forward),
/// `facing` being how straight the look goes at its middle.
fn side_seen(at: Vec2, bb: [f32; 6], facing: f32) -> u8 {
    let (x, y) = (at.x - bb[3], at.y - bb[4]);
    let (beside, along) = (x.abs() - bb[0] * 0.5, y.abs() - bb[1] * 0.5);
    let far = beside.max(along);
    // (close to a long bus its middle is out of the view although the side fills it)
    if !(0.0..SIGHT).contains(&far) || facing < 0.0 {
        return 0;
    }
    match (along > beside, y > 0.0, x > 0.0) {
        (true, true, _) => FRONT,
        (true, false, _) => 2,
        (false, _, true) => 4,
        (false, _, false) => 8,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BUS: [f32; 6] = [2.5, 12.0, 3.0, 0.0, 0.0, 1.5];

    #[test]
    fn each_side_is_seen_from_its_own_place() {
        let seen = |x, y| side_seen(Vec2::new(x, y), BUS, 1.0);
        assert_eq!(seen(0.0, 10.0), FRONT);
        let all = seen(0.0, 10.0) | seen(0.0, -10.0) | seen(5.0, 0.0) | seen(-5.0, 0.0);
        assert_eq!(all, ALL_ROUND);
    }

    #[test]
    fn a_look_away_from_far_off_or_from_inside_is_none() {
        assert_eq!(side_seen(Vec2::new(0.0, 10.0), BUS, -0.5), 0);
        assert_eq!(side_seen(Vec2::new(0.0, 60.0), BUS, 1.0), 0);
        assert_eq!(side_seen(Vec2::ZERO, BUS, 1.0), 0);
    }

    #[test]
    fn a_ticked_item_is_told_once() {
        let mut check = Check {
            items: vec![(Item::Doors, false), (Item::Dirt, false)],
            ..Default::default()
        };
        check.tick(Item::Doors);
        assert_eq!(check.take_ticked(), [Item::Doors]);
        assert!(check.take_ticked().is_empty());
        check.tick(Item::Doors);
        assert!(check.take_ticked().is_empty());
        assert_eq!(check.left(), 1);
    }

    fn vehicle_with_vars(vars: &[&str], pantograph: Option<&str>) -> VehicleInstance {
        let program = omsi_script::compile(&omsi_script::CompileInput {
            builtin_vars: vars.iter().map(|s| (*s).to_string()).collect(),
            ..Default::default()
        });
        assert!(program.errors.is_empty(), "{:?}", program.errors);
        let def = omsi_vehicle::Vehicle {
            pantograph_var: pantograph.map(str::to_string),
            ..Default::default()
        };
        let ty = std::sync::Arc::new(crate::VehicleType {
            def,
            model: Default::default(),
            model_dir: Default::default(),
            program: std::sync::Arc::new(program),
            meshes: Vec::new(),
            lod_meshes: Vec::new(),
            paint_schemes: Vec::new(),
            texchanges: Vec::new(),
            wheel_meshes: Vec::new(),
            suspension_axles: Vec::new(),
            missing_packs: Vec::new(),
            mesh_bounds: Vec::new(),
            mesh_boxes: Vec::new(),
        });
        VehicleInstance::new(ty, crate::VehicleHost::new(Default::default()))
    }

    #[test]
    fn a_pantograph_door_variable_does_not_block_the_doors_check() {
        let mut tram = vehicle_with_vars(&["door_0", "door_1"], Some("Door_0"));
        tram.set_var("door_0", 1.0); // pantograph raised
        tram.set_var("door_1", 0.0); // passenger door closed
        assert_eq!(doors(&tram), Some(false));
        let mut check = Check::new(&tram);
        assert!(check.items().contains(&(Item::Doors, false)));
        let step = |check: &mut Check, tram: &VehicleInstance| {
            check.step(&Now {
                bus: tram,
                eye: DVec3::ZERO,
                towards: Vec3::Y,
                in_cab: true,
                indicator: 0,
                dt: 0.1,
            })
        };
        tram.set_var("door_1", 1.0);
        assert_eq!(step(&mut check, &tram), Some(Vec::new()));
        tram.set_var("door_1", 0.0);
        assert_eq!(step(&mut check, &tram), Some(vec![Item::Doors]));
        assert!(check.items().contains(&(Item::Doors, true)));

        let mut panto_only = vehicle_with_vars(&["door_0"], Some("door_0"));
        panto_only.set_var("door_0", 1.0);
        assert_eq!(doors(&panto_only), None);
        assert!(
            !Check::new(&panto_only)
                .items()
                .iter()
                .any(|x| x.0 == Item::Doors)
        );
    }
}
