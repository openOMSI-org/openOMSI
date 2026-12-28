//! The game's side of the plugin API's functions (`omsi_plugin::PluginIo`, implemented in
//! `plugins.rs`): what each one reads of the game and how it changes it, a file per part.

pub(crate) mod bus;
pub(crate) mod bus_shape;
pub(crate) mod cameras;
pub(crate) mod duty;
pub(crate) mod insides;
pub(crate) mod object;
pub(crate) mod world;

pub(crate) mod data;
pub(crate) mod hof;

/// What the plugins have in the scene besides their meshes, and what is kept to answer them.
#[derive(Default)]
pub(crate) struct Drawn {
    pub(crate) cables: omsi_scene::plugin_cables::PluginCables,
    pub(crate) cameras: cameras::PluginCameras,
    pub(crate) rays: omsi_scene::plugin_rays::Spheres,
}
