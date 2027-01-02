use crate::config::Config;
use crate::provider::{self, Provider, Request};
use crate::{AiError, schema};
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

const QUEUE: usize = 16;
const TROUBLE_LIMIT: u32 = 6;
const FIRST_PAUSE: Duration = Duration::from_secs(15);
const LONGEST_PAUSE: Duration = Duration::from_secs(300);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lane {
    Vehicles,
    Passengers,
}

/// What a lane has done so far.
#[derive(Clone, Debug, Default)]
pub struct Stats {
    pub answered: u64,
    pub failed: u64,
    pub dropped: u64,
    pub tokens_in: u64,
    pub tokens_out: u64,
    pub last_time: Duration,
    pub last_error: Option<AiError>,
}

struct Slot {
    answer: Mutex<Option<Result<Value, AiError>>>,
    wanted: AtomicBool,
}

/// A question under way. Dropping it withdraws the question.
pub struct Ticket(Arc<Slot>);

impl Ticket {
    /// The answer once it is there; never waits.
    pub fn poll(&self) -> Option<Result<Value, AiError>> {
        locked(&self.0.answer).take()
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        self.0.wanted.store(false, Ordering::Relaxed);
    }
}

struct Job {
    priority: u8,
    order: u64,
    expires: Instant,
    request: Request,
    slot: Arc<Slot>,
}

impl Job {
    fn end(self, answer: Result<Value, AiError>) {
        *locked(&self.slot.answer) = Some(answer);
    }

    fn rank(&self) -> (u8, std::cmp::Reverse<u64>) {
        (self.priority, std::cmp::Reverse(self.order))
    }
}

#[derive(Default)]
struct Queue {
    jobs: Vec<Job>,
    order: u64,
    trouble: u32,
    pauses: u32,
    paused_until: Option<Instant>,
    stats: Stats,
}

impl Queue {
    fn pause(&self) -> Option<Duration> {
        self.paused_until?.checked_duration_since(Instant::now())
    }

    fn succeeded(&mut self) {
        (self.trouble, self.pauses, self.paused_until) = (0, 0, None);
    }

    /// Counts a failure and, when they pile up, leaves the service alone for a while.
    fn failed(&mut self, error: &AiError) {
        self.trouble += if error.is_outage() { 2 } else { 1 };
        let wait = match error {
            AiError::RateLimited(wait) => Some(wait.unwrap_or(FIRST_PAUSE).max(FIRST_PAUSE)),
            AiError::Setup(_) | AiError::Auth | AiError::NotFound => Some(LONGEST_PAUSE),
            _ if self.trouble >= TROUBLE_LIMIT => Some(FIRST_PAUSE * 2u32.pow(self.pauses.min(5))),
            _ => None,
        };
        if let Some(wait) = wait {
            self.pauses += 1;
            self.paused_until = Some(Instant::now() + wait.min(LONGEST_PAUSE));
            for job in self.jobs.drain(..) {
                job.end(Err(AiError::Busy));
            }
        }
    }
}

struct LaneState {
    provider: Arc<dyn Provider>,
    queue: Mutex<Queue>,
    wake: Condvar,
}

/// Asks the models on threads of its own, so that the game never waits for an answer.
pub struct Engine {
    vehicles: Option<Arc<LaneState>>,
    passengers: Option<Arc<LaneState>>,
    stop: Arc<AtomicBool>,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Engine {
    /// The engine for `config`. May ask the system for a key, so not on the game's thread.
    pub fn from_config(config: &Config) -> Result<Engine, AiError> {
        let (v, p) = (&config.vehicles, &config.passengers);
        let cars = config
            .drives()
            .then(|| (config.model_for(&v.model), v.max_requests));
        let people = config
            .talks()
            .then(|| (config.model_for(&p.model), p.max_requests));
        let make = |(model, slots): (&str, u32)| provider::from_config(config, model, slots);
        let (cars_ask, people_ask) = match (cars, people) {
            (Some(c), Some(p)) if c.0 == p.0 => {
                let shared = make((c.0, c.1 + p.1))?;
                (Some(shared.clone()), Some(shared))
            }
            _ => (cars.map(make).transpose()?, people.map(make).transpose()?),
        };
        Ok(Engine::new(
            cars_ask.map(|a| (a, v.max_requests)),
            people_ask.map(|a| (a, p.max_requests)),
        ))
    }

    pub fn new(
        vehicles: Option<(Arc<dyn Provider>, u32)>,
        passengers: Option<(Arc<dyn Provider>, u32)>,
    ) -> Engine {
        let stop = Arc::new(AtomicBool::new(false));
        let lane = |(provider, workers): (Arc<dyn Provider>, u32)| {
            let state = Arc::new(LaneState {
                provider,
                queue: Mutex::default(),
                wake: Condvar::new(),
            });
            for _ in 0..workers.clamp(1, 8) {
                let (state, stop) = (state.clone(), stop.clone());
                let worker = std::thread::Builder::new()
                    .name("ai-request".into())
                    .spawn(move || work(&state, &stop));
                if let Err(e) = worker {
                    log::warn!("AI: no thread for requests: {e}");
                }
            }
            state
        };
        Engine {
            vehicles: vehicles.map(lane),
            passengers: passengers.map(lane),
            stop,
        }
    }

    fn lane(&self, lane: Lane) -> Option<&Arc<LaneState>> {
        match lane {
            Lane::Vehicles => self.vehicles.as_ref(),
            Lane::Passengers => self.passengers.as_ref(),
        }
    }

    /// Asks `request`; an answer that would come later than `useful` is not worth a call.
    pub fn ask(
        &self,
        lane: Lane,
        priority: u8,
        useful: Duration,
        request: Request,
    ) -> Result<Ticket, AiError> {
        let state = self
            .lane(lane)
            .ok_or_else(|| AiError::Setup("this part of the AI is off".into()))?;
        let mut queue = locked(&state.queue);
        if queue.pause().is_some() {
            return Err(AiError::Busy);
        }
        queue.jobs.retain(|j| j.slot.wanted.load(Ordering::Relaxed));
        if queue.jobs.len() >= QUEUE {
            let last = (0..queue.jobs.len())
                .min_by_key(|i| queue.jobs[*i].rank())
                .filter(|i| queue.jobs[*i].priority < priority)
                .ok_or(AiError::Busy)?;
            queue.stats.dropped += 1;
            queue.jobs.swap_remove(last).end(Err(AiError::Busy));
        }
        queue.order += 1;
        let slot = Arc::new(Slot {
            answer: Mutex::new(None),
            wanted: AtomicBool::new(true),
        });
        let job = Job {
            priority,
            order: queue.order,
            expires: Instant::now() + useful,
            request,
            slot: slot.clone(),
        };
        queue.jobs.push(job);
        state.wake.notify_one();
        Ok(Ticket(slot))
    }

    pub fn stats(&self, lane: Lane) -> Option<Stats> {
        self.lane(lane).map(|l| locked(&l.queue).stats.clone())
    }

    /// How long the service is left alone after failures, if it is.
    pub fn pause(&self, lane: Lane) -> Option<Duration> {
        locked(&self.lane(lane)?.queue).pause()
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        for lane in [&self.vehicles, &self.passengers].into_iter().flatten() {
            locked(&lane.queue).jobs.clear();
            lane.wake.notify_all();
        }
        let providers: Vec<_> = [&self.vehicles, &self.passengers]
            .into_iter()
            .flatten()
            .map(|l| l.provider.clone())
            .collect();
        let end = move || providers.iter().for_each(|p| p.stop());
        if let Err(e) = std::thread::Builder::new().spawn(end) {
            log::warn!("AI: the engine could not be ended: {e}");
        }
    }
}

fn next(state: &LaneState, stop: &AtomicBool) -> Option<Job> {
    let mut queue = locked(&state.queue);
    loop {
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        let first = (0..queue.jobs.len()).max_by_key(|i| queue.jobs[*i].rank());
        let Some(first) = first else {
            queue = state
                .wake
                .wait(queue)
                .unwrap_or_else(PoisonError::into_inner);
            continue;
        };
        let job = queue.jobs.swap_remove(first);
        if !job.slot.wanted.load(Ordering::Relaxed) {
            continue;
        }
        if Instant::now() > job.expires {
            queue.stats.dropped += 1;
            job.end(Err(AiError::Timeout));
            continue;
        }
        return Some(job);
    }
}

fn work(state: &LaneState, stop: &AtomicBool) {
    while let Some(job) = next(state, stop) {
        let since = Instant::now();
        let reply = state.provider.complete(&job.request);
        let mut queue = locked(&state.queue);
        queue.stats.last_time = since.elapsed();
        let answer = reply.and_then(|reply| {
            queue.stats.tokens_in += reply.tokens_in;
            queue.stats.tokens_out += reply.tokens_out;
            schema::parse(&reply.text, &job.request.schema)
        });
        match &answer {
            Ok(_) => {
                queue.stats.answered += 1;
                queue.succeeded();
            }
            Err(AiError::Cancelled) => {}
            Err(e) => {
                if queue.stats.last_error.as_ref() != Some(e) {
                    log::warn!("AI: {e}");
                }
                queue.stats.failed += 1;
                queue.stats.last_error = Some(e.clone());
                queue.failed(e);
            }
        }
        drop(queue);
        job.end(answer);
    }
}
