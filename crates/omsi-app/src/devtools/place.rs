//! Where the picture is taken from and what the map and the bus lack, for a report.

use super::*;
use crate::settings::Settings;
use omsi_settings_ui::report::{Section, shortened};

/// "Dev", the version and the commit it was built from.
pub(crate) fn version_tag() -> String {
    format!("Dev {}", version())
}

fn version() -> String {
    let commit = crate::startup::BUILD.split(' ').next().unwrap_or_default();
    format!("{} · {commit}", crate::startup::VERSION)
}

/// The corner of the picture: the frame rate if it is shown, and the developer mode's label.
pub(crate) fn corner_text(
    renderer: &omsi_render::Renderer,
    size: &wgpu::SurfaceConfiguration,
    settings: &Settings,
    perf: &crate::app::PerfState,
    arrange: bool,
) -> Option<String> {
    let developer = settings.hud_look.developer;
    // (the thin glass panel has one line for both)
    let rate = settings.show_fps || arrange || (developer && settings.perf_overlay_on());
    let rate = rate.then(|| {
        let upscaler = renderer.upscaler_in_use(size.width, size.height);
        omsi_ui::performance::corner(perf.fps, Some(perf.generated.1), upscaler)
    });
    match (rate, developer.then(version_tag)) {
        (Some(rate), Some(tag)) => Some(format!("{rate} · {tag}")),
        (rate, tag) => rate.or(tag),
    }
}

/// A file as it is under its content folder, so that no personal path is copied.
fn content_path(path: &std::path::Path) -> String {
    let roots = omsi_cfg::content_roots();
    let roots = roots.iter().map(|r| r.to_string_lossy());
    omsi_settings_ui::report::content_path(&path.to_string_lossy(), roots)
}

impl App {
    /// The `--cam` value of the view.
    pub(super) fn cam_text(&self) -> Option<String> {
        let c = self.camera.as_ref()?;
        let p = c.position;
        Some(format!(
            "{:.1},{:.1},{:.1},{:.0},{:.0}",
            p.x, p.y, p.z, c.yaw, c.pitch
        ))
    }

    pub(super) fn place_report(&self) -> Vec<Section> {
        let mut out = vec![("Version", vec![version()])];
        if let Some(w) = self.world.as_ref() {
            let map = w.map_dir.file_name().unwrap_or_default();
            out.push(("Map", vec![map.to_string_lossy().into_owned()]));
        }
        if let Some(p) = self.player.as_ref() {
            let bus = content_path(&p.vehicle.ty.def.path);
            out.push(("Bus", vec![bus]));
        }
        if let (Some(c), Some(cam)) = (self.camera.as_ref(), self.cam_text()) {
            let ((tx, ty), (x, y)) = omsi_map::world_to_tile_local(c.position.x, c.position.y);
            out.push((
                "Position",
                vec![
                    format!("tile_{tx}_{ty}.map  {x:.1}, {y:.1}, {:.1}", c.position.z),
                    format!("--cam {cam}"),
                ],
            ));
        }
        if let (Some(w), Some(c)) = (self.world.as_ref(), self.camera.as_ref()) {
            let id = crate::editor::Editor::default().pick(w, c.position, c.forward());
            let objects = w.edit_objects.lock();
            if let Some((id, o)) = id.and_then(|id| Some((id, objects.get(&id)?))) {
                out.push((
                    "Object in the middle of the view",
                    vec![
                        content_path(&o.sco),
                        format!("id {id}  {:.0} m", o.pos.distance(c.position)),
                    ],
                ));
            }
        }
        if let Some(w) = self.world.as_ref() {
            let (files, textures) = w.missing_content();
            let files = files.iter().map(|(f, what)| (f, *what));
            let textures = textures.iter().map(|t| (t, "texture"));
            let lines = files
                .chain(textures)
                .map(|(f, what)| format!("{}  ({what})", content_path(f.as_ref())));
            out.push(("Missing files", shortened(lines.collect())));
        }
        if let Some(p) = self.player.as_ref() {
            let v = &p.vehicle;
            let programs =
                std::iter::once(&v.ty.program).chain(v.trailers.iter().map(|t| &t.ty.program));
            let errors = programs.flat_map(|p| &p.errors).map(|e| {
                let file = content_path(&e.file);
                // (the message of a file that cannot be read has its whole path)
                let message = e.message.replace(&*e.file.to_string_lossy(), &file);
                format!("{file}:{}  {message}", e.line)
            });
            out.push(("Script errors", shortened(errors.collect())));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_label_has_the_version_and_no_date() {
        let tag = version_tag();
        assert!(tag.starts_with(&format!("Dev {} · ", crate::startup::VERSION)));
        assert_eq!(tag.split(' ').count(), 4);
    }
}
