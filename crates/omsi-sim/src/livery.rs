//! The livery of the vehicle the player drives: its file, its paint, its fleet number and
//! its plate. The AI's buses of the same file leave them alone (#3477): a bus of one's own
//! repaint standing at the next stop with one's own plate reads as a copy of one's own bus.

use hashbrown::HashMap;
use std::path::{Path, PathBuf};

/// What a vehicle shows to tell it from the others of its type: the file (as the vehicle
/// lists and the ailists name it, under the content root), the paint scheme's name (the
/// model's own paint when it has none of the list) and the fleet number and plate the
/// scripts' `number` and `ident` strings hold.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlayerLivery {
    pub bus: PathBuf,
    pub paint: String,
    pub number: String,
    pub ident: String,
}

impl PlayerLivery {
    /// What `v` shows.
    pub fn of(v: &crate::VehicleInstance) -> PlayerLivery {
        PlayerLivery {
            bus: v.ty.def.path.clone(),
            paint: v
                .host
                .paint_scheme
                .flatten()
                .and_then(|i| v.ty.paint_schemes.get(i))
                .map(|s| s.name.clone())
                .unwrap_or_else(|| v.ty.def.default_paint.clone()),
            number: v.number(),
            ident: v.ident(),
        }
    }

    /// Allocation-free check whether `self` already matches `PlayerLivery::of(v)`.
    pub fn matches(&self, v: &crate::VehicleInstance) -> bool {
        let paint = v
            .host
            .paint_scheme
            .flatten()
            .and_then(|i| v.ty.paint_schemes.get(i))
            .map(|s| s.name.as_str())
            .unwrap_or(v.ty.def.default_paint.as_str());
        self.bus == v.ty.def.path
            && self.paint == paint
            && self.number == v.number_str()
            && self.ident == v.ident_str()
    }

    /// Is `ty` the player's own vehicle file?
    pub fn is_bus_of(&self, ty: &crate::VehicleType) -> bool {
        self.bus == ty.def.path
    }

    /// Does `name` (a paint scheme's name, or a `[aigroup_depot_typgroup_2]` line's repaint)
    /// name the player's paint? An unknown paint (no name at all) is nobody's.
    pub fn is_paint(&self, name: &str) -> bool {
        let mine = self.paint.trim();
        !mine.is_empty() && mine.eq_ignore_ascii_case(name.trim())
    }

    /// Does `number` or `plate` name the player's own fleet number or plate?
    pub fn is_number_or_plate(&self, number: &str, plate: &str) -> bool {
        let (mine, plate_mine) = (self.number.trim(), self.ident.trim());
        (!mine.is_empty() && mine.eq_ignore_ascii_case(number.trim()))
            || (!plate_mine.is_empty() && plate_mine.eq_ignore_ascii_case(plate.trim()))
    }
}

impl crate::vehicle::PaintScheme {
    /// openOMSI's own test bus livery: for the player and for a depot list that names it. The
    /// random traffic of a map set in 1989 does not wear it.
    pub fn only_when_named(&self) -> bool {
        omsi_cfg::builtin::is_ours(&self.dir)
    }
}

impl crate::VehicleType {
    /// The paint schemes a bus of the traffic draws from.
    pub fn traffic_schemes(&self) -> Vec<usize> {
        // (openOMSI's own bicycle has no other paints)
        let ours = omsi_cfg::builtin::is_ours(&self.def.path);
        (0..self.paint_schemes.len())
            .filter(|i| ours || !self.paint_schemes[*i].only_when_named())
            .collect()
    }

    /// Texture substitutions of a paint scheme: default `[CTCTexture]` file (lower case) →
    /// replacement file, plus the folder to search first.
    pub fn scheme_substitutions(
        &self,
        scheme: usize,
        find_texture: fn(&str, &[&Path]) -> Option<PathBuf>,
    ) -> (HashMap<String, String>, Option<PathBuf>) {
        let mut map = HashMap::new();
        let Some(s) = self.paint_schemes.get(scheme) else {
            return (map, None);
        };
        for (ctc_name, file) in &s.textures {
            // The picture is the scheme folder's, named in full; one the folder has not
            // is looked for where the model's own textures are. Only what the `.cti` names
            // comes from the scheme folder: the folder is no search path for the rest of
            // the model's textures - with it first in line, a same-named file left there
            // for another scheme (the IK-103's yellow `sedista-diffuse.bmp` beside the grey
            // bars schemes) painted the details of every scheme of the folder.
            let value = match find_texture(file, &[s.dir.as_path()]) {
                Some(full) => full.to_string_lossy().into_owned(),
                None => file.clone(),
            };
            for (name, default) in &self.model.ctc_textures {
                if name.eq_ignore_ascii_case(ctc_name) {
                    map.insert(default.to_ascii_lowercase(), value.clone());
                }
            }
            // a slot written as a file's name is that texture itself: a wheel, a seat, the
            // dots of a display, which the model gives no `[CTCTexture]`
            if ctc_name.contains('.') {
                map.entry(ctc_name.trim().to_ascii_lowercase())
                    .or_insert(value);
            }
        }
        (map, Some(s.dir.clone()))
    }
}

/// How many lines of the map's `registrations.txt` a random vehicle tries for its free plate
/// before it takes the player's own plate after all (#3477).
const FREE_PLATE_TRIES: usize = 7;

/// Fleet number and plate of a random-traffic vehicle. The caller must put these into
/// `VehicleHost::initial_number` and `initial_ident` before making the instance: vehicle
/// scripts may copy `ident` into the string variable their plate texture reads in `{init}`,
/// and writing the strings after the instance was made left that texture blank (#3607).
pub fn ai_identity(
    ty: &crate::VehicleType,
    seed: u64,
    mut free_registration: impl FnMut(u64) -> Option<String>,
    mine: Option<&PlayerLivery>,
) -> (Option<String>, Option<String>) {
    let (mut number, mut ident) = (None, None);
    // A vehicle with a `[number]` list takes a number of it at random and the plate beside it,
    // else the plate its mode makes of the number (TRoadVehicleInst.virtual_11 at 0x7e7b51).
    // Step past the player's own number and plate (#3477), as the old draw after `{init}` did.
    let numbers = ty.def.numbers_with_plates();
    if !numbers.is_empty() {
        let at = (seed.rotate_left(29) % numbers.len() as u64) as usize;
        let (n, plate) = (0..numbers.len())
            .map(|k| &numbers[(at + k) % numbers.len()])
            .find(|(n, plate)| !mine.is_some_and(|p| p.is_number_or_plate(n, plate)))
            .unwrap_or(&numbers[at]);
        number = Some(n.clone());
        if ty.def.registration_mode != 1 {
            ident = Some(if plate.is_empty() {
                ty.def.plate_of_number(n)
            } else {
                plate.clone()
            });
        }
    }
    // A free plate is one of the map's registrations.txt, whether or not there is a number;
    // try further lines while the free one is the player's own (#3477).
    if ty.def.registration_mode == 1 {
        let mut seed = seed.rotate_left(17);
        let mut plate = free_registration(seed);
        for _ in 0..FREE_PLATE_TRIES {
            if !plate
                .as_deref()
                .is_some_and(|r| mine.is_some_and(|p| p.is_number_or_plate("", r)))
            {
                break;
            }
            seed = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
            plate = free_registration(seed);
        }
        ident = plate;
    }
    (number, ident)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn livery() -> PlayerLivery {
        PlayerLivery {
            bus: PathBuf::from("Vehicles/MAN_SD200/sd200.bus"),
            paint: "BVG Gelb".into(),
            number: "1234".into(),
            ident: "B-V 1234".into(),
        }
    }

    #[test]
    fn a_livery_names_its_own_paint_number_and_plate() {
        let l = livery();
        assert!(l.is_paint("BVG Gelb") && l.is_paint(" bvg gelb "));
        assert!(!l.is_paint("BVG Rot") && !l.is_paint(""));
        assert!(l.is_number_or_plate("1234", "B-V 1234"));
        assert!(l.is_number_or_plate(" 1234 ", ""));
        assert!(l.is_number_or_plate("", "b-v 1234"));
        assert!(!l.is_number_or_plate("5678", "B-V 5678"));
    }

    #[test]
    fn an_unknown_paint_or_number_is_nobodys() {
        let l = PlayerLivery {
            paint: "  ".into(),
            number: String::new(),
            ident: String::new(),
            ..livery()
        };
        assert!(!l.is_paint("BVG Gelb"));
        assert!(!l.is_number_or_plate("1234", "B-V 1234"));
    }
}
