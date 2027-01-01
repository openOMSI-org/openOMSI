//! The folders of this installation (`openomsi-folders.cfg` beside the program, #3172):
//! settings, content and cache (#2906).

use super::*;

/// The settings and content folders chosen for this installation (`openomsi-folders.cfg`
/// beside the program, #3172), as they were at the start.
pub(crate) fn view() -> Value {
    let f = omsi_cfg::folders::configured();
    let text = |p: &Option<std::path::PathBuf>| p.as_ref().map(|p| p.to_string_lossy().to_string());
    let mods: Vec<String> = f
        .mods
        .iter()
        .map(|p| p.to_string_lossy().to_string())
        .collect();
    json!({ "settings": text(&f.settings), "content": text(&f.content), "cache": text(&f.cache), "mods": mods, "file": omsi_cfg::folders::FILE })
}

/// Choose the settings and content folders of this installation (empty: the usual ones).
/// They apply from the next start.
pub(crate) fn save(args: &Value) -> Answer {
    let pick = |k: &str| -> Result<_, String> {
        let s = arg::<Option<String>>(args, k)?.unwrap_or_default();
        Ok((!s.trim().is_empty()).then(|| std::path::PathBuf::from(s.trim())))
    };
    let (settings, content, cache) = (pick("settings")?, pick("content")?, pick("cache")?);
    let mods = match arg::<Option<Vec<String>>>(args, "mods")? {
        Some(list) => {
            let mut out = Vec::new();
            for s in list {
                let s = s.trim();
                if s.is_empty() {
                    continue;
                }
                let p = std::path::PathBuf::from(s);
                if !out.contains(&p) {
                    out.push(p);
                }
            }
            out
        }
        None => omsi_cfg::folders::configured().mods.clone(),
    };
    let f = omsi_cfg::folders::Folders {
        settings,
        content,
        cache,
        mods,
    };
    // (a relative path is the program folder's, as the next start reads the file: the folder
    // checked and made here is the one that will be used; the file keeps it relative)
    for p in [&f.settings, &f.content, &f.cache].into_iter().flatten() {
        let d = &omsi_cfg::folders::resolve(p).map_err(err)?;
        std::fs::create_dir_all(d).map_err(err)?;
        if !omsi_cfg::is_writable(d) {
            return Err(core::i18n::trf(
                "{folder} cannot be written to",
                &[("folder", &d.display())],
            ));
        }
    }
    for p in &f.mods {
        let d = omsi_cfg::folders::resolve(p).map_err(err)?;
        if !d.is_dir() {
            std::fs::create_dir_all(&d).map_err(err)?;
        }
    }
    let file = omsi_cfg::folders::save(&f).map_err(err)?;
    Ok(json!({ "saved": true, "file": file.to_string_lossy() }))
}
