//! Reads what real passengers say with a real model, for somebody who changes their prompts.

mod support;

use omsi_ai::catalogue;
use omsi_ai::config::Config;
use omsi_ai::engine::Lane;
use omsi_ai_director::Director;
use omsi_sim::people::Place;
use omsi_sim::people::pax::{DutyTrip, Task};
use std::sync::Arc;
use std::time::Duration;
use support::*;

const QUESTIONS: &[(&str, &[&str])] = &[
    (
        "fr",
        &[
            "Bonjour, comment allez-vous ?",
            "C'est quoi le prochain arrêt ?",
            "On est bientôt à l'école ?",
            "Vous descendez où ?",
            "On passe par la Zeppelinstr. ?",
            "Est-ce qu'on va à la gare ?",
            "Désolé pour le retard !",
            "Il fait trop froid dans le bus ?",
            "Vous êtes dans le bus ou dehors ?",
            "Vous vous appelez comment ?",
            "Quel temps il fait ?",
            "Vous aimez le football ?",
            "Tenez-vous bien, ça va secouer !",
            "Quelqu'un veut descendre ici ?",
            "Désolé, j'ai raté votre arrêt ?",
            "Les portes sont ouvertes ?",
            "Il reste des places assises ?",
            "Pardon pour le coup de frein !",
            "Vous avez un ticket ?",
            "Bonne journée, au revoir !",
        ],
    ),
    (
        "de",
        &[
            "Guten Morgen, wie geht es Ihnen?",
            "Was ist die nächste Haltestelle?",
            "Fahren wir zum Bahnhof?",
            "Kommen wir an der Schule vorbei?",
            "Halten wir in der Zeppelinstr.?",
            "Wo steigen Sie aus?",
            "Möchte hier jemand aussteigen?",
            "Habe ich Ihre Haltestelle verpasst?",
            "Ist noch ein Platz frei?",
        ],
    ),
    (
        "en",
        &[
            "Good morning, how are you?",
            "What is the next stop?",
            "Do we go to the school?",
            "Where do you get off?",
            "Does anybody want to get off here?",
            "Did I miss your stop?",
            "Are the doors open?",
        ],
    ),
    (
        "es",
        &[
            "¿Cuál es la próxima parada?",
            "¿Vamos al hospital?",
            "¿Dónde se baja usted?",
            "¿Está dentro del autobús?",
        ],
    ),
    (
        "pl",
        &[
            "Jaki jest następny przystanek?",
            "Czy jedziemy na dworzec?",
            "Gdzie pan wysiada?",
            "Jak się pan nazywa?",
        ],
    ),
];

/// What the driver says to somebody who came to the front with a question.
const ANSWERS: &[(&str, &[&str])] = &[
    (
        "fr",
        &[
            "Oui, avec plaisir !",
            "Ça fait un moment, oui, je commence à être fatigué.",
            "Bonne question, je me renseigne tout de suite.",
            "Désolé, je n'en sais rien.",
            "Retournez vous asseoir, s'il vous plaît.",
        ],
    ),
    (
        "de",
        &["Ja, gerne, ich sage Ihnen Bescheid.", "Seit sechs Uhr."],
    ),
    ("en", &["Sure, I will tell you.", "Since six this morning."]),
    (
        "es",
        &["Claro, yo le aviso.", "Desde las seis de la mañana."],
    ),
    ("pl", &["Tak, oczywiście, dam znać.", "Od szóstej rano."]),
];

struct Print;

impl log::Log for Print {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.target().starts_with("omsi_ai")
    }

    fn log(&self, r: &log::Record) {
        if self.enabled(r.metadata()) {
            println!("    [{}]", r.args());
        }
    }

    fn flush(&self) {}
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum When {
    Driving,
    /// The stop they had asked for is behind them.
    Missed,
    /// At their stop, with the doors shut.
    Shut,
    Outside,
}

fn on_the_way(language: &'static str, when: When) -> Ride {
    let waiting = when == When::Outside;
    let mut r = ride(2);
    (r.language, r.pace) = (language, Duration::from_millis(20));
    let names = ["Rathaus", "Siegener Str.", "Zeppelinstr.", "Freudstr."];
    let stops = (1..).zip(names).map(|(id, n)| (id, n.to_string(), true));
    let trip = DutyTrip {
        name: "137_01".into(),
        departure: 0.0,
        terminus: "Freudstr.".into(),
        public: true,
        stops: stops.collect(),
        previous_terminus: None,
        previous_end: None,
        next_trip: None,
    };
    r.people.duty = Some((Arc::new(trip), 1, false));
    (r.people.delay, r.people.time_of_day) = (250.0, 8.0 * 3600.0);
    r.people.wet = true;
    (r.bus.air.outside, r.bus.air.brightness) = (7.0, 1.0);
    r.bus.air.temp = Some(21.0);
    for p in &mut r.people.people {
        p.age = [34.0, 71.0][p.id as usize % 2];
        if waiting {
            p.place = Place::Ground;
        }
    }
    for id in 0..2 {
        let pax = r.people.pax_mut(id).unwrap();
        pax.dest = Some("Zeppelinstr.".into());
        if waiting {
            (pax.inside, pax.task) = (None, Task::WaitingForBus);
        }
    }
    if matches!(when, When::Missed | When::Shut) {
        for id in 0..2 {
            let pax = r.people.pax_mut(id).unwrap();
            (pax.task, pax.st) = (Task::InBusToExit, 7);
        }
        let world = omsi_sim::world_data::WorldData::default();
        let (people, at) = (&mut r.people, r.bus.pos);
        let stop = people.build_pax_stop(&world, None, 3, at, 0.0, "Zeppelinstr.");
        people.stops.insert(3, stop);
    }
    if when == When::Missed {
        r.people.duty.as_mut().unwrap().1 = 3;
        r.people.talk.on = true;
        r.people.missed_stop_complaints(Some(&r.bus), &[3]);
        r.people.missed_stop_complaints(Some(&r.bus), &[]);
    }
    if when == When::Shut {
        (r.people.duty.as_mut().unwrap().1, r.people.served_stop) = (2, Some(3));
    }
    if matches!(when, When::Shut | When::Outside) {
        r.bus.speed = 0.0;
    }
    r
}

/// `OMSI_USER_DIR` names a folder with the engine and the models, as the launcher leaves it.
#[test]
#[ignore = "needs the llama.cpp engine and a model in the settings folder"]
fn passengers_answer_with_a_real_model() {
    let _ = log::set_logger(&Print);
    log::set_max_level(log::LevelFilter::Debug);
    let mut c: Config = config(false, true);
    let wanted = std::env::var("OMSI_AI_TEST_MODEL").ok();
    let known = catalogue::get().models.iter().map(|m| m.id.clone());
    let installed = known.filter(|id| catalogue::model_path(id).is_some_and(|p| p.is_file()));
    let mut all = installed.chain(catalogue::own_models().into_iter().map(|m| m.0));
    c.local.model = wanted.or_else(|| all.next()).expect("a model");
    c.passengers.interval_s = 600.0;
    println!("{}", c.local.model);
    let only = std::env::var("OMSI_AI_TEST_LANGUAGE").unwrap_or_default();
    for (language, _) in QUESTIONS.iter().filter(|q| q.0 == only) {
        let mut chatty = c.clone();
        chatty.passengers.interval_s = 10.0;
        let mut r = on_the_way(language, When::Driving);
        r.pace = Duration::from_millis(8);
        let mut d = Director::new(chatty, |t| t.into());
        println!("== {language}, among themselves");
        for (who, words, _) in r.go(&mut d, 600.0) {
            println!("  {who}: {words}");
        }
        println!("== {language}, worried");
        r.people.talk.went_past("Rathaus", r.people.time);
        r.people.delay = 900.0;
        r.bus.air.temp = Some(5.0);
        r.bus.speed = 0.0;
        for (who, words, to_driver) in r.go(&mut d, 200.0) {
            println!("  {who}, to the driver {to_driver}: {words}");
        }
    }
    for (language, _) in QUESTIONS.iter().filter(|q| q.0 == only) {
        println!("== {language}, at the driver");
        let words = ANSWERS.iter().find(|a| a.0 == *language).unwrap().1;
        for (k, words) in words.iter().enumerate() {
            let mut eager = c.clone();
            eager.passengers.interval_s = 10.0;
            let mut r = on_the_way(language, When::Driving);
            r.people.people.truncate(1);
            r.people.people[0].id = k as u32 * 7;
            r.take_seats();
            r.people.delay = 0.0;
            r.people.time_of_day += 60.0 * k as f64;
            r.pace = Duration::from_millis(25);
            let mut d = Director::new(eager, |t| t.into());
            let asked = (0..120).flat_map(|_| r.walk(&mut d, 0.5)).find(|l| l.2);
            println!("  {}", asked.map_or("(nothing)".into(), |l| l.1));
            r.people.driver_says(words);
            let after = (0..30).flat_map(|_| r.walk(&mut d, 0.5)).find(|l| l.2);
            let after = after.map_or("(nothing)".into(), |l| l.1);
            println!("      {words}\n      {after}");
        }
    }
    for when in [When::Driving, When::Missed, When::Shut, When::Outside] {
        for (language, questions) in QUESTIONS.iter().filter(|q| only.is_empty() || q.0 == only) {
            let mut r = on_the_way(language, when);
            let mut d = Director::new(c.clone(), |t| t.into());
            while d.stats(Lane::Passengers).is_none() {
                assert!(d.is_on(), "{:?}", d.take_failure());
                r.go(&mut d, 1.0);
            }
            println!("== {language}, {when:?}");
            for (who, words, to_driver) in r.go(&mut d, 40.0) {
                println!("  {who}, to the driver {to_driver}: {words}");
            }
            for q in *questions {
                assert!(r.people.driver_says(q), "nobody hears");
                let heard = (0..60).flat_map(|_| r.go(&mut d, 0.3)).find(|l| l.2);
                let answer = heard.as_ref().map(|l| &*l.1);
                println!("  {q}\n      {}", answer.unwrap_or("(nothing)"));
            }
        }
    }
}
