//! openOMSI's scene: builds a renderable scene from a map and its vehicles - terrain,
//! splines, scenery objects, the vehicles' types and materials, their lights, the rain and
//! the wipers on their glass, the puddles - and keeps the world it was built from (`World`).
//! The game's own per-frame view sync (omsi-app's `view_sync`) and everything that needs the
//! game stay in omsi-app; what the game hands the scene is in `host`.
//!
//! Loading is parallel: every tile is parsed and tessellated on the rayon pool, scenery
//! object types are loaded once and shared, then everything is uploaded to the GPU on the
//! calling thread.

use anyhow::{Context, Result};
use glam::{DVec2, DVec3, Mat4};
use hashbrown::HashMap;
use omsi_geometry::{
    MeshData, SplineCurve, TileSurface, build_spline_mesh, build_terrain_mesh, mesh_from_o3d,
    object_rotation,
};
use omsi_map::{GlobalCfg, Terrain, tile_size};
use omsi_model::{MaterialDef, MeshDef, Model};
use omsi_render::{
    AlphaMode, MaterialExtra, MaterialId, MeshId, RenderPhase, Renderer, Scene, TextureId,
};
use omsi_scenery::{SceneryObject, Spline};
use omsi_sim::traffic::{Lane, LaneBuilder, LaneKey, LaneKind, TrafficLightController};
use omsi_texture::{Image, TextureCache, TextureData};
use omsi_world::map_index::{MapIndex, Pose};
use parking_lot::Mutex;
use rayon::prelude::*;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub mod animals;
pub mod arc_fx;
pub mod barriers;
pub mod beacons;
pub mod breath;
pub mod camera_arm;
mod crossing;
pub mod driver;
pub mod lights;
pub mod mapgen;
pub mod memory_recovery;
pub mod money;
pub mod people_phones;
pub mod people_props;
pub mod people_things;
pub mod people_umbrellas;
pub mod plugin_cables;
pub mod plugin_meshes;
pub mod plugin_rays;
pub mod puddles;
pub mod rain;
pub mod rider;
pub mod road_dirt;
pub mod road_paint;
pub mod road_snow;
pub mod route_arrows;
pub mod sun_glow;
pub mod threads;
pub mod traffic_dirt;
pub mod trolley_derive;
pub mod trolley_view;
pub mod wheel_surface;
pub mod window_wipers;

mod batching;
pub mod complexity;
mod cut_terrain;
mod fallen_leaves;
mod far_textures;
mod lightmaps;
pub mod mirror_glass;
mod open;
mod parked_share;
mod place;
mod place_step;
mod props;
mod scripted;
mod solid;
pub mod sound_probe;
mod spline_layers;
mod stage;
mod staging;
mod terrain_paint;
mod tile_swap;
mod tree_shape;
mod upload;
mod world;
pub use scripted::DayKind;
mod freetex_reload;
mod vehicle_freetex;
mod vehicle_materials;
mod vehicle_types;
pub use freetex_reload::FreeTextureReloads;
mod pane_uv;
/// Mesh `i` of a vehicle type as the GPU takes it (the glass with its film's coordinates in
/// metres, see `pane_uv`): for a mesh uploaded again after it was changed.
pub fn gpu_mesh_of(vt: &omsi_sim::VehicleType, i: usize) -> Option<omsi_geometry::MeshData> {
    pane_uv::gpu_mesh(vt, i).map(std::borrow::Cow::into_owned)
}
pub mod camera_util;
pub mod check;
pub mod editor;
pub mod export;
pub mod head_idle;
pub mod host;
pub mod hud;
mod lanes;
pub mod schedule_paper;
mod season_looks;
pub mod tiles;
mod vehicles;

pub use batching::*;
use far_textures::*;
use lanes::*;
use lightmaps::*;
pub use mirror_glass::*;
pub use open::*;
#[cfg(test)]
use place::field_height;
pub use props::*;
pub use scripted::*;
pub use stage::*;
pub use staging::*;
mod lamp_slots;
pub use lamp_slots::*;
pub use terrain_paint::*;
pub use vehicle_materials::*;
pub use vehicle_types::*;
pub use world::*;

#[cfg(test)]
mod surf_map_tests;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod sign_tests;

#[cfg(test)]
mod material_tests;

#[cfg(test)]
mod navigation_road_tests;

#[cfg(test)]
mod object_path_tests;

#[cfg(test)]
mod season_reload_tests;
#[cfg(test)]
mod terrain_mapping_tests;

#[cfg(test)]
mod crossing_deformation_tests;

#[cfg(test)]
mod terrain_benchmark;

#[cfg(test)]
mod traffic_dirt_tests;
