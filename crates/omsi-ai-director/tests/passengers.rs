//! The whole way with real passengers: a moment aboard is asked, and the words come back.

mod support;

use omsi_ai::AiError;
use omsi_ai::provider::Request;
use std::sync::atomic::{AtomicUsize, Ordering};
use support::*;

fn words(request: &Request) -> Result<String, AiError> {
    static N: AtomicUsize = AtomicUsize::new(0);
    let n = N.fetch_add(1, Ordering::Relaxed);
    Ok(match request.schema_name {
        "conversation" => format!(r#"{{"first":"Il fait beau {n}.","second":"Oui, enfin {n}."}}"#),
        _ => format!(r#"{{"line":"Merci chauffeur {n}.","mood":"better"}}"#),
    })
}

#[test]
fn two_neighbours_talk_and_one_answers_the_other() {
    let provider = fake(words);
    let mut ride = ride(3);
    let heard = ride.go(&mut director(&config(false, true), &provider), 12.0);
    assert!(heard.len() >= 2, "{heard:?}");
    assert!(heard[0].1.starts_with("Il fait beau") && !heard[0].2);
    assert!(heard[1].1.starts_with("Oui, enfin") && heard[1].0 != heard[0].0);
    let asked = provider.asked.lock().unwrap();
    assert!(asked[0].0 == "conversation" && asked[0].1.contains("Language of the lines: fr"));
}

#[test]
fn a_passenger_answers_the_driver() {
    let provider = fake(words);
    let mut ride = ride(1);
    let mut d = director(&config(false, true), &provider);
    ride.go(&mut d, 2.0);
    assert!(d.listens());
    assert!(ride.people.driver_says("We wait here for two minutes."));
    let before = ride.people.talk.mood(0).unwrap();
    let heard = ride.go(&mut d, 5.0);
    let answer = heard.iter().find(|l| l.2).expect("somebody answers");
    assert!(answer.1.starts_with("Merci chauffeur"));
    assert!(ride.people.talk.mood(0).unwrap() > before);
    let asked = provider.asked.lock().unwrap();
    assert!(
        asked
            .iter()
            .any(|a| a.1.contains("We wait here for two minutes."))
    );
}

#[test]
fn nobody_speaks_when_the_ai_is_off_broken_or_talks_nonsense() {
    let provider = fake(words);
    let mut quiet = ride(3);
    let mut off = director(&config(true, false), &provider);
    assert!(quiet.go(&mut off, 5.0).is_empty() && !off.listens());
    assert!(!quiet.people.driver_says("Hello"));
    for say in [
        (|| Err(AiError::Timeout)) as fn() -> Result<String, AiError>,
        || Ok("Bonjour !".into()),
        || Ok(r#"{"first":"Bonjour","second":"Salut","money":100}"#.into()),
        || Ok(r#"{"first":"Voyez https://example.org","second":"Salut"}"#.into()),
    ] {
        let provider = fake(move |_| say());
        let mut r = ride(3);
        let heard = r.go(&mut director(&config(false, true), &provider), 6.0);
        assert!(heard.is_empty(), "{heard:?}");
        assert!(provider.count() > 0);
    }
}
