//! What a session's host tells of its mods (`GET /mods`), with which of them are installed here;
//! and what the author of a mod installed here says about passing it on.

use crate::{Answer, arg};
use omsi_cfg::share_permission::{self, clean_link, clean_name};
use omsi_net::ws::SessionMod;
use serde_json::{Value, json};

/// The commands about them.
pub(crate) fn answer(cmd: &str, args: &Value) -> Answer {
    match cmd {
        "session_mods" => session_mods(arg(args, "address")?),
        "mod_permission" => mod_permission(arg(args, "path")?),
        _ => Err(format!("unknown command {cmd}")),
    }
}

fn told(m: &SessionMod) -> Value {
    json!({
        "path": m.path,
        "installed": omsi_cfg::find_in_roots(&m.path).is_some(),
        "share": m.share,
        "bytes": m.bytes,
        // (another machine's words: a plain name, a plain web address)
        "author": clean_name(&m.author),
        "link": clean_link(&m.link),
    })
}

/// The mods of the session whose gateway is at `address` (`server_query`'s `reached_at`).
fn session_mods(address: String) -> Answer {
    let m = omsi_net::ws::query_mods(&address)?;
    let list = |l: &[SessionMod]| l.iter().map(told).collect::<Vec<_>>();
    Ok(json!({
        "sharing": m.sharing,
        "ready": m.ready,
        "map": (!m.map.path.is_empty()).then(|| told(&m.map)),
        "parts": list(&m.parts),
        "traffic": list(&m.traffic),
        "buses": list(&m.buses),
    }))
}

/// May the mod `path` (a file of it, `Vehicles/<folder>/x.bus`, or its folder) be passed on? What
/// its author's file says; `said` is false where there is none, `paid` true for a paid add-on from
/// Steam, which never may. The game looks further before it
/// sends anything: a protected model never goes, nor a file nobody spoke for.
fn mod_permission(path: String) -> Answer {
    let path = path.replace('\\', "/");
    let folder: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).take(2).collect();
    if folder.len() < 2 || folder.contains(&"..") {
        return Err("no mod's path".into());
    }
    let rel = folder.join("/");
    let dir = omsi_cfg::find_in_roots(&rel).map(|(_, dir)| dir);
    let known = omsi_cfg::steam_dlc::Paid::installed();
    let paid = dir.as_deref().is_some_and(|d| known.in_folder(&rel, d));
    // (nobody but its publisher can speak for OMSI 2's own content)
    let word = dir
        .filter(|_| !known.is_base(&rel))
        .and_then(|dir| share_permission::in_folder(&dir));
    let said = word.is_some();
    let w = word.unwrap_or_default();
    Ok(
        json!({ "said": said, "paid": paid, "share": w.share && !paid, "author": w.author, "link": w.link }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mods_permission_is_what_its_author_says() {
        let content = std::env::temp_dir().join(format!("openomsi-perm-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&content);
        for (bus, word) in [
            ("PermYes", Some("share = yes\nauthor = Ann")),
            ("PermNone", None),
            // (OMSI 2's own: nobody here can allow it)
            ("MAN_SD200", Some("share = yes")),
        ] {
            let dir = content.join("Vehicles").join(bus);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("a.bus"), "").unwrap();
            if let Some(w) = word {
                std::fs::write(dir.join(share_permission::FILE), w).unwrap();
            }
        }
        omsi_cfg::add_content_root(content.clone());
        let ask = |p: &str| mod_permission(p.into());
        let yes = ask("Vehicles\\PermYes\\a.bus").unwrap();
        assert_eq!(
            (&yes["share"], &yes["author"]),
            (&json!(true), &json!("Ann"))
        );
        for bus in ["PermNone", "MAN_SD200"] {
            let none = ask(&format!("Vehicles/{bus}/a.bus")).unwrap();
            assert_eq!(
                (&none["share"], &none["said"]),
                (&json!(false), &json!(false))
            );
        }
        assert!(ask("Vehicles").is_err() && ask("../Vehicles/x").is_err());
        let shown = told(&SessionMod {
            path: "Vehicles/PermYes/a.bus".into(),
            link: "javascript:alert(1)".into(),
            ..Default::default()
        });
        assert_eq!(
            (&shown["installed"], &shown["link"]),
            (&json!(true), &json!(""))
        );
        omsi_cfg::remove_content_root(&content);
        let _ = std::fs::remove_dir_all(&content);
    }
}
