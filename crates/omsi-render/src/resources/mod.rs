//! What the scene's draws are made of on the GPU: meshes, textures, materials, and their
//! slots let go of and taken over again.

mod free;
mod material_uniforms;
mod materials;
mod meshes;
mod mirror_textures;
mod texture_format;
mod textures;

pub(crate) use free::*;
pub(crate) use material_uniforms::*;
pub use materials::*;
pub use meshes::*;
pub use textures::*;
