//! A base of its own: content made to run without OMSI 2.
//!
//! Every drive needs a base folder: the sky, the weather, the fonts, the people and the other
//! files a map and a bus take for granted. For OMSI 2 content that is the player's OMSI 2
//! ([`crate::missing_original_essentials`]), and nothing here changes that. A map that brings all
//! of it itself says so with a file named [`FILE`] in its base folder:
//!
//! ```text
//! [name]
//! Example City
//!
//! [author]
//! Example Studio
//!
//! [licence]
//! CC BY 4.0
//! ```
//!
//! Such a folder is used only when the player (or a start script) names it. The search for an
//! installation never picks one, so whoever has OMSI 2 keeps playing on it.
//!
//! A folder that holds anything only OMSI 2 has ([`ONLY_IN_OMSI`]) is never a base of its own:
//! the file is no way round owning the game whose content is played.

use crate::{CfgFile, missing_original_essentials, resolve_existing};
use std::path::Path;

/// The declaration, in the base folder itself.
pub const FILE: &str = "openomsi-base.cfg";

/// What a base must have for any map: the engine reads these before it knows the map.
pub const ESSENTIALS: &[&str] = &["envir.cfg", "Texture", "Weather"];

/// What only a copy of OMSI 2 has: its program, its maps and its buses.
const ONLY_IN_OMSI: &[&str] = &[
    "Omsi.exe",
    "maps/Grundorf",
    "maps/Berlin-Spandau",
    "Vehicles/MAN_SD200",
    "Vehicles/MAN_SD202",
    "Vehicles/MAN_NL_NG",
];

/// Who made a base, and on what terms it is given to others.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OwnBase {
    pub name: String,
    pub author: String,
    pub licence: String,
}

fn has(root: &Path, rel: &str) -> bool {
    resolve_existing(root, &rel.split('/').collect::<Vec<_>>()).is_some()
}

/// The declaration in `root`; None where there is none, or where `root` holds OMSI 2's own.
pub fn declared(root: &Path) -> Option<OwnBase> {
    let file = resolve_existing(root, &[FILE])?;
    if ONLY_IN_OMSI.iter().any(|rel| has(root, rel)) {
        return None;
    }
    let cfg = CfgFile::read(&file).ok()?;
    let mut base = OwnBase::default();
    let mut r = cfg.reader();
    while let Some(keyword) = r.next_keyword() {
        let field = match keyword.to_ascii_lowercase().as_str() {
            "name" => &mut base.name,
            "author" => &mut base.author,
            "licence" | "license" => &mut base.licence,
            _ => continue,
        };
        *field = r.str().trim().to_string();
    }
    Some(base)
}

/// What `root` lacks to be played on: nothing for a complete OMSI 2, and nothing for a complete
/// base of its own.
pub fn missing_essentials(root: &Path) -> Vec<String> {
    let Some(base) = declared(root) else {
        return missing_original_essentials(root);
    };
    let said = [
        ("name", &base.name),
        ("author", &base.author),
        ("licence", &base.licence),
    ];
    let unsaid = said
        .iter()
        .filter(|(_, value)| value.is_empty())
        .map(|(keyword, _)| format!("[{keyword}] in {FILE}"));
    let absent = ESSENTIALS.iter().filter(|rel| !has(root, rel));
    unsaid.chain(absent.map(|rel| rel.to_string())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAID: &str = "[name]\nExample City\n\n[author]\nExample Studio\n\n[licence]\nCC BY 4.0\n";

    /// A base with `cfg` as its declaration, in a folder of the test's own.
    fn base(test: &str, cfg: &str) -> std::path::PathBuf {
        let root =
            std::env::temp_dir().join(format!("openomsi-own-base-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for dir in ["Texture", "Weather"] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
        }
        std::fs::write(root.join("envir.cfg"), "").unwrap();
        std::fs::write(root.join(FILE), cfg).unwrap();
        root
    }

    #[test]
    fn a_complete_base_of_its_own_needs_no_omsi_2() {
        let root = base("complete", SAID);
        assert_eq!(
            declared(&root),
            Some(OwnBase {
                name: "Example City".into(),
                author: "Example Studio".into(),
                licence: "CC BY 4.0".into(),
            })
        );
        assert!(missing_essentials(&root).is_empty());
        // and it is no OMSI 2 for that
        assert!(!missing_original_essentials(&root).is_empty());
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn what_a_base_does_not_say_or_have_is_named() {
        let root = base("incomplete", "[name]\nExample City\n[licence]\n\n");
        std::fs::remove_dir_all(root.join("Weather")).unwrap();
        assert_eq!(
            missing_essentials(&root),
            [
                "[author] in openomsi-base.cfg",
                "[licence] in openomsi-base.cfg",
                "Weather"
            ]
        );
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn without_the_file_a_folder_is_asked_for_all_of_omsi_2() {
        let root = base("undeclared", SAID);
        std::fs::remove_file(root.join(FILE)).unwrap();
        assert_eq!(
            missing_essentials(&root),
            missing_original_essentials(&root)
        );
        assert!(missing_essentials(&root).contains(&"Omsi.exe".to_string()));
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_copy_of_part_of_omsi_2_is_no_base_of_its_own() {
        for rel in ONLY_IN_OMSI {
            let root = base("copy", SAID);
            // (spelled otherwise, as Windows would still find it)
            let p = root.join(rel.to_uppercase());
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "").unwrap();
            crate::content_changed();
            assert_eq!(declared(&root), None, "{rel}");
            assert!(!missing_essentials(&root).is_empty(), "{rel}");
            std::fs::remove_dir_all(&root).ok();
        }
    }

    #[test]
    fn the_search_for_omsi_2_takes_a_base_only_where_it_was_named() {
        let root = base("search", SAID);
        assert_eq!(
            crate::find_original_install(std::slice::from_ref(&root)),
            Some(root.clone())
        );
        assert!(!crate::install_search::candidates().contains(&root));
        std::fs::remove_dir_all(&root).ok();
    }
}
