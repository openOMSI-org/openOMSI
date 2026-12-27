use super::*;
use omsi_plugin::ui::Anchor;
use omsi_ui::tr;

fn icon(name: &str, size: f32) -> Element {
    el(
        None,
        Kind::Icon {
            name: name.into(),
            size,
        },
    )
}

pub(crate) fn panel(app: &crate::App, pal: Palette) -> Panel {
    let small = |t: &str| text(t, 13.0, Weight::Regular);
    let name = Element {
        grow: true,
        ..title(&tr("Stream overlay"))
    };
    let mut c = vec![
        row(vec![icon("videocam", 22.0), name], RowAlign::Start),
        small(&tr(DESCRIPTION)),
        divider(),
    ];
    let overlay = &app.integrations.overlay;
    let close = button("close", &tr("Close"), Some("close"));
    if overlay.address().is_some() {
        let on = overlay.linked() > 0;
        let (sign, said) = if on {
            ("check_circle", "Overlay connected: it works.")
        } else {
            ("wifi_tethering", "Waiting for your streaming program…")
        };
        c.push(small(&tr("Its page opens in your browser: choose what it shows, move the blocks, and follow the steps to add it to OBS, Streamlabs or TikTok LIVE Studio.")));
        c.push(grow_row(vec![button(
            "set_up",
            &tr("Set up my overlay"),
            Some("tune"),
        )]));
        c.push(row(
            vec![icon(sign, 18.0), small(&tr(said))],
            RowAlign::Start,
        ));
        c.push(note(&tr("Only this computer can open it."), pal));
        c.push(divider());
        c.push(grow_row(vec![
            button("off", &tr("Switch off"), Some("power_settings_new")),
            close,
        ]));
    } else {
        if overlay.failed() {
            let taken = tr("Port {port} is taken by another program")
                .replace("{port}", &app.settings.stream_overlay_port.to_string());
            c.push(Element {
                color: Some(theme_color(pal.danger)),
                ..small(&taken)
            });
        }
        c.push(grow_row(vec![
            button("on", &tr("Switch on"), Some("power_settings_new")),
            close,
        ]));
    }
    card(Anchor::Center, 0.0, 0.0, 480.0, 240, pal, c)
}

pub(crate) const DESCRIPTION: &str =
    "Your line, next stop, passengers and score on your stream, for OBS, Streamlabs or TikTok";

pub(crate) fn open(app: &mut crate::App) {
    app.close_game_menu();
    app.menus.game_panels.overlay = true;
}

pub(crate) fn click(app: &mut crate::App, id: &str) {
    match id {
        "on" | "off" => {
            let on = id == "on";
            app.settings.stream_overlay = on;
            crate::game_lists::remember_setting("stream_overlay", if on { "1" } else { "0" });
        }
        "set_up" => {
            if let Some(url) = app.integrations.overlay.address() {
                omsi_platform::updater::open_url(&url);
            }
        }
        "close" => app.menus.game_panels.overlay = false,
        _ => {}
    }
}
