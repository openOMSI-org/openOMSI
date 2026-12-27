//! PBR maps for a map or a bus (the Mods page): the game makes them (`--pbr-map`,
//! `--pbr-vehicle`, see `omsi-pbr`) into `<content>/Mods/PBR - <name>`, a mod
//! folder the game mounts at its next start. Here a run is started as a game process of its
//! own, its progress read from the lines it writes, and the folders made are listed and
//! taken out again - only a folder with the run's note in it, never a mod of someone else's.
//!
//! The page asks `pbr_status` every few seconds while it is open.

use super::arg;
use omsi_launcher_lib as core;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Instant;

type Answer = Result<Value, String>;

/// The note a run leaves in its folder (`omsi_pbr::README`).
const README: &str = "openomsi-pbr.txt";
/// A model the AI maps need (`omsi_pbr::ai::NORMAL`): the folder has the models when it has this.
const MODEL: &str = "1x-PBRify_NormalV3.onnx";
/// The slow, finer upscaler, which no release brings.
const FINE: &str = "4x-PBRify-UpscalerV4.onnx";

struct Job {
    /// map, vehicle
    kind: &'static str,
    target: String,
    /// running, done, failed, cancelled
    state: &'static str,
    done: usize,
    total: usize,
    /// The last thing the run said (its summary at the end, or why it failed).
    message: String,
    started: Instant,
    finished: Option<f64>,
    child: Arc<Mutex<Option<Child>>>,
}

static JOB: Mutex<Option<Job>> = Mutex::new(None);

pub(super) fn answer(what: &str, args: &Value) -> Answer {
    match what {
        "status" => status(),
        "make" => make(
            &arg::<String>(args, "kind")?,
            &arg::<String>(args, "target")?,
            arg::<Option<u32>>(args, "size")?,
            arg::<Option<bool>>(args, "redo")?.unwrap_or(false),
            arg::<Option<bool>>(args, "fine")?.unwrap_or(false),
        ),
        "cancel" => cancel(),
        "remove" => remove(&arg::<String>(args, "name")?),
        other => Err(format!("unknown command pbr_{other}")),
    }
}

fn with<T>(f: impl FnOnce(&mut Option<Job>) -> T) -> T {
    f(&mut JOB.lock().unwrap_or_else(|e| e.into_inner()))
}

fn mods_dir() -> Option<PathBuf> {
    core::content_dir().map(|c| c.join("Mods"))
}

/// The models folder the game would take (`ai::models_dir` of omsi-pbr): `pbr-models` beside
/// it or in its content folder, else its own folder.
fn models_dir() -> Option<PathBuf> {
    let game = core::game_binary().and_then(|g| g.parent().map(Path::to_path_buf));
    let content = core::content_dir().map(|c| c.join("pbr-models"));
    [game.as_ref().map(|d| d.join("pbr-models")), content, game]
        .into_iter()
        .flatten()
        .find(|d| d.join(MODEL).is_file())
}

/// Bytes and files under `dir`.
fn size_of(dir: &Path) -> (u64, usize) {
    let (mut bytes, mut files) = (0, 0);
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            match e.file_type() {
                Ok(t) if t.is_dir() => stack.push(e.path()),
                Ok(_) => {
                    bytes += e.metadata().map(|m| m.len()).unwrap_or(0);
                    files += 1;
                }
                Err(_) => {}
            }
        }
    }
    (bytes, files)
}

/// The folders runs made (those with the note), by name.
fn folders() -> Vec<Value> {
    let Some(mods) = mods_dir() else {
        return Vec::new();
    };
    let mut out: Vec<Value> = std::fs::read_dir(&mods)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            let note = std::fs::read_to_string(path.join(README)).ok()?;
            let (bytes, files) = size_of(&path);
            Some(json!({
                "name": e.file_name().to_string_lossy(),
                "path": path,
                "kind": if note.contains("for the vehicle") { "vehicle" } else { "map" },
                "ai": note.contains("PBRify"),
                "bytes": bytes,
                "files": files,
            }))
        })
        .collect();
    out.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    out
}

fn status() -> Answer {
    let job = with(|j| {
        j.as_ref().map(|j| {
            json!({
                "kind": j.kind,
                "target": j.target,
                "state": j.state,
                "done": j.done,
                "total": j.total,
                "message": j.message,
                "seconds": j.finished.unwrap_or_else(|| j.started.elapsed().as_secs_f64()),
            })
        })
    });
    Ok(json!({
        "models": models_dir(),
        "fine": models_dir().is_some_and(|d| d.join(FINE).is_file()),
        "game": core::game_binary().is_some(),
        "job": job,
        "folders": folders(),
    }))
}

/// What a line of the run says: (done, total) or nothing.
fn progress_of(line: &str) -> Option<(Option<usize>, Option<usize>)> {
    let l = line.trim();
    // "1184 textures; making their maps into ..."
    if let Some((n, rest)) = l.split_once(' ') {
        if rest.starts_with("textures; making") {
            return n.parse().ok().map(|n| (Some(0), Some(n)));
        }
    }
    // "  17 of 1184"
    let (k, n) = l.split_once(" of ")?;
    Some((Some(k.parse().ok()?), Some(n.parse().ok()?)))
}

/// Starts a run for a map (`maps/<folder>/global.cfg` or its folder's name) or a vehicle (a
/// `.bus` of it or its folder). `size`: the largest side of a texture made (none: the
/// game's own choice, 4096 for a vehicle and for roads, 2048 for a map's objects).
/// `fine`: the slow, cleaner upscaler (`--pbr-fine`).
fn make(kind: &str, target: &str, size: Option<u32>, redo: bool, fine: bool) -> Answer {
    let kind: &'static str = match kind {
        "map" => "map",
        "vehicle" => "vehicle",
        k => return Err(format!("not a map or a vehicle: {k}")),
    };
    if with(|j| j.as_ref().is_some_and(|j| j.state == "running")) {
        return Err("PBR maps are being made already".into());
    }
    let game = core::game_binary().ok_or("the game binary was not found (set it under Setup)")?;
    let root = core::root_dir().map_err(|e| format!("{e:#}"))?;
    let mut cmd = Command::new(&game);
    cmd.arg("--root")
        .arg(&root)
        .arg(if kind == "map" {
            "--pbr-map"
        } else {
            "--pbr-vehicle"
        })
        .arg(target);
    if let Some(s) = size {
        cmd.arg("--pbr-texture-size")
            .arg(s.clamp(256, 8192).to_string());
    }
    if redo {
        cmd.arg("--pbr-redo");
    }
    if fine {
        cmd.arg("--pbr-fine");
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = cmd
        .env("RUST_LOG", "warn")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("starting the game: {e}"))?;
    let stderr = child.stderr.take();
    let child = Arc::new(Mutex::new(Some(child)));
    with(|j| {
        *j = Some(Job {
            kind,
            target: target.to_string(),
            state: "running",
            done: 0,
            total: 0,
            message: String::new(),
            started: Instant::now(),
            finished: None,
            child: child.clone(),
        })
    });
    std::thread::Builder::new()
        .name("pbr maps".into())
        .spawn(move || {
            let mut last = String::new();
            if let Some(err) = stderr {
                for line in BufReader::new(err).lines().map_while(Result::ok) {
                    if let Some((done, total)) = progress_of(&line) {
                        with(|j| {
                            if let Some(j) = j.as_mut() {
                                j.done = done.unwrap_or(j.done);
                                j.total = total.unwrap_or(j.total);
                            }
                        });
                    } else if !line.trim().is_empty() && !line.contains(" WARN ") {
                        last = line.trim().trim_start_matches("Error: ").to_string();
                        let said = last.clone();
                        with(|j| {
                            if let Some(j) = j.as_mut() {
                                if said.starts_with("Done in") {
                                    j.done = j.total;
                                }
                                j.message = said;
                            }
                        });
                    }
                }
            }
            let ok = child
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take()
                .and_then(|mut c| c.wait().ok())
                .is_some_and(|s| s.success());
            with(|j| {
                if let Some(j) = j.as_mut() {
                    j.finished = Some(j.started.elapsed().as_secs_f64());
                    if j.state == "running" {
                        j.state = if ok { "done" } else { "failed" };
                        if !ok && j.message.is_empty() {
                            j.message = if last.is_empty() {
                                "the game stopped".into()
                            } else {
                                last
                            };
                        }
                    }
                }
            });
        })
        .map_err(|e| e.to_string())?;
    status()
}

/// Stops a run; what it made so far stays (a next run goes on from there).
fn cancel() -> Answer {
    let child = with(|j| {
        j.as_mut().filter(|j| j.state == "running").map(|j| {
            j.state = "cancelled";
            j.child.clone()
        })
    });
    if let Some(c) = child {
        if let Some(c) = c.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            let _ = c.kill();
        }
    }
    status()
}

/// Deletes a folder a run made (`PBR - Berlin-Spandau`): only one in Mods with the note.
fn remove(name: &str) -> Answer {
    if name.is_empty() || name.contains(['/', '\\']) || name.starts_with('.') {
        return Err(format!("not a folder name: {name}"));
    }
    let mods = mods_dir().ok_or("no content folder")?;
    let dir = mods.join(name);
    if !dir.join(README).is_file() {
        return Err(format!("{name} was not made by openOMSI's PBR maps"));
    }
    if with(|j| j.as_ref().is_some_and(|j| j.state == "running")) {
        return Err("PBR maps are being made: wait until they are done or cancel them".into());
    }
    std::fs::remove_dir_all(&dir)
        .map_err(|e| format!("{}: {e} (is the game running?)", dir.display()))?;
    status()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_runs_lines_say_how_far_it_is() {
        assert_eq!(
            progress_of("1184 textures; making their maps into D:/x"),
            Some((Some(0), Some(1184)))
        );
        assert_eq!(progress_of("  17 of 1184"), Some((Some(17), Some(1184))));
        assert_eq!(progress_of("Listing the textures of Grundorf..."), None);
        assert_eq!(
            progress_of("Done in 12 s: 3 textures got maps (2 of them upscaled; 4 MB in all)"),
            None
        );
    }

    #[test]
    fn only_a_plain_folder_name_is_removed() {
        for bad in ["", "../x", "a/b", "a\\b", ".."] {
            assert!(remove(bad).is_err(), "{bad}");
        }
    }
}
