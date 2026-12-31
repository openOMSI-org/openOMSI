//! May a mod be passed on to other players? Only its author can say so, in a text file in the
//! mod's own folder (`FILE`), which travels with the mod:
//!
//! ```text
//! share  = yes
//! author = Jane Doe
//! link   = https://example.org/my-bus
//! also   = Fonts/MyBus.oft
//! also   = Sounds/MyBus/
//! ```
//!
//! Without the file, or without `share = yes` in it, nobody has said yes: the mod is not passed
//! on. `also` names what the mod keeps outside its folder (fonts, sounds, scripts, textures); it
//! cannot speak for another vehicle, map, object or spline, whose own author has to.
//! `link` (the mod's page) is shown to players who lack it, whatever `share` says.
//!
//! The file is a statement, not a lock: whoever can write into the folder can write it. What
//! is protected stays protected whatever the file says (`omsi_lan`'s `guard`).

use std::path::Path;

/// The author's statement, in the mod's folder (any case).
pub const FILE: &str = "openomsi-share.txt";
/// The longest statement that is read.
const MAX: usize = 16 * 1024;

/// What the author's file says.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Statement {
    /// It may be passed on.
    pub share: bool,
    pub author: String,
    /// The mod's own page (`https://…` or `http://…`), else empty.
    pub link: String,
    also: Vec<String>,
}

/// `rel` in the form paths are compared in.
fn norm(rel: &str) -> String {
    rel.split(['/', '\\'])
        .map(str::trim)
        .filter(|p| !p.is_empty() && *p != ".")
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join("/")
}

/// Folders whose subfolders are mods of their own: each needs its own author's word.
fn of_its_own(norm: &str) -> bool {
    matches!(
        norm.split('/').next().unwrap_or(""),
        "maps" | "vehicles" | "trains" | "sceneryobjects" | "splines"
    )
}

/// A web address that is safe to show and open, else empty.
pub fn clean_link(link: &str) -> String {
    let l = link.trim();
    let plain = l.len() <= 300
        && (l.starts_with("https://") || l.starts_with("http://"))
        && l.chars()
            .all(|c| c.is_ascii_graphic() && !matches!(c, '"' | '<' | '>' | '\\' | '`' | '\''))
        && !l.contains('@');
    if plain { l.to_string() } else { String::new() }
}

/// One line of text for people, without control characters.
pub fn clean_name(name: &str) -> String {
    name.chars()
        .filter(|c| !c.is_control())
        .take(80)
        .collect::<String>()
        .trim()
        .to_string()
}

impl Statement {
    pub fn parse(data: &[u8]) -> Statement {
        let text = String::from_utf8_lossy(&data[..data.len().min(MAX)]);
        let mut s = Statement::default();
        for line in text.trim_start_matches('\u{feff}').lines() {
            let line = line.trim();
            if line.starts_with(['#', ';']) {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim();
            match key.trim().to_lowercase().as_str() {
                "share" => {
                    s.share = matches!(value.to_lowercase().as_str(), "yes" | "1" | "true" | "on")
                }
                "author" => s.author = clean_name(value),
                "link" => s.link = clean_link(value),
                "also" => {
                    let n = norm(value);
                    // (a whole content folder is nobody's: a file or a folder in it)
                    if n.contains('/') && !n.split('/').any(|p| p == "..") && !of_its_own(&n) {
                        s.also.push(n);
                    }
                }
                _ => {}
            }
        }
        s
    }

    /// Does the author speak for `rel`, which lies outside the mod's folder?
    pub fn also_covers(&self, rel: &str) -> bool {
        let rel = norm(rel);
        self.also.iter().any(|a| {
            rel.strip_prefix(a.as_str())
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        })
    }
}

/// The statement in the folder `dir` (on the disk or in an archive), if there is one.
pub fn in_folder(dir: &Path) -> Option<Statement> {
    let path = file_in(dir)?;
    crate::vfs::read(&path).ok().map(|d| Statement::parse(&d))
}

/// Where the statement of the folder `dir` is.
pub fn file_in(dir: &Path) -> Option<std::path::PathBuf> {
    let plain = dir.join(FILE);
    if crate::vfs::is_file(&plain) {
        return Some(plain);
    }
    crate::vfs::list_dir(dir)?
        .into_iter()
        .find(|(n, is_dir)| !is_dir && n.to_string_lossy().eq_ignore_ascii_case(FILE))
        .map(|(n, _)| dir.join(n))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_clear_yes_is_a_yes() {
        for no in [
            "",
            "share = no",
            "share",
            "# share = yes",
            "share = maybe",
            "share = yes\nshare = no",
        ] {
            assert!(!Statement::parse(no.as_bytes()).share, "{no:?}");
        }
        for yes in [
            "share=yes",
            "\u{feff}Share = YES\r\nauthor = A",
            "share = 1",
        ] {
            assert!(Statement::parse(yes.as_bytes()).share, "{yes:?}");
        }
    }

    #[test]
    fn it_speaks_for_its_own_files_only() {
        let s = Statement::parse(
            b"share = yes\nalso = Fonts\\Mine.oft\nalso = Sounds/Mine/\nalso = Vehicles/Other\nalso = Fonts\nalso = Fonts/../Vehicles/x",
        );
        assert!(s.also_covers("fonts/mine.oft"));
        assert!(s.also_covers("Sounds/Mine/a.wav"));
        for other in [
            "Sounds/Mine2/a.wav",
            "Fonts/other.oft",
            "Vehicles/Other/a.bus",
        ] {
            assert!(!s.also_covers(other), "{other}");
        }
    }

    #[test]
    fn a_link_is_a_plain_web_address() {
        assert_eq!(
            clean_link(" https://example.org/a?b=1 "),
            "https://example.org/a?b=1"
        );
        for bad in [
            "javascript:alert(1)",
            "file:///etc/passwd",
            "https://a@b.c/",
            "https://a.b/\"x",
            "",
        ] {
            assert_eq!(clean_link(bad), "", "{bad}");
        }
    }
}
