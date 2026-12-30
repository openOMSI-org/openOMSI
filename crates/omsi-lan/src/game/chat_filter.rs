use rustrict::{Censor, Replacements, Type};
use std::sync::LazyLock;

/// Everyday words of other languages that rustrict takes for English insults (French
/// "retard", Italian "ho", Turkish "çok", Vietnamese "phục"), without their accents.
const EVERYDAY: &[&str] = &[
    "retard", "ho", "hoe", "cok", "dik", "dic", "sex", "phuc", "dong", "annal", "ligger", "nude",
];
/// Insults rustrict misses, rates as mild or finds only in part, without their accents.
const INSULTS: &[&str] = &[
    "fils de pute",
    "negre",
    "connard",
    "connasse",
    "wichser",
    "hijo de puta",
    "сука",
];

// rustrict's own table takes the whole Georgian alphabet for Latin letters
static LEET: LazyLock<Replacements> = LazyLock::new(|| {
    let mut leet = Replacements::new();
    for (from, to) in "013457@$!".chars().zip("oieastasi".chars()) {
        leet.insert(from, to);
    }
    leet
});

/// A chat line with its insults and slurs starred out: whole words only, and neither mild
/// swearing nor the rest of the line is touched.
pub fn filter_chat(text: &str) -> String {
    let run = |threshold| -> Vec<char> {
        let lower = text.chars().filter_map(|c| c.to_lowercase().next());
        Censor::new(lower)
            .with_replacements(&LEET)
            .with_censor_threshold(threshold)
            .censor()
            .chars()
            .collect()
    };
    // rustrict drops the accents: `plain` is what it read, to compare with
    let plain = run(Type::NONE);
    let starred = run(Type::INAPPROPRIATE & Type::MODERATE_OR_HIGHER);
    let in_word = |i: usize| plain.get(i).is_some_and(|c| c.is_alphanumeric());

    let mut hidden = vec![false; plain.len()];
    let mut i = 0;
    while i < plain.len() {
        if starred[i] == plain[i] {
            i += 1;
            continue;
        }
        let first = i;
        while i < plain.len() && starred[i] != plain[i] {
            i += 1;
        }
        // (the first letter of a word is mostly left readable)
        let start = first - usize::from(first > 0 && in_word(first - 1));
        let end = (i..).find(|&e| !in_word(e)).unwrap_or(i);
        if (start == 0 || !in_word(start - 1)) && is_insult(&plain[start..end], end - i) {
            hidden[first..end].fill(true);
        }
        i = end;
    }
    for insult in INSULTS {
        let insult: Vec<char> = insult.chars().collect();
        for (at, _) in plain
            .windows(insult.len())
            .enumerate()
            .filter(|(_, w)| *w == insult)
        {
            let mut end = at + insult.len();
            end += usize::from(plain.get(end) == Some(&'s'));
            if (at == 0 || !in_word(at - 1)) && !in_word(end) {
                hidden[at + 1..end].fill(true);
            }
        }
    }
    if !hidden.contains(&true) {
        return text.to_string();
    }
    let star = |(c, hide): (char, &bool)| if *hide { '*' } else { c };
    if plain.len() == text.chars().count() {
        text.chars().zip(&hidden).map(star).collect()
    } else {
        plain.iter().copied().zip(&hidden).map(star).collect()
    }
}

/// Whether what rustrict found is an insult; it did not cover the last `tail` letters.
fn is_insult(found: &[char], tail: usize) -> bool {
    let word: String = found.iter().filter(|c| c.is_alphanumeric()).collect();
    let spaced = found.contains(&' ');
    let whole = tail == 0 || (tail == 1 && !spaced && word.ends_with('s'));
    // ("a 55 min" reads as a word once its digits are letters)
    let numbers = spaced && word.contains(|c: char| c.is_ascii_digit());
    let everyday = EVERYDAY.contains(&word.as_str())
        || word
            .strip_suffix('s')
            .is_some_and(|w| EVERYDAY.contains(&w));
    whole && !numbers && !everyday
}

#[cfg(test)]
mod tests {
    use super::filter_chat;

    #[test]
    fn everyday_lines_stay_as_they_were_typed() {
        for line in [
            "Je suis en retard de 3 minutes, t'es où ?",
            "assez de place à l'arrêt",
            "merde, j'ai raté l'arrêt",
            "damn, what the hell is this traffic",
            "Wir fahren weniger, fügt sich",
            "ho perso la fermata",
            "otobüs çok yavaş",
            "Hoe laat vertrek je? de launcher biedt hem aan als",
            "ავტობუსის დეპოს",
            "चलो बस स्टॉप पर मिलते हैं",
            "Citaro K, O405, NL202",
            "a 55 min",
            "",
        ] {
            assert_eq!(filter_chat(line), line);
        }
    }

    #[test]
    fn insults_are_starred_and_the_rest_keeps_its_accents() {
        for (line, shown) in [
            ("t'es où, fucking idiot", "t'es où, f****** idiot"),
            ("FUCK YOU", "F*******"),
            ("f u c k", "f******"),
            ("sh1t", "s***"),
            ("fuckers!", "f******!"),
            ("du Arschloch", "du A********"),
            ("espèce d'enculé", "espèce d'e*****"),
            ("fils de pute !", "f*********** !"),
            ("sale nègre", "sale n****"),
            ("bande de connards", "bande de c*******"),
            ("Connasse !", "C******* !"),
            ("du Wichser", "du W******"),
            ("hijo de puta", "h***********"),
            ("Сука", "С***"),
        ] {
            assert_eq!(filter_chat(line), shown);
        }
        for line in ["n1gg3r", "kill yourself"] {
            assert!(filter_chat(line).contains("****"), "{line}");
        }
    }
}
