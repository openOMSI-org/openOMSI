use clap::Parser;
use winit::keyboard::KeyCode;

#[test]
fn a_gamepad_gives_no_key_and_only_b_cancels_the_asking() {
    use omsi_input::pad_now::MenuPress;
    let mut app = crate::assemble_app(crate::Args::parse_from(["openomsi"]), Default::default());
    app.menus.key_capture = Some((true, 0));
    for press in [
        MenuPress::Key(KeyCode::Enter),
        MenuPress::Key(KeyCode::ArrowDown),
        MenuPress::Page(true),
        MenuPress::Leave,
    ] {
        assert!(app.pad_while_a_key_is_asked(press));
        assert_eq!(app.menus.key_capture, Some((true, 0)));
    }
    assert!(app.pad_while_a_key_is_asked(MenuPress::Key(KeyCode::Escape)));
    assert_eq!(app.menus.key_capture, None);
    assert!(!app.pad_while_a_key_is_asked(MenuPress::Key(KeyCode::Enter)));
}
