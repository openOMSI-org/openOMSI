//! The whole way with real traffic: what the cars see is asked, and the answers are driven.

mod support;

use omsi_ai::AiError;
use omsi_ai::engine::Lane;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use support::*;

const SLOW: &str = r#"{"maneuver":"slow_down"}"#;

fn mean(r: &Road) -> f32 {
    let places = r.places();
    places.iter().map(|p| p.2).sum::<f32>() / places.len() as f32
}

#[test]
fn cars_ask_and_drive_what_they_are_told() {
    let provider = fake(|_| Ok(SLOW.into()));
    let config = config(true, false);
    let (mut with, mut without) = (road(4), road(4));
    let mut asked = director(&config, &provider);
    let mut silent = director(&support::config(false, false), &provider);
    with.drive(&mut asked, 10.0);
    without.drive(&mut silent, 10.0);
    assert!(provider.count() > 0);
    assert!(with.traffic.advice.taken > 0);
    assert!(
        mean(&with) < mean(&without) * 0.9,
        "{} {}",
        mean(&with),
        mean(&without)
    );
}

#[test]
fn alike_situations_are_asked_once_and_no_car_asks_too_often() {
    let provider = fake(|_| Ok(r#"{"maneuver":"keep_on"}"#.into()));
    let mut r = road(6);
    let mut d = director(&config(true, false), &provider);
    r.drive(&mut d, 20.0);
    let asked = provider.asked.lock().unwrap().clone();
    let mut different = asked.clone();
    different.sort();
    different.dedup();
    assert_eq!(asked.len(), different.len());
    assert!(asked.len() <= 6 * 6, "{}", asked.len());
}

#[test]
fn traffic_drives_as_ever_when_the_ai_is_off_broken_or_talks_nonsense() {
    let mut plain = road(4);
    let off = fake(|_| Ok(SLOW.into()));
    let mut none = director(&config(false, false), &off);
    plain.drive(&mut none, 15.0);
    assert_eq!(off.count(), 0);
    for say in [
        (|| Err(AiError::Unreachable)) as fn() -> Result<String, AiError>,
        || Ok("Sure! I would brake now.".into()),
        || Ok(r#"{"maneuver":"teleport"}"#.into()),
        || Ok(r#"{"maneuver":"brake","set_speed":500}"#.into()),
    ] {
        let provider = fake(move |_| say());
        let mut r = road(4);
        let mut d = director(&config(true, false), &provider);
        r.drive(&mut d, 15.0);
        assert!(provider.count() > 0);
        assert_eq!(r.traffic.advice.taken + r.traffic.advice.softened, 0);
        assert_eq!(r.places(), plain.places());
    }
}

#[test]
fn a_slow_model_holds_nothing_up_and_keeps_to_its_requests() {
    let provider = fake(|_| {
        std::thread::sleep(Duration::from_millis(400));
        Ok(SLOW.into())
    });
    let mut c = config(true, false);
    c.vehicles.max_requests = 2;
    c.vehicles.cars = 12;
    let mut r = road(12);
    let mut d = director(&c, &provider);
    let mut longest = Duration::ZERO;
    for _ in 0..400 {
        r.traffic.tick(DT, None);
        let player = Some(r.traffic.cars[0].vehicle.position);
        let start = Instant::now();
        d.step(omsi_ai_director::Scene {
            dt: DT,
            traffic: Some(&mut r.traffic),
            people: None,
            player,
            language: "en",
            aloud: false,
        });
        longest = longest.max(start.elapsed());
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(longest < Duration::from_millis(200), "{longest:?}");
    assert!(provider.most.load(Ordering::SeqCst) <= 2);
    assert!(d.stats(Lane::Vehicles).unwrap().answered > 0);
}
