use super::*;

#[test]
fn no_button_is_cut_off_in_any_language() {
    let _language = omsi_ui::i18n::LanguageGuard::capture();
    omsi_ui::i18n::set_lookup(|lang, text| {
        crate::_rust_i18n_try_translate(lang, text).map(|value| value.into_owned())
    });
    let fonts = omsi_ui::Fonts::new();
    for lang in crate::_rust_i18n_available_locales() {
        omsi_ui::i18n::set_language(lang.as_ref());
        let mut c = chooser_of(&format!("{} 10 / 10", omsi_ui::tr("Passenger view")));
        c.push(super::super::save_row("own_reset", "Reset"));
        c.push(super::super::save_row("delete", "Delete"));
        let pal = Palette::OPENOMSI;
        let card = super::super::card(Anchor::Right, -12.0, 0.0, WIDTH, 170, pal, c);
        let laid = crate::plugin_ui::layout(&card, &fonts, 1.0);
        for item in &laid.items {
            if let crate::plugin_ui::Item::Text { text, .. } = item {
                assert!(!text.ends_with("..."), "{lang}: {text}");
            }
        }
    }
}
