//! Where the game's memory goes, once a minute in game.log, and what is let go when it grows.

use crate::app::App;

/// Growth worth a warning: the places of a map differ by less.
const STEP: u64 = 400_000_000;
/// The first minutes fill the memory for good reasons.
const SETTLED_MINUTES: u32 = 5;

#[derive(Default)]
pub(crate) struct MemoryWatch {
    leaks: omsi_heap::Watch,
    saved: bool,
    told_too_much: bool,
    minutes: u32,
    told: Option<(u32, Counts)>,
}

#[derive(Clone, Default)]
struct Counts {
    game: u64,
    card: u64,
    parts: Vec<(&'static str, u64)>,
}

impl MemoryWatch {
    /// Whether to save the drive and to tell the player, each once. `over`: the game is above
    /// its limit, and `sure`: not only because a big map takes as much.
    fn alarm(&mut self, over: bool, full: bool, sure: bool) -> (bool, bool) {
        let tell = over && (full || sure) && !self.told_too_much;
        // (again with the message: another program may have used up the first time)
        let save = tell || ((over || full) && !self.saved);
        self.saved |= save;
        self.told_too_much |= tell;
        (save, tell)
    }

    /// The warning when `now` is a step above what was last told.
    fn grown(&mut self, now: Counts) -> Option<String> {
        self.minutes += 1;
        if self.minutes < SETTLED_MINUTES {
            return None;
        }
        let Some((since, before)) = &self.told else {
            self.told = Some((self.minutes, now));
            return None;
        };
        let more = |a: u64, b: u64| a as i64 - b as i64;
        let (game, card) = (more(now.game, before.game), more(now.card, before.card));
        if game.max(card) < STEP as i64 {
            return None;
        }
        let mut parts: Vec<(&str, i64)> = now
            .parts
            .iter()
            .zip(&before.parts)
            .map(|((name, a), (_, b))| (*name, more(*a, *b)))
            .collect();
        parts.sort_by_key(|(_, d)| -d);
        let parts: Vec<String> = parts
            .iter()
            .map(|(name, d)| format!("{name} {:+}", d / 1_000_000))
            .collect();
        let text = format!(
            "memory: in {} minutes RAM {:+} MB, graphics card {:+} MB; by part in MB: {}",
            self.minutes - since,
            game / 1_000_000,
            card / 1_000_000,
            parts.join(", ")
        );
        self.told = Some((self.minutes, now));
        Some(text)
    }
}

fn outside_name(kept: Option<u64>) -> &'static str {
    match kept {
        Some(_) => "driver and system",
        None => "driver, system and freed",
    }
}

impl App {
    /// Once a minute: the parts for the status line, and what can go when memory grows or runs short.
    pub(crate) fn watch_memory(&mut self) -> String {
        let (pages, held) = omsi_sim::htmltex::pages_memory();
        let (sounds, sound_bytes) = self.sound.audio.as_ref().map_or((0, 0), |a| a.clips_held());
        let ahead = self.world.as_ref().map_or(0, |w| w.prefetched_bytes());
        let game = crate::memory::process_memory().unwrap_or(0);
        let card = match (&self.renderer, &self.scene) {
            (Some(r), Some(s)) => Some(r.gpu_memory(s)),
            _ => None,
        };
        let mut parts = vec![
            ("display pages", held.page as u64),
            ("their pictures", held.pictures as u64),
            ("sounds", sound_bytes as u64),
            ("read ahead", ahead as u64),
        ];
        let counted: u64 = parts.iter().map(|p| p.1).sum();
        let used = omsi_heap::live().total();
        let kept = crate::memory::heap_committed()
            .filter(|_| cfg!(windows)) // (elsewhere it counts what was only reserved, too)
            .map(|c| c.saturating_sub(used));
        let outside = game.saturating_sub(used + kept.unwrap_or(0));
        // (on phones and in the Mac app the heap is not counted)
        let heap_counted = used > 0;
        if heap_counted {
            parts.push(("the game's other data", used.saturating_sub(counted)));
            parts.extend(kept.map(|kept| ("freed and kept", kept)));
            parts.push((outside_name(kept), outside));
        } else {
            parts.push(("the rest", game.saturating_sub(counted)));
        }
        if let Some(c) = &card {
            parts.push(("textures", c.textures));
            parts.push(("meshes", c.meshes));
            parts.push(("rest of the card", c.other));
        }
        let now = Counts {
            game,
            card: card.map_or(0, |c| c.total()),
            parts,
        };
        let grown = self.perf.log_state.memory.grown(now);
        if let Some(text) = &grown {
            log::warn!("{text}");
            if let Some(held) = self.renderer.as_ref().and_then(|r| r.allocator_summary()) {
                log::warn!("memory: the graphics hold {held}");
            }
        }
        let watch = &mut self.perf.log_state.memory;
        let forced = omsi_cfg::flags::OMSI_HEAP_WATCH.is_set();
        (watch.leaks).minute(game, forced, |text| log::warn!("memory: {text}"));
        let over = crate::memory::ram_limit().is_some_and(|l| game > l);
        let full = crate::memory::nearly_full().is_some();
        let short = over || full;
        let sure = watch.leaks.climbed() || omsi_cfg::flags::OMSI_RAM_LIMIT.is_set();
        // (not before there is a drive to save)
        let driving = self.player.is_some();
        let (save, tell) = driving
            .then(|| watch.alarm(over, full, sure))
            .unwrap_or_default();
        if save {
            log::warn!(
                "memory: the game holds {} MB, all that can go is let go",
                game / 1_000_000
            );
            self.save_while_memory_lasts();
        }
        if tell {
            let text = "The game is using too much memory. Save and start it again soon.";
            self.service_msg = Some((text.into(), 15.0));
        }
        let cut = short || (!forced && omsi_heap::tracing());
        if cut && let Some(a) = self.sound.audio.as_ref() {
            a.trim_clips(std::time::Duration::from_secs(5));
        }
        if cut
            && ahead > 0
            && let Some(w) = self.world.as_ref()
        {
            w.forget_prefetched();
            log::warn!("memory: {} MB read ahead let go", ahead / 1_000_000);
        }
        // (the first minute: what the loading left)
        if cut || grown.is_some() || self.perf.log_state.memory.minutes == 1 {
            crate::memory::give_back_all_freed_memory();
        }
        let mb = |b: usize| b / 1_000_000;
        let big = |b: u64| b / 1_000_000;
        let of_it = if heap_counted {
            format!(
                ", of it {} MB in use{}, {} MB {}",
                big(used),
                kept.map_or(String::new(), |k| format!(", {} MB freed and kept", big(k))),
                big(outside),
                outside_name(kept),
            )
        } else {
            String::new()
        };
        format!(
            "{of_it}, {pages} display pages {} MB and pictures {} MB, {sounds} sounds {} MB, read ahead {} MB",
            mb(held.page),
            mb(held.pictures),
            mb(sound_bytes),
            mb(ahead)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn growth_is_told_once_a_step_with_the_part_that_grew_first() {
        let at = |mb: u64, sounds: u64| Counts {
            game: mb * 1_000_000,
            card: 0,
            parts: vec![
                ("sounds", sounds * 1_000_000),
                ("rest of RAM", (mb - sounds) * 1_000_000),
            ],
        };
        let mut w = MemoryWatch::default();
        for _ in 1..SETTLED_MINUTES {
            assert_eq!(w.grown(at(2000, 10)), None, "still loading");
        }
        assert_eq!(w.grown(at(800, 10)), None, "the start");
        assert_eq!(w.grown(at(1100, 300)), None, "not a step yet");
        assert_eq!(
            w.grown(at(1300, 460)).as_deref(),
            Some(
                "memory: in 2 minutes RAM +500 MB, graphics card +0 MB; by part in MB: sounds +450, rest of RAM +50"
            )
        );
        assert_eq!(w.grown(at(1310, 460)), None, "told already");
    }

    #[test]
    fn the_player_is_told_when_the_game_is_to_blame_and_the_drive_saved_with_it() {
        let mut w = MemoryWatch::default();
        assert_eq!(w.alarm(false, false, true), (false, false));
        assert_eq!(
            w.alarm(false, true, false),
            (true, false),
            "another program"
        );
        assert_eq!(w.alarm(true, false, false), (false, false), "a big map");
        assert_eq!(w.alarm(true, false, true), (true, true), "and saved again");
        assert_eq!(w.alarm(true, true, true), (false, false), "each once");
        let mut w = MemoryWatch::default();
        assert_eq!(w.alarm(true, false, false), (true, false), "a big map");
        assert_eq!(w.alarm(true, true, false), (true, true), "no room left");
    }
}
