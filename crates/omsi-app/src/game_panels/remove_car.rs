//! Taking one AI vehicle off the road from the map camera (#1453): a car stuck in a
//! junction holds up the traffic behind it, and "Clear AI traffic" took all of it away
//! at once. A click on the vehicle asks, and Yes takes that one away; the random traffic
//! fills the roads again as it does.

use super::{button, card, grow_row, note, title};
use omsi_plugin::ui::{Anchor, Element, Panel};
use omsi_ui::theme::Palette;

pub(crate) fn panel(name: &str, follow: Option<Element>, pal: Palette) -> Panel {
    card(
        Anchor::Center,
        0.0,
        0.0,
        380.0,
        if follow.is_some() { 290 } else { 236 },
        pal,
        [
            title(&omsi_ui::tr("Take this vehicle off the road?")),
            note(name, pal),
        ]
        .into_iter()
        .chain(follow)
        .chain([grow_row(vec![
            button("yes", &omsi_ui::tr("Remove"), Some("delete")),
            button("no", &omsi_ui::tr("Cancel"), Some("close")),
        ])])
        .collect(),
    )
}

/// A click of the map camera on an AI vehicle (not a timetable bus: its trip would go
/// with it): the question. Not in a LAN client, whose traffic is the host's.
pub(crate) fn ask(app: &mut crate::App, id: u64) -> bool {
    if app
        .net
        .lan
        .as_ref()
        .is_some_and(|l| l.role == omsi_net::Role::Client)
    {
        return false;
    }
    app.menus.game_panels.remove = Some(id);
    true
}

/// The vehicle's name, while it is still on the road.
pub(crate) fn name_of(app: &crate::App, id: u64) -> Option<String> {
    let c = app
        .session
        .traffic
        .as_ref()?
        .cars
        .iter()
        .find(|c| c.id == id && !c.gone)?;
    let d = &c.vehicle.ty.def;
    let name = format!("{} {}", d.manufacturer.trim(), d.type_name.trim());
    let name = name.trim();
    Some(if name.is_empty() {
        d.path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default()
    } else {
        name.to_string()
    })
}

/// (with the vehicle gone by itself no panel shows the question, yet it would hold the
/// mouse and keys)
pub(crate) fn forget_gone(app: &mut crate::App) {
    if app
        .menus
        .game_panels
        .remove
        .is_some_and(|id| name_of(app, id).is_none())
    {
        app.menus.game_panels.remove = None;
    }
}

pub(crate) fn click(app: &mut crate::App, el: &str) {
    let Some(id) = app.menus.game_panels.remove.take() else {
        return;
    };
    if el == "follow" {
        super::follow_vehicle::toggle(app, id);
    }
    if el != "yes" {
        return;
    }
    if let (Some(t), Some(w), Some(r), Some(scene)) = (
        app.session.traffic.as_mut(),
        app.world.as_ref(),
        app.renderer.as_ref(),
        app.scene.as_mut(),
    ) {
        if t.remove_car(id) {
            crate::view_sync::apply_traffic(t, &mut app.gfx.sim_view.traffic, w, r, scene);
            app.service_msg = Some((
                omsi_ui::tr("The vehicle was taken off the road").into_owned(),
                3.0,
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_question_goes_when_its_vehicle_has_left_before_the_answer() {
        let args = <crate::cli::Args as clap::Parser>::parse_from(["openomsi"]);
        let mut app = crate::assemble_app(args, Default::default());
        assert!(super::ask(&mut app, 42));
        assert!(app.menus.game_panels.any(), "the question holds the mouse");
        super::forget_gone(&mut app);
        assert_eq!(app.menus.game_panels.remove, None);
        assert!(!app.menus.game_panels.any());
        // answered with no vehicle left: nothing happens, the panel closes
        app.menus.game_panels.remove = Some(42);
        super::click(&mut app, "yes");
        assert_eq!(app.menus.game_panels.remove, None);
    }
}
