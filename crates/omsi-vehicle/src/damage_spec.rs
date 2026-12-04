//! How a vehicle takes damage in openOMSI's realistic damage (the `realistic_damage`
//! setting): the `.bus` / `.ovh` keywords a modder tunes it with, and where the engine sits.
//! OMSI 2 skips every one of these keywords; a vehicle works without any of them.
//!
//! | Keyword | Lines | Meaning |
//! |---|---|---|
//! | `[damage_off]` | - | no dents, scratches, broken glass or engine damage |
//! | `[damage_stiffness]` | factor | how hard the body is: 2 dents half as deep, 0.5 twice |
//! | `[damage_max_depth]` | metres | how far a panel can be pushed in at most (0.35) |
//! | `[damage_no_scratches]` | - | the paint takes no scratches |
//! | `[damage_rigid]` | mesh | this mesh is never dented (a frame, the chassis) |
//! | `[damage_glass]` | mesh, kind | a pane's glass: `laminated`, `tempered` or `none` |
//! | `[damage_engine]` | x, y, z | where the engine is (the body's frame) |
//! | `[damage_engine_none]` | - | no engine to damage: an electric bus, a trolleybus |
//! | `[damage_engine_toughness]` | factor | 2: the engine takes half the damage |
//! | `[damage_smoke]` | x, y, z | where a damaged engine's smoke leaves the body |

use crate::sound::SoundCfg;

/// What a pane is made of, which decides how it breaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GlassKind {
    /// Chosen by the mesh's name and place: the windscreen is laminated, the rest tempered.
    #[default]
    Auto,
    /// A windscreen: it cracks in a web round the blow and stays in its frame.
    Laminated,
    /// A side or rear window: it crumbles into small cubes all over and mostly falls out.
    Tempered,
    /// Not glass at all (a mesh whose name only sounds like it), or glass that never breaks.
    None,
}

impl GlassKind {
    pub fn parse(s: &str) -> GlassKind {
        match s.trim().to_ascii_lowercase().as_str() {
            "laminated" | "windscreen" | "windshield" | "verbund" => GlassKind::Laminated,
            "tempered" | "toughened" | "safety" | "esg" => GlassKind::Tempered,
            "none" | "off" | "unbreakable" | "no" => GlassKind::None,
            _ => GlassKind::Auto,
        }
    }
}

/// Where the engine is, as the `.bus` file says it.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum EnginePlace {
    /// Found from the sound configuration, if it can be found reliably (see
    /// [`engine_from_sounds`]).
    #[default]
    Auto,
    /// `[damage_engine]`.
    At([f32; 3]),
    /// `[damage_engine_none]`.
    None,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DamageSpec {
    pub off: bool,
    pub stiffness: f32,
    pub max_depth: Option<f32>,
    pub scratches: bool,
    pub rigid_meshes: Vec<String>,
    pub glass: Vec<(String, GlassKind)>,
    pub engine: EnginePlace,
    pub engine_toughness: f32,
    pub smoke: Option<[f32; 3]>,
    /// The engine's place found in the sound configuration when the vehicle was loaded
    /// (`EnginePlace::Auto` only; None when it could not be told reliably).
    pub engine_found: Option<[f32; 3]>,
}

impl Default for DamageSpec {
    fn default() -> Self {
        DamageSpec {
            off: false,
            stiffness: 1.0,
            max_depth: None,
            scratches: true,
            rigid_meshes: Vec::new(),
            glass: Vec::new(),
            engine: EnginePlace::Auto,
            engine_toughness: 1.0,
            smoke: None,
            engine_found: None,
        }
    }
}

fn finite_or(x: f32, or: f32) -> f32 {
    if x.is_finite() { x } else { or }
}

impl DamageSpec {
    /// Read a `[damage_*]` keyword; false when `keyword` is none of them.
    pub fn read(&mut self, keyword: &str, r: &mut omsi_cfg::CfgReader<'_>) -> bool {
        match keyword {
            "damage_off" => self.off = true,
            "damage_stiffness" => self.stiffness = finite_or(r.f32(), 1.0).clamp(0.1, 20.0),
            "damage_max_depth" => {
                self.max_depth = Some(finite_or(r.f32(), 0.35).abs().clamp(0.0, 2.0))
            }
            "damage_no_scratches" => self.scratches = false,
            "damage_rigid" => self.rigid_meshes.push(r.str().trim().to_string()),
            "damage_glass" => {
                let mesh = r.str().trim().to_string();
                let kind = GlassKind::parse(r.str());
                self.glass.push((mesh, kind));
            }
            "damage_engine" => {
                let p = r.f32s::<3>();
                if p.iter().all(|x| x.is_finite()) {
                    self.engine = EnginePlace::At(p);
                }
            }
            "damage_engine_none" => self.engine = EnginePlace::None,
            "damage_engine_toughness" => {
                self.engine_toughness = finite_or(r.f32(), 1.0).clamp(0.05, 50.0)
            }
            "damage_smoke" => {
                let p = r.f32s::<3>();
                if p.iter().all(|x| x.is_finite()) {
                    self.smoke = Some(p);
                }
            }
            _ => return false,
        }
        true
    }

    /// Where the engine is: the file's own place, else the one found in the sounds.
    pub fn engine_pos(&self) -> Option<[f32; 3]> {
        match self.engine {
            EnginePlace::At(p) => Some(p),
            EnginePlace::None => None,
            EnginePlace::Auto => self.engine_found,
        }
    }

    /// Whether `name` (a mesh's file or `[mesh_ident]`) is the mesh a keyword names: the
    /// same name, or the same file without its folder, either case.
    pub fn names(listed: &str, name: &str) -> bool {
        let tail = |s: &str| {
            s.rsplit(['\\', '/'])
                .next()
                .unwrap_or(s)
                .trim()
                .to_ascii_lowercase()
        };
        !listed.is_empty() && tail(listed) == tail(name)
    }

    pub fn is_rigid(&self, names: &[&str]) -> bool {
        self.rigid_meshes
            .iter()
            .any(|l| names.iter().any(|n| Self::names(l, n)))
    }

    pub fn glass_kind(&self, names: &[&str]) -> GlassKind {
        self.glass
            .iter()
            .rev()
            .find(|(l, _)| names.iter().any(|n| Self::names(l, n)))
            .map(|(_, k)| *k)
            .unwrap_or(GlassKind::Auto)
    }
}

/// The engine's place as the sound configuration tells it, or None when it does not tell
/// it reliably.
///
/// An engine's running sounds are those whose pitch, volume or condition follows the
/// engine's speed (`engine_n`, the OMSI 2 buses' variable); OMSI places a 3D sound where
/// it comes from, so theirs sit at the engine. Taken only when at least one such sound has
/// a place of its own (one at the model's origin is a sound heard all round, no place), and
/// when they agree: at least two thirds of them within 2.5 m of their middle along the bus.
/// A bus whose engine sounds are not placed, or placed all over, has no engine found.
pub fn engine_from_sounds(cfg: &SoundCfg) -> Option<[f32; 3]> {
    const ENGINE_VARS: [&str; 4] = ["engine_n", "motor_n", "engine_rpm", "motor_rpm"];
    let follows_engine = |v: &str| {
        let v = v.trim().to_ascii_lowercase();
        ENGINE_VARS.contains(&v.as_str())
    };
    let mut places: Vec<[f32; 3]> = cfg
        .sounds
        .iter()
        .filter(|s| {
            follows_engine(&s.pitch_variable)
                || s.vol_curves.iter().any(|c| follows_engine(&c.variable))
                || s.conditions.iter().any(|c| follows_engine(&c.variable))
        })
        .filter_map(|s| s.pos)
        .filter(|p| p.iter().all(|x| x.is_finite()))
        .filter(|p| (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt() > 0.3)
        .collect();
    if places.is_empty() {
        return None;
    }
    places.sort_by(|a, b| a[1].total_cmp(&b[1]));
    let middle = places[places.len() / 2][1];
    let near: Vec<[f32; 3]> = places
        .iter()
        .copied()
        .filter(|p| (p[1] - middle).abs() <= 2.5)
        .collect();
    if near.len() * 3 < places.len() * 2 {
        return None;
    }
    let n = near.len() as f32;
    let mean = near.iter().fold([0.0f32; 3], |a, p| {
        [a[0] + p[0] / n, a[1] + p[1] / n, a[2] + p[2] / n]
    });
    // (an engine is under the floor or behind the rear axle, not out at a side mirror)
    if mean[0].abs() > 1.5 {
        return None;
    }
    Some(mean)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(text: &str) -> SoundCfg {
        SoundCfg::parse(&omsi_cfg::CfgFile::from_str("sound.cfg", text))
    }

    #[test]
    fn the_engine_is_found_where_its_placed_sounds_agree() {
        let c = cfg(
            "[loopsound]\nengine.wav\n44100\nengine_n\n1000\n1\n\n[3d]\n0\n-4.8\n0.9\n15\n\n\
             [loopsound]\nengine_hi.wav\n44100\nengine_n\n2000\n1\n\n[3d]\n0.2\n-5.2\n0.7\n15\n\n\
             [loopsound]\nwind.wav\n44100\nvelocity\n50\n1\n\n[3d]\n0\n5\n2\n15\n",
        );
        let p = engine_from_sounds(&c).unwrap();
        assert!((p[1] + 5.0).abs() < 0.01, "{p:?}");
    }

    #[test]
    fn no_engine_without_placed_or_agreeing_sounds() {
        // heard all round: no place
        let c = cfg("[loopsound]\nengine.wav\n44100\nengine_n\n1000\n1\n\n[3d]\n0\n0\n0\n15\n");
        assert_eq!(engine_from_sounds(&c), None);
        // no placed sound at all
        let c = cfg("[loopsound]\nengine.wav\n44100\nengine_n\n1000\n1\n");
        assert_eq!(engine_from_sounds(&c), None);
        // all over the bus
        let c = cfg(
            "[loopsound]\na.wav\n44100\nengine_n\n1000\n1\n\n[3d]\n0\n5\n1\n15\n\n\
             [loopsound]\nb.wav\n44100\nengine_n\n1000\n1\n\n[3d]\n0\n-5\n1\n15\n",
        );
        assert_eq!(engine_from_sounds(&c), None);
    }

    #[test]
    fn keywords_tune_and_name_meshes_by_file() {
        let f = omsi_cfg::CfgFile::from_str(
            "x.bus",
            "[damage_stiffness]\n2\n\n[damage_glass]\nmodel\\Fenster_vorne.o3d\nlaminated\n\n\
             [damage_engine]\n0\n-5\n0.8\n\n[damage_rigid]\nchassis.o3d\n",
        );
        let mut s = DamageSpec::default();
        let mut r = f.reader();
        while let Some(k) = r.next_keyword() {
            assert!(s.read(&k, &mut r), "{k}");
        }
        assert_eq!(s.stiffness, 2.0);
        assert_eq!(s.engine_pos(), Some([0.0, -5.0, 0.8]));
        assert_eq!(s.glass_kind(&["fenster_vorne.o3d"]), GlassKind::Laminated);
        assert!(s.is_rigid(&["model/chassis.o3d"]));
        assert!(!s.is_rigid(&["body.o3d"]));
    }
}
