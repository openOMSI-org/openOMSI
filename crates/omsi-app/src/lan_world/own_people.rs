//! How many people the host keeps of one client.

use super::looks::Described;
use super::{Instant, Track, Upstream};
use omsi_net::world::PersonState;

/// People of one client at once: several times a full articulated bus.
const MOST_PEOPLE: usize = 512;
const MOST_DESCRIBED: usize = 2 * MOST_PEOPLE;

impl Upstream {
    pub(super) fn describe(&mut self, id: u32, as_told: Described) {
        if self.files.len() >= MOST_DESCRIBED && !self.files.contains_key(&id) {
            let tracks = &self.tracks;
            self.files.retain(|k, _| tracks.contains_key(k));
        }
        self.files.insert(id, as_told);
    }

    /// Where the news of person `id` goes; None when the client has too many.
    pub(super) fn track_of(&mut self, id: u32) -> Option<&mut Track<PersonState>> {
        let room = self.tracks.len() < MOST_PEOPLE || self.tracks.contains_key(&id);
        room.then(|| {
            self.tracks.entry(id).or_insert_with(|| Track {
                samples: Vec::new(),
                heard: Instant::now(),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_client_has_so_many_people_and_descriptions() {
        let mut up = Upstream::default();
        for id in 0..3000 {
            up.describe(id, ("Humans/a.hum".into(), None));
            up.track_of(id);
        }
        assert_eq!(up.tracks.len(), MOST_PEOPLE);
        assert!(up.files.len() <= MOST_DESCRIBED);
        assert!(up.tracks.keys().all(|id| up.files.contains_key(id)));
        assert!(up.track_of(5).is_some(), "known");
        up.tracks.remove(&5);
        assert!(up.track_of(2999).is_some());
    }
}
