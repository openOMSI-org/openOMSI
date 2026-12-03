//! The three WebSocket host rows of the in-game Plugins page.

use super::*;

pub(super) fn plugin_ws_rows(app: &App) -> Vec<(String, String)> {
    let h = |n: usize, name: &str, key: &str| {
        let (v, ed) = match n {
            0 => (
                &app.settings.ws_host_1,
                app.menus.menu_edit_ws_host == Some(0),
            ),
            1 => (
                &app.settings.ws_host_2,
                app.menus.menu_edit_ws_host == Some(1),
            ),
            _ => (
                &app.settings.ws_host_3,
                app.menus.menu_edit_ws_host == Some(2),
            ),
        };
        let t = if ed {
            let mut s = app.menus.menu_edit.clone().unwrap_or_default();
            if s.is_empty() {
                s.push('_');
            }
            format!("{s}  ({})", omsi_ui::tr("typing"))
        } else if v.is_empty() {
            omsi_ui::tr("Not set").into_owned()
        } else {
            v.clone()
        };
        (
            row(
                name,
                if ed { 'E' } else { 'e' },
                &t,
                "A host name or wss:// address a plugin may connect to (empty: not set). Merged with websocket-hosts.txt in the plugins folder.",
                None,
            ),
            key.to_string(),
        )
    };
    vec![
        h(0, "WebSocket host 1", "ws_host_1_edit"),
        h(1, "WebSocket host 2", "ws_host_2_edit"),
        h(2, "WebSocket host 3", "ws_host_3_edit"),
    ]
}
