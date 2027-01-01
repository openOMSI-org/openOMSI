use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::{add_content_root_before, content_roots, is_sandbox, owner_root};

static MOD_ROOTS: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

pub(crate) fn add_mod_root_before(root: PathBuf, before: &Path) {
    mark_mod_root(root.clone());
    add_content_root_before(root, before);
}

pub(crate) fn remove_mod_root(root: &Path) {
    MOD_ROOTS.lock().unwrap().retain(|x| x != root);
}

pub fn mark_mod_root(root: PathBuf) {
    let mut r = MOD_ROOTS.lock().unwrap();
    if !r.contains(&root) {
        r.push(root);
    }
}

pub fn mod_roots() -> Vec<PathBuf> {
    MOD_ROOTS.lock().unwrap().clone()
}

pub fn is_mod_root(root: &Path) -> bool {
    MOD_ROOTS.lock().unwrap().iter().any(|r| r == root)
}

pub fn is_in_mod_root(path: &Path) -> bool {
    MOD_ROOTS
        .lock()
        .unwrap()
        .iter()
        .any(|r| path.starts_with(r))
}

pub fn roots_for(base: Option<&Path>) -> Vec<PathBuf> {
    let roots = content_roots();
    let Some(base) = base else {
        return roots;
    };
    let Some(owner) = owner_root(base, &roots).cloned() else {
        return roots;
    };
    let mods = mod_roots();
    if !mods.iter().any(|m| m == &owner) {
        return roots;
    }
    let mut out = Vec::with_capacity(roots.len());
    for r in roots.iter().take_while(|r| *r != &owner) {
        if is_sandbox(r) {
            out.push(r.clone());
        }
    }
    out.push(owner.clone());
    for r in roots {
        if r != owner && !out.contains(&r) {
            out.push(r);
        }
    }
    out
}

/// The `Mods` subfolders of the content folder that the launcher keeps for its own
/// bookkeeping (an installed pack's notes, the inbox, packs held back, the switched-off
/// ones, the files a mod replaced): they are not mods to mount.
const MODS_OWN: [&str; 7] = [
    "installed",
    "waiting",
    "plugins-not-enabled",
    "uninstalled",
    "disabled",
    "replaced",
    ".installed-records",
];
const SHARED_CONTENT_FOLDERS: [&str; 3] = ["Texture", "Sounds", "Scripts"];
const LONE_CONTENT_EXTENSIONS: [&str; 5] = ["bus", "ovh", "zug", "sco", "sli"];

fn is_ignored_mod_entry(name: &str, skip_own: bool) -> bool {
    name.starts_with('.') || (skip_own && MODS_OWN.iter().any(|o| name.eq_ignore_ascii_case(o)))
}

fn unwrap_mod_dir(p: &Path) -> PathBuf {
    let inner: Vec<PathBuf> = std::fs::read_dir(p)
        .map(|rd| rd.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    match (inner.len(), inner.first()) {
        (1, Some(one)) if one.is_dir() => {
            let iname = one
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            if crate::CONTENT_FOLDERS
                .iter()
                .any(|t| iname.eq_ignore_ascii_case(t))
            {
                p.to_path_buf()
            } else {
                one.clone()
            }
        }
        _ => p.to_path_buf(),
    }
}

fn mods_parents(content: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(content) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_dir()
                && p.file_name()
                    .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("mods"))
        })
        .collect();
    out.sort();
    out
}

pub fn mod_dirs_in(dir: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = Vec::new();
    for e in rd.flatten() {
        let p = e.path();
        let name = p
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        if !p.is_dir() || is_ignored_mod_entry(&name, true) {
            continue;
        }
        out.push(unwrap_mod_dir(&p));
    }
    out.sort();
    out
}

/// The mod folders of `<content>/Mods`, in name order, each the root a mod is used from:
/// a pack dropped there as it came (`Mods/MyPack/Vehicles/...`) is not merged into the
/// content folder's tree. A pack that was unzipped with its own folder inside
/// (`Mods/MyPack/MyPack/Vehicles/...`) is used from that inner folder, unless the inner
/// folder is one the game itself has at the top (`Mods/MyPack/Vehicles/...`).
pub fn mod_dirs(content: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for parent in mods_parents(content) {
        for d in mod_dirs_in(&parent) {
            if !out.contains(&d) {
                out.push(d);
            }
        }
    }
    out.sort();
    out
}

pub fn all_mod_dirs(content: &Path, extra_dirs: &[PathBuf]) -> Vec<PathBuf> {
    let mut out = mod_dirs(content);
    for dir in extra_dirs {
        for d in mod_dirs_in(dir) {
            if !out.contains(&d) {
                out.push(d);
            }
        }
    }
    out
}

pub fn is_structured_mod_dir(path: &Path) -> bool {
    let Some(name) = path.file_name().map(|n| n.to_string_lossy()) else {
        return false;
    };
    if !path.is_dir() || is_ignored_mod_entry(&name, true) {
        return false;
    }
    let root = unwrap_mod_dir(path);
    let Ok(rd) = std::fs::read_dir(&root) else {
        return false;
    };
    let mut has_content_dir = false;
    for e in rd.flatten() {
        let p = e.path();
        let ename = p
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        if p.is_dir() {
            if crate::CONTENT_FOLDERS
                .iter()
                .any(|t| ename.eq_ignore_ascii_case(t))
                && !SHARED_CONTENT_FOLDERS
                    .iter()
                    .any(|s| ename.eq_ignore_ascii_case(s))
            {
                has_content_dir = true;
            }
        } else if ename.eq_ignore_ascii_case("global.cfg")
            || p.extension().is_some_and(|ext| {
                let ext = ext.to_string_lossy();
                LONE_CONTENT_EXTENSIONS
                    .iter()
                    .any(|e| ext.eq_ignore_ascii_case(e))
            })
        {
            return false;
        }
    }
    has_content_dir
}

/// Mount every mod folder of `<content>/Mods` as a content root of its own (#2135): a pack
/// lies where it was put, and is searched before the content folder, so its `Vehicles/...`
/// or `maps/...` is found as if it were installed - without copying it into the content
/// folder's tree, and deleting the folder takes the mod out again. Returns the roots added.
pub fn mount_mod_dirs(content: &Path) -> Vec<PathBuf> {
    mount_mod_dirs_with(content, &crate::folders::extra_mod_dirs())
}

pub fn mount_mod_dirs_with(content: &Path, extra_dirs: &[PathBuf]) -> Vec<PathBuf> {
    let dirs = all_mod_dirs(content, extra_dirs);
    for d in &dirs {
        add_mod_root_before(d.clone(), content);
    }
    dirs
}
