//! The `impl App` methods of the running game, one module per concern (they grew up in
//! input_script.rs, which keeps the keys and the `OMSI_INPUT` script).

use super::*;

mod actions;
pub(crate) mod breakdown;
mod click;
mod clock;
pub(crate) mod company_shifts;
mod coupling;
pub(crate) mod departure_check;
mod depot;
pub(crate) mod depot_leave;
pub(crate) mod directions;
mod editor_ops;
pub(crate) mod events;
pub(crate) mod exercises;
mod hover;
mod hud_arrange;
pub(crate) use clock::{
    JumpCx, ShiftClockCx, real_time_locked, restart_timetable, shift_clock, time_speed,
    timetable_after_clock_jump,
};
pub(crate) use hover::{HoverLook, hud_cursor, hud_size, sight_extent, triple_rig};
pub(crate) use vehicles::{PlacementCx, placement, placement_args};
mod accident;
pub(crate) mod autopilot;
pub(crate) mod lan_tick;
pub(crate) mod lost_property;
mod menu_lists;
mod menus;
mod mouse;
pub(crate) use mouse::vehicle_in_reach;
mod mouse_grab;
mod quick_actions;
pub(crate) mod replay;
pub(crate) mod replay_files;
pub(crate) mod road_closures;
mod room_world;
pub(crate) mod rooms;
pub(crate) mod saves;
mod shell_link;
pub(crate) mod succession;
mod vehicles;
mod view;
mod voice_tick;
mod weather;

pub(crate) use actions::{SELECTOR, gate_gear_var, selector_place};
pub(crate) use menu_lists::dropdown_top_at;
pub(crate) use menus::{GAME_MENU, MenuLine, on_server};
#[cfg(windows)]
pub(crate) use mouse_grab::blank_cursor as mouse_grab_blank;
pub(crate) use mouse_grab::{GrabMode, MouseGrab, steer_reach as mouse_grab_reach};
pub(crate) use view::{
    ZOOM_INTENT, ZOOM_INTENT_F1, ZoomHold, cab_look_yaw, chase_orbit_step, drawn_fov, ease_look,
    look_key_is, look_key_of, precision_zoom_step, reset_blend, swap_cam_zoom, swap_view_look,
    sync_view_look, with_zoom_hold, zoom_view,
};
