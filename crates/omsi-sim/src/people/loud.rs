//! A loud passenger on a late trip (`PeopleSim::loud`, the setting "Loud passengers at
//! night", #5341): now and then a rider of the player's bus gets loud, and those near them are
//! less content. The driver can ask them to be quiet, ask them to leave at the next stop or
//! call the police. Mostly that helps; sometimes they refuse, which costs time. Loud is all
//! they are: nobody is hurt and nothing is broken.

use super::*;

/// Late evening and night (s of the day): from here, until there.
const FROM: f64 = 21.0 * 3600.0;
const UNTIL: f64 = 4.0 * 3600.0;
/// Somebody may get loud once in this time (s), and does one time in so many.
const LOOK: f64 = 60.0;
const ONE_IN: u64 = 12;
/// This long after one of them the bus stays calm (s).
const CALM: f64 = 900.0;
/// Those within this distance (m) are bothered, one more each time this passes (s), and no
/// more than so many.
const NEAR: f64 = 4.0;
const BOTHERS: f64 = 40.0;
const BOTHERED: usize = 3;
/// They take this long to give in or refuse (s), and the police to come to a standing bus.
const THINKS: f64 = 5.0;
const POLICE: f64 = 90.0;

/// What the driver does about them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Quiet,
    Leave,
    Police,
}

/// What the player is told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum News {
    Loud,
    CalmedDown,
    WillLeave,
    Refused,
    PoliceComing,
    /// The police stand by; the doors are to be opened.
    PoliceHere,
    TakenOff,
    /// They got off by themselves.
    Gone,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    Loud,
    /// Told something, since when.
    Told(Step, f64),
    /// On the way out at the next stop.
    Leaving,
    /// How long the bus has stood since the police were called.
    Police(f64),
}

#[derive(Clone, Debug)]
struct Loud {
    who: u32,
    state: State,
    /// When the next one near is bothered, and who has been.
    bothers: f64,
    bothered: Vec<u32>,
}

#[derive(Clone, Debug, Default)]
pub struct LoudPassengers {
    /// The setting "Loud passengers at night".
    pub on: bool,
    now: Option<Loud>,
    next_look: f64,
    news: Vec<News>,
}

fn late(time_of_day: f64) -> bool {
    !(UNTIL..FROM).contains(&time_of_day)
}

/// Whether they do as they are told, of a number drawn 0 to 1.
fn gives_in(step: Step, r: f64) -> bool {
    match step {
        Step::Quiet => r < 0.6,
        Step::Leave => r < 0.75,
        Step::Police => true,
    }
}

impl LoudPassengers {
    /// Somebody is loud and the driver may still do something about it.
    pub fn open(&self) -> bool {
        self.now.as_ref().is_some_and(|l| l.state == State::Loud)
    }

    /// True once the police have arrived for passenger `id` and are waiting for the doors.
    pub fn police_here(&self, id: u32) -> bool {
        self.now
            .as_ref()
            .is_some_and(|l| l.who == id && matches!(l.state, State::Police(t) if t >= POLICE))
    }

    pub fn take_news(&mut self) -> Option<News> {
        (!self.news.is_empty()).then(|| self.news.remove(0))
    }

    /// The driver does `step`, at `time`.
    pub fn act(&mut self, step: Step, time: f64) {
        let Some(l) = self.now.as_mut().filter(|l| l.state == State::Loud) else {
            return;
        };
        l.state = match step {
            Step::Police => {
                self.news.push(News::PoliceComing);
                State::Police(0.0)
            }
            _ => State::Told(step, time),
        };
    }

    fn end(&mut self, news: News, time: f64) {
        self.now = None;
        self.next_look = time + CALM;
        self.news.push(news);
    }
}

impl PeopleSim {
    /// Once a frame, of `dt` seconds.
    pub(super) fn loud_tick(
        &mut self,
        dt: f32,
        buses: &[BusNow],
        bus_ix: &HashMap<BusId, usize>,
        world: &dyn World,
    ) {
        let bus = bus_ix.get(&BusId::Player).map(|k| &buses[*k]);
        let Some(bus) = bus.filter(|_| self.loud.on && !self.mirror) else {
            self.loud.now = None;
            return;
        };
        let Some(mut l) = self.loud.now.take() else {
            self.somebody_gets_loud(bus);
            return;
        };
        let time = self.time;
        let Some(i) = (self.people.iter())
            .position(|p| p.id == l.who)
            .filter(|&i| self.pax(i).is_some_and(|p| p.inside == Some(BusId::Player)))
        else {
            let news = match l.state {
                State::Police(t) if t >= POLICE => News::TakenOff,
                _ => News::Gone,
            };
            self.loud.end(news, time);
            return;
        };
        if time >= l.bothers && l.bothered.len() < BOTHERED {
            l.bothers = time + BOTHERS;
            self.bother_somebody(i, &mut l.bothered);
        }
        match l.state {
            State::Told(step, since) if time > since + THINKS => {
                let does = gives_in(step, self.rand_f());
                match step {
                    Step::Quiet if does => {
                        self.loud.end(News::CalmedDown, time);
                        return;
                    }
                    Step::Leave if does => {
                        l.state = State::Leaving;
                        self.loud.news.push(News::WillLeave);
                        self.set_off(i, buses, bus_ix, world);
                    }
                    _ => {
                        l.state = State::Loud;
                        self.loud.news.push(News::Refused);
                    }
                }
            }
            State::Police(stood) => {
                let standing = bus.speed.abs() < 0.3;
                let now = if standing { stood + dt as f64 } else { stood };
                l.state = State::Police(now);
                if stood < POLICE && now >= POLICE {
                    self.loud.news.push(News::PoliceHere);
                    self.set_off(i, buses, bus_ix, world);
                }
            }
            _ => {}
        }
        self.loud.now = Some(l);
    }

    /// Rider `i` gets up and goes to an exit.
    fn set_off(
        &mut self,
        i: usize,
        buses: &[BusNow],
        bus_ix: &HashMap<BusId, usize>,
        world: &dyn World,
    ) {
        if self.pax(i).is_some_and(|p| p.task == Task::SittingInBus) {
            self.set_task(i, Task::InBusToExit, buses, bus_ix, world);
        }
    }

    fn somebody_gets_loud(&mut self, bus: &BusNow) {
        if self.time < self.loud.next_look {
            return;
        }
        self.loud.next_look = self.time + LOOK;
        // (under way, with others around to be bothered; not a child, nor anybody who
        // cannot simply get up and leave)
        if !late(self.time_of_day) || bus.speed.abs() < 1.0 || self.rand() % ONE_IN != 0 {
            return;
        }
        let riders: Vec<usize> = (0..self.people.len())
            .filter(|&i| {
                let p = &self.people[i];
                p.age >= 18.0
                    && !p.carry.needs_space()
                    && self.pax(i).is_some_and(|x| {
                        x.inside == Some(BusId::Player)
                            && x.task == Task::SittingInBus
                            && !x.is_inspector
                    })
            })
            .collect();
        if riders.len() < 3 {
            return;
        }
        let i = riders[self.rand() as usize % riders.len()];
        self.loud.now = Some(Loud {
            who: self.people[i].id,
            state: State::Loud,
            bothers: self.time + BOTHERS,
            bothered: Vec::new(),
        });
        self.loud.news.push(News::Loud);
    }

    /// One more of those near rider `i` has had enough: less content with the ride.
    fn bother_somebody(&mut self, i: usize, bothered: &mut Vec<u32>) {
        let at = self.people[i].position;
        let one = (0..self.people.len()).find(|&k| {
            k != i
                && !bothered.contains(&self.people[k].id)
                && (self.people[k].position - at).length() < NEAR
                && (self.pax(k)).is_some_and(|p| p.inside == Some(BusId::Player))
        });
        if let Some(k) = one {
            bothered.push(self.people[k].id);
            self.content = self.content.saturating_sub(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loud() -> LoudPassengers {
        LoudPassengers {
            on: true,
            now: Some(Loud {
                who: 1,
                state: State::Loud,
                bothers: 0.0,
                bothered: Vec::new(),
            }),
            ..Default::default()
        }
    }

    #[test]
    fn only_late() {
        let h = |h: f64| late(h * 3600.0);
        assert!(h(21.0) && h(23.9) && h(0.0) && h(3.9));
        assert!(!h(4.0) && !h(12.0) && !h(20.9));
    }

    #[test]
    fn mostly_they_give_in() {
        assert!(gives_in(Step::Quiet, 0.5) && !gives_in(Step::Quiet, 0.7));
        assert!(gives_in(Step::Leave, 0.7) && !gives_in(Step::Leave, 0.8));
        assert!(gives_in(Step::Police, 0.99));
    }

    #[test]
    fn the_driver_acts_once_at_a_time() {
        let mut l = loud();
        assert!(l.open());
        l.act(Step::Quiet, 5.0);
        assert!(!l.open() && l.take_news().is_none());
        l.act(Step::Police, 6.0);
        assert_eq!(l.now.as_ref().unwrap().state, State::Told(Step::Quiet, 5.0));
    }

    #[test]
    fn the_police_come_and_it_is_calm_after() {
        let mut l = loud();
        l.act(Step::Police, 5.0);
        assert_eq!(l.take_news(), Some(News::PoliceComing));
        l.end(News::TakenOff, 100.0);
        assert_eq!((l.take_news(), l.take_news()), (Some(News::TakenOff), None));
        assert_eq!(l.next_look, 100.0 + CALM);
    }

    #[test]
    fn police_let_a_loud_passenger_off_between_stops() {
        let ty = super::super::ticket_hook_tests::human_type("loud-police");
        let bus = super::super::ticket_hook_tests::player_bus("loud-police");
        let mut h = PeopleSim::new(Path::new("/nonexistent"), 200);
        h.people = vec![super::super::ticket_hook_tests::boarding(
            &ty,
            1,
            Task::InBusToExit,
        )];
        let p = h.pax_mut(0).unwrap();
        p.inside = Some(BusId::Player);
        p.pos = DVec3::new(1.1, -3.0, 0.4);
        p.pt = Some(3);
        p.pt_target = Some(3);
        p.door = Some(0);
        p.st = 7;
        h.loud = LoudPassengers {
            on: true,
            now: Some(Loud {
                who: 1,
                state: State::Police(POLICE - 1.0),
                bothers: 0.0,
                bothered: Vec::new(),
            }),
            ..Default::default()
        };
        assert!(!h.loud.police_here(1));
        let bus_ix = [(BusId::Player, 0)].into_iter().collect();
        let at_stops = HashMap::new();
        let world = crate::world_data::WorldData::default();
        h.task_to_exit(
            0,
            std::slice::from_ref(&bus),
            &bus_ix,
            &at_stops,
            &world,
            &mut Vec::new(),
        );
        assert!(
            h.pax(0).is_some_and(|p| p.inside == Some(BusId::Player)),
            "stays on until the police arrive"
        );
        h.loud.now.as_mut().unwrap().state = State::Police(POLICE);
        assert!(h.loud.police_here(1) && !h.loud.police_here(2));
        h.task_to_exit(
            0,
            std::slice::from_ref(&bus),
            &bus_ix,
            &at_stops,
            &world,
            &mut Vec::new(),
        );
        assert!(
            h.pax(0).is_none_or(|p| p.inside.is_none()),
            "gets off between stops once the police are here"
        );
    }
}
