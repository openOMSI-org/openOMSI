use super::hot_reload_tests::no_hardware;
use super::*;

/// In foreground mode the focus change itself lets the wheels go and takes them again
/// (`set_focus`), so the return asks for nothing more.
#[test]
fn foreground_focus_return_leaves_the_wheels_to_set_focus() {
    let mut c = Controllers::with_devices(no_hardware(), Vec::new());
    c.set_background(false);
    c.set_focus(false);
    c.set_focus(true);
    assert!(!c.focus_returned());
}

/// In background mode the wheels are kept while another window is in front (the app keeps
/// `set_focus(true)`), and a force feedback wheel came back with its own centring spring on:
/// the return takes them again.
#[test]
fn background_focus_return_takes_the_wheels_again() {
    let mut c = Controllers::with_devices(no_hardware(), Vec::new());
    c.set_background(true);
    // (what the app does when the window loses the focus in background mode)
    c.set_focus(true);
    assert!(c.focus_returned());
}

/// Not focused (background mode switched off while away), the return is `set_focus`'s.
#[test]
fn focus_return_while_let_go_asks_for_nothing() {
    let mut c = Controllers::with_devices(no_hardware(), Vec::new());
    c.set_background(true);
    c.set_focus(false);
    assert!(!c.focus_returned());
}
