//! The renderer's debug switches as variables (`r.*`): the enhanced picture's term views,
//! the shadow maps and the back-face culling. They are the tools' own and go to
//! `omsi_render::debug` every frame; the graphics settings themselves are the game's
//! (`s.*`).

use crate::vars::{Kind, Vars};

/// The enhanced picture's terms (`OMSI_DEBUG_ENHANCED`'s numbers), by name.
pub const VIEWS: [(&str, u32, &str); 19] = [
    (
        "env",
        u32::MAX,
        "as OMSI_DEBUG_ENHANCED says (normally the whole picture)",
    ),
    ("final", 0, "the whole picture"),
    ("shadow", 1, "sun shadow"),
    ("ao", 2, "ambient occlusion"),
    ("normal", 3, "normals"),
    ("air", 4, "air transmittance"),
    ("ambient", 5, "ambient light"),
    ("reflection", 6, "reflections"),
    ("albedo", 7, "albedo: the textures' colour without light"),
    ("sun", 8, "direct sun"),
    ("inscatter", 9, "in-scattered air"),
    ("alpha", 10, "alpha, glass and envmap"),
    ("depth", 11, "distance and depth"),
    ("surface", 12, "alpha mode, terrain and surface"),
    ("occlusion", 13, "cab, AO and specular occlusion"),
    (
        "lighting",
        14,
        "light alone: direct and ambient, no textures",
    ),
    ("lamps", 15, "lamps and headlights"),
    ("emissive", 16, "what glows by itself"),
    ("pbr", 17, "roughness, F0 and metalness"),
];

pub fn define(v: &mut Vars) {
    v.define(
        "r.view",
        Kind::Enum(VIEWS.iter().map(|x| x.0.to_string()).collect()),
        "env",
        0,
        "Show one term of the enhanced picture alone (Enhanced graphics only).",
    );
    v.bool_var("r.no_shadows", false, 0, "Draw no sun or moon shadow maps.");
    v.bool_var("r.no_cull", false, 0, "Draw every mesh from both sides.");
}

pub fn apply(v: &Vars) {
    let view = v.get("r.view").unwrap_or("env");
    let n = VIEWS.iter().find(|x| x.0 == view).map_or(u32::MAX, |x| x.1);
    omsi_render::debug::set_view((n != u32::MAX).then_some(n));
    omsi_render::debug::set_no_shadows(v.on("r.no_shadows"));
    omsi_render::debug::set_no_cull(v.on("r.no_cull"));
    omsi_render::debug::request_gpu_timers(v.on("perf.gpu_timers"));
}
