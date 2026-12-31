//! `(T.F.trigger)`: a script names the file a sound entry plays.

use super::*;

impl SoundSet {
    /// Play the sound of a `(T.F.trigger)` event: the entry listening to `trigger` loads
    /// `file` (relative to the sound folder) into a new buffer and plays it as if its
    /// trigger had fired (0x74f2e8). An empty `file` loads nothing: 0x74f2e8 skips the
    /// load for an empty string and fires the entry all the same, so it plays again the
    /// file it already has (its own, or the one the last `(T.F.)` gave it) from the start.
    ///
    /// Any other name first frees the entry's buffer (0x74fb3c calls 0x75030c: the playing
    /// sound stops) before the new file is loaded. A file that cannot be loaded - `" "`, a
    /// name of blanks only, names none - leaves the entry without a buffer and marked
    /// "not loaded" (0x74fe28 sets +0x1c, which 0x750340 skips the entry for): silent, its
    /// `""` re-fires too, until a `(T.F.)` names a file that loads.
    pub fn play_file_trigger(
        &mut self,
        engine: &AudioEngine,
        trigger: &str,
        file: &str,
        var: &dyn Fn(&str) -> Option<f32>,
        object_to_world: &Mat4,
    ) {
        // too far for `[sound_maxcount]`: 0x74f2e8 plays nothing
        if engine.pack_too_far(self.pack.id) {
            return;
        }
        let trigger = self.announcer(trigger);
        if !engine.enabled
            || !self.sounds.iter().any(|s| {
                s.def
                    .triggers
                    .iter()
                    .any(|d| d.trim().eq_ignore_ascii_case(trigger))
            })
        {
            return;
        }
        if file.is_empty()
            && self
                .awaited
                .iter()
                .any(|(t, _)| t.eq_ignore_ascii_case(trigger))
        {
            return;
        }
        self.awaited
            .retain(|(t, _)| !t.eq_ignore_ascii_case(trigger));
        // (blanks only: no file, and nothing to look for on disk)
        let path = (!file.trim().is_empty())
            .then(|| omsi_cfg::resolve_path(&self.dir, &file_trigger_name(file)));
        if let Some(path) = &path
            && !engine.clips_ready(std::slice::from_ref(path))
        {
            self.free_file_trigger_entries(engine, trigger);
            self.awaited.push((trigger.to_string(), path.clone()));
            return;
        }
        self.play_read_file(engine, trigger, file.is_empty(), path, var, object_to_world);
    }

    /// Plays what [`SoundSet::play_file_trigger`] left to the background once it is read.
    pub(super) fn play_awaited(
        &mut self,
        engine: &AudioEngine,
        var: &dyn Fn(&str) -> Option<f32>,
        object_to_world: &Mat4,
    ) {
        for (trigger, path) in std::mem::take(&mut self.awaited) {
            if engine.clips_ready(std::slice::from_ref(&path)) {
                self.play_read_file(engine, &trigger, false, Some(path), var, object_to_world);
            } else {
                self.awaited.push((trigger, path));
            }
        }
    }

    /// The entries of `trigger` play the file at `path`, or (`again`) the one they have.
    fn play_read_file(
        &mut self,
        engine: &AudioEngine,
        trigger: &str,
        again: bool,
        path: Option<std::path::PathBuf>,
        var: &dyn Fn(&str) -> Option<f32>,
        object_to_world: &Mat4,
    ) {
        let loaded = if again {
            None
        } else {
            let clip = path.and_then(|path| {
                let clip = engine.load_clip(&path);
                if clip.is_none() {
                    warn_missing_once(trigger, &path);
                }
                clip
            });
            let Some(clip) = clip else {
                self.free_file_trigger_entries(engine, trigger);
                return;
            };
            Some(clip)
        };
        let ctx = self.ctx(engine);
        for s in self.sounds.iter_mut() {
            if !s
                .def
                .triggers
                .iter()
                .any(|d| d.trim().eq_ignore_ascii_case(trigger))
            {
                continue;
            }
            if let Some(id) = s.voice.take() {
                engine.stop(id);
            }
            if let Some(clip) = &loaded {
                s.clip = Some(clip.clone());
            }
            // (what a script plays this way is an announcement, whatever file it had first)
            s.announce = true;
            // (none yet: its own file was not found and no `(T.F.)` gave it one)
            let Some(clip) = s.clip.clone() else { continue };
            s.last_gain = 1.0;
            s.last_pitch = 1.0;
            let e = ctx.eval(s, &|n| road::heard(n, var(n)), object_to_world);
            if e.audible && !e.wrong_view {
                s.voice = Some(engine.play(clip, ctx.params(s, &e, false, object_to_world)));
            }
        }
    }

    /// The entries listening to `trigger` after a `(T.F.)` whose file did not load: their
    /// buffer freed (0x75030c stops the playing sound) and none in its place, so they stay
    /// silent until a `(T.F.)` gives them a file that loads (see `play_file_trigger`).
    fn free_file_trigger_entries(&mut self, engine: &AudioEngine, trigger: &str) {
        for s in self.sounds.iter_mut() {
            if s.def
                .triggers
                .iter()
                .any(|d| d.trim().eq_ignore_ascii_case(trigger))
            {
                if let Some(id) = s.voice.take() {
                    engine.stop(id);
                }
                s.clip = None;
            }
        }
    }
}
