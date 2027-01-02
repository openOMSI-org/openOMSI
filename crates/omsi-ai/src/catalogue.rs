use crate::download::Item;
use crate::{AiError, archive};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

#[derive(Debug, Deserialize)]
pub struct Model {
    pub id: String,
    pub name: String,
    pub quantisation: String,
    pub licence: String,
    pub publisher: String,
    pub url: String,
    pub size: u64,
    pub sha256: String,
    pub tier: String,
}

#[derive(Debug, Deserialize)]
pub struct Build {
    pub os: String,
    pub arch: String,
    pub file: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug, Deserialize)]
pub struct LlamaCpp {
    pub version: String,
    pub licence: String,
    pub base: String,
    pub builds: Vec<Build>,
}

#[derive(Debug, Deserialize)]
pub struct Catalogue {
    pub models: Vec<Model>,
    pub engine: LlamaCpp,
}

/// The models and the llama.cpp release that openOMSI offers, each with its exact hash.
pub fn get() -> &'static Catalogue {
    static LIST: OnceLock<Catalogue> = OnceLock::new();
    LIST.get_or_init(|| {
        serde_json::from_str(include_str!("catalogue.json")).expect("the built-in catalogue")
    })
}

pub fn folder() -> Option<PathBuf> {
    Some(omsi_cfg::folders::user_dir()?.join("ai"))
}

pub fn models_folder() -> Option<PathBuf> {
    Some(folder()?.join("models"))
}

const OWN: &str = "file:";

/// The file of the model `id`: one of the catalogue, or `file:` and a name in the models folder.
pub fn model_path(id: &str) -> Option<PathBuf> {
    let folder = models_folder()?;
    if let Some(name) = id.strip_prefix(OWN) {
        return is_model_file(name).then(|| folder.join(name));
    }
    let model = get().models.iter().find(|m| m.id == id)?;
    Some(folder.join(file_name(&model.url)))
}

fn file_name(url: &str) -> &str {
    url.rsplit('/').next().unwrap_or(url)
}

fn is_model_file(name: &str) -> bool {
    !name.contains(['/', '\\', ':']) && !name.starts_with('.') && name.ends_with(".gguf")
}

/// The models the player put into the folder, beside those of the catalogue.
pub fn own_models() -> Vec<(String, u64)> {
    models_folder()
        .map(|d| own_models_in(&d))
        .unwrap_or_default()
}

pub fn own_models_in(folder: &Path) -> Vec<(String, u64)> {
    let known: Vec<&str> = get().models.iter().map(|m| file_name(&m.url)).collect();
    let mut own: Vec<(String, u64)> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| Some((e.file_name().into_string().ok()?, e.metadata().ok()?)))
        .filter(|(name, meta)| {
            meta.is_file() && is_model_file(name) && !known.contains(&name.as_str())
        })
        .map(|(name, meta)| (format!("{OWN}{name}"), meta.len()))
        .collect();
    own.sort();
    own
}

pub fn model_item(model: &Model) -> Result<Item, AiError> {
    let to = model_path(&model.id).ok_or_else(|| AiError::Setup("no settings folder".into()))?;
    Ok(Item {
        url: model.url.clone(),
        size: model.size,
        sha256: model.sha256.clone(),
        to,
    })
}

/// The llama.cpp build for this computer, when its makers offer one.
pub fn build() -> Option<&'static Build> {
    let (os, arch) = (std::env::consts::OS, std::env::consts::ARCH);
    get()
        .engine
        .builds
        .iter()
        .find(|b| b.os == os && b.arch == arch)
}

pub fn engine_folder() -> Option<PathBuf> {
    Some(folder()?.join("engine").join(&get().engine.version))
}

pub fn engine_item() -> Result<Item, AiError> {
    let build = build()
        .ok_or_else(|| AiError::Setup("there is no local AI engine for this system".into()))?;
    let folder = folder().ok_or_else(|| AiError::Setup("no settings folder".into()))?;
    Ok(Item {
        url: format!("{}{}", get().engine.base, build.file),
        size: build.size,
        sha256: build.sha256.clone(),
        to: folder.join("engine").join(&build.file),
    })
}

/// Unpacks the checked archive of the engine and removes it.
pub fn install_engine(archive: &Path) -> Result<(), AiError> {
    let to = engine_folder().ok_or_else(|| AiError::Setup("no settings folder".into()))?;
    install_engine_in(archive, &to)
}

fn install_engine_in(archive: &Path, to: &Path) -> Result<(), AiError> {
    let failed = |e: std::io::Error| AiError::Setup(format!("the AI engine: {e}"));
    let fresh = to.with_extension("new");
    for old in [&fresh, to] {
        if old.exists() {
            std::fs::remove_dir_all(old).map_err(failed)?;
        }
    }
    archive::unpack(archive, &fresh).map_err(failed)?;
    if program_in(&fresh).is_none() {
        return Err(AiError::Setup("the AI engine has no server in it".into()));
    }
    std::fs::rename(&fresh, to).map_err(failed)?;
    let _ = std::fs::remove_file(archive);
    Ok(())
}

/// Takes every version of the engine off the computer.
pub fn remove_engine() -> Result<(), AiError> {
    let Some(engines) = folder().map(|f| f.join("engine")).filter(|f| f.exists()) else {
        return Ok(());
    };
    let failed = |e| AiError::Setup(format!("the AI engine could not be removed: {e}"));
    std::fs::remove_dir_all(engines).map_err(failed)
}

/// The installed `llama-server`.
pub fn engine_program() -> Option<PathBuf> {
    program_in(&engine_folder()?)
}

fn program_in(folder: &Path) -> Option<PathBuf> {
    let name = if cfg!(windows) {
        "llama-server.exe"
    } else {
        "llama-server"
    };
    let below = std::fs::read_dir(folder)
        .ok()?
        .flatten()
        .map(|e| e.path().join(name));
    std::iter::once(folder.join(name))
        .chain(below)
        .find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_entry_is_pinned_and_has_an_open_licence() {
        let list = get();
        let pinned = |url: &str, sha: &str, size: u64| {
            url.starts_with("https://") && sha.len() == 64 && size > 1_000_000
        };
        for m in &list.models {
            assert!(pinned(&m.url, &m.sha256, m.size), "{}", m.id);
            assert!(!m.url.contains("/resolve/main/"), "{}", m.id);
            assert_eq!(m.licence, "Apache-2.0");
            assert!(["small", "medium", "large"].contains(&&*m.tier));
        }
        for b in &list.engine.builds {
            let url = format!("{}{}", list.engine.base, b.file);
            assert!(pinned(&url, &b.sha256, b.size), "{}", b.file);
            assert!(b.file.contains(&list.engine.version));
        }
    }

    #[test]
    fn an_own_model_is_a_plain_file_name() {
        for bad in [
            "file:../x.gguf",
            "file:a/b.gguf",
            "file:C:\\x.gguf",
            "file:x.exe",
            "nothing",
        ] {
            assert_eq!(model_path(bad), None, "{bad}");
        }
    }
}
