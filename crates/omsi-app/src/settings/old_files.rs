use super::Settings;

impl Settings {
    /// The launcher wrote its default `sim_thread=0` for everybody before version 7, and
    /// `min_fps=0` before version 8.
    pub(super) fn launcher_defaults_from_old_file(&mut self, version: u32) {
        self.sim_thread |= version < 7 && Self::default().sim_thread;
        if version < 8 && self.min_fps == 0 {
            self.min_fps = Self::default().min_fps;
        }
    }
}
