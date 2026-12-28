//! Level crossings held shut by a train.

use super::{Asker, TrafficLightController};

/// TH_Wald's Altenfeld crossing: the clock goes back from 29 s to 24 s, barriers down, for
/// as long as the train asks (#5462).
#[test]
fn a_level_crossing_stays_shut_until_the_train_is_through() {
    let mut c = TrafficLightController::from_program(
        vec![
            (vec![(0, 22.0), (6, 15.0), (0, 8.0)], Some(30.0)),
            (
                vec![(6, 3.0), (9, 8.0), (0, 12.0), (1, 12.0), (3, 10.0)],
                Some(30.0),
            ),
        ],
        Some(45.0),
        &[],
        &[[0.0, 3.0, 1.0, 0.0], [0.0, 29.0, 0.0, 24.0]],
    );
    let train = Asker {
        train: true,
        ..Default::default()
    };
    let car = Asker::default();
    let mut run = |train_there: bool, seconds: usize| {
        let mut seen = Vec::new();
        for _ in 0..seconds * 10 {
            c.request.fill(false);
            c.trains.clear();
            c.ask(1, &car);
            if train_there {
                c.ask(0, &train);
            }
            c.advance(0.1);
            if seen.last() != Some(&c.state(1)) {
                seen.push(c.state(1));
            }
        }
        seen
    };
    assert_eq!(run(false, 60), [6], "open while no train comes");
    assert_eq!(run(true, 180), [6, 9, 0, 1], "shut once, and shut it stays");
    assert_eq!(run(false, 60), [1, 3, 6], "open again behind the train");
}
