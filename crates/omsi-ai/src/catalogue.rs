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
    /// The published result (per cent) in MMMLU, questions in many languages: orders the language
    /// models from the least to the most capable.
    #[serde(default)]
    pub score: f32,
    /// The bytes that stay in the computer's memory when the graphics card runs the model.
    #[serde(default)]
    pub aside: u64,
    /// How the speech engine calls its kind; empty for a language model.
    #[serde(default)]
    pub family: String,
    /// The languages it knows, as the game names them; empty for all of the game's.
    #[serde(default)]
    pub languages: Vec<String>,
    /// Where its licence can be read when it has conditions for the player.
    #[serde(default)]
    pub terms: String,
}

impl Model {
    pub fn knows(&self, language: &str) -> bool {
        let code = crate::speech::plain(language);
        self.languages.is_empty() || self.languages.iter().any(|l| l == code)
    }
}

#[derive(Debug, Deserialize)]
pub struct Build {
    pub os: String,
    pub arch: String,
    pub file: String,
    pub size: u64,
    pub sha256: String,
    /// What it computes with when the player allows the graphics card.
    #[serde(default)]
    pub backend: String,
}

#[derive(Debug, Deserialize)]
pub struct Release {
    pub version: String,
    pub licence: String,
    pub base: String,
    pub builds: Vec<Build>,
}

#[derive(Debug, Deserialize)]
pub struct Catalogue {
    pub models: Vec<Model>,
    pub engine: Release,
    /// Models that speak, and models that understand what is spoken.
    pub voices: Vec<Model>,
    pub ears: Vec<Model>,
    pub speech_engine: Release,
}

impl Catalogue {
    /// Every model of the list, whatever it does.
    pub fn all(&self) -> impl Iterator<Item = &Model> {
        self.models.iter().chain(&self.voices).chain(&self.ears)
    }
}

/// The models and engines that openOMSI offers, each with its exact hash.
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
const PART: &str = ".part";

/// The file of the model `id`: one of the catalogue, or `file:` and a name in the models folder.
pub fn model_path(id: &str) -> Option<PathBuf> {
    let folder = models_folder()?;
    if let Some(name) = id.strip_prefix(OWN) {
        return is_model_file(name).then(|| folder.join(name));
    }
    let model = get().all().find(|m| m.id == id)?;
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
    let known: Vec<&str> = get().all().map(|m| file_name(&m.url)).collect();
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

/// Something on the disk that no entry of the catalogue stands for: a model of the player's own,
/// or what an older version of the game has left.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Extra {
    pub id: String,
    pub size: u64,
    path: PathBuf,
}

pub fn extras() -> Vec<Extra> {
    let known: Vec<&str> = get().all().map(|m| file_name(&m.url)).collect();
    let is_extra = |name: &str| {
        let whole = name.strip_suffix(PART).unwrap_or(name);
        is_model_file(whole) && !known.contains(&whole)
    };
    let models = models_folder().map(|d| entries(&d)).unwrap_or_default();
    let models = (models.into_iter())
        .filter(|(name, _)| is_extra(name))
        .map(|(name, path)| (format!("{OWN}{name}"), path));
    let engines = [Engine::Words, Engine::Speech].into_iter().flat_map(|e| {
        let old = e.versions().map(|all| e.old_versions(&all));
        (old.into_iter().flatten())
            .map(move |(name, path)| (format!("{}:{name}", e.names().0), path))
    });
    models
        .chain(engines)
        .map(|(id, path)| Extra {
            id,
            size: size_of(&path),
            path,
        })
        .collect()
}

/// Deletes one of [`extras`], and nothing that is not among them.
pub fn remove_extra(id: &str) -> Result<(), AiError> {
    let extra = extras().into_iter().find(|e| e.id == id);
    let extra = extra.ok_or_else(|| AiError::Setup("no such model".into()))?;
    delete(&extra.path).map_err(|e| AiError::Setup(format!("the file could not be removed: {e}")))
}

/// How much of the disk (bytes) the models and the engines take.
pub fn used() -> u64 {
    folder().map_or(0, |f| size_of(&f))
}

fn entries(folder: &Path) -> Vec<(String, PathBuf)> {
    let mut all: Vec<_> = (std::fs::read_dir(folder).into_iter().flatten().flatten())
        .filter_map(|e| Some((e.file_name().into_string().ok()?, e.path())))
        .collect();
    all.sort();
    all
}

/// The size of a file or of everything in a folder; a link counts as nothing.
fn size_of(path: &Path) -> u64 {
    match std::fs::symlink_metadata(path) {
        Ok(m) if m.is_dir() => entries(path).iter().map(|(_, p)| size_of(p)).sum(),
        Ok(m) if m.is_file() => m.len(),
        _ => 0,
    }
}

fn delete(path: &Path) -> std::io::Result<()> {
    if std::fs::symlink_metadata(path)?.is_dir() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    }
}

/// Where an engine is unpacked before it takes its place.
fn fresh(to: &Path) -> PathBuf {
    let mut name = to.as_os_str().to_os_string();
    name.push(".new");
    name.into()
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

/// The programs that run the models: llama.cpp for words, audio.cpp for speech.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Engine {
    Words,
    Speech,
}

impl Engine {
    pub fn release(self) -> &'static Release {
        match self {
            Engine::Words => &get().engine,
            Engine::Speech => &get().speech_engine,
        }
    }

    /// Its folder below `ai` and the program in it.
    fn names(self) -> (&'static str, &'static str) {
        match self {
            Engine::Words => ("engine", "llama-server"),
            Engine::Speech => ("speech", "audiocpp_server"),
        }
    }

    /// The build for this computer, when its makers offer one.
    pub fn build(self) -> Option<&'static Build> {
        let (os, arch) = (std::env::consts::OS, std::env::consts::ARCH);
        let mut builds = self.release().builds.iter();
        builds.find(|b| b.os == os && b.arch == arch)
    }

    fn versions(self) -> Option<PathBuf> {
        Some(folder()?.join(self.names().0))
    }

    pub fn folder(self) -> Option<PathBuf> {
        Some(self.versions()?.join(&self.release().version))
    }

    pub fn item(self) -> Result<Item, AiError> {
        let build = (self.build())
            .ok_or_else(|| AiError::Setup("there is no local AI engine for this system".into()))?;
        let folder =
            (self.versions()).ok_or_else(|| AiError::Setup("no settings folder".into()))?;
        Ok(Item {
            url: format!("{}{}", self.release().base, build.file),
            size: build.size,
            sha256: build.sha256.clone(),
            to: folder.join(&build.file),
        })
    }

    /// Unpacks the checked archive of the engine and removes it.
    pub fn install(self, archive: &Path) -> Result<(), AiError> {
        let to = (self.folder()).ok_or_else(|| AiError::Setup("no settings folder".into()))?;
        self.install_in(archive, &to)?;
        for (_, old) in to.parent().map_or(Vec::new(), |all| self.old_versions(all)) {
            if let Err(e) = delete(&old) {
                log::warn!("AI: {} stays on the disk: {e}", old.display());
            }
        }
        Ok(())
    }

    /// What is in the folder `all` and does not belong to the version of the catalogue.
    fn old_versions(self, all: &Path) -> Vec<(String, PathBuf)> {
        let now = all.join(&self.release().version);
        let archive = self.build().map_or("", |b| &b.file);
        let current = [
            now.file_name().unwrap_or_default().to_string_lossy().into(),
            fresh(&now)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into(),
            archive.to_string(),
            format!("{archive}{PART}"),
        ];
        (entries(all).into_iter())
            .filter(|(name, _)| !current.contains(name))
            .collect()
    }

    fn install_in(self, archive: &Path, to: &Path) -> Result<(), AiError> {
        let failed = |e: std::io::Error| AiError::Setup(format!("the AI engine: {e}"));
        let fresh = fresh(to);
        for old in [&fresh, to] {
            if old.exists() {
                std::fs::remove_dir_all(old).map_err(failed)?;
            }
        }
        archive::unpack(archive, &fresh).map_err(failed)?;
        if self.program_in(&fresh).is_none() {
            return Err(AiError::Setup("the AI engine has no server in it".into()));
        }
        std::fs::rename(&fresh, to).map_err(failed)?;
        let _ = std::fs::remove_file(archive);
        Ok(())
    }

    /// Takes every version of the engine off the computer.
    pub fn remove(self) -> Result<(), AiError> {
        let Some(all) = self.versions().filter(|f| f.exists()) else {
            return Ok(());
        };
        let failed = |e| AiError::Setup(format!("the AI engine could not be removed: {e}"));
        std::fs::remove_dir_all(all).map_err(failed)
    }

    /// The installed server.
    pub fn program(self) -> Option<PathBuf> {
        self.program_in(&self.folder()?)
    }

    fn program_in(self, folder: &Path) -> Option<PathBuf> {
        let name = format!("{}{}", self.names().1, std::env::consts::EXE_SUFFIX);
        let below = (std::fs::read_dir(folder).ok()?.flatten()).map(|e| e.path().join(&name));
        (std::iter::once(folder.join(&name)).chain(below)).find(|p| p.is_file())
    }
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
            assert!(m.score > 0.0 && m.score < 100.0 && m.aside < m.size);
        }
        for m in list.voices.iter().chain(&list.ears) {
            assert!(pinned(&m.url, &m.sha256, m.size), "{}", m.id);
            assert!(!m.url.contains("/resolve/main/"), "{}", m.id);
            assert!(crate::speech::Family::named(&m.family).is_some());
            let open = ["Apache-2.0", "MIT"].contains(&&*m.licence);
            assert!(open || m.terms.starts_with("https://"), "{}", m.id);
        }
        for release in [&list.engine, &list.speech_engine] {
            for b in &release.builds {
                let url = format!("{}{}", release.base, b.file);
                assert!(pinned(&url, &b.sha256, b.size), "{}", b.file);
                assert!(b.file.contains(&release.version));
            }
        }
        let ids: std::collections::HashSet<_> = list.all().map(|m| &m.id).collect();
        assert_eq!(ids.len(), list.all().count());
    }

    #[test]
    fn a_voice_is_offered_for_every_language_of_the_game() {
        let list = get();
        for l in [
            "", "en", "fr", "be", "ca", "ka", "kk", "ms", "sr", "th", "tl", "zh-tw",
        ] {
            assert!(list.voices.iter().any(|v| v.knows(l)), "{l}");
            assert!(list.ears.iter().any(|v| v.knows(l)), "{l}");
        }
        let light = list.voices.iter().find(|v| v.tier == "small").unwrap();
        assert!(light.knows("fr") && light.knows("pt-pt") && !light.knows("th"));
    }

    #[test]
    fn only_other_versions_of_an_engine_are_old() {
        let all = std::env::temp_dir().join(format!("omsi-ai-old-{}", std::process::id()));
        let now = &Engine::Speech.release().version;
        for name in [now.as_str(), "v0.1.0", "v0.1.1.new"] {
            std::fs::create_dir_all(all.join(name)).unwrap();
        }
        std::fs::write(all.join("v0.1.0/program"), [0; 70]).unwrap();
        std::fs::write(all.join("audio-v0.1.0.tar.gz.part"), [0; 30]).unwrap();
        if let Some(build) = Engine::Speech.build() {
            std::fs::write(all.join(format!("{}{PART}", build.file)), "half").unwrap();
        }
        let old = Engine::Speech.old_versions(&all);
        let names: Vec<&str> = old.iter().map(|(name, _)| &**name).collect();
        assert_eq!(names, ["audio-v0.1.0.tar.gz.part", "v0.1.0", "v0.1.1.new"]);
        assert_eq!(old.iter().map(|(_, p)| size_of(p)).sum::<u64>(), 100);
        for (_, path) in &old {
            delete(path).unwrap();
        }
        assert!(Engine::Speech.old_versions(&all).is_empty() && all.join(now).exists());
        std::fs::remove_dir_all(&all).unwrap();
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
