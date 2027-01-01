//! What a visit to the depot says.

/// An object the walker can use, `text` being what it says of itself.
pub fn to_use(text: &str, touch: bool) -> String {
    for_these_controls(&format!("G: {}", omsi_ui::tr(text)), "Use", touch)
}

pub fn shift_text(line: &str, time: &str, bus: &str, touch: bool) -> String {
    // (the key first: a bus's name may have a G of its own)
    let text = omsi_ui::tr(
        "Your shift: line {line} at {time}. Take {bus}: G at its driver's door, then out through the gate",
    );
    for_these_controls(&text, "Drive", touch)
        .replace("{line}", line)
        .replace("{time}", time)
        .replace("{bus}", bus)
}

pub fn depot_text(shown: usize, all: usize, touch: bool) -> (String, f32) {
    let tr = |text: &str| {
        let holes: [(&str, &dyn std::fmt::Display); 2] = [("{shown}", &shown), ("{all}", &all)];
        for_these_controls(&omsi_ui::i18n::tr_fill(text, &holes), "Drive", touch)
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

fn for_these_controls(text: &str, button: &str, touch: bool) -> String {
    match touch {
        true => without_key(text, &omsi_ui::tr(button)),
        false => text.to_string(),
    }
}

/// A text for a phone: the button's name where the key G stands.
fn without_key(text: &str, button: &str) -> String {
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
