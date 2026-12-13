//! A piece's model from the props folder (`<piece>.glb`, and its colours in `props.json`),
//! when there is one.

use super::Piece;
use omsi_geometry::MeshData;
use std::path::PathBuf;

pub struct Model {
    pub mesh: MeshData,
    /// Each material's texture file (none: plain) and colour.
    pub materials: Vec<(Option<PathBuf>, [f32; 4])>,
    /// The materials that take a colour, and the colours.
    pub tint: Vec<usize>,
    pub colours: Vec<[f32; 3]>,
}

/// The folder of the pieces' models: `OMSI_PROPS_DIR`, else `props` in the user's folder.
fn props_dir() -> Option<std::path::PathBuf> {
    omsi_cfg::flags::OMSI_PROPS_DIR
        .var()
        .map(std::path::PathBuf::from)
        .or_else(|| omsi_cfg::folders::user_dir().map(|d| d.join("props")))
        .filter(|d| d.is_dir())
}

pub fn load(piece: Piece) -> Option<Model> {
    let dir = props_dir()?;
    let name = format!("{piece:?}").to_ascii_lowercase();
    let path = dir.join(format!("{name}.glb"));
    let bytes = std::fs::read(&path).ok()?;
    let model = match omsi_o3d::parse_mesh(&bytes, &path) {
        Ok(m) => m,
        Err(e) => {
            log::warn!("props: {}: {e}", path.display());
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
    let (tint, colours) = palette(&dir, &name);
    Some(Model {
        mesh: omsi_geometry::mesh_from_o3d(&model),
        materials,
        tint,
        colours,
    })
}

/// The materials of `name` that take a colour and its colours, from `props.json`.
fn palette(dir: &std::path::Path, name: &str) -> (Vec<usize>, Vec<[f32; 3]>) {
    let json: Option<serde_json::Value> = std::fs::read_to_string(dir.join("props.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok());
    let Some(entry) = json.as_ref().and_then(|j| j.get(name)) else {
        return (Vec::new(), Vec::new());
    };
    let tint = entry["tint"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_u64())
        .map(|v| v as usize)
        .collect();
    let colours = entry["colours"]
        .as_array()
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
