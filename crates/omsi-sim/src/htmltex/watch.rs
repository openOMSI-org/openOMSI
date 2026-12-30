//! The memory of the pages: counted once a minute, and a page that fills it is started again.

use super::*;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

const EVERY: Duration = Duration::from_secs(60);
/// A page's scripts and elements; the pictures have a budget of their own.
const PAGE_LIMIT: usize = 64 * 1024 * 1024;
const MOST_RESTARTS: u32 = 3;
/// A page that lasted this long since it was started again has its restarts back.
const HELD_WELL: Duration = Duration::from_secs(30 * 60);

static PAGES: AtomicUsize = AtomicUsize::new(0);
static PAGE_BYTES: AtomicUsize = AtomicUsize::new(0);
static PICTURE_BYTES: AtomicUsize = AtomicUsize::new(0);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PageMemory {
    pub page: usize,
    pub pictures: usize,
}

/// How many pages there are and what they held when they were last counted.
pub fn pages_memory() -> (usize, PageMemory) {
    let held = PageMemory {
        page: PAGE_BYTES.load(Relaxed),
        pictures: PICTURE_BYTES.load(Relaxed),
    };
    (PAGES.load(Relaxed), held)
}

pub(super) struct PageWatch {
    html: Arc<str>,
    api: PageApi,
    pub(super) dirs: Vec<PathBuf>,
    counted: PageMemory,
    next: Instant,
    restarts: u32,
    restarted: Option<Instant>,
}

/// The same text once for all the vehicles that show it.
fn shared(html: &str) -> Arc<str> {
    static TEXTS: Mutex<Vec<Weak<str>>> = Mutex::new(Vec::new());
    let mut texts = TEXTS.lock().unwrap();
    texts.retain(|t| t.strong_count() > 0);
    if let Some(t) = texts
        .iter()
        .filter_map(Weak::upgrade)
        .find(|t| **t == *html)
    {
        return t;
    }
    let t: Arc<str> = html.into();
    texts.push(Arc::downgrade(&t));
    t
}

impl PageWatch {
    pub(super) fn new(html: &str, api: PageApi) -> PageWatch {
        PAGES.fetch_add(1, Relaxed);
        PageWatch {
            html: shared(html),
            api,
            dirs: Vec::new(),
            counted: PageMemory::default(),
            next: Instant::now() + EVERY,
            restarts: 0,
            restarted: None,
        }
    }

    /// The end of the page's folder only: the whole path may hold the player's name.
    fn name(&self) -> String {
        let dir = self.dirs.first().map(PathBuf::as_path);
        let parts: Vec<_> = dir.unwrap_or(Path::new("?")).iter().collect();
        parts[parts.len().saturating_sub(3)..]
            .iter()
            .collect::<PathBuf>()
            .display()
            .to_string()
    }

    fn count(&mut self, now: PageMemory) {
        PAGE_BYTES.fetch_add(now.page, Relaxed);
        PAGE_BYTES.fetch_sub(self.counted.page, Relaxed);
        PICTURE_BYTES.fetch_add(now.pictures, Relaxed);
        PICTURE_BYTES.fetch_sub(self.counted.pictures, Relaxed);
        self.counted = now;
    }
}

impl Drop for PageWatch {
    fn drop(&mut self) {
        PAGES.fetch_sub(1, Relaxed);
        self.count(PageMemory::default());
    }
}

impl HtmlTexture {
    pub(crate) fn watch_memory(&mut self) {
        self.watch_memory_at(Instant::now());
    }

    pub(crate) fn watch_memory_at(&mut self, now: Instant) {
        if now < self.watch.next || self.renderer.busy() {
            return;
        }
        self.watch.next = now + EVERY;
        let held = self.renderer.memory();
        self.watch.count(held);
        if held.page <= PAGE_LIMIT {
            return;
        }
        let mb = held.page / 1_000_000;
        let name = self.watch.name();
        self.watch.count(PageMemory::default());
        if self.watch.restarted.is_some_and(|t| now - t >= HELD_WELL) {
            self.watch.restarts = 0;
        }
        if self.watch.restarts == MOST_RESTARTS {
            log::warn!(
                "memory: the display page of {name} held {mb} MB again: it is stopped and keeps its last picture"
            );
            self.renderer = Box::new(NoPage);
            return;
        }
        self.watch.restarts += 1;
        self.watch.restarted = Some(now);
        log::warn!("memory: the display page of {name} held {mb} MB: it is started again");
        let html = self.watch.html.clone();
        self.renderer = make_renderer(self.width, self.height, &html, self.watch.api);
        self.renderer.set_asset_dirs(self.watch.dirs.clone());
        self.last_num.clear();
        self.last_str.clear();
        self.last_api = None;
        self.last_env = None;
        self.last_departures = None;
        self.started = false;
    }
}

#[cfg(test)]
impl HtmlTexture {
    pub(crate) fn look_at_the_next_update(&mut self) {
        self.watch.next = Instant::now();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Greedy;

    impl HtmlRenderer for Greedy {
        fn set_vars(&mut self, _num: &[(String, f32)], _strs: &[(String, String)]) {}
        fn poll_frame(&mut self) -> Option<Vec<u8>> {
            None
        }
        fn take_events(&mut self) -> Vec<(String, f32)> {
            Vec::new()
        }
        fn memory(&self) -> PageMemory {
            PageMemory {
                page: PAGE_LIMIT + 1,
                pictures: 7,
            }
        }
    }

    #[test]
    fn a_page_that_fills_the_memory_starts_again_then_stops() {
        let mut page = HtmlTexture::new(0, 4, 4, "<p>x</p>");
        let mut now = Instant::now();
        page.renderer = Box::new(Greedy);
        page.started = true;
        page.watch_memory_at(now);
        assert!(page.started, "looked at before its minute");
        let mut fill = |page: &mut HtmlTexture, wait: Duration| {
            page.renderer = Box::new(Greedy);
            page.started = true;
            now += wait;
            page.watch_memory_at(now);
            assert_eq!(page.renderer.memory(), PageMemory::default());
            !page.started
        };
        for _ in 0..MOST_RESTARTS {
            assert!(fill(&mut page, EVERY));
        }
        assert!(!fill(&mut page, EVERY), "stopped");

        let mut slow = HtmlTexture::new(0, 4, 4, "<p>x</p>");
        for _ in 0..MOST_RESTARTS * 3 {
            assert!(fill(&mut slow, HELD_WELL), "a slow leak never stops a page");
        }
    }
}
