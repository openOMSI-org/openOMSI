//! Model-space crossing deformation, shared by placements and GPU uploads.
//!
//! Omsi.exe drapes a crossing by its own height field while loading the type (0x7c5934),
//! wherever a map places it. Ground height must not change the deformation: that made
//! London Bridge sag and left raised kerbs on the Juliusturm crossing (#961). A vertical
//! ray outside the field leaves the authored vertex unchanged; do not extend the field's
//! corner heights. The stored terrain remains separate.
use super::*;

impl ObjectType {
    /// The crossing is warped in model space, independently of its placement. Share the
    /// result between tiles and the GPU type cache, including simultaneous tile workers.
    pub(crate) fn deformed_meshes(&self) -> Option<Arc<Vec<MeshData>>> {
        self.deform.as_ref()?;
        self.crossing_meshes
            .get_or_init(|| {
                let base = self.deform.as_ref()?;
                let mut moved = false;
                let mut biggest = 0.0f32;
                let meshes = self
                    .meshes
                    .iter()
                    .map(|(mesh, _, _)| {
                        let mut mesh = mesh.clone();
                        for vertex in &mut mesh.positions {
                            if let Some(height) =
                                crate::place::field_height(base, vertex.x, vertex.y)
                            {
                                if height.abs() > 0.001 {
                                    vertex.z += height;
                                    moved = true;
                                    biggest = biggest.max(height.abs());
                                }
                            }
                        }
                        // Preserve the same normals as the former per-placement deformation.
                        omsi_geometry::compute_normals_d3d(&mut mesh);
                        mesh
                    })
                    .collect();
                if biggest > 1.0 && omsi_cfg::flags::OMSI_DEBUG_WARP.is_set() {
                    log::info!(
                        "crossing {} moved up to {biggest:.2} m by its model-space height field (shared by its placements)",
                        self.sco.path.display()
                    );
                }
                moved.then(|| Arc::new(meshes))
            })
            .clone()
    }
}
