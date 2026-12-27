//! The game's logger: every line without the players' internet addresses (`omsi_lan::logmask`).

pub(crate) use omsi_lan::logmask::with_record;

/// The logger of the game: env_logger's, every line it is given with the public addresses cut.
pub(crate) fn init() {
    let inner =
        env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).build();
    let max = inner.filter();
    if log::set_boxed_logger(Box::new(Masked(inner))).is_ok() {
        log::set_max_level(max);
    }
}

struct Masked(env_logger::Logger);

impl log::Log for Masked {
    fn enabled(&self, m: &log::Metadata) -> bool {
        self.0.enabled(m)
    }

    fn log(&self, r: &log::Record) {
        if !self.0.matches(r) {
            return;
        }
        with_record(r, |r| self.0.log(r));
    }

    fn flush(&self) {
        self.0.flush()
    }
}
