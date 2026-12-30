//! Which of the places of `[openomsi_bays]` a bus gets.

use crate::global::Bay;

/// How near a vehicle's middle takes a bay (m).
const TAKEN: f64 = 2.5;

/// The shortest bay that holds a vehicle `length` metres long, else the longest there is.
pub fn bay_for(free: &[Bay], length: f64) -> Option<&Bay> {
    let by_length = |a: &&Bay, b: &&Bay| a.length.total_cmp(&b.length);
    free.iter()
        .filter(|b| b.length >= length)
        .min_by(by_length)
        .or_else(|| {
            let longest = free.iter().max_by(by_length)?.length;
            free.iter().find(|b| b.length == longest)
        })
}

/// The free bays a bus may have: the workshop's for one out of order, while there are any.
pub fn free_bays(bays: &[Bay], taken: &[[f64; 2]], broken: bool) -> Vec<Bay> {
    let free = |workshop: bool| -> Vec<Bay> {
        bays.iter()
            .filter(|b| b.workshop == workshop)
            .filter(|b| {
                !taken
                    .iter()
                    .any(|t| (t[0] - b.pos[0]).hypot(t[1] - b.pos[1]) < TAKEN)
            })
            .cloned()
            .collect()
    };
    let own = free(broken);
    if own.is_empty() { free(!broken) } else { own }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bay(x: f64, length: f64, workshop: bool) -> Bay {
        Bay {
            pos: [x, 0.0, 0.0],
            heading: 0.0,
            length,
            workshop,
        }
    }

    #[test]
    fn a_bus_gets_the_shortest_free_bay_that_holds_it() {
        let bays = [
            bay(0.0, 19.0, false),
            bay(4.0, 13.5, false),
            bay(8.0, 13.5, false),
            bay(50.0, 14.0, true),
        ];
        let at = |taken: &[[f64; 2]], broken, length| {
            bay_for(&free_bays(&bays, taken, broken), length).map(|b| b.pos[0])
        };
        assert_eq!(at(&[], false, 12.0), Some(4.0));
        assert_eq!(at(&[[4.1, 0.2]], false, 12.0), Some(8.0));
        assert_eq!(at(&[], false, 18.0), Some(0.0));
        assert_eq!(
            at(&[], false, 25.0),
            Some(0.0),
            "too long for all: the longest"
        );
        assert_eq!(at(&[], true, 12.0), Some(50.0), "before the workshop");
        assert_eq!(
            at(&[[50.0, 0.0]], true, 12.0),
            Some(4.0),
            "the workshop is full"
        );
        assert_eq!(
            at(&[[0.0; 2], [4.0, 0.0], [8.0, 0.0], [50.0, 0.0]], false, 9.0),
            None
        );
    }
}
