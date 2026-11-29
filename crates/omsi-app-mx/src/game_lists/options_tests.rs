//! Focused checks that a legacy setting is not exposed as an editable option.

use clap::Parser;

use super::{Move, option_do, toggle_now, toggle_set};

/// `mouse_hold` is read from old configuration files but is no longer an option the player can
/// change: the visible system cursor always steers (#2863).
#[test]
fn mouse_hold_is_not_an_editable_option() {
    let mut app = crate::assemble_app(
        <crate::cli::Args as Parser>::parse_from(["openomsi"]),
        Default::default(),
    );
    app.settings.mouse_hold = true;
    assert_eq!(toggle_now(&app, "mouse_hold"), None);
    assert_eq!(toggle_set(&mut app, "mouse_hold", false), None);
    assert!(!option_do(&mut app, "mouse_hold", "", Move::Next));
    assert!(app.settings.mouse_hold);
}
