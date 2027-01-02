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
        "topic" => r#"{"about":"request"}"#.into(),
        _ if request.system.contains("to the passenger beside you") => {
            let line = request.user.split('"').nth(1).unwrap_or_default();
            format!(r#"{{"speech":"{line} {n}","mood":"same"}}"#)
        }
        _ => format!(r#"{{"speech":"Merci chauffeur {n}.","mood":"better"}}"#),
    })
}

#[test]
fn two_neighbours_talk_in_turns_about_their_lives() {
    let provider = fake(words);
    let mut ride = ride(3);
    let heard = ride.go(&mut director(&config(false, true), &provider), 30.0);
    assert!(heard.len() >= 4, "{heard:?}");
    for (k, (who, _, to_driver)) in heard[..4].iter().enumerate() {
        assert!(!to_driver && *who == heard[k % 2].0);
    }
    assert_ne!(heard[0].0, heard[1].0);
}

#[test]
fn without_voices_only_what_is_for_the_driver_is_asked() {
    let provider = fake(words);
    let mut ride = ride(3);
    ride.aloud = false;
    let mut d = director(&config(false, true), &provider);
    assert!(ride.go(&mut d, 30.0).is_empty());
    assert_eq!(provider.count(), 0);
    assert!(ride.people.driver_says("We wait here for two minutes."));
    let heard = ride.go(&mut d, 5.0);
    assert!(heard.len() == 1 && heard[0].2, "{heard:?}");
}

#[test]
fn neighbours_are_quiet_when_the_driver_speaks() {
    let provider = fake(words);
    let mut ride = ride(3);
    let mut d = director(&config(false, true), &provider);
    while ride.go(&mut d, 0.1).is_empty() {}
    assert!(ride.people.driver_says("We wait here for two minutes."));
    let heard = ride.go(&mut d, 12.0);
    assert!(heard[0].2 && heard.len() == 1, "{heard:?}");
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
    let about_it = |a: &&(String, String)| a.1.contains("We wait here for two minutes.");
    let kinds: Vec<&str> = (asked.iter().filter(about_it)).map(|a| &*a.0).collect();
    assert_eq!(kinds, ["topic", "speech"]);
}

#[test]
fn the_driver_is_answered_at_once_however_long_the_pause_between_conversations() {
    let provider = fake(words);
    let mut ride = ride(1);
    let mut config = config(false, true);
    config.passengers.interval_s = 600.0;
    let mut d = director(&config, &provider);
    ride.go(&mut d, 2.0);
    for k in 0..4 {
        assert!(
            ride.people
                .driver_says(&format!("Number {k}, how are you?"))
        );
        let heard = ride.go(&mut d, 8.0);
        assert!(heard.iter().any(|l| l.2), "nobody answers number {k}");
    }
}

#[test]
fn somebody_goes_to_the_driver_to_ask_and_reacts_to_the_answer() {
    let provider = fake(|request| {
        let line = match request.system.contains("had asked the driver") {
            true => "Merci beaucoup !",
            false => "Vous conduisez depuis longtemps ?",
        };
        Ok(format!(r#"{{"speech":"{line}","mood":"better"}}"#))
    });
    let mut ride = ride(1);
    ride.take_seats();
    let mut config = config(false, true);
    config.passengers.interval_s = 10.0;
    let mut d = director(&config, &provider);
    let from = ride.people.pax(0).unwrap().pos;
    let asked = (0..60).flat_map(|_| ride.walk(&mut d, 0.5)).next();
    assert_eq!(asked.unwrap().1, "Vous conduisez depuis longtemps ?");
    assert!(ride.people.pax(0).unwrap().pos.distance(from) > 3.0);
    assert!(ride.people.driver_says("Since this morning."));
    let heard = ride.walk(&mut d, 2.0);
    assert_eq!(heard[0].1, "Merci beaucoup !");
    ride.walk(&mut d, 20.0);
    assert!(ride.people.pax(0).unwrap().pos.distance(from) < 0.5);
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
        || Ok(r#"{"speech":"Bonjour","mood":"same","money":100}"#.into()),
        || Ok(r#"{"speech":"Voyez https://example.org","mood":"same"}"#.into()),
    ] {
        let provider = fake(move |_| say());
        let mut r = ride(3);
        let heard = r.go(&mut director(&config(false, true), &provider), 6.0);
        assert!(heard.is_empty(), "{heard:?}");
        assert!(provider.count() > 0);
    }
}
