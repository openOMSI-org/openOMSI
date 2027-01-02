use omsi_ai::engine::{Engine, Lane, Ticket};
use omsi_ai::provider::{Provider, Reply, Request};
use omsi_ai::{AiError, config};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

type Say = dyn Fn(&Request) -> Result<String, AiError> + Send + Sync;

struct Fake {
    say: Box<Say>,
    now: AtomicUsize,
    most: AtomicUsize,
    asked: Mutex<Vec<String>>,
}

fn fake(say: impl Fn(&Request) -> Result<String, AiError> + Send + Sync + 'static) -> Arc<Fake> {
    Arc::new(Fake {
        say: Box::new(say),
        now: AtomicUsize::new(0),
        most: AtomicUsize::new(0),
        asked: Mutex::default(),
    })
}

impl Provider for Fake {
    fn complete(&self, request: &Request) -> Result<Reply, AiError> {
        let now = self.now.fetch_add(1, Ordering::SeqCst) + 1;
        self.most.fetch_max(now, Ordering::SeqCst);
        self.asked.lock().unwrap().push(request.user.clone());
        let text = (self.say)(request);
        self.now.fetch_sub(1, Ordering::SeqCst);
        Ok(Reply {
            text: text?,
            ..Reply::default()
        })
    }

    fn models(&self) -> Result<Vec<String>, AiError> {
        Ok(Vec::new())
    }
}

fn request(user: &str) -> Request {
    Request {
        system: String::new(),
        before: Vec::new(),
        user: user.into(),
        schema_name: "n",
        schema: Arc::new(json!({
            "type": "object",
            "properties": {"n": {"type": "integer", "minimum": 0, "maximum": 9}},
            "required": ["n"],
            "additionalProperties": false,
        })),
        max_tokens: 10,
        temperature: 0.0,
        timeout: Duration::from_secs(5),
    }
}

const SOON: Duration = Duration::from_secs(10);

fn ask(engine: &Engine, priority: u8, user: &str) -> Result<Ticket, AiError> {
    engine.ask(Lane::Vehicles, priority, SOON, request(user))
}

fn wait(ticket: &Ticket) -> Result<Value, AiError> {
    let since = Instant::now();
    loop {
        if let Some(answer) = ticket.poll() {
            return answer;
        }
        assert!(since.elapsed() < Duration::from_secs(10), "no answer");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn asking_never_waits_and_the_limit_of_requests_holds() {
    let slow = fake(|_| {
        std::thread::sleep(Duration::from_millis(60));
        Ok(r#"{"n":1}"#.into())
    });
    let engine = Engine::new(Some((slow.clone(), 3)), None);
    let since = Instant::now();
    let tickets: Vec<_> = (0..12)
        .map(|i| ask(&engine, 1, &i.to_string()).unwrap())
        .collect();
    assert!(since.elapsed() < Duration::from_millis(50));
    for t in &tickets {
        assert_eq!(wait(t).unwrap()["n"], 1);
    }
    assert_eq!(slow.most.load(Ordering::SeqCst), 3);
    assert_eq!(engine.stats(Lane::Vehicles).unwrap().answered, 12);
    assert!(engine.stats(Lane::Passengers).is_none());
}

#[test]
fn answers_outside_the_schema_are_refused() {
    for bad in [
        "brake!",
        r#"{"n":"1"}"#,
        r#"{"n":12}"#,
        r#"{"n":1.5}"#,
        "{}",
        r#"{"n":1,"run":"rm"}"#,
        "[1]",
    ] {
        let engine = Engine::new(Some((fake(move |_| Ok(bad.into())), 1)), None);
        let got = wait(&ask(&engine, 1, "x").unwrap());
        assert!(matches!(got, Err(AiError::Invalid(_))), "{bad}: {got:?}");
    }
    let engine = Engine::new(
        Some((fake(|_| Ok("```json\n{\"n\":2}\n```".into())), 1)),
        None,
    );
    assert_eq!(wait(&ask(&engine, 1, "x").unwrap()).unwrap()["n"], 2);
}

#[test]
fn urgent_questions_go_first_and_withdrawn_ones_are_not_asked() {
    let model = fake(|r| {
        if r.user == "first" {
            std::thread::sleep(Duration::from_millis(150));
        }
        Ok(r#"{"n":0}"#.into())
    });
    let engine = Engine::new(Some((model.clone(), 1)), None);
    let first = ask(&engine, 1, "first").unwrap();
    std::thread::sleep(Duration::from_millis(40));
    let calm = ask(&engine, 1, "calm").unwrap();
    drop(ask(&engine, 9, "withdrawn").unwrap());
    let urgent = ask(&engine, 5, "urgent").unwrap();
    for t in [&first, &urgent, &calm] {
        wait(t).unwrap();
    }
    assert_eq!(*model.asked.lock().unwrap(), ["first", "urgent", "calm"]);
}

#[test]
fn a_full_queue_gives_way_only_to_something_more_urgent() {
    let model = fake(|_| {
        std::thread::sleep(Duration::from_millis(200));
        Ok(r#"{"n":0}"#.into())
    });
    let engine = Engine::new(Some((model, 1)), None);
    let _running = ask(&engine, 1, "running").unwrap();
    std::thread::sleep(Duration::from_millis(40));
    let waiting: Vec<_> = (0..16)
        .map(|i| ask(&engine, 1, &i.to_string()).unwrap())
        .collect();
    assert_eq!(ask(&engine, 1, "more").err(), Some(AiError::Busy));
    let _urgent = ask(&engine, 2, "urgent").unwrap();
    assert_eq!(waiting[15].poll(), Some(Err(AiError::Busy)));
    assert_eq!(engine.stats(Lane::Vehicles).unwrap().dropped, 1);
}

#[test]
fn a_service_that_keeps_failing_is_left_alone() {
    let model = fake(|_| Err(AiError::Unreachable));
    let engine = Engine::new(Some((model.clone(), 1)), None);
    for _ in 0..3 {
        assert_eq!(
            wait(&ask(&engine, 1, "x").unwrap()),
            Err(AiError::Unreachable)
        );
    }
    assert_eq!(ask(&engine, 1, "x").err(), Some(AiError::Busy));
    assert!(engine.pause(Lane::Vehicles).unwrap() > Duration::from_secs(10));
    assert_eq!(model.asked.lock().unwrap().len(), 3);

    let engine = Engine::new(Some((fake(|_| Err(AiError::Auth)), 1)), None);
    assert_eq!(wait(&ask(&engine, 1, "x").unwrap()), Err(AiError::Auth));
    assert!(engine.pause(Lane::Vehicles).unwrap() > Duration::from_secs(200));
}

#[test]
fn an_answer_that_would_come_too_late_is_not_asked_for() {
    let model = fake(|_| {
        std::thread::sleep(Duration::from_millis(120));
        Ok(r#"{"n":0}"#.into())
    });
    let engine = Engine::new(Some((model.clone(), 1)), None);
    let _running = ask(&engine, 1, "running").unwrap();
    std::thread::sleep(Duration::from_millis(30));
    let late = engine
        .ask(
            Lane::Vehicles,
            1,
            Duration::from_millis(20),
            request("late"),
        )
        .unwrap();
    assert_eq!(wait(&late), Err(AiError::Timeout));
    assert_eq!(*model.asked.lock().unwrap(), ["running"]);
}

#[test]
fn ending_the_engine_does_not_wait_for_a_request() {
    let model = fake(|_| {
        std::thread::sleep(Duration::from_secs(2));
        Ok(r#"{"n":0}"#.into())
    });
    let engine = Engine::new(Some((model, 1)), None);
    let _ticket = ask(&engine, 1, "x").unwrap();
    std::thread::sleep(Duration::from_millis(30));
    let since = Instant::now();
    drop(engine);
    assert!(since.elapsed() < Duration::from_millis(200));
}

#[test]
fn settings_are_kept_without_a_key_and_out_of_range_values_are_mended() {
    let dir = std::env::temp_dir().join(format!("omsi-ai-config-{}", std::process::id()));
    let path = dir.join(config::FILE);
    assert_eq!(config::Config::load_from(&path), config::Config::default());
    assert!(!config::Config::default().enabled);
    let mut chosen = config::Config {
        enabled: true,
        source: config::Source::External,
        ..config::Config::default()
    };
    chosen.external.model = "one".into();
    chosen.passengers.model = "two".into();
    chosen.vehicles.max_requests = 500;
    chosen.vehicles.interval_s = f32::INFINITY;
    chosen.save_to(&path).unwrap();
    let back = config::Config::load_from(&path);
    assert_eq!(back.vehicles.max_requests, 8);
    assert_eq!(back.vehicles.interval_s, 4.0);
    assert_eq!(back.model_for(&back.vehicles.model), "one");
    assert_eq!(back.model_for(&back.passengers.model), "two");
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(!text.to_lowercase().contains("key"));
    std::fs::write(&path, "{ broken").unwrap();
    assert!(!config::Config::load_from(&path).enabled);
    std::fs::remove_dir_all(dir).unwrap();
}
