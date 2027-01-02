use crate::{VehicleVariable, VehicleVariableValue, is_onboard_computer};
use std::path::PathBuf;

/// `[item]` names of every `.cti` in the model's `[CTC]` folders (in every content root):
/// the paint schemes, the folders they were read from, and the `[setvar]`s each sets.
pub(crate) struct PaintScan {
    pub(crate) names: Vec<String>,
    pub(crate) dirs: Vec<PathBuf>,
    /// paint name -> its `[setvar]` lines, in the order the files write them.
    pub(crate) vars: Vec<(String, Vec<(String, f32)>)>,
}

pub(crate) fn paint_schemes(vehicle: &omsi_vehicle::Vehicle) -> PaintScan {
    let mut names: Vec<String> = Vec::new();
    let mut dirs_read: Vec<PathBuf> = Vec::new();
    let mut vars: Vec<(String, Vec<(String, f32)>)> = Vec::new();
    let Some(model_rel) = vehicle.model.as_ref() else {
        return PaintScan {
            names,
            dirs: dirs_read,
            vars,
        };
    };
    let model_path = omsi_cfg::resolve_path(vehicle.dir(), model_rel);
    let Ok(model) = omsi_model::Model::load(&model_path) else {
        return PaintScan {
            names,
            dirs: dirs_read,
            vars,
        };
    };
    for c in &model.ctc {
        let dir = omsi_cfg::resolve_path(vehicle.dir(), &c.path);
        let mut files: Vec<PathBuf> = Vec::new();
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut copies = omsi_cfg::mirrored_dirs(&dir);
        if !copies.contains(&dir) {
            copies.push(dir.clone());
        }
        for d in copies {
            dirs_read.push(d.clone());
            let Some(list) = omsi_cfg::vfs::list_dir(&d) else {
                continue;
            };
            let mut here: Vec<PathBuf> = list
                .into_iter()
                .map(|(n, _)| d.join(n))
                .filter(|p| {
                    p.extension()
                        .map(|e| e.eq_ignore_ascii_case("cti"))
                        .unwrap_or(false)
                })
                .collect();
            here.sort();
            for f in here {
                if seen.insert(
                    f.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_ascii_lowercase(),
                ) {
                    files.push(f);
                }
            }
        }
        for f in files {
            let Ok(cfg) = omsi_cfg::CfgFile::read(&f) else {
                continue;
            };
            let mut r = cfg.reader();
            // (a `[setvar]` belongs to the `[item]` before it, as Omsi.exe files it)
            let mut item: Option<String> = None;
            while let Some(k) = r.next_keyword() {
                match k.as_str() {
                    "item" => {
                        let name = r.str().trim().to_string();
                        item = Some(name.clone()).filter(|n| !n.is_empty());
                        if let Some(name) = &item {
                            if !names.iter().any(|n| n.eq_ignore_ascii_case(name)) {
                                names.push(name.clone());
                            }
                            if !vars.iter().any(|(n, _)| n.eq_ignore_ascii_case(name)) {
                                vars.push((name.clone(), Vec::new()));
                            }
                        }
                    }
                    "setvar" => {
                        let var = r.str().trim().to_string();
                        let value = r.f32();
                        if let Some(item) = &item {
                            if !var.is_empty() {
                                if let Some((_, list)) =
                                    vars.iter_mut().find(|(n, _)| n.eq_ignore_ascii_case(item))
                                {
                                    list.push((var, value));
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    dirs_read.sort();
    dirs_read.dedup();
    PaintScan {
        names,
        dirs: dirs_read,
        vars,
    }
}

/// The variables of a bus's paints (paint name -> its `[setvar]` lines) as the launcher offers
/// them: one entry per variable, its values ascending, the onboard computers first.
pub(crate) fn vehicle_variables(paints: &[(String, Vec<(String, f32)>)]) -> Vec<VehicleVariable> {
    // (lower-case name, the name as written, its values with the paints that give them)
    let mut by: Vec<(String, String, Vec<(f32, Vec<String>)>)> = Vec::new();
    for (paint, vars) in paints {
        for (name, value) in vars {
            let at = match by
                .iter()
                .position(|(key, _, _)| key.eq_ignore_ascii_case(name))
            {
                Some(at) => at,
                None => {
                    by.push((
                        name.to_ascii_lowercase(),
                        name.trim().to_string(),
                        Vec::new(),
                    ));
                    by.len() - 1
                }
            };
            let values = &mut by[at].2;
            match values.iter_mut().find(|(v, _)| *v == *value) {
                Some((_, paints_here)) => {
                    if !paints_here.iter().any(|p| p.eq_ignore_ascii_case(paint)) {
                        paints_here.push(paint.clone());
                    }
                }
                None => values.push((*value, vec![paint.clone()])),
            }
        }
    }
    let mut out: Vec<VehicleVariable> = by
        .into_iter()
        .map(|(_, name, mut values)| {
            values.sort_by(|a, b| a.0.total_cmp(&b.0));
            VehicleVariable {
                onboard_computer: is_onboard_computer(&name),
                name,
                values: values
                    .into_iter()
                    .map(|(v, mut paints)| {
                        paints.sort();
                        VehicleVariableValue {
                            value: v.to_string(),
                            paints,
                        }
                    })
                    .collect(),
            }
        })
        .collect();
    // the onboard computers first, then by name, so that the one the player wants is at hand
    out.sort_by(|a, b| {
        b.onboard_computer.cmp(&a.onboard_computer).then_with(|| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
        })
    });
    out
}
