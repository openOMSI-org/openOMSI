//! Focused checks that the mouse steering's hold is still an editable option.

use clap::Parser;

use super::{Move, option_do, toggle_now, toggle_set};

/// `mouse_hold` changes the cursor's hold and is offered in the driving options (#2863).
#[test]
fn mouse_hold_is_an_editable_option() {
    let mut app = crate::assemble_app(
        <crate::cli::Args as Parser>::parse_from(["openomsi"]),
        Default::default(),
    );
    app.settings.mouse_hold = true;
    assert_eq!(toggle_now(&app, "mouse_hold"), Some(true));
    assert_eq!(
        toggle_set(&mut app, "mouse_hold", false),
        Some(("mouse_hold", "0".to_string()))
    );
    assert!(!app.settings.mouse_hold);
    assert!(option_do(&mut app, "mouse_hold", "", Move::Next));
    assert!(app.settings.mouse_hold);
}
