//! Where the picture is taken from and what the map and the bus lack, for a report.

use super::*;

/// A heading and its lines. The copied text stays in English, for the issues.
pub(super) type Section = (&'static str, Vec<String>);

const LISTED: usize = 200;

/// "Dev", the version and the commit it was built from.
pub(crate) fn version_tag() -> String {
    format!("Dev {}", version())
}

fn version() -> String {
    let commit = crate::startup::BUILD.split(' ').next().unwrap_or_default();
    format!("{} · {commit}", crate::startup::VERSION)
}

/// A file from its content folder on, so that no personal path is copied.
fn content_path(path: &str) -> String {
    let path = path.replace('\\', "/");
    let parts: Vec<&str> = path.split('/').collect();
    let folders = ["vehicles", "sceneryobjects", "splines", "maps", "texture"];
    let from = parts
        .iter()
        .position(|p| folders.contains(&p.to_ascii_lowercase().as_str()))
        .unwrap_or(parts.len() - 1);
    parts[from..].join("/")
}

fn shortened(mut lines: Vec<String>) -> Vec<String> {
    let more = lines.len().saturating_sub(LISTED);
    lines.truncate(LISTED);
    if more > 0 {
        lines.push(format!("... {more} more"));
    }
    lines
}

pub(super) fn report_text(sections: &[Section]) -> String {
    let mut out = String::new();
    for (title, lines) in sections {
        out.push_str(&format!("{title}\n"));
        for line in lines {
            out.push_str(&format!("  {line}\n"));
        }
    }
    out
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
            let bus = content_path(&p.vehicle.ty.def.path.to_string_lossy());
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
                        content_path(&o.sco.to_string_lossy()),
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
                .map(|(f, what)| format!("{}  ({what})", content_path(f)));
            out.push(("Missing files", shortened(lines.collect())));
        }
        if let Some(p) = self.player.as_ref() {
            let v = &p.vehicle;
            let programs =
                std::iter::once(&v.ty.program).chain(v.trailers.iter().map(|t| &t.ty.program));
            let errors = programs.flat_map(|p| &p.errors).map(|e| {
                let file = content_path(&e.file.to_string_lossy());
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
    fn a_copied_path_starts_at_the_content_folder() {
        for (path, shown) in [
            (
                r"C:\Users\Anna\OMSI 2\Sceneryobjects\Trees\oak.sco",
                "Sceneryobjects/Trees/oak.sco",
            ),
            ("/home/anna/omsi/vehicles/A/a.bus", "vehicles/A/a.bus"),
            ("/home/anna/other/wall.bmp", "wall.bmp"),
            ("wall.bmp", "wall.bmp"),
        ] {
            assert_eq!(content_path(path), shown);
        }
    }

    #[test]
    fn a_long_list_says_how_much_is_left_out() {
        let lines = shortened(vec!["a".into(); LISTED + 3]);
        assert_eq!(lines.len(), LISTED + 1);
        assert_eq!(lines[LISTED], "... 3 more");
        assert_eq!(shortened(vec!["a".into()]).len(), 1);
    }

    #[test]
    fn the_label_has_the_version_and_no_date() {
        let tag = version_tag();
        assert!(tag.starts_with(&format!("Dev {} · ", crate::startup::VERSION)));
        assert_eq!(tag.split(' ').count(), 4);
    }
}
