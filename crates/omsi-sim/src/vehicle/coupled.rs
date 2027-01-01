//! The vehicles coupled behind another one, read from their files.

use super::*;
use omsi_vehicle::vehicle::{MAX_COUPLED_PARTS, chain_has_part, next_coupled};

/// The `[couple_back]` chain behind `lead` read from its files, each part with whether it
/// is turned round: no vehicle, VM or scene is touched, so a worker thread can read it.
pub fn load_coupled_types(
    root: &Path,
    mut lead: Arc<VehicleType>,
) -> Vec<(Arc<VehicleType>, bool)> {
    let mut parts = Vec::new();
    let mut lead_rev = false;
    let mut seen = vec![lead.def.path.clone()];
    for _ in 0..MAX_COUPLED_PARTS {
        let Some((path, reversed)) = next_coupled(&lead.def, lead_rev, true) else {
            break;
        };
        if chain_has_part(&seen, &path) {
            log::info!(
                "coupled behind {}: {} - already in the train, the consist closes here",
                lead.def
                    .path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy(),
                path.display()
            );
            break;
        }
        match VehicleType::load(root, &path) {
            Ok(t) => {
                let t = Arc::new(t);
                log::info!(
                    "coupled behind {}: {} ({} meshes{})",
                    lead.def
                        .path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy(),
                    path.display(),
                    t.meshes.len(),
                    if reversed { ", reversed" } else { "" }
                );
                parts.push((t.clone(), reversed));
                seen.push(path);
                lead = t;
                lead_rev = reversed;
            }
            Err(e) => {
                log::warn!(
                    "coupled part {} of {}: {e:#}",
                    path.display(),
                    lead.def.path.display()
                );
                break;
            }
        }
    }
    parts
}
