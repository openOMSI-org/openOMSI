//! `game.*`, `lan.*` and the panels' further functions (`ui.*` besides the first ones): the
//! game's settings and state, screenshots and notifications, the LAN session, and changing
//! panels in place.

use super::{def, multi, o, p, rec};
use crate::api::{ApiError, ApiFn, Ctx, Value};

const NEW: &str = crate::api::VERSION;
const V36: &str = "0.3.36";
const V42: &str = "0.3.42";
/// Longest `lan.send` text: the session's command messages carry 160 characters, and the
/// plugin's name goes with it.
pub const LAN_MAX: usize = 120;

fn pairs(v: Vec<(&'static str, crate::InfoValue)>) -> Value {
    Value::Map(
        v.into_iter()
            .map(|(k, v)| (k.to_string(), v.into()))
            .collect(),
    )
}

fn panel_id(c: &mut Ctx<'_>, id: &str) -> Result<u64, ApiError> {
    let s = c.state();
    let owner = s.owner;
    if s.ui().get(owner, id).is_none() {
        return Err(ApiError(format!("no panel \"{id}\"")));
    }
    Ok(owner)
}

pub static FNS: &[ApiFn] = &[
    def!(
        "game.version",
        "game",
        [],
        "string",
        "The game's version (`\"0.2.22\"`).",
        NEW,
        None,
        false,
        |c, a| {
            let io = c.io();
            io.info()
                .into_iter()
                .find(|(k, _)| *k == "version")
                .and_then(|(_, v)| Value::from(v).to_text())
                .unwrap_or_else(|| {
                    option_env!("OPENOMSI_VERSION")
                        .unwrap_or(env!("CARGO_PKG_VERSION"))
                        .to_string()
                })
        }
    ),
    def!(
        "game.api",
        "game",
        [],
        "integer",
        "The version of the plugin interface (`api_abi` of an `.oop`; raised only when something is taken away or changes).",
        NEW,
        None,
        false,
        |c, a| crate::api::ABI
    ),
    def!(
        "game.has",
        "game",
        [p("name", "string")],
        "boolean",
        "Whether this game has an API function (`\"weather.set\"`): for a plugin that should also run in an older openOMSI.",
        NEW,
        None,
        false,
        |c, a| {
            let n = a.str(0)?;
            Ok::<_, ApiError>(crate::api::find(n.strip_prefix("omsi.").unwrap_or(&n)).is_some())
        }
    ),
    def!(
        "game.platform",
        "game",
        [],
        "string",
        "The system the game runs on: `\"windows\"`, `\"macos\"`, `\"linux\"`, `\"android\"`, `\"ios\"`.",
        NEW,
        None,
        false,
        |c, a| std::env::consts::OS
    ),
    def!(
        "game.settings",
        "game",
        [],
        "table",
        "The settings a plugin may read: `graphics` (`\"vanilla\"`, `\"vanilla_plus\"`, `\"enhanced\"`), `language` (the cockpit's, `\"ENG\"`), `ui_language`, `ui_scale`, `volume`, `fov`, `render_scale`, `max_fps`, `fullscreen`, `vsync`, `msaa`, `shadows`, `time_speed`, `units` (`\"metric\"`: speeds are km/h everywhere), ...",
        NEW,
        None,
        false,
        |c, a| pairs(c.io().settings())
    ),
    def!(
        "game.stats",
        "game",
        [],
        "table",
        "This session's counts, as the personnel file has them: `km`, `stops_served`, `stops_skipped`, `crashes`, `heavy_crashes`, `pedestrians`, `tickets`, `cash`, `passengers`, ...",
        NEW,
        None,
        false,
        |c, a| pairs(c.io().stats())
    ),
    def!(
        "game.fps",
        "game",
        [],
        "number or nil",
        "Frames a second now.",
        NEW,
        None,
        false,
        |c, a| c.io().fps().map(|f| f as f64)
    ),
    def!(
        "game.menu_open",
        "game",
        [],
        "boolean",
        "Whether the game menu is open.",
        NEW,
        None,
        false,
        |c, a| c.io().menu_open()
    ),
    def!(
        "game.screenshot",
        "game",
        [],
        "string or nil",
        "Takes a screenshot with the next frame, as the camera key does; the file it goes to (the `screenshot` event says when it is there).",
        NEW,
        Ui,
        false,
        |c, a| c.io().screenshot()
    ),
    def!(
        "game.notify",
        "game",
        [
            p("text", "string"),
            o("kind", "string"),
            o("seconds", "number")
        ],
        "boolean",
        "A notification of the game's own (the cards the server's messages use): `kind` `\"info\"`, `\"warning\"` or `\"alert\"`. `false` when it is not shown, as with the player's *Notifications from plugins* off.",
        NEW,
        Ui,
        false,
        |c, a| {
            let t = a.str(0)?;
            let kind = match a.opt_str(1)?.as_deref() {
                None | Some("info") => 0,
                Some("warning") => 1,
                Some("alert") => 2,
                Some(k) => {
                    return Err(ApiError(format!(
                        "omsi.game.notify: \"{k}\" is none of info, warning, alert"
                    )));
                }
            };
            let s = a.opt_num(2)?.unwrap_or(6.0).clamp(1.0, 60.0) as f32;
            Ok(c.io().notify(&t, kind, s))
        }
    ),
    def!(
        "game.action",
        "game",
        [p("name", "string")],
        "boolean",
        "A game action of keyboard.cfg's `[game]` (`sim_pause`, `view_set_map`, `view_toggle_informationdisplay`, `view_set_schedule`, ...), as its key does; `true` when the game knows it.",
        NEW,
        WorldWrite,
        false,
        |c, a| {
            let n = a.str(0)?;
            Ok::<_, ApiError>(c.io().game_action(&n))
        }
    ),
    def!(
        "lan.active",
        "lan",
        [],
        "boolean",
        "Whether this game is in a LAN session.",
        NEW,
        None,
        false,
        |c, a| c.io().lan().is_some()
    ),
    def!(
        "lan.me",
        "lan",
        [],
        "id, name, host",
        "This player in the session: its id (the host is 1), its name, whether it hosts.",
        NEW,
        None,
        true,
        |c, a| multi(c.io().lan().map(|(h, id, n)| [
            Value::from(id),
            Value::Str(n),
            Value::Bool(h)
        ]))
    ),
    def!(
        "lan.players",
        "lan",
        [],
        "list of tables",
        "The other players of the session: `{id, name, host, bus, line, tour, x, y, z, heading, speed, on_foot, passengers}`.",
        NEW,
        None,
        false,
        |c, a| {
            Value::List(
                c.io()
                    .lan_players()
                    .into_iter()
                    .map(|p| {
                        rec(vec![
                            ("id", p.id.into()),
                            ("name", p.name.into()),
                            ("host", p.host.into()),
                            ("bus", p.bus.into()),
                            ("line", p.line.into()),
                            ("tour", p.tour.into()),
                            ("x", p.pos[0].into()),
                            ("y", p.pos[1].into()),
                            ("z", p.pos[2].into()),
                            ("heading", p.pos[3].into()),
                            ("speed", Value::from(p.speed_kmh)),
                            ("on_foot", p.on_foot.into()),
                            ("passengers", p.passengers.into()),
                        ])
                    })
                    .collect(),
            )
        }
    ),
    def!(
        "lan.session",
        "lan",
        [],
        "table or nil",
        "The host's name and world as it announced them on joining: `{host, map, date, time, weather, season}` (`date` is `YYYY-MM-DD` from that announcement; `time` is the live session clock in seconds since midnight, the same on the host and every client). Nothing outside a LAN session; the host alone supplies the session details, and plugins can only read them.",
        NEW,
        Lan,
        false,
        |c, a| {
            c.io().lan_session().map(|s| {
                rec(vec![
                    ("host", s.host.into()),
                    ("map", s.map.into()),
                    ("date", s.date.into()),
                    ("time", s.time.into()),
                    ("weather", s.weather.into()),
                    ("season", s.season.into()),
                ])
            })
        }
    ),
    def!(
        "lan.send",
        "lan",
        [p("to", "integer"), p("text", "string")],
        "true, or false and the reason",
        "Sends a short text (at most 120 characters, no `|`) to the same plugin on another player's game (`to` its id; 0: every other player); it hears `lan_message(from, text)`. A player sends at most about ten a second; a game without the plugin ignores them.",
        NEW,
        Lan,
        true,
        |c, a| {
            let (to, text) = (a.int(0)?, a.str(1)?);
            if text.chars().count() > LAN_MAX || text.contains(['|', '\n', '\r']) {
                return Ok(super::core::ok_or_reason(Err(format!(
                    "a LAN message is at most {LAN_MAX} characters, without | or line breaks"
                ))));
            }
            let name = c.state().name.clone();
            let io = c.io();
            let r = if to == 0 {
                let ids: Vec<u32> = io.lan_players().into_iter().map(|p| p.id).collect();
                ids.into_iter()
                    .try_for_each(|id| io.lan_send(&name, id, &text))
            } else {
                io.lan_send(&name, to.clamp(0, u32::MAX as i64) as u32, &text)
            };
            Ok::<_, ApiError>(super::core::ok_or_reason(r))
        }
    ),
    def!(
        "lan.chat",
        "lan",
        [p("text", "string")],
        "true, or false and the reason",
        "Says a line in the session's chat, as the player would (every player sees it; at most one a second).",
        NEW,
        Lan,
        true,
        |c, a| {
            let t = a.str(0)?;
            Ok::<_, ApiError>(super::core::ok_or_reason(c.io().lan_chat(&t)))
        }
    ),
    def!(
        "ui.update",
        "ui",
        [
            p("panel", "string"),
            p("element", "string"),
            p("values", "table")
        ],
        "true, or false and the reason",
        "Changes one element of a panel in place, by its id: `text`, `color`, `value` (a bar, a slider), `segments` (a bar), `checked`, `selected`, `name` (an icon), `values` (a chart), `rows` and `aligns` (a table), `stops` (a stop list), `src` (an image) - cheaper than setting the whole panel again.",
        NEW,
        Ui,
        true,
        |c, a| {
            let (id, el) = (a.str(0)?, a.str(1)?);
            let fields = a.table(2)?.clone();
            let s = c.state();
            let (owner, folder) = (s.owner, s.folder.clone());
            let r = s.ui().update(owner, &id, &el, &fields, folder.as_deref());
            Ok::<_, ApiError>(super::core::ok_or_reason(r))
        }
    ),
    def!(
        "ui.value",
        "ui",
        [p("panel", "string"), p("element", "string")],
        "any",
        "The value of a checkbox, slider, text field or tabs element now (as `ui_change` gives it).",
        NEW,
        Ui,
        false,
        |c, a| {
            let (id, el) = (a.str(0)?, a.str(1)?);
            let s = c.state();
            let owner = s.owner;
            let v = s.ui().value(owner, &id, &el);
            Ok::<_, ApiError>(v)
        }
    ),
    def!(
        "ui.show",
        "ui",
        [p("panel", "string"), o("on", "bool")],
        "boolean",
        "Shows a panel (or hides it with `false`; it is kept); `false` when there is none.",
        NEW,
        Ui,
        false,
        |c, a| {
            let (id, on) = (a.str(0)?, a.flag(1, true));
            let s = c.state();
            let owner = s.owner;
            let r = s.ui().set_visible(owner, &id, on);
            Ok::<_, ApiError>(r)
        }
    ),
    def!(
        "ui.toggle",
        "ui",
        [p("panel", "string")],
        "boolean",
        "Shows a hidden panel or hides a shown one; whether it shows now.",
        NEW,
        Ui,
        false,
        |c, a| {
            let id = a.str(0)?;
            let owner = panel_id(c, &id)?;
            let s = c.state();
            let on = !s.ui().get(owner, &id).is_some_and(|e| e.panel.visible);
            s.ui().set_visible(owner, &id, on);
            Ok::<_, ApiError>(on)
        }
    ),
    def!(
        "ui.panels",
        "ui",
        [],
        "list of strings",
        "The ids of the plugin's panels.",
        NEW,
        None,
        false,
        |c, a| {
            let s = c.state();
            let owner = s.owner;
            let ids = s.ui().ids(owner);
            ids
        }
    ),
    def!(
        "ui.moved",
        "ui",
        [p("panel", "string")],
        "dx, dy",
        "How far the player dragged a panel from where its table puts it (pixels).",
        NEW,
        None,
        true,
        |c, a| {
            let id = a.str(0)?;
            let s = c.state();
            let owner = s.owner;
            let m = s.ui().get(owner, &id).map(|e| e.moved);
            Ok::<_, ApiError>(multi(m.map(|(x, y)| [Value::from(x), Value::from(y)])))
        }
    ),
    def!(
        "ui.typing",
        "ui",
        [],
        "boolean",
        "Whether the player types into a text field of a plugin now (the keys then go to the field, not to the bus).",
        NEW,
        None,
        false,
        |c, a| c.state().ui().typing().is_some()
    ),
    def!(
        "ui.set_menu_item",
        "ui",
        [p("id", "string"), p("label", "string"), o("icon", "string")],
        "true, or false and the reason",
        "Puts a line in the game's pause menu, or changes the plugin's line `id`: its label (40 characters at most, shown as it is) and a Material Symbols icon of the game's (`\"departure_board\"`; the plugins' own icon without one). Choosing it closes the menu and sends `menu_item` with `id` - to open the plugin's panel, say. A plugin has 3 lines at most; they go when it stops.",
        V36,
        Ui,
        true,
        |c, a| {
            let (id, label, icon) = (a.str(0)?, a.str(1)?, a.opt_str(2)?);
            let s = c.state();
            let owner = s.owner;
            let r = s.ui().set_menu_item(owner, &id, &label, icon);
            Ok::<_, ApiError>(super::core::ok_or_reason(r))
        }
    ),
    def!(
        "ui.set_trip_summary",
        "ui",
        [o("title", "string"), o("rows", "table")],
        "true, or false and the reason",
        "Puts the plugin's own rows on the page the game shows at the end of a trip, under the game's figures: a title and a list of `{ label, value }`, 8 at most, each text at most 40 characters and shown as it is. They stay until the next call; without rows they go. Set them when `trip_done` comes, for the trip that has just ended.",
        "unreleased",
        Ui,
        true,
        |c, a| {
            let title = a.opt_str(0)?.unwrap_or_default();
            let cell = |row: &Value, i: usize| {
                let cell = row.items().get(i).and_then(Value::to_text);
                cell.ok_or_else(|| {
                    ApiError("omsi.ui.set_trip_summary: a row is { label, value }".into())
                })
            };
            let rows = match a.opt_table(1)? {
                Some(rows) => rows
                    .items()
                    .iter()
                    .map(|row| Ok((cell(row, 0)?, cell(row, 1)?)))
                    .collect::<Result<Vec<_>, ApiError>>()?,
                None => Vec::new(),
            };
            let s = c.state();
            let owner = s.owner;
            let r = s.ui().set_trip_rows(owner, &title, rows);
            Ok::<_, ApiError>(super::core::ok_or_reason(r))
        }
    ),
    def!(
        "ui.themes",
        "ui",
        [],
        "list of tables",
        "The game's interface themes: each `{ id, name }`, openOMSI's own look first (its id `\"\"`). A theme is a folder with a `theme.json` (`Themes/<id>/`, or a plugin's own folder: see docs/THEMES.md).",
        V42,
        None,
        false,
        |c, a| {
            let s = c.state();
            let list: Vec<Value> = s
                .ui()
                .themes()
                .iter()
                .map(|t| {
                    Value::map([
                        ("id", Value::from(t.id.clone())),
                        ("name", Value::from(t.name.clone())),
                    ])
                })
                .collect();
            Value::List(list)
        }
    ),
    def!(
        "ui.theme",
        "ui",
        [],
        "string",
        "The id of the interface theme in use (`\"\"`: openOMSI's own look).",
        V42,
        None,
        false,
        |c, a| c.state().ui().theme().to_string()
    ),
    def!(
        "ui.set_theme",
        "ui",
        [p("id", "string")],
        "true, or false and the reason",
        "Switches the game's interface to theme `id` (`\"\"` or `\"openomsi\"`: openOMSI's own look), as if the player chose it in Options › Interface: it is kept for the next start. Ask the player first; they can switch back there.",
        V42,
        Ui,
        true,
        |c, a| {
            let id = a.str(0)?;
            let s = c.state();
            let r = s.ui().ask_theme(&id);
            Ok::<_, ApiError>(super::core::ok_or_reason(r))
        }
    ),
    def!(
        "ui.remove_menu_item",
        "ui",
        [p("id", "string")],
        "boolean",
        "Takes the plugin's line `id` out of the pause menu; `true` when there was one.",
        V36,
        Ui,
        false,
        |c, a| {
            let id = a.str(0)?;
            let s = c.state();
            let owner = s.owner;
            let r = s.ui().remove_menu_item(owner, &id);
            Ok::<_, ApiError>(r)
        }
    ),
    def!(
        "ui.dock",
        "ui",
        [],
        "width, room, height, mine, frame",
        "The navigator's board, where a panel with `anchor = \"navigator\"` goes, in that panel's pixels: its width, the most height there is room for, the height the panel there came to (0 before it is laid out; more than `room`: it is cut off at the bottom), whether that panel is this plugin's (the first one asked for has the board, another waits), and whether it fills the navigator's whole frame (`frame = true`, ui version 6; false under the map, and nothing in an older game). Nothing while the navigator shows no board: it is off, or Shift+N put its lower part away.",
        V36,
        None,
        true,
        |c, a| {
            let s = c.state();
            let owner = s.owner;
            let d = s.ui().dock();
            multi(d.map(|d| {
                [
                    Value::Num(d.width as f64),
                    Value::Num(d.room as f64),
                    Value::Num(d.height as f64),
                    Value::Bool(d.owner == Some(owner)),
                    Value::Bool(d.frame),
                ]
            }))
        }
    ),
];
