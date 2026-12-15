//! The apply, discard, or keep-editing prompt for pending graphics changes.

use super::*;

pub(super) fn draw(sh: &mut Shell, apply: bool) {
    let size = sh.ui.size;
    sh.ui.p().rect(
        Rect::new(0.0, 0.0, size.x, size.y),
        Color::BLACK.alpha(0.65),
    );
    let width = (size.x - 32.0).clamp(0.0, 480.0);
    let height = 120.0;
    let r = Rect::new(
        (size.x - width) * 0.5,
        ((size.y - height) * 0.5).max(0.0),
        width,
        height,
    );
    sh.ui.panel(r);
    let ui = &mut sh.ui;
    ui.text_in(
        &omsi_ui::tr("Apply graphics changes?"),
        Rect::new(r.x + 18.0, r.y + 18.0, r.w - 36.0, 28.0),
        17.0,
        Weight::Bold,
        th().text,
        Align::Left,
    );
    let by = r.y + 60.0;
    let bw = (r.w - 48.0) / 3.0;
    let buttons = [
        ("graphics-popup-keep", "Back", None, ButtonKind::Normal),
        (
            "graphics-popup-cancel",
            "Cancel changes",
            Some(false),
            if apply {
                ButtonKind::Normal
            } else {
                ButtonKind::Danger
            },
        ),
        (
            "graphics-popup-apply",
            "Apply now",
            Some(true),
            if apply {
                ButtonKind::Primary
            } else {
                ButtonKind::Normal
            },
        ),
    ];
    for (i, (id, label, choice, kind)) in buttons.into_iter().enumerate() {
        if ui.button(
            id,
            Rect::new(r.x + 18.0 + (bw + 6.0) * i as f32, by, bw, 42.0),
            &omsi_ui::tr(label),
            None,
            kind,
        ) {
            sh.actions.push(Action::GraphicsPopup(choice));
        }
    }
}
