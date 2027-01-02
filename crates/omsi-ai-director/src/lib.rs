//! Asks the language models about the traffic and the passengers and hands their answers to the
//! simulation, which decides what becomes of them. Nothing here waits: a question is asked in
//! one step and its answer taken in a later one, or never.

mod drivers;
mod life;
mod riders;
mod script;

use glam::DVec3;
use omsi_ai::AiError;
use omsi_ai::config::Config;
use omsi_ai::engine::{Engine, Lane, Stats};
use omsi_sim::ai_traffic::TrafficSim;
use omsi_sim::people::PeopleSim;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

/// Gives a text back without its insults: unchanged when it has none.
pub type Decent = fn(&str) -> String;

/// So often (s) the director looks at the game.
const LOOK: f32 = 0.25;

/// What the director may look at and speak to in one step.
pub struct Scene<'a> {
    /// Seconds since the last step.
    pub dt: f32,
    pub traffic: Option<&'a mut TrafficSim>,
    pub people: Option<&'a mut PeopleSim>,
    /// Where the player's bus is.
    pub player: Option<DVec3>,
    /// The language of the game, as its settings name it (`de`, `zh-tw`, empty for English).
    pub language: &'a str,
    /// Whether the passengers' voices are heard: only then do they talk to each other.
    pub aloud: bool,
}

enum State {
    Off,
    Starting(Receiver<Result<Engine, AiError>>),
    On(Engine),
    Failed(AiError),
}

pub struct Director {
    config: Config,
    decent: Decent,
    state: State,
    wait: f32,
    time: f64,
    told: bool,
    drivers: drivers::Drivers,
    riders: riders::Riders,
}

impl Director {
    /// The director for `config`; its engine is made on a thread of its own.
    pub fn new(config: Config, decent: Decent) -> Director {
        let mut director = Self::with_state(config, decent, State::Off);
        let config = director.config.clone();
        if config.drives() || config.talks() {
            let (send, receive) = channel();
            let made = std::thread::Builder::new()
                .name("ai-start".into())
                .spawn(move || {
                    let _ = send.send(Engine::from_config(&config));
                });
            director.state = match made {
                Ok(_) => State::Starting(receive),
                Err(e) => State::Failed(AiError::Setup(e.to_string())),
            };
        }
        director
    }

    /// With an engine made by the caller (the tests).
    pub fn with_engine(config: Config, decent: Decent, engine: Engine) -> Director {
        Self::with_state(config, decent, State::On(engine))
    }

    fn with_state(config: Config, decent: Decent, state: State) -> Director {
        Director {
            config: config.clamped(),
            decent,
            state,
            wait: 0.0,
            time: 0.0,
            told: false,
            drivers: Default::default(),
            riders: Default::default(),
        }
    }

    pub fn is_on(&self) -> bool {
        matches!(self.state, State::Starting(_) | State::On(_))
    }

    /// Whether the passengers listen to what the driver says.
    pub fn listens(&self) -> bool {
        self.is_on() && self.config.talks()
    }

    /// Why the AI does not run although it should, told once.
    pub fn take_failure(&mut self) -> Option<&AiError> {
        match &self.state {
            State::Failed(e) if !self.told => {
                self.told = true;
                Some(e)
            }
            _ => None,
        }
    }

    pub fn stats(&self, lane: Lane) -> Option<Stats> {
        match &self.state {
            State::On(engine) => engine.stats(lane),
            _ => None,
        }
    }

    pub fn step(&mut self, scene: Scene) {
        if let State::Starting(made) = &self.state {
            match made.try_recv() {
                Ok(Ok(engine)) => self.state = State::On(engine),
                Ok(Err(e)) => self.fail(e),
                Err(TryRecvError::Disconnected) => {
                    self.fail(AiError::Setup("the AI could not be started".into()))
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        let listens = self.listens();
        let Scene {
            dt,
            traffic,
            people,
            player,
            language,
            aloud,
        } = scene;
        let people = people.map(|p| {
            self.riders
                .set_up(p, (listens, aloud), &self.config.passengers);
            p
        });
        let State::On(engine) = &self.state else {
            return;
        };
        self.time += dt.max(0.0) as f64;
        self.wait -= dt.max(0.0);
        if self.wait > 0.0 {
            return;
        }
        self.wait = LOOK;
        if let (Some(traffic), true) = (traffic, self.config.drives()) {
            (self.drivers).step(engine, &self.config, traffic, player, self.time);
        }
        if let (Some(people), true) = (people, listens) {
            let now = (self.time, self.decent);
            (self.riders).step(engine, &self.config, people, language, now);
        }
    }

    fn fail(&mut self, e: AiError) {
        log::warn!("AI: off for this session: {e}");
        self.state = State::Failed(e);
    }
}
