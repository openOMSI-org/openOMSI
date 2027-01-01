//! Where openOMSI keeps its own files (#3172): the settings folder (`~/.openomsi`: settings,
//! logs, caches, the launcher's choices) and the content folder (mods, saves, screenshots).
//!
//! Both may be set per installation in `openomsi-folders.cfg` beside the program (beside an
//! .app bundle on macOS), so that two copies of openOMSI keep apart:
//!
//! ```text
//! settings = D:\openOMSI-test\settings
//! content = D:\openOMSI-test\content
//! cache = E:\openOMSI-cache
//! ```
//!
//! `cache` moves only the caches (textures, map pictures, the shader cache: the many files,
//! #2906) out of the settings folder, e.g. to another drive than the system's.
//!
//! A relative path is taken from the program's folder (`settings = settings` makes a portable
//! copy). `OMSI_USER_DIR` and `OMSI_CONTENT` still win over the file. The file is read once,
//! at the first question: a change applies from the next start.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The file's name, beside the program.
pub const FILE: &str = "openomsi-folders.cfg";

/// What `openomsi-folders.cfg` says (each path made absolute).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Folders {
    pub settings: Option<PathBuf>,
    pub content: Option<PathBuf>,
    pub cache: Option<PathBuf>,
    pub mods: Vec<PathBuf>,
}

impl Folders {
    /// The file's text: `key = path` lines; `#` starts a comment, unknown keys are skipped,
    /// an empty path is none.
    pub fn parse(text: &str, base: &Path) -> Self {
        let mut f = Folders::default();
        for line in text.lines() {
            let line = line.split('#').next().unwrap_or("").trim();
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim().trim_matches('"');
            if value.is_empty() {
                continue;
            }
            let path = resolve_in(Path::new(value), base);
            match key.trim().to_ascii_lowercase().as_str() {
                "settings" => f.settings = Some(path),
                "content" => f.content = Some(path),
                "cache" => f.cache = Some(path),
                "mods" => {
                    if !f.mods.contains(&path) {
                        f.mods.push(path);
                    }
                }
                _ => {}
            }
        }
        f
    }

    /// The file's text for these folders.
    pub fn to_text(&self) -> String {
        let mut out = String::from(
            "# openOMSI's own folders for this installation (written by the launcher's Setup)\n",
        );
        let all = [
            ("settings", &self.settings),
            ("content", &self.content),
            ("cache", &self.cache),
        ];
        for (key, p) in all {
            if let Some(p) = p {
                out.push_str(&format!("{key} = {}\n", p.display()));
            }
        }
        for p in &self.mods {
            out.push_str(&format!("mods = {}\n", p.display()));
        }
        out
    }
}

/// A folder as the file names it: a relative one is the program folder's, as [`Folders::parse`]
/// reads it at the next start (not the current working directory's).
pub fn resolve(p: &Path) -> std::io::Result<PathBuf> {
    Ok(resolve_in(
        p,
        &program_dir().ok_or_else(|| std::io::Error::other("no program folder"))?,
    ))
}

fn resolve_in(p: &Path, program: &Path) -> PathBuf {
    program.join(p)
}

/// The folder the program is in (beside the bundle when it sits inside a macOS .app).
pub fn program_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let dir = if dir.ends_with("Contents/MacOS") {
        dir.parent()?.parent()?.parent()?
    } else {
        dir
    };
    Some(dir.to_path_buf())
}

/// `openomsi-folders.cfg` beside the program, as it was at the start.
pub fn configured() -> &'static Folders {
    static READ: OnceLock<Folders> = OnceLock::new();
    READ.get_or_init(|| {
        let Some(dir) = program_dir() else {
            return Folders::default();
        };
        match std::fs::read_to_string(dir.join(FILE)) {
            Ok(text) => Folders::parse(&text, &dir),
            Err(_) => Folders::default(),
        }
    })
}

/// Write `openomsi-folders.cfg` beside the program (both empty: the file is removed). It
/// applies from the next start.
pub fn save(f: &Folders) -> std::io::Result<PathBuf> {
    let dir = program_dir().ok_or_else(|| std::io::Error::other("no program folder"))?;
    let path = dir.join(FILE);
    if f.settings.is_none() && f.content.is_none() && f.cache.is_none() && f.mods.is_empty() {
        match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    } else {
        crate::write_whole(&path, f.to_text().as_bytes())?;
    }
    Ok(path)
}

/// The settings folder: `OMSI_USER_DIR`, else the one `openomsi-folders.cfg` names, else
/// `~/.openomsi` (`%USERPROFILE%\.openomsi` on Windows).
pub fn user_dir() -> Option<PathBuf> {
    if let Some(d) = crate::flags::OMSI_USER_DIR
        .live_os()
        .filter(|d| !d.is_empty())
    {
        return Some(PathBuf::from(d));
    }
    if let Some(d) = &configured().settings {
        return Some(d.clone());
    }
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    Some(PathBuf::from(home).join(".openomsi"))
}

/// The cache folder (#2906): `OMSI_CACHE_DIR`, else the one `openomsi-folders.cfg` names,
/// else `cache` in the settings folder.
pub fn cache_dir() -> Option<PathBuf> {
    cache_chosen().or_else(|| Some(user_dir()?.join("cache")))
}

/// The cache folder when one was chosen (`OMSI_CACHE_DIR` or `openomsi-folders.cfg`): it
/// wins also where the platform otherwise keeps caches a place of its own (iOS's
/// `Library/Caches`).
pub fn cache_chosen() -> Option<PathBuf> {
    if let Some(d) = crate::flags::OMSI_CACHE_DIR
        .live_os()
        .filter(|d| !d.is_empty())
    {
        return Some(PathBuf::from(d));
    }
    configured().cache.as_deref().map(own_cache)
}

/// Our own folder inside the cache folder the player chose: the clean-up deletes the oldest
/// files of the whole folder, and the chosen one may hold files of theirs.
fn own_cache(chosen: &Path) -> PathBuf {
    const OWN: &str = "openOMSI-cache";
    if chosen.file_name().is_some_and(|n| n == OWN) {
        return chosen.to_path_buf();
    }
    chosen.join(OWN)
}

/// The cache folder of the settings folder `base`: [`cache_dir`] when it is this
/// installation's settings folder, else `cache` in it (another copy's, a test's).
pub fn cache_of(base: &Path) -> PathBuf {
    match (user_dir(), cache_dir()) {
        (Some(u), Some(c)) if u == base => c,
        _ => base.join("cache"),
    }
}

/// The content folder chosen for this installation: `OMSI_CONTENT`, else the one
/// `openomsi-folders.cfg` names. None: the usual one beside the program.
pub fn content_override() -> Option<PathBuf> {
    crate::flags::OMSI_CONTENT
        .live_os()
        .map(PathBuf::from)
        .or_else(|| configured().content.clone())
}

pub fn extra_mod_dirs() -> Vec<PathBuf> {
    if let Some(v) = crate::flags::OMSI_MOD_DIRS.live_os() {
        let dirs: Vec<PathBuf> = std::env::split_paths(&v)
            .filter(|p| !p.as_os_str().is_empty())
            .collect();
        if !dirs.is_empty() {
            return dirs;
        }
    }
    configured().mods.clone()
}

/// What a game started by the launcher is told, so that it uses the launcher's folders even
/// when it is another program somewhere else.
pub fn for_child() -> Vec<(&'static str, PathBuf)> {
    let mut env = Vec::new();
    if let Some(d) = user_dir().filter(|_| configured().settings.is_some()) {
        env.push(("OMSI_USER_DIR", d));
    }
    if let Some(d) = content_override().filter(|_| configured().content.is_some()) {
        env.push(("OMSI_CONTENT", d));
    }
    if let Some(d) = cache_dir().filter(|_| configured().cache.is_some()) {
        env.push(("OMSI_CACHE_DIR", d));
    }
    if !configured().mods.is_empty() {
        if let Ok(joined) = std::env::join_paths(extra_mod_dirs()) {
            env.push(("OMSI_MOD_DIRS", PathBuf::from(joined)));
        }
    }
    env
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_both_folders_relative_to_the_program() {
        let base = Path::new("/games/openOMSI");
        let f = Folders::parse(
            "# mine\nsettings = settings\nCONTENT = \"/data/content\" # there\nother = x\n",
            base,
        );
        assert_eq!(f.settings, Some(base.join("settings")));
        assert_eq!(f.content, Some(PathBuf::from("/data/content")));
    }

    #[test]
    fn a_saved_folder_is_checked_where_the_next_start_reads_it() {
        let base = Path::new("/games/openOMSI");
        let typed = Path::new("settings");
        let read = Folders::parse("settings = settings\n", base)
            .settings
            .unwrap();
        assert_eq!(resolve_in(typed, base), read);
        assert_eq!(
            resolve_in(Path::new("/data/s"), base),
            PathBuf::from("/data/s")
        );
    }

    #[test]
    fn a_chosen_cache_folder_gets_a_folder_of_our_own() {
        let own = Path::new("/home/me/Documents/openOMSI-cache");
        assert_eq!(own_cache(Path::new("/home/me/Documents")), own);
        assert_eq!(own_cache(own), own);
    }

    #[test]
    fn an_empty_path_is_none_and_the_text_reads_back() {
        let base = Path::new("/games/openOMSI");
        assert_eq!(Folders::parse("settings =\n", base), Folders::default());
        let f = Folders {
            settings: Some(PathBuf::from("/a/settings")),
            content: None,
            cache: Some(PathBuf::from("/e/cache")),
            mods: vec![PathBuf::from("/b/mods"), base.join("extra_mods")],
        };
        assert_eq!(Folders::parse(&f.to_text(), base), f);
        assert_eq!(
            Folders::parse("cache = cache\n", base).cache,
            Some(base.join("cache"))
        );
        assert_eq!(
            Folders::parse("mods = /b/mods\nmods = /b/mods\nmods = extra_mods\n", base).mods,
            vec![PathBuf::from("/b/mods"), base.join("extra_mods")]
        );
    }
}
