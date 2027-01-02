//! The report of the developer tools' map page: its text and its drawing.

use glam::Vec2;
use omsi_ui::kit::{ButtonKind, Ui};
use omsi_ui::theme::th;
use omsi_ui::{Rect, Weight};

/// A heading and its lines. The copied text stays in English, for the issues.
pub type Section = (&'static str, Vec<String>);

const LISTED: usize = 200;

/// A file as it is under the content root it lies in; of any other whole path only the file's
/// name, as its folders can name a person.
pub fn content_path(path: &str, roots: impl Iterator<Item = impl AsRef<str>>) -> String {
    let path = path.replace('\\', "/");
    let under = |root: &str| {
        let root = root.replace('\\', "/");
        let root = root.trim_end_matches('/');
        let start = path.get(..root.len())?;
        let rest = path[root.len()..].strip_prefix('/')?;
        (!root.is_empty() && start.eq_ignore_ascii_case(root)).then_some(rest)
    };
    let shortest = roots
        .filter_map(|root| under(root.as_ref()))
        .min_by_key(|rest| rest.len());
    let whole = path.starts_with('/') || path.contains(':');
    let name = || path.rsplit('/').next().unwrap_or_default();
    shortest
        .unwrap_or_else(|| if whole { name() } else { &path })
        .to_string()
}

pub fn shortened(mut lines: Vec<String>) -> Vec<String> {
    let more = lines.len().saturating_sub(LISTED);
    lines.truncate(LISTED);
    if more > 0 {
        lines.push(format!("... {more} more"));
    }
    lines
}

pub fn text(sections: &[Section]) -> String {
    let mut out = String::new();
    for (title, lines) in sections {
        out.push_str(&format!("{title}\n"));
        let none = "none".to_string();
        let empty = lines.is_empty().then_some(&none);
        for line in lines.iter().chain(empty) {
            out.push_str(&format!("  {line}\n"));
        }
    }
    out
}

/// The page; whether everything, and whether the position, is to be copied.
pub fn page(ui: &mut Ui, sections: &[Section], r: Rect) -> [bool; 2] {
    let half = (r.w - 8.0) * 0.5;
    let button = |ui: &mut Ui, k: usize, label: &str, kind: ButtonKind| {
        let at = Rect::new(r.x + k as f32 * (half + 8.0), r.y, half, 32.0);
        let label = omsi_ui::tr(label);
        ui.button(&format!("dt-copy{k}"), at, &label, None, kind)
    };
    let pressed = [
        button(ui, 0, "Copy everything", ButtonKind::Primary),
        button(ui, 1, "Copy the position", ButtonKind::Normal),
    ];
    let list = Rect::new(r.x, r.y + 44.0, r.w, (r.h - 44.0).max(26.0));
    let none = omsi_ui::tr("None").into_owned();
    ui.scroll_area("dt-map", list, &mut |ui, area| {
        let mut y = area.y;
        for (title, lines) in sections {
            ui.heading(Rect::new(area.x, y, area.w, 26.0), title, None);
            y += 24.0;
            let empty = lines.is_empty().then_some(&none);
            for line in lines.iter().chain(empty) {
                let (w, px) = (area.w - 8.0, 12.0);
                let h = ui.paragraph_height(line, w, px, Weight::Regular);
                if ui.rect_visible(Rect::new(area.x, y, w, h)) {
                    let at = Vec2::new(area.x, y);
                    ui.paragraph(line, at, w, px, Weight::Regular, th().text_soft);
                }
                y += h + 3.0;
            }
            y += 8.0;
        }
        y - area.y
    });
    pressed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copied_path_names_nobody() {
        let roots = [
            r"D:\Maps\Anna Meier\OMSI 2",
            "/home/anna",
            "/home/anna/vehicles/omsi/",
        ];
        for (path, shown) in [
            (
                r"d:\maps\Anna Meier\OMSI 2\Vehicles\A\a.bus",
                "Vehicles/A/a.bus",
            ),
            (
                "/home/anna/vehicles/omsi/maps/M/global.cfg",
                "maps/M/global.cfg",
            ),
            (r"D:\Maps\Anna Meier\OMSI 2 old\Vehicles\b.bus", "b.bus"),
            ("/home/annabel/vehicles/c.bus", "c.bus"),
            (r"..\texture\wall.bmp", "../texture/wall.bmp"),
            ("wall.bmp", "wall.bmp"),
        ] {
            assert_eq!(content_path(path, roots.iter()), shown);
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
    fn the_page_draws_its_sections_and_asks_nothing() {
        let mut ui = Ui::new();
        ui.begin(Vec2::new(1280.0, 800.0), 1.0, 0.016);
        let sections = [
            ("Map", vec!["Grundorf".to_string()]),
            ("Missing files", vec![]),
        ];
        let asked = page(&mut ui, &sections, Rect::new(880.0, 100.0, 372.0, 600.0));
        ui.finish();
        assert_eq!(asked, [false; 2]);
        assert_eq!(text(&sections), "Map\n  Grundorf\nMissing files\n  none\n");
    }
}
