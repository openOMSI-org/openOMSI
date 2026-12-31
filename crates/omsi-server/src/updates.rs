//! Explicit, local-console-only release checks for the native headless host.
//! The graphical updater targets another ZIP. Never replace a running server,
//! its server.cfg, OMSI content or private mod store from this module: what it
//! has downloaded and checked is put in place by the launcher, once the server
//! has ended (`update install`), which can also put the version before back.

use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

const OFFICIAL_RELEASE: &str = "https://api.github.com/repos/openOMSI-org/openOMSI/releases/latest";
const OFFICIAL_ASSETS: &str = "https://github.com/openOMSI-org/openOMSI/releases/download/";
/// The key releases are signed with: `omsi_platform::updater::signed::UPDATE_KEY` (a test
/// compares them), a crate the server does without.
const UPDATE_KEY: &str = "78a16bf9041eb6d34c3a99f0ef048aa77df822c09c480c457380a8c1ee177e04";
const MAX_MANIFEST_BYTES: u64 = 4 << 20;
const MAX_ARCHIVE_BYTES: u64 = 512 * 1024 * 1024;
/// The folder beside the server for its updates, and what is in it: the update that is ready
/// (file, SHA-256, version, a line each) and what the launcher is to do once the server ended.
pub const FOLDER: &str = ".headless-updates";
pub const READY: &str = "ready.txt";
const TASK: &str = "task.txt";
pub const SERVER_FILE: &str = if cfg!(windows) {
    "openomsi-server.exe"
} else {
    "openomsi-server"
};
static BUSY: AtomicBool = AtomicBool::new(false);
static STATUS: OnceLock<Mutex<String>> = OnceLock::new();

fn current() -> &'static str {
    crate::VERSION
}

fn status_slot() -> &'static Mutex<String> {
    STATUS.get_or_init(|| Mutex::new("no update check requested".into()))
}

fn status(text: String) {
    log::info!("server update: {text}");
    *status_slot().lock().unwrap_or_else(|e| e.into_inner()) = text;
}

pub fn report() {
    let text = status_slot().lock().unwrap_or_else(|e| e.into_inner());
    log::info!("server update: {text}");
}

/// How far `update` goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Goal {
    Check,
    Download,
    Install,
}

/// What the launcher does with the server's files once the server has ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Task {
    Install,
    Back,
}

/// What the server that ran in `dir` asked for, once.
pub fn take_task(dir: &Path) -> Option<Task> {
    let file = dir.join(FOLDER).join(TASK);
    let text = fs::read_to_string(&file).ok()?;
    fs::remove_file(&file).ok()?;
    match text.trim() {
        "install" => Some(Task::Install),
        "back" => Some(Task::Back),
        _ => None,
    }
}

/// Ask the launcher for `task`, and end for it.
fn ask(task: Task) -> Result<()> {
    let text = match task {
        Task::Install => "install",
        Task::Back => "back",
    };
    fs::write(folder()?.join(TASK), text).context("asking the launcher for it")?;
    ensure!(
        crate::console::start_again(),
        "only openomsi-server-launcher can do it"
    );
    Ok(())
}

/// `update back`: the version the last update replaced.
pub fn back() {
    if let Err(error) = ask(Task::Back) {
        status(format!("failed: {error:#}"));
    }
}

/// The server's folder for its updates.
fn folder() -> Result<PathBuf> {
    let executable = std::env::current_exe().context("locating server binary")?;
    let dir = executable
        .parent()
        .context("server binary has no parent directory")?
        .join(FOLDER);
    fs::create_dir_all(&dir).context("creating private update staging directory")?;
    Ok(dir)
}

/// /update is a read-only check. /update download stages a validated ZIP.
/// No network work runs on the authoritative simulation tick.
pub fn start(goal: Goal) {
    if BUSY
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Relaxed)
        .is_err()
    {
        report();
        return;
    }
    status(format!(
        "{} official stable headless release (running {})",
        if goal == Goal::Check {
            "checking"
        } else {
            "checking and staging"
        },
        current()
    ));
    let spawned = std::thread::Builder::new()
        .name("headless update check".into())
        .spawn(move || {
            let result = check_and_stage(goal);
            if let Err(error) = result {
                status(format!("failed: {error:#}"));
            }
            BUSY.store(false, Ordering::Release);
        });
    if let Err(error) = spawned {
        BUSY.store(false, Ordering::Release);
        status(format!("cannot start update worker: {error}"));
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Candidate {
    version: String,
    filename: String,
    url: String,
    sha256: String,
    size: u64,
}

fn number_version(text: &str) -> Option<[u64; 3]> {
    let clean = text.trim_start_matches('v');
    let mut fields = clean.split('.');
    let v = [
        fields.next()?.parse().ok()?,
        fields.next()?.parse().ok()?,
        fields.next()?.parse().ok()?,
    ];
    fields.next().is_none().then_some(v)
}

/// The server's zip of a release, named as `release.yml` names it.
fn file_for(version: &str) -> Option<String> {
    let platform = if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        "windows-x64"
    } else if cfg!(all(target_os = "windows", target_arch = "aarch64")) {
        "windows-arm64"
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        "linux-x64"
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        "linux-arm64"
    } else {
        return None;
    };
    Some(format!("openOMSI-{version}-server-{platform}.zip"))
}

fn parse_release(release: &Value, version: &str) -> Result<Option<Candidate>> {
    ensure!(
        release["draft"] != true,
        "the selected GitHub release is a draft"
    );
    ensure!(
        release["prerelease"] != true,
        "only stable releases are supported"
    );
    let tag = release["tag_name"]
        .as_str()
        .context("release missing tag_name")?;
    let candidate = tag
        .strip_prefix('v')
        .context("release tag must start with v")?;
    let Some(new) = number_version(candidate) else {
        bail!("invalid official release version");
    };
    // The test build must never silently downgrade to the last stable version.
    let Some(installed) = number_version(version) else {
        bail!("this build is not a stable release; do not replace PR/dev builds");
    };
    if new <= installed {
        return Ok(None);
    }
    let filename = file_for(candidate).context("no native headless release for this platform")?;
    let assets = release["assets"]
        .as_array()
        .context("release assets missing")?;
    let asset = assets
        .iter()
        .find(|asset| asset["name"].as_str() == Some(filename.as_str()))
        .context("the release has no server package for this platform")?;
    let url = asset["browser_download_url"]
        .as_str()
        .context("asset URL missing")?;
    let expected_url = format!("{OFFICIAL_ASSETS}{tag}/{filename}");
    ensure!(
        url == expected_url,
        "asset URL does not belong to the expected official release"
    );
    let sha256 = asset["digest"]
        .as_str()
        .and_then(|value| value.strip_prefix("sha256:"))
        .context("GitHub published no SHA-256 digest: refusing an unverified update")?;
    ensure!(
        sha256.len() == 64 && sha256.bytes().all(|c| c.is_ascii_hexdigit()),
        "invalid release SHA-256 digest"
    );
    let size = asset["size"].as_u64().context("archive size missing")?;
    ensure!(
        (1..=MAX_ARCHIVE_BYTES).contains(&size),
        "archive size exceeds safety limit"
    );
    Ok(Some(Candidate {
        version: candidate.to_owned(),
        filename,
        url: url.to_owned(),
        sha256: sha256.to_ascii_lowercase(),
        size,
    }))
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(30))
        .user_agent(concat!("openOMSI-headless/", env!("CARGO_PKG_VERSION")))
        .build()
}

fn check_and_stage(goal: Goal) -> Result<()> {
    ensure!(
        option_env!("OPENOMSI_VERSION").is_some(),
        "development server build: update using git and cargo, not an official release ZIP"
    );
    ensure!(
        std::env::var_os("OMSI_NO_UPDATE").is_none(),
        "updates disabled by OMSI_NO_UPDATE"
    );
    ensure!(
        goal != Goal::Install || std::env::var_os(crate::SUPERVISED).is_some(),
        "only openomsi-server-launcher installs an update: use update download, stop the server and unpack the file over it"
    );
    let response = agent()
        .get(OFFICIAL_RELEASE)
        .set("Accept", "application/vnd.github+json")
        .call()
        .context("checking official GitHub release")?;
    let body = response
        .into_string()
        .context("reading official release metadata")?;
    let json: Value = serde_json::from_str(&body).context("parsing official release metadata")?;
    let Some(candidate) = parse_release(&json, current())? else {
        status(format!(
            "already at the newest stable headless release ({})",
            current()
        ));
        return Ok(());
    };
    status(format!(
        "official headless version {} available: {}",
        candidate.version, candidate.url
    ));
    if goal == Goal::Check {
        return Ok(());
    }
    fetch_signed(&candidate)?;
    let file = stage(&candidate)?;
    if goal == Goal::Install {
        status(format!(
            "verified version {} is ready; the server ends and starts again with it, the players have to rejoin",
            candidate.version
        ));
        return ask(Task::Install);
    }
    status(format!(
        "verified version {} staged at {}; `update install` puts it in place, or stop the server and unpack it over it (server.cfg stays)",
        candidate.version,
        file.display()
    ));
    Ok(())
}

fn hex_bytes(text: &str) -> Option<Vec<u8>> {
    let t = text.trim();
    (t.len() % 2 == 0 && t.bytes().all(|b| b.is_ascii_hexdigit())).then_some(())?;
    (0..t.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&t[i..i + 2], 16).ok())
        .collect()
}

/// The release's manifest (`scripts/release/make-manifest.py`) is signed with `key` and names
/// this very package.
fn check_signed(json: &[u8], signature: &str, key: &str, candidate: &Candidate) -> Result<()> {
    let key = hex_bytes(key).context("invalid update key")?;
    let signature = hex_bytes(signature).context("the manifest's signature is not hex")?;
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, key)
        .verify(json, &signature)
        .ok()
        .context("the manifest's signature does not match openOMSI's key")?;
    let manifest: Value = serde_json::from_slice(json).context("parsing the signed manifest")?;
    ensure!(
        manifest["format"] == 1 && manifest["version"] == candidate.version.as_str(),
        "the signed manifest is not the one of {}",
        candidate.version
    );
    let file = &manifest["assets"][candidate.filename.as_str()];
    ensure!(
        file["sha256"]
            .as_str()
            .is_some_and(|h| h.eq_ignore_ascii_case(&candidate.sha256))
            && file["size"] == candidate.size,
        "the signed manifest does not list this {}",
        candidate.filename
    );
    Ok(())
}

fn fetch_signed(candidate: &Candidate) -> Result<()> {
    let v = &candidate.version;
    let url = format!("{OFFICIAL_ASSETS}v{v}/openOMSI-{v}-manifest.json");
    let get = |url: &str| -> Result<Vec<u8>> {
        let mut bytes = Vec::new();
        agent()
            .get(url)
            .call()
            .context("fetching the release's signed manifest")?
            .into_reader()
            .take(MAX_MANIFEST_BYTES)
            .read_to_end(&mut bytes)?;
        Ok(bytes)
    };
    let signature = String::from_utf8(get(&format!("{url}.sig"))?)?;
    check_signed(&get(&url)?, &signature, UPDATE_KEY, candidate)
}

fn stage(candidate: &Candidate) -> Result<PathBuf> {
    let dir = folder()?;
    let file = dir.join(&candidate.filename);
    let partial = dir.join(format!("{}.part", candidate.filename));
    let mut downloaded = 0u64;
    let mut hasher = Sha256::new();
    let stream = agent()
        .get(&candidate.url)
        .call()
        .context("downloading headless ZIP")?;
    let mut reader = stream.into_reader();
    let result = (|| -> Result<()> {
        let mut output = File::create(&partial).context("opening partial update file")?;
        let mut chunk = [0u8; 64 * 1024];
        loop {
            let n = reader.read(&mut chunk).context("reading update archive")?;
            if n == 0 {
                break;
            }
            downloaded += n as u64;
            ensure!(
                downloaded <= candidate.size,
                "update archive exceeded advertised size"
            );
            hasher.update(&chunk[..n]);
            output
                .write_all(&chunk[..n])
                .context("writing update archive")?;
        }
        output.sync_all().context("flushing downloaded archive")?;
        ensure!(downloaded == candidate.size, "incomplete archive");
        let got: String = hasher
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        ensure!(
            got == candidate.sha256,
            "SHA-256 does not match GitHub release digest"
        );
        if file.exists() {
            fs::remove_file(&file).context("replacing an older staged archive")?;
        }
        fs::rename(&partial, &file).context("finalizing verified update archive")?;
        // Sidecar is for an offline installer to recheck the exact ZIP bytes
        // after the server is fully stopped.
        fs::write(
            dir.join(format!("{}.sha256", candidate.filename)),
            format!("{}  {}\n", candidate.sha256, candidate.filename),
        )
        .context("writing verified checksum sidecar")?;
        let marker = dir.join(READY);
        let temporary = dir.join(format!("{READY}.tmp"));
        fs::write(
            &temporary,
            format!(
                "{}\n{}\n{}\n",
                candidate.filename, candidate.sha256, candidate.version
            ),
        )
        .context("writing staged update marker")?;
        if marker.exists() {
            fs::remove_file(&marker).context("replacing an older staged update marker")?;
        }
        fs::rename(&temporary, &marker).context("publishing verified staged update")?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(partial);
    }
    result?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn version_parser_rejects_pr_and_non_numeric_names() {
        assert_eq!(number_version("0.3.54"), Some([0, 3, 54]));
        assert_eq!(number_version("v0.3.54"), Some([0, 3, 54]));
        assert_eq!(number_version("0.3.54-pr405"), None);
        assert_eq!(number_version("0.3.54-extra"), None);
        assert_eq!(number_version("../0.3.54"), None);
    }

    #[test]
    fn a_task_for_the_launcher_is_done_once() {
        let dir = std::env::temp_dir().join(format!("omsi-server-task-{}", std::process::id()));
        fs::create_dir_all(dir.join(FOLDER)).unwrap();
        for (text, task) in [
            ("install", Some(Task::Install)),
            ("back\n", Some(Task::Back)),
            ("format c:", None),
        ] {
            fs::write(dir.join(FOLDER).join(TASK), text).unwrap();
            assert_eq!(take_task(&dir), task);
            assert_eq!(take_task(&dir), None);
        }
        fs::remove_dir_all(dir).unwrap();
    }

    /// The name looked for is one the release makes (it was not: no update was ever found).
    #[test]
    fn the_package_is_named_as_the_release_names_it() {
        let made = include_str!("../../../.github/workflows/release.yml");
        let Some(name) = file_for("V") else { return };
        let (os, arch) = name
            .strip_prefix("openOMSI-V-server-")
            .and_then(|n| n.strip_suffix(".zip"))
            .and_then(|n| n.split_once('-'))
            .unwrap();
        assert!(made.contains(&format!("-server-{os}-${{{{ matrix.arch }}}}.zip")));
        assert!(made.contains(&format!("\"{arch}\"")), "{arch}");
    }

    #[test]
    fn only_a_package_the_signed_manifest_lists_is_taken() {
        use ring::signature::{Ed25519KeyPair, KeyPair};
        let hex = |b: &[u8]| b.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let pair = Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
        let key = hex(pair.public_key().as_ref());
        let candidate = |sha: &str, size| Candidate {
            version: "9.9.9".into(),
            filename: "p.zip".into(),
            url: String::new(),
            sha256: sha.repeat(64),
            size,
        };
        let manifest = |version: &str| {
            let assets = json!({ "p.zip": { "size": 5, "sha256": "a".repeat(64), "files": {} } });
            json!({ "format": 1, "version": version, "assets": assets }).to_string()
        };
        let good = manifest("9.9.9");
        let sig = hex(pair.sign(good.as_bytes()).as_ref()) + "\n";
        let check = |json: &str, sig: &str, key: &str, c: &Candidate| {
            check_signed(json.as_bytes(), sig, key, c)
        };
        check(&good, &sig, &key, &candidate("a", 5)).unwrap();
        assert!(check(&good, &sig, &key, &candidate("b", 5)).is_err());
        assert!(check(&good, &sig, &key, &candidate("a", 6)).is_err());
        assert!(check(&good, &sig, UPDATE_KEY, &candidate("a", 5)).is_err());
        assert!(check(&good, "", &key, &candidate("a", 5)).is_err());
        let older = manifest("9.9.8");
        assert!(check(&older, &sig, &key, &candidate("a", 5)).is_err());
        let sig = hex(pair.sign(older.as_bytes()).as_ref());
        assert!(check(&older, &sig, &key, &candidate("a", 5)).is_err());
    }

    #[test]
    fn the_key_is_the_games() {
        let game = include_str!("../../omsi-platform/src/updater/signed.rs");
        assert!(game.contains(&format!("UPDATE_KEY: &str = \"{UPDATE_KEY}\"")));
    }

    #[test]
    fn release_selection_rejects_spoofs_and_missing_digest() {
        let Some(name) = file_for("9.9.9") else {
            return;
        };
        let url = format!("{OFFICIAL_ASSETS}v9.9.9/{name}");
        let base = json!({
            "tag_name": "v9.9.9",
            "draft": false,
            "prerelease": false,
            "assets": [{
                "name": name,
                "browser_download_url": url,
                "size": 2000,
                "digest": format!("sha256:{}", "a".repeat(64))
            }]
        });
        assert!(parse_release(&base, "0.3.54").unwrap().is_some());
        let mut wrong = base.clone();
        wrong["assets"][0]["browser_download_url"] = json!("https://evil.example/archive.zip");
        assert!(parse_release(&wrong, "0.3.54").is_err());
        let mut missing = base.clone();
        missing["assets"][0]["digest"] = Value::Null;
        assert!(parse_release(&missing, "0.3.54").is_err());
        assert!(parse_release(&base, "9.9.9").unwrap().is_none());
        assert!(parse_release(&base, "0.3.54-pr405").is_err());
    }
}
