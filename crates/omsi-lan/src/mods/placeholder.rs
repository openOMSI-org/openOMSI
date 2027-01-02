//! What another player's bus is drawn as while it is not here as that bus - being made sure
//! of, downloading, or not to be had: a plain grey box of its size, never another bus (and
//! never this player's own, which said a wrong thing about who drove what). It is a vehicle
//! like any other - written once for each size as a `.bus`, a model and a box mesh in the
//! data folder, and loaded as the game loads every bus - so the traffic, the people and the
//! collisions take its real size, which its player's INFO says (`length`, `width`,
//! `box_offset`, `height`).
//!
//! A vehicle of the host's AI traffic that is not here is such a box too, a green one (`green`):
//! what is grey has a player in it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Once};
use std::time::Duration;

/// The size of a bus that says none (an older game): a city bus.
const LENGTH: f32 = 12.0;
const WIDTH: f32 = 2.5;
const HEIGHT: f32 = 3.0;

type Boxes = HashMap<String, Arc<omsi_sim::VehicleType>>;

static MADE: Mutex<Option<Boxes>> = Mutex::new(None);

/// Boxes kept at once, here and on the disk: the buses and lorries there are come in a few
/// dozen sizes.
const MOST: usize = 256;
/// A box of an earlier game goes from the disk after this long, once there are more.
const KEEP: Duration = Duration::from_secs(86_400);

/// The colours of the boxes (red, green, blue).
const GREY: [u8; 3] = [118, 124, 132];
const GREEN: [u8; 3] = [46, 184, 76];

/// The box for a player's bus of that size (m; `offset`: how far its centre lies ahead of its
/// origin).
pub(crate) fn of_size(
    root: &Path,
    length: f32,
    width: f32,
    height: f32,
    offset: f32,
) -> Option<Arc<omsi_sim::VehicleType>> {
    coloured(root, [length, width, height, offset], GREY)
}

/// The box for a vehicle of the traffic, `size` long, wide and high (m).
pub fn green(root: &Path, size: [f32; 3]) -> Option<Arc<omsi_sim::VehicleType>> {
    let [length, width, height] = size;
    coloured(root, [length, width, height, 0.0], GREEN)
}

fn coloured(
    root: &Path,
    [length, width, height, offset]: [f32; 4],
    colour: [u8; 3],
) -> Option<Arc<omsi_sim::VehicleType>> {
    let sane = |v: f32, lo: f32, hi: f32, d: f32| {
        if v.is_finite() && v >= lo && v <= hi {
            v
        } else {
            d
        }
    };
    let (l, w, h) = (
        sane(length, 2.0, 60.0, LENGTH),
        sane(width, 1.0, 8.0, WIDTH),
        sane(height, 1.0, 10.0, HEIGHT),
    );
    let o = sane(offset, -40.0, 40.0, 0.0);
    // (to a decimetre: one box for every bus of about that size)
    let green = if colour == GREY { "" } else { "g" };
    let key = format!("{:.1}x{:.1}x{:.1}{:+.1}{green}", l, w, h, o);
    if let Some(t) = MADE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|m| m.get(&key))
    {
        return Some(t.clone());
    }
    let boxes = super::sandbox_base()?.with_file_name("placeholders");
    static OLD: Once = Once::new();
    OLD.call_once(|| remove_old(&boxes, MOST, KEEP));
    let bus = match write(&boxes.join(&key), l, w, h, o, colour) {
        Ok(b) => b,
        Err(e) => {
            log::warn!("placeholder {key}: {e}");
            return None;
        }
    };
    let ty = match omsi_sim::VehicleType::load(root, &bus) {
        Ok(t) => Arc::new(t),
        Err(e) => {
            log::warn!("placeholder {key}: {e}");
            return None;
        }
    };
    let mut made = MADE.lock().unwrap_or_else(|e| e.into_inner());
    let made = made.get_or_insert_with(HashMap::new);
    make_place(made, &boxes, MOST);
    made.insert(key, ty.clone());
    Some(ty)
}

/// A place for one more box: one that stands for no bus now goes when there are `most`.
fn make_place(made: &mut Boxes, boxes: &Path, most: usize) {
    while made.len() >= most {
        let unused = made.iter().find(|(_, t)| Arc::strong_count(t) == 1);
        let Some(key) = unused.map(|(k, _)| k.clone()) else {
            return;
        };
        made.remove(&key);
        remove(&boxes.join(key));
    }
}

/// The boxes earlier games left go but for the newest `most`: those older than `age`.
fn remove_old(boxes: &Path, most: usize, age: Duration) {
    let Ok(dirs) = std::fs::read_dir(boxes) else {
        return;
    };
    let mut old: Vec<(Duration, PathBuf)> = dirs
        .flatten()
        .filter_map(|d| {
            let bus = d.path().join(FILES[0]);
            let at = std::fs::metadata(bus).ok()?.modified().ok()?;
            Some((at.elapsed().unwrap_or_default(), d.path()))
        })
        .collect();
    old.sort();
    for (_, dir) in old.iter().skip(most).filter(|(unused, _)| *unused > age) {
        remove(dir);
    }
}

/// What `write` makes of a box.
const FILES: [&str; 4] = [
    "placeholder.bus",
    "model/model.cfg",
    "model/box.x",
    "model/box.bmp",
];

/// The files of the box in `dir` removed, and its folders if nothing else is in them.
fn remove(dir: &Path) {
    for file in FILES {
        let _ = std::fs::remove_file(dir.join(file));
    }
    let _ = std::fs::remove_dir(dir.join("model"));
    let _ = std::fs::remove_dir(dir);
}

/// The placeholder's files in `dir`: its `.bus` (returned), `model/model.cfg`, the box mesh
/// and its texture of one `colour`.
fn write(dir: &Path, l: f32, w: f32, h: f32, o: f32, colour: [u8; 3]) -> std::io::Result<PathBuf> {
    let model = dir.join("model");
    std::fs::create_dir_all(&model)?;
    let bus = dir.join("placeholder.bus");
    std::fs::write(
        &bus,
        format!(
            "[model]\nmodel\\model.cfg\n\n[boundingbox]\n{w:.2}\n{l:.2}\n{h:.2}\n0\n{o:.2}\n{:.2}\n",
            h / 2.0
        ),
    )?;
    std::fs::write(
        model.join("model.cfg"),
        "[mesh]\nbox.x\n\n[matl]\nbox.bmp\n0\n",
    )?;
    std::fs::write(model.join("box.x"), box_x(l, w, h, o))?;
    std::fs::write(model.join("box.bmp"), bmp_of(colour))?;
    Ok(bus)
}

/// The box as a DirectX text mesh (x right, y up, z ahead): its six sides, each both ways
/// round - seen from outside and from inside alike, whichever way the renderer culls.
fn box_x(l: f32, w: f32, h: f32, o: f32) -> String {
    let (x0, x1, y0, y1, z0, z1) = (-w / 2.0, w / 2.0, 0.0, h, o - l / 2.0, o + l / 2.0);
    let v = [
        [x0, y0, z0],
        [x1, y0, z0],
        [x1, y1, z0],
        [x0, y1, z0],
        [x0, y0, z1],
        [x1, y0, z1],
        [x1, y1, z1],
        [x0, y1, z1],
    ];
    let faces = [
        [0, 1, 2, 3],
        [5, 4, 7, 6],
        [4, 0, 3, 7],
        [1, 5, 6, 2],
        [3, 2, 6, 7],
        [4, 5, 1, 0],
    ];
    let mut tris: Vec<[usize; 3]> = Vec::new();
    for f in faces {
        for t in [[f[0], f[1], f[2]], [f[0], f[2], f[3]]] {
            tris.push(t);
            tris.push([t[0], t[2], t[1]]);
        }
    }
    let verts: Vec<String> = v
        .iter()
        .map(|p| format!(" {:.3};{:.3};{:.3};", p[0], p[1], p[2]))
        .collect();
    let tri: Vec<String> = tris
        .iter()
        .map(|t| format!(" 3;{},{},{};", t[0], t[1], t[2]))
        .collect();
    let uvs: Vec<String> = v.iter().map(|_| " 0.5;0.5;".to_string()).collect();
    format!(
        "xof 0303txt 0032\nMesh placeholder {{\n {};\n{};\n {};\n{};\n MeshMaterialList {{\n  1;\n  {};\n{};\n  Material {{ 1;1;1;1;; 0; 0;0;0;; 0;0;0;; TextureFilename {{ \"box.bmp\"; }} }}\n }}\n MeshTextureCoords {{\n  {};\n{};\n }}\n}}\n",
        v.len(),
        verts.join(",\n"),
        tris.len(),
        tri.join(",\n"),
        tris.len(),
        tris.iter().map(|_| "  0").collect::<Vec<_>>().join(",\n"),
        v.len(),
        uvs.join(",\n"),
    )
}

/// An 8×8 bitmap of one colour (24-bit BMP): one that says "not here yet", no livery.
fn bmp_of([red, green, blue]: [u8; 3]) -> Vec<u8> {
    let (w, h) = (8u32, 8u32);
    let row = (w * 3).div_ceil(4) * 4;
    let size = 54 + row * h;
    let mut b = Vec::with_capacity(size as usize);
    b.extend_from_slice(b"BM");
    b.extend_from_slice(&size.to_le_bytes());
    b.extend_from_slice(&[0, 0, 0, 0]);
    b.extend_from_slice(&54u32.to_le_bytes());
    b.extend_from_slice(&40u32.to_le_bytes());
    b.extend_from_slice(&w.to_le_bytes());
    b.extend_from_slice(&h.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&24u16.to_le_bytes());
    b.extend_from_slice(&[0; 24]);
    for _ in 0..h {
        for _ in 0..w {
            b.extend_from_slice(&[blue, green, red]);
        }
        b.resize(b.len() + (row - w * 3) as usize, 0);
    }
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_box_mesh_is_a_box_of_that_size() {
        let mesh = omsi_o3d::xfile::parse_x(box_x(12.0, 2.5, 3.2, 1.0).as_bytes()).unwrap();
        assert_eq!(mesh.vertices.len(), 8);
        assert_eq!(mesh.triangles.len(), 24);
        let xs: Vec<f32> = mesh.vertices.iter().map(|v| v.position.x).collect();
        assert!(xs.iter().all(|x| (x.abs() - 1.25).abs() < 1e-3));
        for colour in [GREY, GREEN] {
            let img = image::load_from_memory(&bmp_of(colour)).unwrap().to_rgb8();
            assert_eq!((img.width(), img.height()), (8, 8));
            assert_eq!(img.get_pixel(3, 3).0, colour);
        }
    }

    #[test]
    fn so_many_boxes_are_kept_and_only_their_own_files_go() {
        let boxes =
            std::env::temp_dir().join(format!("openomsi-placeholders-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&boxes);
        let mut made = Boxes::new();
        let make = |made: &mut Boxes, key: &str| {
            let bus = write(&boxes.join(key), 12.0, 2.5, 3.0, 0.0, GREY).unwrap();
            let ty = Arc::new(omsi_sim::VehicleType::load(&boxes, &bus).unwrap());
            make_place(made, &boxes, 2);
            made.insert(key.into(), ty.clone());
            ty
        };
        let driven = make(&mut made, "driven");
        make(&mut made, "gone");
        std::fs::write(boxes.join("gone/a player's own.txt"), "").unwrap();
        let last = make(&mut made, "last");
        assert!(made.contains_key("driven") && !made.contains_key("gone"));
        assert!(boxes.join("driven/model/box.x").exists());
        assert!(!boxes.join("gone/model").exists() && !boxes.join("gone/placeholder.bus").exists());
        assert!(boxes.join("gone/a player's own.txt").exists());
        // all in use: one more all the same
        make(&mut made, "more");
        assert_eq!(made.len(), 3);
        drop((driven, last));

        // those of an earlier game, by their age
        for (key, hours) in [("driven", 90), ("last", 60), ("more", 30)] {
            let bus = std::fs::File::options()
                .write(true)
                .open(boxes.join(key).join(FILES[0]))
                .unwrap();
            let at = std::time::SystemTime::now() - Duration::from_secs(hours * 3600);
            bus.set_modified(at).unwrap();
        }
        remove_old(&boxes, 1, Duration::from_secs(80 * 3600));
        assert!(!boxes.join("driven").exists() && boxes.join("last").exists());
        remove_old(&boxes, 1, KEEP);
        assert!(!boxes.join("last").exists() && boxes.join("more").exists());
        let _ = std::fs::remove_dir_all(&boxes);
    }

    /// Loaded as every bus is (`OMSI_ROOT`, for the game's variable lists): a bus with no
    /// script, its box of the size asked.
    #[test]
    fn it_loads_as_a_vehicle_of_its_size() {
        let Some(root) = std::env::var_os("OMSI_ROOT").map(PathBuf::from) else {
            return;
        };
        let ty = of_size(&root, 18.0, 2.55, 3.1, -2.0).unwrap();
        assert_eq!(
            ty.def.bounding_box.map(|b| [b[0], b[1], b[2], b[4]]),
            Some([2.55, 18.0, 3.1, -2.0])
        );
        assert_eq!(ty.meshes.len(), 1);
        // the same size again: the one made already
        assert!(Arc::ptr_eq(
            &ty,
            &of_size(&root, 18.02, 2.55, 3.1, -2.0).unwrap()
        ));
    }
}
