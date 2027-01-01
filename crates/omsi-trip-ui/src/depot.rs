//! What a visit to the depot says.

pub fn depot_text(shown: usize, all: usize) -> (String, f32) {
    let tr = |text: &str| {
        omsi_ui::i18n::tr_fill(
            text,
            &[("{shown}", &shown.to_string()), ("{all}", &all.to_string())],
        )
    };
    if all == 0 {
        (
            tr("Your depot is empty: buses are added on the launcher's Depot page"),
            10.0,
        )
    } else if shown < all {
        (
            tr(
                "Your depot: {shown} of your {all} buses stand here, as many as the graphics memory holds. G at a driver's door to drive one",
            ),
            10.0,
        )
    } else {
        (
            tr("Your depot: G at a bus's driver's door to drive it"),
            8.0,
        )
    }
}

/// A text for a phone: the button's name where the key G stands.
pub fn without_key(text: &str, button: &str) -> String {
    let key = (text.match_indices('G').map(|(i, _)| i))
        .find(|i| !text[i + 1..].starts_with(|c: char| c.is_ascii_alphabetic()));
    match key {
        Some(i) => format!("{}\"{button}\"{}", &text[..i], &text[i + 1..]),
        None => text.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::without_key;

    #[test]
    fn a_phone_reads_the_button_instead_of_the_key() {
        assert_eq!(
            without_key("der Grafikspeicher fasst. G an einer Fahrertür", "Fahren"),
            "der Grafikspeicher fasst. \"Fahren\" an einer Fahrertür"
        );
        assert_eq!(
            without_key("문에서 G를 누르면", "운전"),
            "문에서 \"운전\"를 누르면"
        );
        assert_eq!(without_key("empty", "Drive"), "empty");
    }
}
