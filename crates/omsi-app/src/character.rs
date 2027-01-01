//! The player's driver character (Settings → "Driver's character"): looks for the avatars it
//! is one of, and changes the figure at the wheel and on foot when another is picked or the
//! one picked has been read (`omsi_scene::driver::character`).

use crate::App;
use crate::driver::{DriverFigure, character, player_type};
use omsi_sim::human::avatar::AvatarInfo;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// The name of character `id`: what it is and which one of those, or the `.hum` label.
pub(crate) fn name(id: &str) -> Option<String> {
    if let Some((_, what, n)) = character::all().find(|c| c.0 == id) {
        return Some(format!("{} {n}", omsi_ui::tr(what)));
    }
    character::human_label(id)
}

/// Looks for the avatars now and then until they are there; `wanted`: downloads them. Says
/// whether the download has just begun.
fn look_for_avatars(wanted: bool) -> bool {
    static NEXT: parking_lot::Mutex<Option<Instant>> = parking_lot::Mutex::new(None);
    static SAID: AtomicBool = AtomicBool::new(false);
    if character::known() {
        return false;
    }
    let mut next = NEXT.lock();
    if next.is_some_and(|t| Instant::now() < t) {
        return false;
    }
    *next = Some(Instant::now() + Duration::from_secs(3));
    drop(next);
    omsi_scene::threads::background_pool().spawn(move || {
        match omsi_platform::avatars::find_dir() {
            Some(dir) => {
                character::install(omsi_platform::avatars::load(&dir).into_iter().map(|a| {
                    let info = AvatarInfo {
                        id: a.id,
                        female: a.female,
                        child: a.child,
                    };
                    (info, a.file)
                }));
            }
            None if wanted => omsi_platform::avatars::fetch_if_missing(),
            None => {}
        }
    });
    wanted && omsi_platform::avatars::fetching() && !SAID.swap(true, Ordering::Relaxed)
}

/// The character `id` before a picture's bus is made; the avatars are not downloaded for it.
pub(crate) fn choose_for_picture(id: &str, root: &std::path::Path) {
    crate::driver::wait_for_hands();
    if id.is_empty() {
        return;
    }
    let late = Instant::now() + Duration::from_secs(20);
    if character::is_avatar_id(id) {
        look_for_avatars(false);
        while !character::known() && Instant::now() < late {
            std::thread::sleep(Duration::from_millis(20));
            if omsi_platform::avatars::find_dir().is_none() {
                return;
            }
        }
    }
    character::choose_in(id, root);
    while character::reading_mine() && Instant::now() < late {
        std::thread::sleep(Duration::from_millis(20));
    }
}

impl App {
    /// Once a frame.
    pub(crate) fn frame_character(&mut self) {
        static SEEN: AtomicU64 = AtomicU64::new(0);
        static CHOSEN: parking_lot::Mutex<Option<(String, PathBuf, bool)>> =
            parking_lot::Mutex::new(None);
        let (pick, root) = (&self.settings.driver_character, &self.args.root);
        let mut chosen = CHOSEN.lock();
        let wanted = match chosen.as_ref().filter(|c| c.0 == *pick && c.1 == *root) {
            Some(c) => c.2,
            None => {
                character::choose_in(pick, root);
                let wanted = character::is_avatar_id(pick);
                *chosen = Some((pick.clone(), root.clone(), wanted));
                wanted
            }
        };
        drop(chosen);
        // (another player's character is drawn too where the avatars are, not fetched for it)
        if (wanted || self.net.lan.is_some()) && look_for_avatars(wanted) {
            let text =
                "Downloading the characters (about 250 MB): yours appears when they are here";
            self.service_msg = Some((omsi_ui::i18n::tr_fill(text, &[]), 8.0));
        }
        let now = character::generation();
        // (while the new one is read, the old one stays)
        if SEEN.load(Ordering::Relaxed) == now || character::reading_mine() {
            return;
        }
        let (Some(w), Some(r), Some(scene)) = (
            self.world.as_deref(),
            self.renderer.as_ref(),
            self.scene.as_mut(),
        ) else {
            return;
        };
        SEEN.store(now, Ordering::Relaxed);
        let Some(ty) = player_type(w) else { return };
        if let Some(p) = self.player.as_mut() {
            let same = |d: &DriverFigure| Arc::ptr_eq(&d.human_type(), &ty);
            if !p.driver.as_ref().is_some_and(same) {
                if let Some(d) = p.driver.take() {
                    d.release(r, scene);
                }
                p.driver = DriverFigure::new_player(w, r, scene, &p.vehicle);
            }
        }
        if let (Some(f), Some(h)) = (self.session.on_foot.as_mut(), self.session.humans.as_mut()) {
            f.dress(h, ty);
        }
    }
}
