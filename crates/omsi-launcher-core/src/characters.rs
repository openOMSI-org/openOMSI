use super::*;
use std::collections::HashSet;

const MAX_CHARACTERS: usize = 500;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct CharacterOption {
    pub path: String,
    pub label: String,
    pub source: &'static str,
}

pub fn list_characters(map: &str) -> Vec<CharacterOption> {
    if root().is_err() {
        return Vec::new();
    }
    let map_dir = (!map.trim().is_empty())
        .then(|| resolve_content(map).ok())
        .flatten()
        .and_then(|p| p.parent().map(Path::to_path_buf));
    list_characters_in(map_dir.as_deref(), &bases())
}

fn list_characters_in(map_dir: Option<&Path>, roots: &[PathBuf]) -> Vec<CharacterOption> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut push = |raw: &str, source: &'static str| {
        if out.len() >= MAX_CHARACTERS {
            return;
        }
        let Some(rel) = omsi_net::human_path(raw) else {
            return;
        };
        if rel
            .get(..16)
            .is_some_and(|p| p.eq_ignore_ascii_case("humans/openomsi/"))
        {
            return;
        }
        if !roots
            .iter()
            .any(|b| omsi_cfg::vfs::is_file(&omsi_cfg::resolve_path(b, &rel)))
        {
            return;
        }
        if seen.insert(rel.to_ascii_lowercase()) {
            out.push(CharacterOption {
                label: character_label(&rel),
                path: rel,
                source,
            });
        }
    };
    if let Some(dir) = map_dir {
        for file in ["drivers.txt", "humans.txt"] {
            for line in omsi_map::ailists::load_list(&omsi_cfg::resolve_path(dir, file)) {
                push(&line, file);
            }
        }
    }
    let mut found = Vec::new();
    for base in roots {
        let dir = omsi_cfg::resolve_path(base, "Humans");
        if omsi_cfg::vfs::is_dir(&dir) {
            walk_humans(&dir, "Humans", 0, &mut found);
        }
    }
    found.sort_by_key(|p| p.to_ascii_lowercase());
    for rel in found {
        push(&rel, "Humans");
    }
    out
}

fn character_label(rel: &str) -> String {
    let stripped = if rel
        .get(..7)
        .is_some_and(|p| p.eq_ignore_ascii_case("humans/"))
    {
        &rel[7..]
    } else {
        rel
    };
    let len = stripped.len().saturating_sub(4);
    if stripped.is_char_boundary(len) {
        stripped[..len].to_string()
    } else {
        stripped.to_string()
    }
}

fn walk_humans(dir: &Path, prefix: &str, depth: usize, out: &mut Vec<String>) {
    if depth > 2 || out.len() >= MAX_CHARACTERS * 2 {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn character_setting_accepts_avatar_ids_and_safe_human_paths() {
        let round = |v: &str| {
            let parsed = settings_from_text_on(Some(&format!("driver_character={v}\n")), false);
            let out = settings_to_text(&parsed, None);
            out.lines()
                .find_map(|l| l.strip_prefix("driver_character="))
                .unwrap_or_default()
                .to_string()
        };
        assert_eq!(round("Male_Adult_03"), "Male_Adult_03");
        assert_eq!(round(r"Humans\axyz\man01.hum"), "Humans/axyz/man01.hum");
        for bad in ["../x.hum", "Humans/../x.hum", "C:/x.hum", "/x.hum", "x.txt"] {
            assert_eq!(round(bad), "", "{bad}");
        }
    }

    #[test]
    fn lists_map_drivers_then_humans_then_default_models() {
        let root = std::env::temp_dir().join(format!("omsi-lchar-{}", std::process::id()));
        let map = root.join("maps/Demo");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("Humans/axyz")).unwrap();
        std::fs::create_dir_all(root.join("Humans/openOMSI")).unwrap();
        std::fs::create_dir_all(&map).unwrap();
        for f in [
            "Humans/axyz/driver01.hum",
            "Humans/axyz/pax01.hum",
            "Humans/axyz/extra01.hum",
            "Humans/openOMSI/Male_Adult_01.hum",
        ] {
            std::fs::write(root.join(f), "").unwrap();
        }
        std::fs::write(
            map.join("drivers.txt"),
            "Humans\\axyz\\driver01.hum\nHumans\\..\\escape.hum\nHumans\\missing.hum\n",
        )
        .unwrap();
        std::fs::write(
            map.join("humans.txt"),
            "Humans\\axyz\\driver01.hum\nHumans\\axyz\\pax01.hum\n",
        )
        .unwrap();
        let list = list_characters_in(Some(&map), &[root.clone()]);
        let _ = std::fs::remove_dir_all(&root);
        let got: Vec<_> = list
            .into_iter()
            .map(|c| (c.path, c.label, c.source))
            .collect();
        assert_eq!(
            got,
            vec![
                (
                    "Humans/axyz/driver01.hum".into(),
                    "axyz/driver01".into(),
                    "drivers.txt"
                ),
                (
                    "Humans/axyz/pax01.hum".into(),
                    "axyz/pax01".into(),
                    "humans.txt"
                ),
                (
                    "Humans/axyz/extra01.hum".into(),
                    "axyz/extra01".into(),
                    "Humans"
                ),
            ]
        );
    }
}
