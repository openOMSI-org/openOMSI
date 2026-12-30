//! The driver's character a player picks for themself: one of the "High quality" people (the
//! Microsoft Rocketbox avatars, `omsi_platform::avatars`), whichever people the passengers are
//! drawn as. It sits at the wheel, walks about on foot and is what the other players see: its
//! name goes over the network as a figure file that no installation has
//! (`Humans/openOMSI/Male_Adult_03.hum`), so an older game, or one without the avatars on its
//! disk, draws the map's driver in its place.
//!
//! The models are read on a worker, pictures and all, the first time somebody wears them; until
//! then [`get`] gives nothing and the map's driver sits there. [`generation`] counts what
//! changes: the pick, a model that has arrived.

use omsi_sim::human::HumanType;
use omsi_sim::human::avatar::AvatarInfo;
use omsi_texture::TextureData;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

/// The folder of the figure files that stand for characters.
const FOLDER: &str = "Humans/openOMSI/";
/// Their pictures are kept no larger than this (as many as twenty of them on a server).
const LARGEST: u32 = 1024;

/// The characters to choose from, by what they are: the name shown, how their files begin and
/// their numbers. (The children of the pack do not drive; the launcher's list is
/// `launcher/ui/js/characters.js`.)
const GROUPS: [(&str, &[(&str, &[u8])]); 12] = [
    (
        "Man",
        &[(
            "Male_Adult",
            &[
                1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 18, 20,
            ],
        )],
    ),
    (
        "Woman",
        &[(
            "Female_Adult",
            &[1, 2, 3, 4, 5, 6, 7, 8, 9, 11, 12, 13, 14, 15, 17],
        )],
    ),
    ("Businessman", &[("Business_Male", &[1, 2, 3, 4, 5, 6, 7])]),
    ("Businesswoman", &[("Business_Female", &[1, 2, 3, 4])]),
    ("Police officer", &[("Police_Male", &[1])]),
    (
        "Security guard",
        &[("Security_Male", &[1]), ("Security_Female", &[1])],
    ),
    (
        "Medical staff",
        &[("Medical_Male", &[2]), ("Medical_Female", &[3])],
    ),
    (
        "Construction worker",
        &[
            ("Construction_Male", &[1, 7, 8]),
            ("Construction_Female", &[1]),
        ],
    ),
    ("Athlete", &[("Sports_Male", &[4]), ("Sports_Female", &[2])]),
    ("Courier", &[("Delivery_Male", &[1])]),
    ("Gardener", &[("Gardener_Male", &[1])]),
    ("Lumberjack", &[("Wood_Male", &[1])]),
];

/// Every character: its id, what it is, and which one of those (from 1).
pub fn all() -> impl Iterator<Item = (String, &'static str, usize)> {
    GROUPS.iter().flat_map(|(name, files)| {
        files
            .iter()
            .flat_map(|(file, numbers)| numbers.iter().map(move |n| format!("{file}_{n:02}")))
            .enumerate()
            .map(move |(k, id)| (id, *name, k + 1))
    })
}

enum Model {
    Reading,
    Ready(Arc<HumanType>),
    /// Not to be read: the map's driver stays.
    Bad,
}

#[derive(Default)]
struct Characters {
    /// The files of the pack on this computer.
    files: HashMap<String, (AvatarInfo, PathBuf)>,
    models: HashMap<String, Model>,
    pictures: HashMap<PathBuf, Arc<TextureData>>,
    /// The player's own pick ("": the map's driver).
    mine: String,
}

static GENERATION: AtomicU64 = AtomicU64::new(1);

fn characters() -> MutexGuard<'static, Characters> {
    static ALL: std::sync::LazyLock<Mutex<Characters>> = std::sync::LazyLock::new(Default::default);
    ALL.lock().unwrap_or_else(|e| e.into_inner())
}

/// Counts the changes: another pick, a model read.
pub fn generation() -> u64 {
    GENERATION.load(Ordering::Acquire)
}

/// The figure file that names character `id`.
pub fn figure(id: &str) -> String {
    format!("{FOLDER}{id}.hum")
}

/// The character a figure file names.
pub fn id_of(figure: &str) -> Option<&str> {
    let id = figure.strip_prefix(FOLDER)?.strip_suffix(".hum")?;
    (!id.is_empty() && !id.contains('/')).then_some(id)
}

/// The avatars found on this computer.
pub fn known() -> bool {
    !characters().files.is_empty()
}

/// The avatars of the pack on this computer, with their files.
pub fn install(files: impl IntoIterator<Item = (AvatarInfo, PathBuf)>) {
    let mut c = characters();
    c.files = files
        .into_iter()
        .filter(|(a, _)| !a.child)
        .map(|(a, p)| (a.id.clone(), (a, p)))
        .collect();
    GENERATION.fetch_add(1, Ordering::AcqRel);
}

/// The player's own pick ("" the map's driver).
pub fn choose(id: &str) {
    let mut c = characters();
    if c.mine != id {
        c.mine = id.to_string();
        GENERATION.fetch_add(1, Ordering::AcqRel);
    }
}

/// The figure the other players are told: the player's pick, here already or not (None: the
/// map's driver).
pub fn told() -> Option<PathBuf> {
    let c = characters();
    (!c.mine.is_empty()).then(|| figure(&c.mine).into())
}

/// The player's own character, once it is read.
pub fn mine() -> Option<Arc<HumanType>> {
    let id = characters().mine.clone();
    get(&id)
}

/// The player's own character is being read.
pub fn reading_mine() -> bool {
    mine().is_none() && {
        let c = characters();
        matches!(c.models.get(&c.mine), Some(Model::Reading))
    }
}

/// Character `id`; None while it is read, and for one that is not on this computer.
pub fn get(id: &str) -> Option<Arc<HumanType>> {
    let mut c = characters();
    match c.models.get(id) {
        Some(Model::Ready(t)) => return Some(t.clone()),
        Some(_) => return None,
        None => {}
    }
    let (info, path) = c.files.get(id)?.clone();
    c.models.insert(id.to_string(), Model::Reading);
    drop(c);
    crate::threads::background_pool().spawn(move || {
        let read = HumanType::load_avatar(&path, &info).map(|mut ty| {
            let pictures = pictures(&ty);
            // (known by the name the other games know it by)
            ty.def.path = figure(&info.id).into();
            (Arc::new(ty), pictures)
        });
        let mut c = characters();
        let model = match read {
            Ok((ty, pictures)) => {
                c.pictures.extend(pictures);
                Model::Ready(ty)
            }
            Err(e) => {
                log::warn!("driver character {}: {e:#}", info.id);
                Model::Bad
            }
        };
        c.models.insert(info.id, model);
        GENERATION.fetch_add(1, Ordering::AcqRel);
    });
    None
}

/// A picture of a character that has been read, at the size it is drawn.
pub fn picture(path: &Path) -> Option<Arc<TextureData>> {
    characters().pictures.get(path).cloned()
}

fn pictures(ty: &HumanType) -> Vec<(PathBuf, Arc<TextureData>)> {
    let dirs = ty.texture_dirs(Path::new(""));
    let look: Vec<&Path> = dirs.iter().map(|p| p.as_path()).collect();
    let mut found: Vec<PathBuf> = ty
        .meshes
        .iter()
        .flat_map(|m| m.materials.iter())
        .filter_map(|m| omsi_texture::find_texture(&m.texture, &look))
        .collect();
    found.sort();
    found.dedup();
    found
        .into_iter()
        .filter_map(|p| match omsi_texture::gpu::load_gpu(&p) {
            Ok((t, _)) => Some((p, Arc::new(fitted(t)))),
            Err(e) => {
                log::warn!("driver character: {e:#}");
                None
            }
        })
        .collect()
}

/// `t` without the levels larger than `LARGEST`.
fn fitted(t: TextureData) -> TextureData {
    let over = (t.width.max(t.height) / LARGEST).max(1).ilog2() as usize;
    t.without_top_levels(over)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_character_goes_by_a_figure_file() {
        let f = figure("Male_Adult_03");
        assert_eq!(f, "Humans/openOMSI/Male_Adult_03.hum");
        assert_eq!(id_of(&f), Some("Male_Adult_03"));
        assert_eq!(id_of("Humans/axyz/man01.hum"), None);
        assert_eq!(id_of("Humans/openOMSI/../x.hum"), None);
        assert_eq!(id_of("Humans/openOMSI/.hum"), None);
    }

    /// Every adult once; the launchers offer the same ones in the same order (their pictures
    /// are cut from one sheet by their places in it).
    #[test]
    fn the_launchers_have_the_same_list() {
        let ours: Vec<String> = all().map(|c| c.0).collect();
        assert_eq!(ours.len(), 58);
        let once: std::collections::HashSet<&String> = ours.iter().collect();
        assert_eq!(once.len(), ours.len());
        for list in [
            "launcher/ui/js/characters.js",
            "apple/Shared/Pages/CharacterPicker.swift",
        ] {
            let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
            let text = std::fs::read_to_string(root.join(list)).unwrap();
            let theirs: Vec<&str> = text
                .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                .filter(|w| {
                    w.matches('_').count() == 2 && w.as_bytes()[w.len() - 1].is_ascii_digit()
                })
                .collect();
            assert_eq!(theirs, ours, "{list}");
        }
    }

    #[test]
    fn large_pictures_lose_their_top_levels() {
        let t = |size: u32| TextureData {
            width: size,
            height: size,
            format: omsi_texture::PixelFormat::Bc1,
            levels: vec![Vec::new(); omsi_texture::gpu::mip_count(size, size) as usize],
            has_alpha: false,
            gpu_mips: false,
        };
        assert_eq!(fitted(t(2048)).width, 1024);
        assert_eq!(fitted(t(4096)).width, 1024);
        assert_eq!(fitted(t(1024)).width, 1024);
        assert_eq!(fitted(t(256)).width, 256);
    }
}
