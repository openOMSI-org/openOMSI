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
const MAX_HUMAN_PATH: usize = 260;
const MAX_HUMAN_LIST: usize = 500;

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
    /// The player's own pick ("": the map's driver, avatar id, or safe relative `.hum` path).
    mine: String,
    root: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HumanOption {
    pub path: String,
    pub label: String,
    pub group: &'static str,
}

static GENERATION: AtomicU64 = AtomicU64::new(1);

fn characters() -> MutexGuard<'static, Characters> {
    static ALL: std::sync::LazyLock<Mutex<Characters>> = std::sync::LazyLock::new(Default::default);
    ALL.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn is_avatar_id(id: &str) -> bool {
    all().any(|c| c.0 == id)
}

pub fn human_file(raw: &str) -> Option<String> {
    let p = raw.trim().replace('\\', "/");
    if p.is_empty()
        || p.len() > MAX_HUMAN_PATH
        || p.starts_with('/')
        || p.chars().any(|c| c == ':' || c == '|' || c.is_control())
    {
        return None;
    }
    if p.split('/')
        .any(|part| part.trim_matches(|c| c == '.' || c == ' ').is_empty())
    {
        return None;
    }
    let file = p.rsplit('/').next()?;
    let ext = file.rsplit_once('.')?.1;
    ext.eq_ignore_ascii_case("hum").then_some(p)
}

pub fn setting_value(raw: &str) -> String {
    let v = raw.trim();
    if is_avatar_id(v) {
        v.to_string()
    } else {
        human_file(v).unwrap_or_default()
    }
}

pub fn human_label(value: &str) -> Option<String> {
    let rel = human_file(value)?;
    let stripped = if rel
        .get(..7)
        .is_some_and(|p| p.eq_ignore_ascii_case("humans/"))
    {
        &rel[7..]
    } else {
        &rel
    };
    let len = stripped.len().checked_sub(4)?;
    stripped
        .is_char_boundary(len)
        .then(|| stripped[..len].to_string())
}

fn file_key(root: &Path, rel: &str) -> String {
    format!(
        "file:{}:{}",
        root.to_string_lossy().to_ascii_lowercase(),
        rel.to_ascii_lowercase()
    )
}

fn mine_key(c: &Characters) -> Option<String> {
    if c.mine.is_empty() {
        return None;
    }
    if let Some(rel) = human_file(&c.mine) {
        return c.root.as_deref().map(|r| file_key(r, &rel));
    }
    Some(c.mine.clone())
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
    choose_value(id, None);
}

pub fn choose_in(id: &str, root: &Path) {
    choose_value(id, Some(root));
}

fn choose_value(id: &str, root: Option<&Path>) {
    let want = setting_value(id);
    let mut c = characters();
    let mut changed = false;
    if let Some(r) = root {
        if c.root.as_deref() != Some(r) {
            c.root = Some(r.to_path_buf());
            changed = true;
        }
    }
    if c.mine != want {
        c.mine = want;
        changed = true;
    }
    if changed {
        GENERATION.fetch_add(1, Ordering::AcqRel);
    }
}

/// The figure the other players are told: the player's pick, here already or not (None: the
/// map's driver).
pub fn told() -> Option<PathBuf> {
    let c = characters();
    if c.mine.is_empty() {
        return None;
    }
    if let Some(rel) = human_file(&c.mine) {
        return Some(rel.into());
    }
    Some(figure(&c.mine).into())
}

/// The player's own character, once it is read.
pub fn mine() -> Option<Arc<HumanType>> {
    let (id, root) = {
        let c = characters();
        (c.mine.clone(), c.root.clone())
    };
    if id.is_empty() {
        return None;
    }
    if human_file(&id).is_some() {
        return get_human(root.as_deref()?, &id);
    }
    get(&id)
}

/// The player's own character is being read.
pub fn reading_mine() -> bool {
    mine().is_none() && {
        let c = characters();
        mine_key(&c).is_some_and(|k| matches!(c.models.get(&k), Some(Model::Reading)))
    }
}

pub fn ready_figure(root: &Path, figure: &str) -> Option<Arc<HumanType>> {
    if let Some(id) = id_of(figure) {
        return get(id);
    }
    get_human(root, figure)
}

pub fn get_human(root: &Path, figure: &str) -> Option<Arc<HumanType>> {
    let rel = human_file(figure)?;
    if let Some(id) = id_of(&rel) {
        return get(id);
    }
    let key = file_key(root, &rel);
    let mut c = characters();
    match c.models.get(&key) {
        Some(Model::Ready(t)) => return Some(t.clone()),
        Some(_) => return None,
        None => {}
    }
    c.models.insert(key.clone(), Model::Reading);
    drop(c);
    let root = root.to_path_buf();
    crate::threads::background_pool().spawn(move || {
        let path = omsi_cfg::resolve_path(&root, &rel);
        let model = if !omsi_cfg::vfs::is_file(&path) {
            Model::Bad
        } else {
            match HumanType::load(&path) {
                Ok(ty) => Model::Ready(Arc::new(ty)),
                Err(e) => {
                    log::warn!("driver character {rel}: {e:#}");
                    Model::Bad
                }
            }
        };
        let mut c = characters();
        c.models.insert(key, model);
        GENERATION.fetch_add(1, Ordering::AcqRel);
    });
    None
}

pub fn list_humans(map_dir: &Path, root: &Path) -> Vec<HumanOption> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut push = |raw: &str, group: &'static str| {
        if out.len() >= MAX_HUMAN_LIST {
            return;
        }
        let Some(rel) = human_file(raw) else {
            return;
        };
        if rel
            .get(..16)
            .is_some_and(|p| p.eq_ignore_ascii_case("humans/openomsi/"))
        {
            return;
        }
        if !omsi_cfg::vfs::is_file(&omsi_cfg::resolve_path(root, &rel)) {
            return;
        }
        if seen.insert(rel.to_ascii_lowercase()) {
            let label = human_label(&rel).unwrap_or_else(|| rel.clone());
            out.push(HumanOption {
                path: rel,
                label,
                group,
            });
        }
    };
    for file in ["drivers.txt", "humans.txt"] {
        for line in omsi_map::ailists::load_list(&omsi_cfg::resolve_path(map_dir, file)) {
            push(&line, file);
        }
    }
    let mut found = Vec::new();
    for dir in omsi_cfg::content_dirs("Humans") {
        walk_humans(&dir, "Humans", 0, &mut found);
    }
    found.sort_by_key(|p| p.to_ascii_lowercase());
    for rel in found {
        push(&rel, "Humans");
    }
    out
}

fn walk_humans(dir: &Path, prefix: &str, depth: usize, out: &mut Vec<String>) {
    if depth > 2 || out.len() >= MAX_HUMAN_LIST * 2 {
        return;
    }
    let mut entries = omsi_cfg::vfs::list_dir(dir).unwrap_or_default();
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    for (raw_name, is_dir) in entries {
        let name = raw_name.to_string_lossy();
        if name.starts_with('.') || name.contains('/') || name.contains('\\') {
            continue;
        }
        let rel = format!("{prefix}/{name}");
        if is_dir {
            if !name.eq_ignore_ascii_case("openOMSI") {
                walk_humans(&dir.join(&raw_name), &rel, depth + 1, out);
            }
        } else if name
            .rsplit_once('.')
            .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("hum"))
        {
            out.push(rel);
        }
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

    #[test]
    fn human_file_validation_and_setting_values() {
        assert_eq!(
            human_file(r"Humans\axyz\man01.hum").as_deref(),
            Some("Humans/axyz/man01.hum")
        );
        assert_eq!(
            human_label(r"Humans\axyz\man01.hum").as_deref(),
            Some("axyz/man01")
        );
        for bad in [
            "",
            "../x.hum",
            "Humans/../x.hum",
            "/Humans/man01.hum",
            "C:/Humans/man01.hum",
            "Humans/./man01.hum",
            "Humans/man01.txt",
            "Humans/a|b.hum",
        ] {
            assert_eq!(human_file(bad), None, "{bad}");
        }
        let long = format!("Humans/{}.hum", "a".repeat(MAX_HUMAN_PATH));
        assert_eq!(human_file(&long), None);
        assert_eq!(setting_value("Male_Adult_03"), "Male_Adult_03");
        assert_eq!(
            setting_value(r"Humans\axyz\man01.hum"),
            "Humans/axyz/man01.hum"
        );
        assert_eq!(setting_value("Male_Child_01"), "");
        assert_eq!(setting_value("Humans/../man01.hum"), "");
    }

    #[test]
    fn list_humans_orders_map_lists_before_installed_and_deduplicates() {
        let pid = std::process::id();
        let group = format!("test_char_{pid}");
        let prefix = format!("Humans/{group}/");
        let root = std::env::temp_dir().join(format!("omsi-char-list-{pid}"));
        let map = root.join("maps/Test");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join(&prefix)).unwrap();
        std::fs::create_dir_all(root.join("Humans/openOMSI")).unwrap();
        std::fs::create_dir_all(&map).unwrap();
        for f in [
            format!("{prefix}driver01.hum"),
            format!("{prefix}pax01.hum"),
            format!("{prefix}extra01.hum"),
            "Humans/openOMSI/Male_Adult_01.hum".to_string(),
        ] {
            std::fs::write(root.join(f), "").unwrap();
        }
        std::fs::write(
            map.join("drivers.txt"),
            format!("Humans\\{group}\\driver01.hum\nHumans\\..\\bad.hum\nHumans\\missing.hum\n"),
        )
        .unwrap();
        std::fs::write(
            map.join("humans.txt"),
            format!("Humans\\{group}\\driver01.hum\nHumans\\{group}\\pax01.hum\n"),
        )
        .unwrap();
        omsi_cfg::add_content_root(root.clone());
        let list = list_humans(&map, &root);
        omsi_cfg::remove_content_root(&root);
        let _ = std::fs::remove_dir_all(&root);
        let mine: Vec<_> = list
            .into_iter()
            .filter(|h| h.path.starts_with(&prefix))
            .map(|h| (h.path, h.group))
            .collect();
        assert_eq!(
            mine,
            vec![
                (format!("{prefix}driver01.hum"), "drivers.txt"),
                (format!("{prefix}pax01.hum"), "humans.txt"),
                (format!("{prefix}extra01.hum"), "Humans"),
            ]
        );
    }
}
