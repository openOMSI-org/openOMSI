//! Traffic light programs: the cycle clock, its stops and jumps, and the aspects it shows.

use omsi_scenery::{AskerKind, LightAskers, SceneryObject, TrafficLight, TrafficLightTime};

/// The vehicle that asks a light, for lights that not everybody may ask (`LightAskers`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Asker {
    pub bus: bool,
    pub player: bool,
    /// A train, not a tram: a level crossing stays shut for as long as it asks.
    pub train: bool,
    /// How late it is on its timetable trip (s, below 0 early); None on no trip.
    pub late: Option<f32>,
}

impl Asker {
    /// A player's vehicle on no trip.
    pub const PLAYER: Asker = Asker {
        bus: true,
        player: true,
        train: false,
        late: None,
    };

    /// Vehicle `v`: a bus by its `[ai_veh_type]` or by what it does (`bus`), a player's or
    /// not, on the trip its scripts are told of.
    pub fn of(v: &crate::VehicleInstance, bus: bool, player: bool) -> Asker {
        Asker {
            bus: bus || v.ty.def.ai_veh_type == 2,
            player,
            train: crate::ai_traffic::model::is_train(&v.ty.def)
                && !crate::ai_traffic::model::is_tram(&v.ty.def),
            late: (v.host.schedule_active > 0.5).then_some(v.host.tt_delay),
        }
    }

    /// Does a light with the rule `rule` hear it?
    pub fn heard_by(&self, rule: &LightAskers) -> bool {
        let who = match rule.who {
            AskerKind::Any => true,
            AskerKind::Bus => self.bus,
            AskerKind::Scheduled => self.late.is_some(),
            AskerKind::Player => self.player,
        };
        let late_enough = |least: f32| self.late.is_some_and(|late| late >= least);
        who && rule.min_delay.is_none_or(late_enough)
    }
}

/// A `[traffic_light_stop]` / `[traffic_light_jump]` of a light program (`TAmpelStop`:
/// ampel, time, jumptime, ifAnf). When the cycle clock reaches `time` and the condition
/// holds, the clock waits there (stop) or continues at `jump_to` (jump). With `if_request`
/// set the condition is "nobody is asking at `light`": the stock railway crossings keep the
/// road green at 1 s until a train approaches, the bus loop of Heerstraße skips its bus
/// phase when no bus is waiting, the depot gates jump over their phases when nothing comes.
/// Without it the condition is "somebody is asking": a gate stays green while buses keep
/// coming, a barrier stays closed while the train is still there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LightStop {
    pub light: usize,
    pub time: f32,
    pub if_request: bool,
    pub jump_to: Option<f32>,
}

/// How far before its stop line a vehicle asks a light for green when the program gives no
/// `[approachdist]` (m). Omsi.exe's `.sco` reader (0x7b4214) starts every `[traffic_light]`
/// with an approach distance of 10 m, and its path search (0x716970) asks the light only
/// once the path start is nearer than that; a default of 50 m had a demand light turn for
/// a car four seconds before it came to the line.
pub const DEFAULT_APPROACH: f32 = 10.0;

/// How far ahead (m) the path search of a vehicle the player drives runs (Omsi.exe 0x7e2574
/// calls the search 0x716970 with 500 m): the lights on the rails it finds are asked.
pub const PLAYER_SEARCH_RANGE: f32 = 500.0;

/// A vehicle waiting with its front within this of the stop line (m) asks its light, the
/// `[approachdist]` notwithstanding (with 0 a car half a metre short never asked).
pub const WAITING_AT_LINE: f32 = 3.0;

/// How far before its stop the clock rests (s): close enough to keep the phase that ends
/// there, and inside the wire's 0.05 s step so a client can be sent the same phase.
const HOLD_MARGIN: f64 = 1e-5;

fn decision_distance(at: f32, time: f64, cycle: f64) -> (f64, bool) {
    let raw = (f64::from(at) - time).rem_euclid(cycle);
    let wrapped = raw > cycle - 1e-6;
    (if wrapped { 0.0 } else { raw }, wrapped)
}

/// The `TrafficLightPhase` of an object no crossing light drives: a signal without a
/// `[varparent]`, one whose crossing has no program, any other scripted object. Omsi.exe
/// binds every placed object's `TrafficLightPhase` and `TrafficLightApproach` to a light
/// of its parent crossing ("RefreshAmpelParenting", 0x77d460) and, failing that, to a
/// shared dummy variable in .bss (0x8619a4), which reads 0: red, not "no light".
pub const UNLINKED_PHASE: i32 = 0;

/// A whole light program: the lights, the cycle, their request distances and the stop and
/// jump points. Held apart from the clock so that a crossing can keep more than one of them
/// and change over at a time of day.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LightProgram {
    pub lights: Vec<Vec<(i32, f32)>>,
    pub cycle: f32,
    pub approach: Vec<Option<f32>>,
    /// Whose requests each light hears (a light past the end hears everybody).
    pub askers: Vec<LightAskers>,
    pub stops: Vec<LightStop>,
}

impl LightProgram {
    /// From the `[traffic_light]` program of a crossing object: (per light: phases as
    /// (state, seconds), `[approachdist]`), the `[traffic_lights_group]` cycle, the stop and
    /// jump points.
    pub fn from_parts(
        lights: Vec<(Vec<(i32, f32)>, Option<f32>)>,
        cycle: Option<f32>,
        stops: &[[f32; 3]],
        jumps: &[[f32; 4]],
    ) -> LightProgram {
        let approach = lights.iter().map(|l| l.1).collect();
        let mut p = LightProgram {
            lights: lights.into_iter().map(|l| l.0).collect(),
            cycle: cycle.unwrap_or(0.0),
            approach,
            askers: Vec::new(),
            stops: Vec::new(),
        };
        // A point names its light by number. Omsi.exe (0x687ffc, building the crossing's
        // program) takes light 0 for a number below 0 or past the last light: a point on a
        // light the crossing does not have waits for that light's requests, which never came,
        // and a stop "until somebody asks" held its crossing for good.
        let count = p.lights.len();
        let light = |n: f32| {
            let i = n.max(0.0) as usize;
            if i < count { i } else { 0 }
        };
        for s in stops {
            p.stops.push(LightStop {
                light: light(s[0]),
                time: s[1],
                if_request: s[2] > 0.5,
                jump_to: None,
            });
        }
        for j in jumps {
            p.stops.push(LightStop {
                light: light(j[0]),
                time: j[1],
                if_request: j[2] > 0.5,
                jump_to: Some(j[3]),
            });
        }
        p
    }
}

/// A `[traffic_light_time]` program of a crossing (openOMSI's own line in the .sco): the
/// program run from `from` to `to`, seconds of the day. Covers the rush hour with the
/// longer greens of one program and the night with another (a flashing yellow is a program
/// whose phases are 9), and - unlike a `[traffic_light_jump]` - needs no stop for it.
#[derive(Debug, Clone, PartialEq)]
pub struct TimedProgram {
    pub from: f64,
    pub to: f64,
    pub program: LightProgram,
}

impl TimedProgram {
    /// Whether the time of day `day` (s) falls in this window; a `to` below `from` runs
    /// across midnight (22:00 until 05:00).
    pub fn holds(&self, day: f64) -> bool {
        let day = day.rem_euclid(86_400.0);
        if self.from <= self.to {
            day >= self.from && day < self.to
        } else {
            day >= self.from || day < self.to
        }
    }
}

/// Traffic light program of a crossing object instance (`TAmpelGroup`): its lights'
/// phases and one cycle clock that runs on game time. The clock is state, not a function
/// of the time of day, because the program may wait at a stop point or jump.
#[derive(Debug, Clone)]
pub struct TrafficLightController {
    /// Per light: phases (state, duration).
    pub lights: Vec<Vec<(i32, f32)>>,
    /// Cycle length (`[traffic_lights_group]`); 0 = the longest light's phases.
    pub cycle: f32,
    pub offset: f32,
    /// `[approachdist]` per light.
    pub approach: Vec<Option<f32>>,
    /// Whose requests each light hears (`LightProgram::askers`).
    pub askers: Vec<LightAskers>,
    pub stops: Vec<LightStop>,
    /// Position in the cycle (s).
    pub time: f64,
    /// Per light: a vehicle (or a pedestrian) is asking for it this frame.
    pub request: Vec<bool>,
    /// The lights a train is asking for this frame.
    pub trains: Vec<usize>,
    /// The clock waits at a stop point.
    pub held: bool,
    /// Per light: game seconds its current red has shown, counted from the frame it came
    /// on (0 while another aspect shows). The cycle clock cannot date a red: it stops at a
    /// stop point and skips at a jump while the lamps stay red. None until the light is
    /// first seen (and after a change of program): then the clock dates it once.
    red_age: Vec<Option<f64>>,
    /// Points already let past at this instant. Remember all of them so coincident
    /// inactive points cannot keep making one another eligible again.
    passed: Vec<usize>,
    /// A short backwards jump has replayed its stretch once. Do not take it again before
    /// the clock has moved past its source time.
    rewound: Option<usize>,
    started: bool,
    /// The file's own program: run at every time of day no window below holds.
    pub base: LightProgram,
    /// `[traffic_light_time]` windows, in file order; the first one that holds is run.
    pub times: Vec<TimedProgram>,
    /// The window the clock currently runs (`None`: the file's own program).
    pub running: Option<usize>,
    /// Client in LAN play: seconds since the host last told where this program stands
    /// (`None`: it never has).
    pub told: Option<f32>,
}

impl TrafficLightController {
    pub fn new(lights: Vec<Vec<(i32, f32)>>, cycle: f32) -> TrafficLightController {
        let n = lights.len();
        let base = LightProgram {
            lights: lights.clone(),
            cycle,
            approach: vec![None; n],
            askers: Vec::new(),
            stops: Vec::new(),
        };
        TrafficLightController {
            lights,
            cycle,
            offset: 0.0,
            approach: vec![None; n],
            askers: Vec::new(),
            stops: Vec::new(),
            time: 0.0,
            request: vec![false; n],
            trains: Vec::new(),
            held: false,
            red_age: vec![None; n],
            passed: Vec::new(),
            rewound: None,
            started: false,
            base,
            times: Vec::new(),
            running: None,
            told: None,
        }
    }

    /// The program(s) of a crossing's object file: its lights and who may ask them, the stop
    /// and jump points and the `[traffic_light_time]` programs of the other times of day.
    pub fn of_object(def: &SceneryObject) -> TrafficLightController {
        fn parts(lights: &[TrafficLight]) -> Vec<(Vec<(i32, f32)>, Option<f32>)> {
            let of = |l: &TrafficLight| {
                let phases = l.phases.iter().map(|p| (p.state, p.duration));
                (phases.collect(), l.approach_dist)
            };
            lights.iter().map(of).collect()
        }
        let mut c = TrafficLightController::from_program(
            parts(&def.traffic_lights),
            def.traffic_lights_group,
            &def.traffic_light_stop,
            &def.traffic_light_jump,
        );
        c.set_askers(def.traffic_lights.iter().map(|l| l.askers).collect());
        if !def.traffic_light_times.is_empty() {
            let timed = |t: &TrafficLightTime| {
                let mut program =
                    LightProgram::from_parts(parts(&t.lights), t.group, &t.stop, &t.jump);
                program.askers = t.lights.iter().map(|l| l.askers).collect();
                TimedProgram {
                    from: f64::from(t.from),
                    to: f64::from(t.to),
                    program,
                }
            };
            c.set_time_programs(def.traffic_light_times.iter().map(timed).collect());
        }
        c
    }

    /// From the `[traffic_light]` program of a crossing object: (per light: name, phases
    /// as (state, seconds), `[approachdist]`), the cycle, the stop and jump points.
    pub fn from_program(
        lights: Vec<(Vec<(i32, f32)>, Option<f32>)>,
        cycle: Option<f32>,
        stops: &[[f32; 3]],
        jumps: &[[f32; 4]],
    ) -> TrafficLightController {
        let program = LightProgram::from_parts(lights, cycle, stops, jumps);
        let mut c = TrafficLightController::new(program.lights.clone(), program.cycle);
        c.base = program;
        c.take_program();
        c
    }

    /// Whose requests the lights of the file's own program hear.
    pub fn set_askers(&mut self, askers: Vec<LightAskers>) {
        self.askers = askers.clone();
        self.base.askers = askers;
    }

    /// `who` asks light `i`, which takes it unless its rule leaves that vehicle out.
    pub fn ask(&mut self, i: usize, who: &Asker) {
        let heard = self.askers.get(i).is_none_or(|rule| who.heard_by(rule));
        if let Some(r) = self.request.get_mut(i).filter(|_| heard) {
            *r = true;
            if who.train && !self.trains.contains(&i) {
                self.trains.push(i);
            }
        }
    }

    /// Take the program `self.base` holds as the one to run now.
    fn take_program(&mut self) {
        let p = self.base.clone();
        self.lights = p.lights;
        self.cycle = p.cycle;
        self.approach = p.approach;
        self.askers = p.askers;
        self.stops = p.stops;
        self.request = vec![false; self.lights.len()];
        self.passed.clear();
        self.rewound = None;
        self.held = false;
        self.red_age = vec![None; self.lights.len()];
    }

    /// Give the crossing the `[traffic_light_time]` programs of its file (in file order).
    pub fn set_time_programs(&mut self, times: Vec<TimedProgram>) {
        self.times = times;
        self.running = None;
    }

    /// Run the program the time of day `day` (s) calls for: `true` when the crossing changed
    /// over. The clock is seeded from the time of day, as `start` does, so two crossings with
    /// the same cycle length keep in step through the change; a file with no window never
    /// changes over and behaves as before.
    pub fn select_time_program(&mut self, day: f64) -> bool {
        let want = self.times.iter().position(|t| t.holds(day));
        if want == self.running {
            return false;
        }
        self.running = want;
        let program = match want {
            Some(i) => self.times[i].program.clone(),
            None => self.base.clone(),
        };
        self.lights = program.lights;
        self.cycle = program.cycle;
        self.approach = program.approach;
        self.askers = program.askers;
        self.stops = program.stops;
        self.request = vec![false; self.lights.len()];
        self.passed.clear();
        self.rewound = None;
        self.held = false;
        // (the new program's reds are dated by its own clock, not by the old program's)
        self.red_age = vec![None; self.lights.len()];
        self.time = (day + self.offset as f64).rem_euclid(self.cycle_len());
        self.started = true;
        true
    }

    /// Length of the cycle in seconds.
    pub fn cycle_len(&self) -> f64 {
        if self.cycle > 0.0 {
            return self.cycle as f64;
        }
        self.lights
            .iter()
            .map(|p| p.iter().map(|x| x.1).sum::<f32>())
            .fold(0.0f32, f32::max)
            .max(1.0) as f64
    }

    /// Set the clock from the time of day (s) the first time the program runs: crossings
    /// with the same cycle length then run in step, as a coordinated street would.
    pub fn start(&mut self, day_time: f64) {
        if !self.started {
            self.time = (day_time + self.offset as f64).rem_euclid(self.cycle_len());
            self.started = true;
        }
    }

    /// Request distance of light `i` (m).
    pub fn approach_dist(&self, i: usize) -> f32 {
        self.approach
            .get(i)
            .copied()
            .flatten()
            .unwrap_or(DEFAULT_APPROACH)
    }

    /// Whether light `i` is asked by a vehicle `gap` m before its stop line (below 0: over
    /// it) going `speed` m/s, the light's path found by the vehicle's path search. Omsi.exe's
    /// search (0x716970) marks a path's light asked when the path starts nearer than the
    /// light's `[approachdist]`, or whatever the distance when the path is a rail one
    /// (`[path]` type 2, `rail`): a level crossing's or a signal's track light is asked as
    /// far ahead as the search runs (`ai_search_range`, 1500 m for a train), its own
    /// distance notwithstanding. Whoever waits at the line asks.
    pub fn is_asked_by(&self, i: usize, gap: f32, speed: f32, rail: bool) -> bool {
        if speed.abs() < 0.5 && gap <= WAITING_AT_LINE {
            return true;
        }
        rail || gap < self.approach_dist(i)
    }

    /// Whether a stop or jump point's condition holds for this frame's requests.
    fn stop_active(&self, p: &LightStop) -> bool {
        let asked = if p.if_request {
            self.stops.iter().any(|q| {
                q.if_request
                    && q.time == p.time
                    && q.jump_to == p.jump_to
                    && self.request.get(q.light).copied().unwrap_or(false)
            })
        } else {
            self.request.get(p.light).copied().unwrap_or(false)
        };
        if p.if_request { !asked } else { asked }
    }

    /// The instant a stop may hold at: `at`, or `p.time` when `at` is in a red-yellow changeover; `None` when the stop itself is in one.
    fn hold_instant(&self, p: &LightStop, at: f64, cycle: f64) -> Option<f64> {
        let stop = p.time as f64;
        if self.in_changeover_at(stop) {
            // (Brixton Road's stop inside red-and-yellow would freeze the junction)
            None
        } else if self.in_changeover_at(at) {
            // The stop's own time must be ahead: never rewind to it after the clock passed.
            ((stop - at).rem_euclid(cycle) < 1e-4).then_some(stop)
        } else {
            Some(at)
        }
    }

    /// Some light shows red-and-yellow at `x` and has a green later: the program is
    /// changing over to green.
    fn in_changeover_at(&self, x: f64) -> bool {
        (0..self.lights.len()).any(|i| {
            Self::aspect(self.state_at(i, x)) == Aspect::RedYellow
                && self.lights[i]
                    .iter()
                    .any(|&(s, _)| matches!(Self::aspect(s), Aspect::Green | Aspect::GreenYellow))
        })
    }

    /// Do not round a conditional program's clock forward on the wire.
    pub(crate) fn mirror_snapshot_time(&self) -> f64 {
        if self.stops.is_empty() || self.held {
            self.time
        } else {
            // LightState uses 50 ms steps. The encoder rounds unheld clocks to nearest.
            (self.time / 0.05).floor() * 0.05
        }
    }

    /// Predict only the linear part of the host's clock. A client cannot decide
    /// whether a requested stop or jump is taken, even when it knows the program.
    pub(crate) fn advance_mirror_clock(&mut self, elapsed: f64) {
        if self.held || !elapsed.is_finite() || elapsed <= 0.0 {
            return;
        }
        let cycle = self.cycle_len();
        let mut step = elapsed;
        for point in &self.stops {
            let (distance, _) = decision_distance(point.time, self.time, cycle);
            step = step.min((distance - HOLD_MARGIN).max(0.0));
            if step == 0.0 {
                return;
            }
        }
        self.time = (self.time + step).rem_euclid(cycle);
    }

    /// Run the cycle clock on by `dt` seconds of game time, honouring the stop and jump
    /// points with this frame's requests (`request`, set by the caller before).
    pub fn advance(&mut self, dt: f32) {
        // Date each red by game time: a light showing another aspect before the step starts
        // its next red at 0, and a red adds the whole step, held or jumped over alike.
        self.red_age.resize(self.lights.len(), None);
        for i in 0..self.lights.len() {
            if Self::aspect(self.state(i)) != Aspect::Red {
                self.red_age[i] = Some(0.0);
            }
        }
        self.advance_clock(dt);
        let step = f64::from(dt.max(0.0));
        for i in 0..self.lights.len() {
            self.red_age[i] = if Self::aspect(self.state(i)) != Aspect::Red {
                Some(0.0)
            } else {
                match self.red_age[i] {
                    Some(age) => Some(age + step),
                    // (red since before it was first seen: the clock dates it once)
                    None => self.clock_red_age(i),
                }
            };
        }
    }

    fn advance_clock(&mut self, dt: f32) {
        let cycle = self.cycle_len();
        let mut left = dt.max(0.0) as f64;
        self.held = false;
        let clear_rewind = |this: &mut Self, move_by: f64| {
            let Some(k) = this.rewound else { return };
            let source = this.stops[k].time as f64;
            if ((this.time - source).abs() < 1e-6 && move_by > 1e-6)
                || (this.time < source && this.time + move_by > source + 1e-6)
            {
                this.rewound = None;
            }
        };
        // Allow every coincident inactive point without losing this frame's time,
        // but still bound authored jump loops.
        for _ in 0..16 + self.stops.len() {
            let mut best: Option<(usize, f64, bool)> = None;
            for (k, p) in self.stops.iter().enumerate() {
                if self.rewound == Some(k) {
                    continue;
                }
                let (d, wrapped) = decision_distance(p.time, self.time, cycle);
                if d < 1e-6 && self.passed.contains(&k) {
                    continue;
                }
                // A jump at the same time as a stop goes first; the stop is left behind.
                let better = match best {
                    None => true,
                    Some((bk, bd, _)) => {
                        d < bd - 1e-6
                            || ((d - bd).abs() <= 1e-6
                                && p.jump_to.is_some()
                                && self.stops[bk].jump_to.is_none())
                    }
                };
                if d <= left && better {
                    best = Some((k, d, wrapped));
                }
            }

            let best_d = best.map_or(f64::INFINITY, |(_, d, _)| d);
            // (a step shorter than the hold margin reaches no point, but a held clock
            // must stay held for the network snapshot: treat that stop as in reach)
            let reach = if best.is_some() { left } else { HOLD_MARGIN };
            let mut barrier: Option<(f64, f64)> = None;
            if best.is_some() || left <= HOLD_MARGIN {
                for (k, p) in self.stops.iter().enumerate() {
                    if p.jump_to.is_some() || self.passed.contains(&k) {
                        continue;
                    }
                    let d = (p.time as f64 - self.time).rem_euclid(cycle);
                    if d <= 1e-6 || d > reach + 1e-6 || d > best_d + 1e-6 || !self.stop_active(p) {
                        continue;
                    }
                    let at = if d > HOLD_MARGIN {
                        (self.time + d - HOLD_MARGIN).rem_euclid(cycle)
                    } else {
                        self.time
                    };
                    if let Some(hold_at) = self.hold_instant(p, at, cycle) {
                        if barrier.map_or(true, |(bd, _)| d < bd) {
                            barrier = Some((d, hold_at));
                        }
                    }
                }
            }

            if let Some((bd, hold_at)) = barrier {
                let jump_first = best.is_some_and(|(k, d, _)| {
                    let p = self.stops[k];
                    p.jump_to.is_some() && (d - bd).abs() <= 1e-6 && self.stop_active(&p)
                });
                if !jump_first {
                    self.time = hold_at.rem_euclid(cycle);
                    self.held = true;
                    return;
                }
            }
            let Some((k, d, wrapped)) = best else {
                if left > 0.0 {
                    clear_rewind(self, left);
                    // (a sliver of a frame left over does not make the clock leave the
                    // points it stands on)
                    if left > 1e-6 {
                        self.passed.clear();
                    }
                }
                self.time = (self.time + left).rem_euclid(cycle);
                return;
            };
            let p = self.stops[k];
            let is_active = self.stop_active(&p);

            // A stop the clock already stands on (within 1e-6 either side) stops
            // here, as it would after a direct placement. An inactive one is behind it.
            if p.jump_to.is_none() && (d < 1e-6 || wrapped) {
                if is_active {
                    if let Some(hold_at) = self.hold_instant(&p, self.time, cycle) {
                        self.time = hold_at.rem_euclid(cycle);
                        self.held = true;
                        self.passed.clear();
                        return;
                    }
                }
                self.passed.push(k);
                continue;
            }

            if d > 1e-6 {
                self.passed.clear();
            }
            clear_rewind(self, d);
            self.time = (self.time + d).rem_euclid(cycle);
            left -= d;

            if p.jump_to.is_none() {
                self.passed.push(k);
                continue;
            }

            if !is_active {
                self.passed.push(k);
                continue;
            }
            match p.jump_to {
                Some(to) => {
                    // A jump a couple of seconds back while somebody asks extends the
                    // current phase. It is not a loop: after replaying that small stretch,
                    // continue through it. One taken while nobody asks is the program's
                    // rest: the main road stays green round it until a request comes
                    // (Winsenburg's win-4: replayed once, it ran through yellow and red
                    // with nobody waiting and flickered between green and yellow, #1722).
                    // Nor is one a train asks for: TH_Wald's Altenfeld crossing keeps its
                    // barriers down that way, and opened them under the train (#5462).
                    // A jump past the cycle's end starts the next cycle at 0, it is not
                    // wrapped round: Städtedreieck's Bergerplatz jumps to 130 s of its
                    // 127 s cycle, and taken as 3 s it ran its night flashing in every
                    // daytime cycle.
                    let source = p.time;
                    let jump_to = f64::from(to);
                    let target = if jump_to < cycle {
                        jump_to.rem_euclid(cycle)
                    } else {
                        0.0
                    };
                    let no_progress = ((target - p.time as f64).rem_euclid(cycle)).abs() < 1e-6;
                    let extends = !p.if_request && !self.trains.contains(&p.light);
                    self.rewound = (extends && to > 1e-6 && to < p.time - 1e-6).then_some(k);
                    self.time = target;
                    // The clock lands on the point it jumped to: the points that lie exactly
                    // there are behind it, as the ones it was jumped over are. Taken again at
                    // the landing, win-4's "nobody asks at the bus light: back to 2 s" fired
                    // on arriving at 22 s by the other bus's jump and sent the clock round
                    // 2 -> 22 -> 2 for good: the second bus light never got its green (#3092).
                    self.passed.clear();
                    for (j, q) in self.stops.iter().enumerate() {
                        let at_source =
                            q.jump_to.is_none() && (q.time - source).abs() as f64 <= 1e-6;
                        let at_target = (q.time as f64 - target).rem_euclid(cycle) < 1e-6
                            || (target - q.time as f64).rem_euclid(cycle) < 1e-6;
                        if (at_source || at_target) && j != k {
                            self.passed.push(j);
                        }
                    }
                    // A jump at the cycle boundary can target zero (for example TCSP17's
                    // `[traffic_light_jump] 4 84 1 0`). At cycle position zero that is a
                    // no-op: without remembering this event, it fires again at distance
                    // zero every frame and the whole controller stays frozen at zero.
                    if no_progress {
                        self.passed.push(k);
                    }
                    if left <= 0.0 {
                        return;
                    }
                }
                None => {}
            }
        }
    }

    /// State of light `i` at position `x` of the cycle (s).
    pub fn state_at(&self, i: usize, x: f64) -> i32 {
        let phases = match self.lights.get(i) {
            Some(p) if !p.is_empty() => p,
            _ => return 6,
        };
        let mut x = x.rem_euclid(self.cycle_len());
        for (state, dur) in phases {
            if x < f64::from(*dur) {
                return *state;
            }
            x -= f64::from(*dur);
        }
        // after the last phase its state holds until the cycle starts again
        phases.last().map(|p| p.0).unwrap_or(0)
    }

    /// Current state of light `i` (the `TrafficLightPhase` value of its lamps).
    pub fn state(&self, i: usize) -> i32 {
        self.state_at(i, self.time)
    }

    /// Whether light `i` lets go and did not yet `secs` seconds ago, by its cycle clock.
    pub fn turned_green_within(&self, i: usize, secs: f64) -> bool {
        Self::allows_go(self.state(i)) && !Self::allows_go(self.state_at(i, self.time - secs))
    }

    /// Whether light `i` shows red and turned red within the last `secs` seconds (a late
    /// red, as a driver just too late for the yellow meets it): by the game time the red
    /// has shown (`red_age`), held at a stop point or jumped over alike; for a red not yet
    /// seen coming on, by the cycle clock (`clock_red_age`).
    pub fn turned_red_within(&self, i: usize, secs: f64) -> bool {
        if self.lights.get(i).is_none_or(|p| p.is_empty())
            || Self::aspect(self.state(i)) != Aspect::Red
        {
            return false;
        }
        let age = match self.red_age.get(i).copied().flatten() {
            Some(age) => Some(age),
            None => self.clock_red_age(i),
        };
        age.is_some_and(|age| age <= secs + 1e-9)
    }

    /// How long light `i`'s red has shown by its cycle clock (None when it is not red, or
    /// red all the cycle round: a permanently red light never turned red). The start of the
    /// red is walked back through the phases, so a short intervening phase (a blink of
    /// green) or the wrap at the cycle's end cannot hide a red that has just come on.
    fn clock_red_age(&self, i: usize) -> Option<f64> {
        let phases = match self.lights.get(i) {
            Some(p) if !p.is_empty() => p,
            _ => return None,
        };
        let cycle = self.cycle_len() as f32;
        let x = self.time.rem_euclid(self.cycle_len()) as f32;
        let n = phases.len();

        // One pass over the phases: the one showing now and where it began, the last
        // phase's length (it runs to the cycle's end) and whether the light is always red
        // (a permanently red light never "turned red").
        let (mut start, mut current, mut last_len, mut all_red) = (0.0f32, None, 0.0f32, true);
        for (m, (state, dur)) in phases.iter().enumerate() {
            let end = if m + 1 == n {
                cycle.max(start + *dur as f32)
            } else {
                start + *dur as f32
            };
            if m + 1 == n {
                last_len = end - start;
            }
            if current.is_none() && x < end {
                current = Some((m, start));
            }
            all_red &= Self::aspect(*state) == Aspect::Red;
            start = end;
        }
        let (k, k_start) = current.unwrap_or((n - 1, start - last_len));
        if Self::aspect(phases[k].0) != Aspect::Red || all_red {
            return None;
        }
        let len = |j: usize| {
            if j + 1 == n {
                last_len
            } else {
                phases[j].1 as f32
            }
        };

        // Walk back through red phases (wrapping round) to where the red began
        let mut since = f64::from(x - k_start);
        let mut j = (k + n - 1) % n;
        while j != k && Self::aspect(phases[j].0) == Aspect::Red {
            since += f64::from(len(j));
            j = (j + n - 1) % n;
        }
        Some(since)
    }

    /// Seconds until light `i` next shows another state, if the clock keeps running (None
    /// within a whole cycle).
    pub fn time_to_change(&self, i: usize) -> Option<f32> {
        let now = self.state(i);
        let cycle = self.cycle_len();
        let mut t = 0.25;
        while t <= cycle {
            if self.state_at(i, self.time + t) != now {
                return Some(t as f32);
            }
            t += 0.25;
        }
        None
    }

    /// Seconds until light `i` lets vehicles go (0 while it does), if the clock keeps
    /// running; None when it never does within a cycle.
    pub fn time_until_go(&self, i: usize) -> Option<f32> {
        self.wait_at(i, 0.0).map(|t| t as f32)
    }

    /// Predicted seconds a vehicle arriving `after_s` seconds from now will wait at
    /// light `i` until it allows going (0.0 if already green/dark at arrival), or None
    /// if the light never turns green within a cycle.
    pub fn wait_at(&self, i: usize, after_s: f64) -> Option<f64> {
        let phases = match self.lights.get(i) {
            Some(p) if !p.is_empty() => p,
            _ => return Some(0.0),
        };
        let cycle = self.cycle_len();
        if cycle <= 0.0 {
            return Self::allows_go(phases[0].0).then_some(0.0);
        }
        let pos = (self.time + after_s.max(0.0)).rem_euclid(cycle);
        let mut cursor = 0.0;
        let mut cur = None;
        for (idx, &(_, dur)) in phases.iter().enumerate() {
            let end = (cursor + f64::from(dur)).min(cycle);
            if pos < end {
                cur = Some((idx, end));
                break;
            }
            cursor = end;
        }
        let (cur_idx, cur_end) = cur.unwrap_or((phases.len() - 1, cycle));
        if Self::allows_go(phases[cur_idx].0) {
            return Some(0.0);
        }
        let mut wait = cur_end - pos;
        let mut t = cur_end;
        for &(state, dur) in &phases[cur_idx + 1..] {
            if t >= cycle {
                break;
            }
            let next_t = (t + f64::from(dur)).min(cycle);
            if next_t > t && Self::allows_go(state) {
                return Some(wait);
            }
            wait += next_t - t;
            t = next_t;
        }
        if t < cycle {
            if Self::allows_go(phases.last().unwrap().0) {
                return Some(wait);
            }
            wait += cycle - t;
        }
        let mut wrapped = 0.0;
        for &(state, dur) in &phases[..=cur_idx] {
            if wrapped >= cycle {
                break;
            }
            let next_w = (wrapped + f64::from(dur)).min(cycle);
            if next_w > wrapped && Self::allows_go(state) {
                return Some(wait);
            }
            wait += next_w - wrapped;
            wrapped = next_w;
        }
        None
    }

    /// Index of the phase light `i` is in (debugging).
    pub fn phase_index(&self, i: usize) -> i32 {
        let phases = match self.lights.get(i) {
            Some(p) if !p.is_empty() => p,
            _ => return -1,
        };
        let mut x = self.time.rem_euclid(self.cycle_len()) as f32;
        for (k, (_, dur)) in phases.iter().enumerate() {
            if x < *dur {
                return k as i32;
            }
            x -= dur;
        }
        phases.len() as i32 - 1
    }

    /// Seconds until light `i` leaves the state it shows now while the clock runs on
    /// (phases in a row with the same state count as one; a stop point may hold it
    /// longer). A pedestrian starts across only when the green lasts.
    pub fn remaining(&self, i: usize) -> f32 {
        let phases = match self.lights.get(i) {
            Some(p) if !p.is_empty() => p,
            _ => return f32::INFINITY,
        };
        // (in f64 as `state_at`: rounded to f32, the last instant of a green had the red's time)
        let cycle = self.cycle_len();
        let x = self.time.rem_euclid(cycle);
        // the schedule of one cycle: (state, start, end); a last phase of length 0 (or a
        // cycle longer than the phases) lasts until the cycle ends
        let mut spans: Vec<(i32, f64, f64)> = Vec::new();
        let mut start = 0.0;
        for (k, &(state, dur)) in phases.iter().enumerate() {
            let dur = f64::from(dur);
            let end = if k + 1 == phases.len() {
                cycle.max(start + dur)
            } else {
                start + dur
            };
            spans.push((state, start, end));
            start = end;
        }
        let Some(k) = spans.iter().position(|s| x < s.2).or(Some(spans.len() - 1)) else {
            return f32::INFINITY;
        };
        let state = spans[k].0;
        if spans.iter().all(|s| s.0 == state) {
            return f32::INFINITY;
        }
        // run on through the following phases (wrapping round) while the state stays
        let mut left = spans[k].2 - x;
        let mut j = (k + 1) % spans.len();
        while spans[j].0 == state && j != k {
            left += spans[j].2 - spans[j].1;
            j = (j + 1) % spans.len();
        }
        left as f32
    }

    /// OMSI light states as the stock lamp scripts read them: 0..2 red, 3..5 red and
    /// yellow, 6..8 green (8: the GDR's green with yellow), 9..11 yellow, 12 and above dark.
    /// (The code once read 8 as yellow and 9 as all-red: every stock program's yellow, 9,
    /// showed red, so the lights went from green straight to red.)
    pub fn aspect(state: i32) -> Aspect {
        match state {
            0..=2 => Aspect::Red,
            3..=5 => Aspect::RedYellow,
            6 | 7 => Aspect::Green,
            8 => Aspect::GreenYellow,
            9..=11 => Aspect::Yellow,
            _ => Aspect::Dark,
        }
    }

    /// May a vehicle drive over the stop line now (not counting yellow, which is the
    /// driver's decision)?
    pub fn allows_go(state: i32) -> bool {
        // state 8 is the go phase of some programs (Tver's left-turn arrows)
        matches!(
            Self::aspect(state),
            Aspect::Green | Aspect::GreenYellow | Aspect::Dark
        )
    }

    /// Lamp variables (red, yellow, green) of a state, for lamp objects without a script
    /// (the rules of the stock `ampel1_ddr.osc`, which agree with `ampel1.osc` for the
    /// states the West Berlin programs use).
    pub fn lamps(state: i32) -> (bool, bool, bool) {
        (
            matches!(state, 0..=5),
            matches!(state, 3..=5 | 8..=11),
            matches!(state, 6..=8),
        )
    }
}

/// What a traffic light shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Aspect {
    Red,
    RedYellow,
    Green,
    GreenYellow,
    Yellow,
    Dark,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_controller(time: f64) -> TrafficLightController {
        let mut ctrl = TrafficLightController::new(
            // 0..30s red (state 0), 30..50s green (state 6), 50..60s yellow (state 9)
            vec![vec![(0, 30.0), (6, 20.0), (9, 10.0)]],
            60.0,
        );
        ctrl.time = time;
        ctrl
    }

    #[test]
    fn wait_at_returns_zero_on_green_arrival() {
        let ctrl = sample_controller(35.0);
        assert_eq!(ctrl.wait_at(0, 0.0), Some(0.0));
        // Arriving 10s later is at 45s (still green)
        assert_eq!(ctrl.wait_at(0, 10.0), Some(0.0));
    }

    #[test]
    fn wait_at_computes_remaining_red_time() {
        let ctrl = sample_controller(10.0);
        // Currently at 10s (red until 30s): wait 20s
        assert_eq!(ctrl.wait_at(0, 0.0), Some(20.0));
        // Arriving 12s later (at 22s): wait 8s
        assert_eq!(ctrl.wait_at(0, 12.0), Some(8.0));
    }

    #[test]
    fn wait_at_wraps_across_cycle_boundary() {
        let ctrl = sample_controller(55.0);
        // Currently at 55s (yellow), arriving 10s later = 65s => 5s into next cycle (red until 30s) => 25s wait
        assert_eq!(ctrl.wait_at(0, 10.0), Some(25.0));
    }

    #[test]
    fn wait_at_returns_exact_fractional_wait() {
        let ctrl = sample_controller(10.1);
        let w = ctrl.wait_at(0, 0.0).unwrap();
        assert!((w - 19.9).abs() < 1e-9, "got {w}");
    }

    #[test]
    fn wait_at_handles_cycle_tail_holding_last_phase() {
        // Cycle length 60s, but phases sum to 40s (0..30 red, 30..40 yellow -> holds yellow 40..60)
        let mut ctrl = TrafficLightController::new(vec![vec![(0, 30.0), (9, 10.0)]], 60.0);
        ctrl.time = 45.0;
        assert_eq!(ctrl.wait_at(0, 0.0), None);
        // If last phase is green (6), tail 40..60 is also green
        let mut ctrl_green_tail =
            TrafficLightController::new(vec![vec![(0, 30.0), (6, 10.0)]], 60.0);
        ctrl_green_tail.time = 45.0;
        assert_eq!(ctrl_green_tail.wait_at(0, 0.0), Some(0.0));
        ctrl_green_tail.time = 10.0;
        assert!((ctrl_green_tail.wait_at(0, 0.0).unwrap() - 20.0).abs() < 1e-9);
    }

    #[test]
    fn wait_at_returns_none_when_never_green() {
        let mut ctrl = TrafficLightController::new(vec![vec![(0, 30.0), (3, 10.0)]], 40.0);
        ctrl.time = 5.0;
        assert_eq!(ctrl.wait_at(0, 0.0), None);
    }
}
