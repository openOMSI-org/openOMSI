//! A piece's models from the props folder, when there are any: the base model
//! `<piece>.glb` and every drop-in variant `<piece>__<variant>.glb` beside it (for
//! example `wheelchair__esportiva.glb`), found by scanning the folder once, when the
//! view is made (`discover`). No JSON edit is needed for a variant to join the piece's
//! rotation; `props.json` still declares, per piece, the materials that take a colour
//! (`tint`) and the colours (`colours`), and may declare the same for one variant under
//! its file stem (`"wheelchair__esportiva"`), which then wins over the piece's entry.
//! Height, anchor and facing are not declared at run time: a model is already in its
//! piece's frame and at its real size when it is dropped in (docs/MODDING.md,
//! "Passenger prop models"). A file that does not parse, names no known piece or has
//! an empty variant is warned about and left out; a piece with no model left is made
//! from simple shapes, as a piece missing from the folder always was.

use super::{PIECES, Piece};
use omsi_geometry::MeshData;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub struct Model {
    pub mesh: MeshData,
    /// Each material's texture file (none: plain) and colour.
    pub materials: Vec<(Option<PathBuf>, [f32; 4])>,
    /// The materials that take a colour, and the colours.
    pub tint: Vec<usize>,
    pub colours: Vec<[f32; 3]>,
}

/// The props folder as found once: where it is, each piece's model files (the base
/// model first, then the variants by file name, so every computer with the same pack
/// numbers them alike) and `props.json` as read.
struct Pack {
    dir: PathBuf,
    files: [Vec<PathBuf>; PIECES],
    json: Option<serde_json::Value>,
}

static PACK: OnceLock<Option<Pack>> = OnceLock::new();

/// Scan the props folder, once: the drop-in variants in it join their pieces'
/// rotation from the start, and a file dropped in later is picked up at the next
/// start. Cheap where there is no folder, and nothing is loaded yet - a piece's
/// geometry is read once, when the piece is first drawn (`load`).
pub fn discover() {
    let _ = pack();
}

fn pack() -> Option<&'static Pack> {
    PACK.get_or_init(|| {
        let dir = props_dir()?;
        let names: Vec<String> = std::fs::read_dir(&dir)
            .ok()?
            .flatten()
            .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
            .filter_map(|e| e.file_name().into_string().ok())
            .collect();
        let (found, ignored) = discover_in(names.iter().map(String::as_str));
        for name in ignored {
            log::warn!(
                "props: {}: not a known piece's model (<piece>.glb or \
                 <piece>__<variant>.glb); ignored",
                dir.join(name).display()
            );
        }
        let json = std::fs::read_to_string(dir.join("props.json"))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok());
        Some(Pack {
            files: found.map(|names| names.into_iter().map(|n| dir.join(n)).collect()),
            dir,
            json,
        })
    })
    .as_ref()
}

/// The folder of the pieces' models: `OMSI_PROPS_DIR`, else `props` in the user's folder.
fn props_dir() -> Option<PathBuf> {
    omsi_cfg::flags::OMSI_PROPS_DIR
        .var()
        .map(PathBuf::from)
        .or_else(|| omsi_cfg::folders::user_dir().map(|d| d.join("props")))
        .filter(|d| d.is_dir())
}

/// Sort file names into each piece's models and the `.glb` names that are no piece's:
/// `<piece>.glb` is the base model, `<piece>__<variant>.glb` a variant (the variant
/// name may not be empty); anything else ending in `.glb` is ignored, and files that
/// are not `.glb` (props.json, textures, credits) are not models at all. Names are
/// matched without regard to case and a name repeated in another case counts once.
/// Each piece's list is the base model first, then the variants by file name.
fn discover_in<'a>(names: impl Iterator<Item = &'a str>) -> ([Vec<String>; PIECES], Vec<String>) {
    let mut files: [Vec<String>; PIECES] = Default::default();
    let mut ignored = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for name in names {
        let Some(stem) = name
            .rsplit_once('.')
            .filter(|(_, ext)| ext.eq_ignore_ascii_case("glb"))
            .map(|(stem, _)| stem)
        else {
            continue;
        };
        if seen.iter().any(|s| s.eq_ignore_ascii_case(name)) {
            ignored.push(name.to_string());
            continue;
        }
        seen.push(name.to_string());
        let lower = stem.to_ascii_lowercase();
        let (piece_name, variant) = match lower.split_once("__") {
            Some((piece, variant)) => (piece, Some(variant)),
            None => (lower.as_str(), None),
        };
        match Piece::from_name(piece_name) {
            Some(piece) if variant.is_none_or(|v| !v.is_empty()) => {
                files[piece as usize].push(name.to_string());
            }
            _ => ignored.push(name.to_string()),
        }
    }
    for list in &mut files {
        // the base model (<piece>.glb) first, then the variants by name
        list.sort_by_key(|n| {
            let lower = n.to_ascii_lowercase();
            (lower.contains("__"), lower)
        });
    }
    ignored.sort();
    (files, ignored)
}

/// Every model of `piece` in the props folder, base first: empty where the folder or
/// the piece is missing, or where every file of it failed to parse (each warned
/// about and left out, the rest still rotate). Called once a piece; the caller keeps
/// the geometry and shares it among everybody drawn with that variant.
pub fn load(piece: Piece) -> Vec<Model> {
    let Some(pack) = pack() else {
        return Vec::new();
    };
    load_from(
        &pack.dir,
        &pack.files[piece as usize],
        pack.json.as_ref(),
        piece,
    )
}

fn load_from(
    dir: &Path,
    files: &[PathBuf],
    json: Option<&serde_json::Value>,
    piece: Piece,
) -> Vec<Model> {
    files
        .iter()
        .filter_map(|path| {
            let bytes = std::fs::read(path).ok()?;
            let model = match omsi_o3d::parse_mesh(&bytes, path) {
                Ok(m) => m,
                Err(e) => {
                    log::warn!("props: {}: {e}; ignored", path.display());
                    return None;
                }
            };
            let materials = model
                .materials
                .iter()
                .map(|m| {
                    (
                        (!m.texture.is_empty()).then(|| dir.join(&m.texture)),
                        m.diffuse,
                    )
                })
                .collect();
            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            let (tint, colours) = palette(json, piece.name(), &stem);
            Some(Model {
                mesh: omsi_geometry::mesh_from_o3d(&model),
                materials,
                tint,
                colours,
            })
        })
        .collect()
}

/// The materials of a model that take a colour and its colours, from `props.json`:
/// the variant's own entry (`stem`, e.g. `wheelchair__esportiva`) where it declares
/// them, else the piece's. A pack from before variants declares only the piece's,
/// which then serves the base model and every variant alike.
fn palette(
    json: Option<&serde_json::Value>,
    piece: &str,
    stem: &str,
) -> (Vec<usize>, Vec<[f32; 3]>) {
    let entry = |key: &str| json.and_then(|j| j.get(key));
    let field = |name: &str| {
        entry(stem)
            .and_then(|e| e.get(name))
            .or_else(|| entry(piece).and_then(|e| e.get(name)))
    };
    let tint = field("tint")
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_u64())
        .map(|v| v as usize)
        .collect();
    let colours = field("colours")
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
        .filter_map(|c| {
            let c: Vec<f32> = c
                .as_array()?
                .iter()
                .filter_map(|v| v.as_f64())
                .map(|v| v as f32)
                .collect();
            (c.len() == 3).then(|| [c[0], c[1], c[2]])
        })
        .collect();
    (tint, colours)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(names: &[&str]) -> ([Vec<String>; PIECES], Vec<String>) {
        discover_in(names.iter().copied())
    }

    #[test]
    fn variants_are_discovered_beside_the_base_model() {
        let (files, ignored) = found(&[
            "wheelchair__esportiva.glb",
            "props.json",
            "wheelchair.glb",
            "CREDITS.txt",
            "wheelchair__dobravel.glb",
            "pram__gemeo.glb",
            "cane.glb",
            "tex.png",
        ]);
        // the base model first, then the variants by name, whatever order the
        // folder listed them in: every computer numbers the same pack alike
        assert_eq!(
            files[Piece::Wheelchair as usize],
            [
                "wheelchair.glb",
                "wheelchair__dobravel.glb",
                "wheelchair__esportiva.glb"
            ]
        );
        // a variant without a base model still rotates (alone, until more come)
        assert_eq!(files[Piece::Pram as usize], ["pram__gemeo.glb"]);
        assert_eq!(files[Piece::Cane as usize], ["cane.glb"]);
        assert!(files[Piece::Handbag as usize].is_empty());
        assert!(ignored.is_empty(), "{ignored:?}");
    }

    #[test]
    fn an_old_pack_without_variants_is_just_the_base_models() {
        let names: Vec<String> = Piece::ALL
            .iter()
            .map(|p| format!("{}.glb", p.name()))
            .collect();
        let (files, ignored) = discover_in(names.iter().map(String::as_str));
        for piece in Piece::ALL {
            assert_eq!(
                files[piece as usize],
                [format!("{}.glb", piece.name())],
                "{piece:?}"
            );
        }
        assert!(ignored.is_empty());
    }

    #[test]
    fn unknown_pieces_and_empty_variants_are_ignored() {
        let (files, ignored) = found(&[
            "skateboard.glb",
            "skateboard__longo.glb",
            "wheelchair__.glb",
            "wheelchair.glb",
            "Wheelchair__Esportiva.GLB",
            "wheelchair__esportiva.glb",
        ]);
        assert_eq!(
            files[Piece::Wheelchair as usize],
            ["wheelchair.glb", "Wheelchair__Esportiva.GLB"]
        );
        // the same name in another case counts once; the rest is warned about
        assert_eq!(
            ignored,
            [
                "skateboard.glb",
                "skateboard__longo.glb",
                "wheelchair__.glb",
                "wheelchair__esportiva.glb"
            ]
        );
    }

    #[test]
    fn a_variant_may_declare_its_own_colours() {
        let json: serde_json::Value = serde_json::json!({
            "wheelchair": {"tint": [1], "colours": [[1.0, 0.0, 0.0]]},
            "wheelchair__esportiva": {"tint": [0, 2], "colours": [[0.0, 1.0, 0.0]]},
            "pram": {"tint": [5], "colours": [[0.0, 0.0, 1.0]]}
        });
        // the variant's entry wins over the piece's...
        let (tint, colours) = palette(Some(&json), "wheelchair", "wheelchair__esportiva");
        assert_eq!(tint, [0, 2]);
        assert_eq!(colours, [[0.0, 1.0, 0.0]]);
        // ...the base model and an undeclared variant take the piece's...
        for stem in ["wheelchair", "wheelchair__dobravel"] {
            let (tint, colours) = palette(Some(&json), "wheelchair", stem);
            assert_eq!(tint, [1], "{stem}");
            assert_eq!(colours, [[1.0, 0.0, 0.0]], "{stem}");
        }
        // ...and no props.json at all is no colours, as before
        assert_eq!(palette(None, "pram", "pram"), (Vec::new(), Vec::new()));
    }

    /// A one-triangle glTF (its buffer as a data URI), as a `.glb` file holding it:
    /// the parser reads a model as what it is, whatever it is called.
    fn triangle() -> String {
        let bin = "AAAAAAAAAAAAAAAAAACAPwAAAAAAAAAAAAAAAAAAgD8AAAAAAAAAAAAAAAAAAIA/\
                   AAAAAAAAAAAAAIA/AAAAAAAAAAAAAIA/AAAAAAAAAAAAAIA/AAAAAAAAAAAAAIA/";
        format!(
            r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":[0]}}],
            "nodes":[{{"mesh":0}}],
            "meshes":[{{"primitives":[{{"attributes":{{"POSITION":0,"NORMAL":1,"TEXCOORD_0":2}}}}]}}],
            "buffers":[{{"byteLength":96,"uri":"data:application/octet-stream;base64,{bin}"}}],
            "bufferViews":[{{"buffer":0,"byteOffset":0,"byteLength":36}},
            {{"buffer":0,"byteOffset":36,"byteLength":36}},
            {{"buffer":0,"byteOffset":72,"byteLength":24}}],
            "accessors":[{{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3",
            "min":[0,0,0],"max":[1,1,0]}},
            {{"bufferView":1,"componentType":5126,"count":3,"type":"VEC3"}},
            {{"bufferView":2,"componentType":5126,"count":3,"type":"VEC2"}}]}}"#
        )
    }

    #[test]
    fn a_broken_variant_is_left_out_and_the_rest_load() {
        let dir = std::env::temp_dir().join(format!("omsi-props-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("wheelchair.glb"), triangle()).unwrap();
        std::fs::write(dir.join("wheelchair__quebrada.glb"), b"not a model").unwrap();
        std::fs::write(dir.join("wheelchair__esportiva.glb"), triangle()).unwrap();
        let names: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .collect();
        let (files, ignored) = discover_in(names.iter().map(String::as_str));
        assert!(ignored.is_empty());
        let paths: Vec<PathBuf> = files[Piece::Wheelchair as usize]
            .iter()
            .map(|n| dir.join(n))
            .collect();
        let json: serde_json::Value =
            serde_json::json!({"wheelchair": {"tint": [0], "colours": [[1.0, 0.0, 0.0]]}});
        let models = load_from(&dir, &paths, Some(&json), Piece::Wheelchair);
        // the broken file is warned about and skipped, no crash; the base model
        // and the good variant load, in that order, with the piece's colours
        assert_eq!(models.len(), 2);
        assert!(models.iter().all(|m| !m.mesh.indices.is_empty()));
        assert!(models.iter().all(|m| m.tint == [0]));
        // a piece whose only file is broken loads nothing: the made-up shape
        let broken = [dir.join("wheelchair__quebrada.glb")];
        assert!(load_from(&dir, &broken, None, Piece::Wheelchair).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
