//! The figures a map brings with it: people dressed for the place, named by its
//! `humans.txt`. With "Character models: Improved" the game's own people are drawn as the
//! avatars; a map's own stay among them, or its author's work was never seen.

use crate::human::HumanType;
use std::sync::Arc;

/// The folders of `Humans/` that come with OMSI 2.
const STOCK: [&str; 2] = ["axyz", "other"];

/// How many of the people at least are avatars, on a map with nothing but figures of its own.
const AVATARS_LEAST: f32 = 0.5;

/// Which figures of the map's list are its own, and how many of the people drawn from them
/// keep them.
#[derive(Default)]
pub struct OwnFigures {
    figures: Vec<Arc<HumanType>>,
    kept: f32,
}

/// Whether a figure comes with OMSI 2 (`key`: `spawn::human_key`).
fn stock(key: &str) -> bool {
    key.split('/').next().is_some_and(|d| STOCK.contains(&d))
}

/// How many of the people of the map's own figures keep them, if `own` of all the people
/// drawn from its list are of such a figure (0 … 1).
fn kept(own: f32) -> f32 {
    ((1.0 - AVATARS_LEAST) / own.max(1e-3)).min(1.0)
}

impl OwnFigures {
    /// Of the people picked from a map's list, an entry listed twice counting twice.
    pub(super) fn of(list: &[Arc<HumanType>]) -> OwnFigures {
        let own =
            |t: &&Arc<HumanType>| !stock(&super::spawn::human_key(&t.def.path.to_string_lossy()));
        let share = list.iter().filter(own).count() as f32 / list.len().max(1) as f32;
        let mut figures: Vec<Arc<HumanType>> = Vec::new();
        for t in list.iter().filter(own) {
            if !figures.iter().any(|f| Arc::ptr_eq(f, t)) {
                figures.push(t.clone());
            }
        }
        OwnFigures {
            figures,
            kept: kept(share),
        }
    }

    /// Whether person `id`, of figure `ty`, is drawn as the map has them: always the same
    /// for the same person.
    pub fn keeps(&self, id: u32, ty: &Arc<HumanType>) -> bool {
        self.figures.iter().any(|f| Arc::ptr_eq(f, ty)) && {
            let h = (id as u64).wrapping_mul(0xD6E8_FEB8_6659_FD93) >> 32;
            (h as f32) < self.kept * (1u64 << 32) as f32
        }
    }

    /// How many different figures there are.
    pub fn len(&self) -> usize {
        self.figures.len()
    }

    pub fn is_empty(&self) -> bool {
        self.figures.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// (Grundorf's list as OMSI 2 has it: nothing of it is the map's own)
    #[test]
    fn what_comes_with_the_game_is_not_the_maps_own() {
        let own = |line: &str| !stock(&super::super::spawn::human_key(line));
        for line in [
            "humans\\axyz\\man02.hum",
            "humans\\axyz\\woman01.hum",
            "humans\\Other\\man01.hum",
            "humans\\other\\woman04.hum",
        ] {
            assert!(!own(line), "{line}");
        }
        for line in [
            "humans\\GSPNS\\man02.hum",
            "humans\\AddOn_DLP-Vol-3_KI-Menschen\\Frau_1\\Frau_1.hum",
            "Humans/Others/man01.hum",
        ] {
            assert!(own(line), "{line}");
        }
    }

    /// A few figures of the map's own are all seen; where there are no others, half of the
    /// people are avatars.
    #[test]
    fn at_least_half_of_the_people_are_avatars() {
        for own in [0.1f32, 0.4, 0.5, 0.8, 1.0] {
            let seen = own * kept(own);
            assert!(seen <= 0.5 + 1e-6, "{own}: {seen}");
            assert!(seen >= own.min(0.5) - 1e-6, "{own}: {seen}");
        }
    }

    /// Of a map's list with people of its own among the game's: theirs keep their look, the
    /// game's never do, and nobody changes from one look to the other.
    #[test]
    fn the_maps_own_people_stay_among_the_avatars() {
        let root = std::env::temp_dir().join(format!("omsi-own-figures-{}", std::process::id()));
        let load = |names: &[&str]| -> Vec<Arc<HumanType>> {
            for name in names {
                let file = root.join("Humans").join(name);
                std::fs::create_dir_all(file.parent().unwrap()).unwrap();
                std::fs::write(&file, "[model]\nmodel.cfg\n").unwrap();
                std::fs::write(file.with_file_name("model.cfg"), "").unwrap();
            }
            let list: Vec<String> = names.iter().map(|n| format!("humans\\{n}")).collect();
            crate::people::map_human_types(&root, &list)
        };
        let kept = |own: &OwnFigures, t| (0..2000).filter(|id| own.keeps(*id, t)).count();

        let stock = load(&["aXYZ/woman01.hum", "Other/man01.hum"]);
        let own = OwnFigures::of(&stock);
        assert!(own.is_empty());
        assert_eq!(kept(&own, &stock[0]), 0);

        let mixed = load(&["aXYZ/woman01.hum", "Rio/ana.hum"]);
        let own = OwnFigures::of(&mixed);
        assert_eq!(own.len(), 1);
        assert_eq!((kept(&own, &mixed[0]), kept(&own, &mixed[1])), (0, 2000));

        let all = load(&["Rio/ana.hum", "Rio/ana.hum", "Rio/edu.hum"]);
        let own = OwnFigures::of(&all);
        assert_eq!(own.len(), 2);
        assert!((900..1100).contains(&kept(&own, &all[0])));
        std::fs::remove_dir_all(&root).ok();
    }
}
