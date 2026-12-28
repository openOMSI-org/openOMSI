//! A piece's models: the base model `<piece>.glb` and its variants
//! `<piece>__<variant>.glb` (for example `wheelchair__esportiva.glb`). The game has its
//! own (`assets/props`, in `built_in`); those of the props folder join them, and one of
//! the same name takes its place. The folder is scanned once, when the view is made
//! (`discover`). No JSON edit is needed for a variant to join the piece's rotation;
//! `props.json` declares, per piece, the materials that take a colour (`tint`) and the
//! colours (`colours`), and may declare the same for one variant under its file stem
//! (`"wheelchair__esportiva"`), which then wins over the piece's entry; what the folder's
//! does not declare is as in the game's own.
//! Height, anchor and facing are not declared at run time: a model is already in its
//! piece's frame and at its real size when it is dropped in (docs/MODDING.md,
//! "Passenger prop models"). A file that does not parse, names no known piece or has
//! an empty variant is warned about and left out; a piece with no model left is made
//! from simple shapes, as a piece missing from the folder always was.

use super::{PIECES, Piece};
use omsi_geometry::MeshData;
use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

mod built_in;

/// The variant hardly anybody has (see `variant_index`): a shopping bag with the game's logo.
const RARE: &str = "shoppingbag__openomsi.glb";

pub struct Model {
    pub rare: bool,
    /// The model but for its wheels.
    pub mesh: MeshData,
    /// The same with fewer triangles, for a few metres away.
    pub far: Option<MeshData>,
    /// A backpack's own shoulder straps (see `pack`), which `mesh` is then without.
    pub straps: Option<MeshData>,
    /// Its wheels, each about its axle, and where that is (see `wheels`).
    pub wheels: Vec<(glam::Vec3, MeshData)>,
    /// Each material's texture file (none: plain) and colour.
    pub materials: Vec<(Option<PathBuf>, [f32; 4])>,
    /// The materials that take a colour, and the colours.
    pub tint: Vec<usize>,
    pub colours: Vec<[f32; 3]>,
}

/// The models there are, as found once: where the props folder is, each piece's model
/// files by name (the base model first, then the variants by file name, so every computer
/// with the same models numbers them alike) and the folder's `props.json` as read.
struct Pack {
    dir: Option<PathBuf>,
    files: [Vec<String>; PIECES],
    json: Option<serde_json::Value>,
}

static PACK: OnceLock<Pack> = OnceLock::new();

/// Scan the props folder, once: the drop-in variants in it join their pieces'
/// rotation from the start, and a file dropped in later is picked up at the next
/// start. Cheap where there is no folder, and nothing is loaded yet - a piece's
/// geometry is read once, when the piece is first drawn (`load`).
pub fn discover() {
    let _ = pack();
}

fn pack() -> &'static Pack {
    PACK.get_or_init(|| scan(props_dir()))
}

fn scan(dir: Option<PathBuf>) -> Pack {
    let entries = dir.as_ref().and_then(|d| std::fs::read_dir(d).ok());
    let names: Vec<String> = entries
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    // (the game's own come after the folder's: of two with one name the folder's counts)
    let own = built_in::MODELS
        .iter()
        .map(|m| m.0)
        .filter(|own| !names.iter().any(|n| n.eq_ignore_ascii_case(own)));
    let (files, ignored) = discover_in(names.iter().map(String::as_str).chain(own));
    let json = dir
        .as_ref()
        .and_then(|d| std::fs::read_to_string(d.join("props.json")).ok())
        .and_then(|t| serde_json::from_str(&t).ok());
    for name in ignored {
        log::warn!(
            "props: {name}: not a known piece's model (<piece>.glb or <piece>__<variant>.glb); ignored"
        );
    }
    Pack { dir, files, json }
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
        // the base model (<piece>.glb) first, then the variants by name, the rare one last
        list.sort_by_key(|n| {
            let lower = n.to_ascii_lowercase();
            (lower.contains("__"), lower == RARE, lower)
        });
    }
    ignored.sort();
    (files, ignored)
}

/// Every model of `piece`, base first: empty only where every file of it failed to parse
/// (each warned about and left out, the rest still rotate). Called once a piece; the
/// caller keeps the geometry and shares it among everybody drawn with that variant.
pub fn load(piece: Piece) -> Vec<Model> {
    load_from(pack(), piece)
}

/// The model file `name`: the props folder's, else the game's own.
fn read(dir: Option<&Path>, name: &str) -> Option<Cow<'static, [u8]>> {
    if let Some(bytes) = dir.and_then(|d| std::fs::read(d.join(name)).ok()) {
        return Some(bytes.into());
    }
    let own = built_in::MODELS.iter().find(|m| m.0 == name)?;
    Some(own.1.into())
}

fn load_from(pack: &Pack, piece: Piece) -> Vec<Model> {
    static OWN: OnceLock<serde_json::Value> = OnceLock::new();
    let own = OWN.get_or_init(|| serde_json::from_str(built_in::COLOURS).unwrap_or_default());
    let dir = pack.dir.as_deref();
    pack.files[piece as usize]
        .iter()
        .filter_map(|name| {
            let bytes = read(dir, name)?;
            let path = dir.unwrap_or(Path::new("")).join(name);
            let model = match omsi_o3d::parse_mesh(&bytes, &path) {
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
                        (!m.texture.is_empty()).then(|| path.with_file_name(&m.texture)),
                        m.diffuse,
                    )
                })
                .collect();
            let stem = name[..name.len() - ".glb".len()].to_ascii_lowercase();
            let jsons: Vec<_> = pack.json.iter().chain([own]).collect();
            let (tint, colours) = palette(&jsons, piece.name(), &stem);
            let super::wheels::Parts { body, wheels, far } = super::wheels::cut(model);
            let bare = |body| {
                let mesh = omsi_geometry::mesh_from_o3d(body);
                let cut = (piece == Piece::Backpack).then(|| super::pack::cut_straps(&mesh));
                match cut.flatten() {
                    Some((mesh, straps)) => (mesh, Some(straps)),
                    None => (mesh, None),
                }
            };
            let (mesh, straps) = bare(&body);
            Some(Model {
                rare: name.eq_ignore_ascii_case(RARE),
                mesh,
                far: far.as_ref().map(|far| bare(far).0),
                straps,
                wheels: wheels
                    .iter()
                    .map(|(axle, m)| (*axle, omsi_geometry::mesh_from_o3d(m)))
                    .collect(),
                materials,
                tint,
                colours,
            })
        })
        .collect()
}

/// The materials of a model that take a colour and its colours, from the first of the
/// `props.json` that declares them: the variant's own entry (`stem`, e.g.
/// `wheelchair__esportiva`), else the piece's. A pack from before variants declares only
/// the piece's, which then serves the base model and every variant alike.
fn palette(jsons: &[&serde_json::Value], piece: &str, stem: &str) -> (Vec<usize>, Vec<[f32; 3]>) {
    let field = |name: &str| {
        jsons
            .iter()
            .flat_map(|j| [j.get(stem), j.get(piece)])
            .find_map(|e| e?.get(name))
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
        let (tint, colours) = palette(&[&json], "wheelchair", "wheelchair__esportiva");
        assert_eq!(tint, [0, 2]);
        assert_eq!(colours, [[0.0, 1.0, 0.0]]);
        // ...the base model and an undeclared variant take the piece's...
        for stem in ["wheelchair", "wheelchair__dobravel"] {
            let (tint, colours) = palette(&[&json], "wheelchair", stem);
            assert_eq!(tint, [1], "{stem}");
            assert_eq!(colours, [[1.0, 0.0, 0.0]], "{stem}");
        }
        // ...what a folder's props.json does not say is as in the next one, the game's...
        let folder = serde_json::json!({"pram": {"colours": [[1.0, 1.0, 1.0]]}});
        let both = palette(&[&folder, &json], "pram", "pram");
        assert_eq!(both, (vec![5], vec![[1.0, 1.0, 1.0]]));
        // ...and no props.json at all is no colours
        assert_eq!(palette(&[], "pram", "pram"), (Vec::new(), Vec::new()));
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
        std::fs::write(
            dir.join("props.json"),
            r#"{"wheelchair": {"tint": [0], "colours": [[1.0, 0.0, 0.0]]}}"#,
        )
        .unwrap();
        let pack = scan(Some(dir.clone()));
        // the folder's join the game's own, those of the same name in their place
        assert_eq!(
            pack.files[Piece::Wheelchair as usize],
            [
                "wheelchair.glb",
                "wheelchair__dobravel.glb",
                "wheelchair__esportiva.glb",
                "wheelchair__quebrada.glb"
            ]
        );
        // the broken file is warned about and skipped, no crash; the others load, in that
        // order, with the piece's colours
        let models = load_from(&pack, Piece::Wheelchair);
        let triangles: Vec<usize> = models.iter().map(|m| m.mesh.indices.len() / 3).collect();
        assert_eq!(triangles.len(), 3);
        assert!(triangles[0] == 1 && triangles[1] > 1000 && triangles[2] == 1);
        assert!(models.iter().all(|m| m.tint == [0]));
        assert!(models.iter().all(|m| m.colours == [[1.0, 0.0, 0.0]]));
        // a piece the folder has nothing of is the game's own
        assert_eq!(load_from(&pack, Piece::Cane).len(), 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The game's own models: three of every piece, at the size and in the frame the hands
    /// and the floor expect (docs/MODDING.md), their first material the one that is coloured.
    #[test]
    fn the_games_own_models_fit_their_pieces() {
        let pack = scan(None);
        for piece in Piece::ALL {
            let models = load_from(&pack, piece);
            let rare = models.iter().filter(|m| m.rare).count();
            assert_eq!(rare, (piece == Piece::ShoppingBag) as usize);
            assert_eq!(models.len(), 3 + rare, "{piece:?}");
            assert!(rare == 0 || models[3].rare, "the rare one is the last");
            let (low, high) = match piece {
                Piece::Wheelchair => (0.0, 0.92),
                Piece::Pram => (0.0, 1.03),
                Piece::Rollator => (0.0, 0.89),
                Piece::Suitcase => (0.0, 0.96),
                Piece::Backpack => (-0.30, 0.15),
                Piece::Cane => (-0.88, 0.02),
                Piece::Briefcase => (-0.34, 0.0),
                Piece::Handbag | Piece::ShoppingBag => (-0.42, 0.0),
            };
            for (m, name) in models.iter().zip(&pack.files[piece as usize]) {
                let on_axles = m
                    .wheels
                    .iter()
                    .flat_map(|(axle, w)| w.positions.iter().map(|p| *p + *axle));
                let all: Vec<_> = m.mesh.positions.iter().copied().chain(on_axles).collect();
                let z = || all.iter().map(|p| p.z);
                let (bottom, top) = (z().fold(9.0, f32::min), z().fold(-9.0, f32::max));
                assert!((bottom - low).abs() < 0.02, "{name}: bottom at {bottom}");
                assert!((top - high).abs() < 0.02, "{name}: top at {top}");
                assert_eq!(m.tint, [0], "{name}");
                // (the light copy is as big as the model, so nothing jumps where it takes over)
                if let Some(far) = &m.far {
                    let ends = |mesh: &MeshData| {
                        let p = || mesh.positions.iter().copied();
                        let low = p().fold(glam::Vec3::MAX, glam::Vec3::min);
                        (low, p().fold(glam::Vec3::MIN, glam::Vec3::max))
                    };
                    let (near, light) = (ends(&m.mesh), ends(far));
                    assert!(
                        near.0.abs_diff_eq(light.0, 0.012),
                        "{name}: {near:?} {light:?}"
                    );
                    assert!(
                        near.1.abs_diff_eq(light.1, 0.012),
                        "{name}: {near:?} {light:?}"
                    );
                    assert!(far.indices.len() * 4 < m.mesh.indices.len(), "{name}");
                }
                let redrawn = [
                    Piece::Handbag,
                    Piece::ShoppingBag,
                    Piece::Briefcase,
                    Piece::Backpack,
                    Piece::Suitcase,
                ];
                assert_eq!(m.far.is_some(), redrawn.contains(&piece), "{name}");
                // (every wheel stands on the floor and is round about its axle)
                for (axle, w) in &m.wheels {
                    let r = |p: &glam::Vec3| p.y.hypot(p.z);
                    let reach = w.positions.iter().map(r).fold(0.0, f32::max);
                    assert!((reach - axle.z).abs() < 0.02, "{name}: {axle} {reach}");
                }
                let wheels = match (piece, name.contains("tres-rodas")) {
                    (Piece::Rollator, true) => 3,
                    (Piece::Wheelchair | Piece::Pram | Piece::Rollator, _) => 4,
                    (Piece::Suitcase, _) if name.contains("vintage") => 2,
                    _ => 0,
                };
                assert_eq!(m.wheels.len(), wheels, "{name}");
                assert!(
                    (m.rare || m.colours.len() > 3) && m.mesh.indices.len() < 3 * 9000,
                    "{name}"
                );
            }
        }
    }
}
