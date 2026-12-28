//! Desktop-only, read-only vehicle preview adapted from Setvar Studio (MIT).
//! See launcher/ui/js/studio/LICENSE.txt. The launcher owns selections and dictionaries.
use serde::Serialize;
use serde_json::{Value, json};
use std::sync::{
    Arc, OnceLock, RwLock,
    atomic::{AtomicU64, Ordering},
};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};
use vehicle::Vehicle;
pub mod config;
pub mod cti;

pub mod o3d;
pub mod oft;
pub mod osc;

pub mod texture;
pub mod vehicle;
pub type Result<T> = std::result::Result<T, String>;
pub type Vars = BTreeMap<String, String>;
pub type Env = HashMap<String, f64>;
pub type Point = [f32; 3];
pub fn decode(b: &[u8]) -> String {
    if b.starts_with(&[255, 254]) || b.get(1) == Some(&0) {
        return encoding_rs::UTF_16LE.decode(b).0.into_owned();
    }
    std::str::from_utf8(b)
        .map(|s| s.trim_start_matches('\u{feff}').to_string())
        .unwrap_or_else(|_| encoding_rs::WINDOWS_1252.decode(b).0.into_owned())
}
fn read(p: &Path) -> Result<String> {
    read_asset(p)
        .map(|b| decode(&b))
        .map_err(|e| format!("{} · {e}", p.display()))
}
fn num(s: &str) -> f64 {
    s.trim()
        .replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|x| x.is_finite())
        .unwrap_or_default()
}
fn at<'a>(v: &[&'a str], i: usize) -> &'a str {
    v.get(i).copied().unwrap_or_default().trim()
}
fn coord(a: &[&str], i: usize) -> Point {
    [
        num(at(a, i)) as f32,
        num(at(a, i + 2)) as f32,
        -num(at(a, i + 1)) as f32,
    ]
}
fn basename(s: &str) -> String {
    s.rsplit(['\\', '/'])
        .next()
        .unwrap_or_default()
        .to_lowercase()
}
fn has(s: &str, words: &str) -> bool {
    words.split('|').any(|w| s.contains(w))
}
fn files(p: &Path) -> Vec<PathBuf> {
    let mut v: Vec<_> = fs::read_dir(p)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .collect();
    v.sort();
    v
}
fn ext(p: &Path) -> String {
    p.extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase()
}
fn inside(root: &Path, p: &Path) -> Option<PathBuf> {
    let p = p.canonicalize().ok()?;
    p.starts_with(root.canonicalize().ok()?).then_some(p)
}
fn walk(p: &Path, depth: u8, f: &mut impl FnMut(PathBuf)) {
    for item in files(p) {
        if item.is_symlink() {
            continue;
        }
        if item.is_file() {
            f(item)
        } else if depth > 0 {
            walk(&item, depth - 1, f)
        }
    }
}

static ROOT: OnceLock<PathBuf> = OnceLock::new();
static CURRENT: RwLock<Option<(u64, Arc<Vehicle>)>> = RwLock::new(None);
static GENERATION: AtomicU64 = AtomicU64::new(0);

// Only read assets below the installation, even for references inside a mod.
fn read_asset(p: &Path) -> std::io::Result<Vec<u8>> {
    let path = p.canonicalize()?;
    if !ROOT.get().is_some_and(|root| path.starts_with(root)) {
        return Err(std::io::ErrorKind::PermissionDenied.into());
    }
    fs::read(path)
}

fn get(id: u64) -> Result<Arc<Vehicle>> {
    CURRENT
        .read()
        .map_err(|_| "Preview unavailable")?
        .as_ref()
        .filter(|(key, _)| *key == id)
        .map(|(_, v)| v.clone())
        .ok_or_else(|| "Vehicle changed".into())
}
pub(super) fn resource(path: &str) -> Option<(Vec<u8>, &'static str)> {
    let mut pieces = path.trim_start_matches('/').split('/');
    let v = get(pieces.next()?.parse().ok()?).ok()?;
    match pieces.next()? {
        "mesh" => {
            let mut buf = v.blob.lock().ok()?;
            if buf.is_empty() {
                return None;
            }
            Some((std::mem::take(&mut *buf), "application/octet-stream"))
        }
        "sample" => Some((
            v.texture_for(
                pieces.next()?.parse().ok()?,
                pieces.next()?.parse().ok()?,
                true,
            )?,
            "image/png",
        )),
        "tex" => Some((
            v.texture(pieces.next()?.parse().ok()?, pieces.next()?.parse().ok()?)?,
            "image/png",
        )),
        _ => None,
    }
}

pub(super) fn run(action: &str, data: &Value) -> Result<Value> {
    let text = |k: &str| data[k].as_str().unwrap_or_default();
    if action == "load" {
        let root = omsi_launcher_lib::root_dir().map_err(|e| e.to_string())?;
        let canonical = root.canonicalize().map_err(|e| e.to_string())?;
        if ROOT.get_or_init(|| canonical.clone()) != &canonical {
            return Err("Restart the launcher after changing the OMSI root".into());
        }
        let id = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
        let mut v = Vehicle::load(&root, text("bus"))?;
        let mut meta = std::mem::take(&mut v.meta);
        meta["id"] = json!(id);
        let mut lock = CURRENT.write().map_err(|_| "Preview unavailable")?;
        if GENERATION.load(Ordering::SeqCst) != id {
            return Err("Selection changed".into());
        }
        *lock = Some((id, Arc::new(v)));
        return Ok(meta);
    }
    let id = data["id"].as_u64().ok_or("No vehicle")?;
    if action == "release" {
        let mut lock = CURRENT.write().map_err(|_| "Preview unavailable")?;
        if lock.as_ref().is_some_and(|(key, _)| *key == id) {
            *lock = None;
        }
        return Ok(Value::Null);
    }
    let v = get(id)?;
    let paint = v.paint(text("paint"))?;
    let vars = data["setvars"]
        .as_object()
        .ok_or("Expected variables")?
        .iter()
        .filter_map(|(name, value)| {
            let n = value.as_str()?.replace(',', ".").parse::<f64>().ok()?;
            n.is_finite().then(|| (name.clone(), n.to_string()))
        })
        .collect();
    let env = v.base(paint, &vars);
    let light = data["light"].as_u64().unwrap_or_default() as u8;
    match action {
        "eval" => Ok(v.evaluate(&env, light)),
        "sample" => Ok(v.evaluate_quick(&env, light)),
        "screen" | "preview" => Ok(json!(v.draw_displays(
            &env,
            text("line"),
            text("dest"),
            action == "preview"
        ))),
        _ => Err("Unknown preview request".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_unscoped_resources() {
        for key in ["../file", "3/tex/../../path", "42/mesh", "0/sample/0/0"] {
            assert!(resource(key).is_none());
        }
        assert!(run("eval", &json!({"id":0})).is_err());
    }

    #[test]
    #[ignore = "requires a local installation with SWB6128V8"]
    fn sticker_value_from_mesh() {
        let meta = run(
            "load",
            &json!({"bus":"Vehicles/[Public]SWB6128V8/SWB6128V8_SC9DF260Q5_QJ6MT_2018.bus"}),
        )
        .unwrap();
        let var = meta["vars"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["name"] == "stickers_shjtk")
            .unwrap();
        assert!(var["options"]["0"].is_string() && var["options"]["1"].is_string());
        let mut args = json!({"id":meta["id"], "paint":"S2R-0067", "setvars":{}});
        let original = run("sample", &args).unwrap();
        args["setvars"]["stickers_shjtk"] = json!("1");
        assert_ne!(
            run("sample", &args).unwrap()["visible"],
            original["visible"]
        );
        args["setvars"]["stickers_shjtk"] = json!("0");
        assert_eq!(
            run("sample", &args).unwrap()["visible"],
            original["visible"]
        );
        run("release", &args).unwrap();
    }

    #[test]
    #[ignore = "requires a local installation with MAN A20"]
    fn a20_change_and_restore() {
        let meta = run(
            "load",
            &json!({"bus":"Vehicles/N_MAN_NL_Enhanced_V4/A20_2D.bus"}),
        )
        .unwrap();
        let id = meta["id"].as_u64().unwrap();
        let mesh = resource(&format!("{id}/mesh")).unwrap().0;
        assert!(!mesh.is_empty());
        let texture =
            (0..get(id).unwrap().sources.len()).find_map(|n| resource(&format!("{id}/tex/{n}/0")));
        assert!(texture.unwrap().0.starts_with(b"\x89PNG"));
        assert!(resource(&format!("{id}/mesh")).is_none());
        let mut args = json!({"id":id,"paint":meta["paints"][0]["name"],"setvars":{"vis_hide_logo_front":"0"}});
        let before = run("eval", &args).unwrap();
        args["setvars"]["vis_hide_logo_front"] = json!("1");
        let after = run("sample", &args).unwrap();
        assert_ne!(before["visible"], after["visible"]);
        assert!(before["anchors"]["vis_hide_logo_front"].is_object());
        args["setvars"]["vis_hide_logo_front"] = json!("0");
        assert_eq!(run("sample", &args).unwrap()["visible"], before["visible"]);
        run("release", &args).unwrap();
        assert!(run("eval", &args).is_err());
    }

    #[test]
    #[ignore = "requires a local installation with NEOMAN Overhaul V3"]
    fn movia_button_and_matrix_locations() {
        for doors in [2, 3] {
            let bus = format!("Vehicles/NEOMAN_Overhaul_V3/_Neo_N4516_{doors}D.bus");
            let meta = run("load", &json!({"bus":bus})).unwrap();
            let id = meta["id"].as_u64().unwrap();
            let args = json!({"id":id,"paint":"DOT Movia Yellow-Red","setvars":{}});
            let state = run("eval", &args).unwrap();
            run("release", &args).unwrap();
            let anchors = &state["anchors"];
            assert!(anchors["vis_matrix_pos_right_trail"].is_null());
            for name in ["vis_CG_buttons_front", "vis_CG_not_in_2_door"] {
                let a = &anchors[name];
                assert_eq!(a["inside"], true);
                let spots = a["spots"].as_array().unwrap();
                assert!(!spots.is_empty());
                for spot in spots {
                    assert!(spot["ids"].as_array().unwrap().iter().all(|i| {
                        let file = &meta["meshes"][i.as_u64().unwrap() as usize]["file"];
                        file.as_str().unwrap().contains("CG_")
                    }));
                }
            }
            for name in [
                "vis_matrix_type",
                "vis_matrix_font_set",
                "vis_special_matrix",
            ] {
                assert_eq!(anchors[name]["inside"], false);
                assert!(anchors[name]["spots"].as_array().unwrap().len() >= 2);
            }
        }
    }
}
