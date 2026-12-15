//! Shortcut editing uses saved IDs; row clicks never execute game actions.
use super::quick_actions::{self, Edit};
use super::*;

fn label(id: &str, menu: &[crate::MenuLine], catalog: &[(&'static str, &'static str)]) -> String {
    let label = menu
        .iter()
        .find(|line| line.0 == id && line.2.is_none())
        .map(|line| line.1.as_ref())
        .or_else(|| catalog.iter().find(|line| line.0 == id).map(|line| line.1))
        .unwrap_or(match id {
            "tobus" => "Back to my bus",
            "players" => "Player list...",
            "admin" => "Administration...",
            "copycode" => "Copy server code",
            _ => id,
        });
    plain(&omsi_ui::tr(label)).0.to_string()
}

pub(super) fn editor(sh: &mut Shell, v: &PauseView, area: Rect) {
    let entries = quick_actions::entries(v.rail, v.quick_actions);
    let chosen = quick_actions::selected(v.quick_actions);
    let mut edits = Vec::new();
    let mut picked = None;
    let focus = sh.quick_focus.min(entries.len().saturating_sub(1));
    let keyboard = v.kbd && !sh.ui.hover(area);
    let row_h = 62.0;
    let scroll_rect = Rect::new(area.x, area.y, area.w, (area.h - 54.0).max(0.0));
    sh.ui.surface(area, corner(10.0), th().surface);
    if th().glass.is_none() {
        sh.ui
            .p()
            .rounded_border(area, corner(10.0), super::EDGE_WIDTH, super::visible_edge());
    }
    sh.ui
        .scroll_area("pause-quick-editor", scroll_rect, &mut |ui, view| {
            for (i, id) in entries.iter().enumerate() {
                let rect = Rect::new(
                    view.x + 8.0,
                    view.y + i as f32 * row_h + 4.0,
                    (view.w - 16.0).max(0.0),
                    row_h - 8.0,
                );
                let available = v.rail.iter().any(|line| line.0 == id && line.2.is_none())
                    && !v.disabled.contains(&id.as_str());
                let on = chosen.contains(id);
                if keyboard && focus == i {
                    ui.p().rounded_border(rect, 6.0, 2.0, th().accent);
                }
                let field = Rect::new(rect.x, rect.y, (rect.w - 88.0).max(0.0), rect.h);
                let (hover, _, clicked) =
                    ui.interact(id_of(&format!("pause-quick-toggle-{id}")), field);
                if hover {
                    ui.p().rounded(field, 6.0, th().surface_2);
                }
                let check = Rect::new(field.x + 8.0, field.center().y - 10.0, 20.0, 20.0);
                ui.p().rounded_border(
                    check,
                    3.0,
                    1.0,
                    if on { th().accent } else { th().ink_muted },
                );
                if on {
                    ui.icon("check", check.center(), 18.0, th().accent);
                }
                let text = label(id, v.rail, v.catalog);
                let name = Rect::new(
                    field.x + 38.0,
                    field.y,
                    (field.w - 44.0).max(0.0),
                    if available { field.h } else { 30.0 },
                );
                ui.text_in(
                    &text,
                    name,
                    15.0,
                    Weight::Medium,
                    if available { th().ink } else { th().ink_muted },
                    Align::Left,
                );
                ui.tooltip(field, &text);
                if !available {
                    ui.text_in(
                        &omsi_ui::tr("Currently unavailable"),
                        Rect::new(name.x, field.y + 29.0, name.w, 18.0),
                        11.0,
                        Weight::Regular,
                        th().ink_muted,
                        Align::Left,
                    );
                }
                if clicked {
                    edits.push(Edit::Toggle(id.clone()));
                    picked = Some(i);
                }
                for (down, icon, tip, x) in [
                    (false, "expand_less", "Up", rect.right() - 84.0),
                    (true, "expand_more", "Down", rect.right() - 40.0),
                ] {
                    let r = Rect::new(x, rect.y + 7.0, 36.0, 40.0);
                    let at = chosen.iter().position(|v| v == id);
                    let enabled =
                        at.is_some_and(|at| if down { at + 1 < chosen.len() } else { at > 0 });
                    if enabled {
                        if ui.button(
                            &format!("pause-quick-move-{id}-{down}"),
                            r,
                            "",
                            Some(icon),
                            ButtonKind::Ghost,
                        ) {
                            edits.push(Edit::Move(id.clone(), down));
                            picked = Some(i);
                        }
                        ui.p().rounded_border(
                            r,
                            corner(6.0),
                            super::EDGE_WIDTH,
                            super::visible_edge(),
                        );
                        ui.tooltip(r, &omsi_ui::tr(tip));
                    } else {
                        ui.icon(icon, r.center(), 18.0, th().ink_muted.alpha(0.3));
                    }
                }
            }
            entries.len() as f32 * row_h + 8.0
        });
    if keyboard {
        let next = (id_of("pause-quick-editor"), focus);
        if sh.last_sel != Some(next) {
            sh.ui.scroll_to(
                "pause-quick-editor",
                focus as f32 * row_h,
                row_h,
                scroll_rect.h,
            );
            sh.last_sel = Some(next);
        }
    }
    if let Some(i) = picked {
        sh.quick_focus = i;
    }
    let w = ((area.w - 24.0) * 0.5).max(0.0);
    let y = area.bottom() - 46.0;
    let reset = Rect::new(area.x + 8.0, y, w, 38.0);
    if sh.ui.button(
        "pause-quick-reset",
        reset,
        &omsi_ui::tr("Reset to defaults"),
        None,
        ButtonKind::Ghost,
    ) {
        edits.push(Edit::Reset);
    }
    sh.ui
        .p()
        .rounded_border(reset, corner(6.0), super::EDGE_WIDTH, super::visible_edge());
    let done = Rect::new(area.right() - 8.0 - w, y, w, 38.0);
    if sh.ui.button(
        "pause-quick-done",
        done,
        &omsi_ui::tr("Done"),
        Some("check"),
        ButtonKind::Primary,
    ) {
        sh.quick_edit = false;
    }
    sh.ui
        .p()
        .rounded_border(done, corner(6.0), super::EDGE_WIDTH, super::visible_edge());
    sh.actions
        .extend(edits.into_iter().map(Action::QuickActions));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BusPreview, Context, State, Summary};
    use glam::Vec2;

    #[test]
    fn quick_action_labels_fall_back_to_the_game_menu_catalog() {
        let catalog = [("map", "City map")];
        assert_eq!(label("map", &[], &catalog), "City map");
    }

    #[test]
    fn quick_actions_reorder_icons_are_available() {
        for icon in ["expand_less", "expand_more", "check"] {
            assert!(
                omsi_ui::icons::svg(icon).is_some(),
                "missing editor icon: {icon}"
            );
        }
    }

    #[test]
    fn legacy_vehicle_shortcut_remains_available_in_the_quick_action_editor() {
        let rail = [("vehicle", "Vehicle options...".into(), None)];
        let view = PauseView {
            paused: true,
            quick_actions: r#"["vehicle"]"#,
            rail: &rail,
            rail_sel: None,
            disabled: &[],
            list: None,
            kbd: false,
            keys: false,
            summary: Summary::default(),
            online: Default::default(),
            graphics_popup: None,
            version: "test",
            catalog: &[],
            selectable: &[],
        };
        let mut ui = Ui::new();
        let mut state = State::default();
        state.quick_edit = true;
        let mut preview = BusPreview::default();
        let mut sh = Context::new(&mut ui, &mut state, &mut preview, None, None, None);
        let area = Rect::new(0.0, 0.0, 500.0, 400.0);

        sh.ui.begin(Vec2::new(500.0, 400.0), 1.0, 1.0 / 60.0);
        editor(&mut sh, &view, area);
        let click = sh
            .ui
            .drawn
            .get(&id_of("pause-quick-toggle-world"))
            .expect("legacy vehicle shortcut should be editable")
            .center();
        let _ = sh.ui.finish();

        sh.ui.begin(Vec2::new(500.0, 400.0), 1.0, 1.0 / 60.0);
        sh.ui.input.mouse = click;
        sh.ui.input.pressed = true;
        sh.ui.input.released = true;
        editor(&mut sh, &view, area);

        assert_eq!(
            sh.actions,
            [Action::QuickActions(Edit::Toggle("world".into()))]
        );
    }
}
