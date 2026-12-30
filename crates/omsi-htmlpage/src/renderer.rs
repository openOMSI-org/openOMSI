//! [`EngineRenderer`]: a page on a thread of its own behind the [`HtmlRenderer`] trait.
//!
//! The scripts run in Boa, whose context is not `Send`, so the page (`PageCore`) lives on a
//! worker thread. Vehicle displays can return the last completed picture and its events while
//! the worker draws the next one. Pointer input still takes effect in the same call.

use super::*;
use crate::page::PageCore;
use std::sync::mpsc;

/// Longest the game waits for a page before it goes on without it.
const PAGE_WAIT: std::time::Duration = std::time::Duration::from_secs(10);

type Job = Box<dyn FnOnce(&mut PageCore) + Send>;

/// What a page in the background did since the game last looked.
#[derive(Default)]
struct Done {
    events: Vec<(String, f32)>,
    triggers: Vec<String>,
    requests: Vec<omsi_sim::htmltex::HtmlRequest>,
    departure_wants: Vec<String>,
    frame: Option<Vec<u8>>,
}

impl Done {
    fn take(c: &PageCore, frame: Option<Vec<u8>>) -> Self {
        let mut st = c.st.borrow_mut();
        Self {
            events: std::mem::take(&mut st.events),
            triggers: std::mem::take(&mut st.triggers),
            requests: std::mem::take(&mut st.requests),
            departure_wants: std::mem::take(&mut st.departure_wants),
            frame,
        }
    }

    fn append(&mut self, next: Self) {
        self.events.extend(next.events);
        self.triggers.extend(next.triggers);
        self.requests.extend(next.requests);
        self.departure_wants.extend(next.departure_wants);
        if next.frame.is_some() {
            self.frame = next.frame;
        }
    }
}

/// One update at a time, even when the page takes longer than a frame.
#[derive(Default)]
struct Background {
    pending: Option<(std::time::Instant, mpsc::Receiver<Done>)>,
    done: Done,
}

/// The engine as an [`HtmlRenderer`].
pub struct EngineRenderer {
    tx: Option<mpsc::Sender<Job>>,
    worker: Option<std::thread::JoinHandle<()>>,
    /// The page did not answer in time: it is asked nothing more, nor waited for.
    stuck: std::cell::Cell<bool>,
    background: Option<Background>,
    pub(crate) wait: std::time::Duration,
}

impl EngineRenderer {
    pub fn new(width: u32, height: u32, html: &str) -> EngineRenderer {
        EngineRenderer::with_api(width, height, html, omsi_sim::htmltex::PageApi::Vehicle)
    }

    /// A page whose `window.omsi` is the one of `api` (see [`omsi_sim::htmltex::PageApi`]).
    pub fn with_api(
        width: u32,
        height: u32,
        html: &str,
        api: omsi_sim::htmltex::PageApi,
    ) -> EngineRenderer {
        let (tx, rx) = mpsc::channel::<Job>();
        let (ready_tx, ready_rx) = mpsc::channel::<()>();
        let html = html.to_string();
        let worker = std::thread::Builder::new()
            .name("html page".into())
            // (a script's recursion and the layout of a deep page need room)
            .stack_size(32 << 20)
            .spawn(move || {
                let mut core = PageCore::new(width, height, &html, api);
                let _ = ready_tx.send(());
                while let Ok(job) = rx.recv() {
                    // a script that brings Boa down takes the page with it, not the game
                    let r =
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| job(&mut core)));
                    if r.is_err() {
                        log::warn!("htmltexture: the page stopped after an internal error");
                        break;
                    }
                }
            })
            .ok();
        let up = worker.is_some() && ready_rx.recv().is_ok();
        EngineRenderer {
            tx: up.then_some(tx),
            worker,
            stuck: Default::default(),
            background: None,
            wait: PAGE_WAIT,
        }
    }

    /// Run `f` on the page's thread and wait for its answer; `None` when the page has stopped.
    /// The page's scripts have run by then.
    fn call<R: Send + 'static>(
        &self,
        f: impl FnOnce(&mut PageCore) -> R + Send + 'static,
    ) -> Option<R> {
        self.call_raw(move |c| {
            c.start();
            f(c)
        })
    }

    /// As `call`, before the scripts have run (telling the page its folders).
    fn call_raw<R: Send + 'static>(
        &self,
        f: impl FnOnce(&mut PageCore) -> R + Send + 'static,
    ) -> Option<R> {
        let tx = self.tx.as_ref().filter(|_| !self.stuck.get())?;
        let (rtx, rrx) = mpsc::channel();
        tx.send(Box::new(move |core| {
            let _ = rtx.send(f(core));
        }))
        .ok()?;
        let r = rrx.recv_timeout(self.wait);
        if matches!(r, Err(mpsc::RecvTimeoutError::Timeout)) {
            // shortcut: its thread keeps running, Boa cannot be interrupted from outside; end
            // it with a job executor of our own should such pages turn up
            log::warn!("htmltexture: a page's script does not end, the page is stopped");
            self.stuck.set(true);
        }
        r.ok()
    }

    /// Tell the page something. The game waits until it is done, except in the background.
    fn tell(&self, f: impl FnOnce(&mut PageCore) + Send + 'static) {
        if self.background.is_none() {
            self.call(f);
        } else if let Some(tx) = self.tx.as_ref().filter(|_| !self.stuck.get()) {
            let _ = tx.send(Box::new(move |c| {
                c.start();
                f(c)
            }));
        }
    }

    /// The page's time is set directly (the tests move the clock).
    #[cfg(test)]
    pub(crate) fn set_now(&self, t: f64) {
        self.call(move |c| c.st.borrow_mut().now = t);
    }

    #[cfg(test)]
    pub(crate) fn advance_now(&self, dt: f64) {
        self.call(move |c| c.st.borrow_mut().now += dt);
    }

    #[cfg(test)]
    pub(crate) fn render(&self) -> Vec<u8> {
        self.call(|c| c.render()).unwrap_or_default()
    }

    #[cfg(test)]
    pub(crate) fn run_timers(&self) -> bool {
        self.call(|c| c.run_timers()).unwrap_or(false)
    }

    #[cfg(test)]
    pub(crate) fn run_js(&self, src: &str) -> Result<(), String> {
        let src = src.to_string();
        self.call(move |c| c.eval(&src))
            .unwrap_or_else(|| Err("page stopped".into()))
    }

    #[cfg(test)]
    pub(crate) fn hit_node(&self, x: f32, y: f32) -> usize {
        self.call(move |c| c.st.borrow_mut().hit_node(x, y))
            .unwrap_or(0)
    }

    #[cfg(test)]
    pub(crate) fn node_count(&self) -> usize {
        self.call(|c| c.st.borrow().dom.nodes.len()).unwrap_or(0)
    }

    #[cfg(test)]
    pub(crate) fn by_id(&self, id: &str) -> Option<usize> {
        let id = id.to_string();
        self.call(move |c| c.st.borrow().dom.by_id(&id)).flatten()
    }

    #[cfg(test)]
    pub(crate) fn parent_of(&self, n: usize) -> Option<usize> {
        self.call(move |c| c.st.borrow().dom.nodes[n].parent)
            .flatten()
    }

    #[cfg(test)]
    pub(crate) fn text_of(&self, id: &str) -> Option<String> {
        let id = id.to_string();
        self.call(move |c| {
            let st = c.st.borrow();
            st.dom.by_id(&id).map(|i| st.dom.text_of(i))
        })
        .flatten()
    }
}

impl Drop for EngineRenderer {
    fn drop(&mut self) {
        self.tx = None;
        // A background script may still be running when its bus leaves the scene.
        if let Some(w) = self
            .worker
            .take()
            .filter(|_| !self.stuck.get() && self.background.is_none())
        {
            let _ = w.join();
        }
    }
}

/// The page's picture, if it changed since the last one.
fn new_frame(c: &mut PageCore) -> Option<Vec<u8>> {
    c.clock();
    c.run_timers();
    let generation = c.st.borrow().dom.generation;
    if !c.dirty && generation == c.rendered_gen {
        return None;
    }
    c.dirty = false;
    let frame = c.render();
    c.rendered_gen = c.st.borrow().dom.generation;
    Some(frame)
}

impl HtmlRenderer for EngineRenderer {
    fn set_vars(&mut self, num: &[(String, f32)], strs: &[(String, String)]) {
        let (num, strs) = (num.to_vec(), strs.to_vec());
        self.tell(move |c| {
            c.clock();
            c.set_vars(&num, &strs);
        });
    }

    fn set_vehicle(&mut self, api: &omsi_sim::vehicle_api::ApiValue) {
        let api = api.clone();
        self.tell(move |c| c.omsi_set("vehicle", &api));
    }

    fn set_env(&mut self, env: &omsi_sim::vehicle_api::ApiValue) {
        let env = env.clone();
        self.tell(move |c| {
            if matches!(env, omsi_sim::vehicle_api::ApiValue::Map(_)) {
                c.omsi_merge(&env);
            }
        });
    }

    fn pointer(&mut self, x: f32, y: f32, kind: PointerKind) {
        let background = self.background.is_some();
        let result = self.call(move |c| {
            c.clock();
            let node = c.st.borrow_mut().hit_node(x, y);
            match kind {
                PointerKind::Down => {
                    c.pressed = true;
                    c.dispatch(node, "pointerdown", x, y);
                    c.dispatch(node, "mousedown", x, y);
                }
                PointerKind::Up => {
                    c.dispatch(node, "pointerup", x, y);
                    c.dispatch(node, "mouseup", x, y);
                    if std::mem::take(&mut c.pressed) {
                        c.dispatch(node, "click", x, y);
                    }
                }
                PointerKind::Move => c.dispatch(node, "mousemove", x, y),
            }
            background.then(|| Done::take(c, None))
        });
        if let Some(Some(input)) = result {
            // Commands run in order, so the preceding frame has also replied.
            self.busy();
            if let Some(b) = &mut self.background {
                b.done.append(input);
            }
        }
    }

    fn take_finished_frame(&mut self) -> Option<Vec<u8>> {
        if self.busy() {
            return None;
        }
        self.background.as_mut()?.done.frame.take()
    }

    fn poll_frame(&mut self) -> Option<Vec<u8>> {
        if self.busy() || self.stuck.get() {
            return None;
        }
        if let Some(b) = self.background.as_mut() {
            let frame = b.done.frame.take();
            let (rtx, rrx) = mpsc::channel();
            let tx = self.tx.as_ref()?;
            tx.send(Box::new(move |c| {
                c.start();
                let frame = new_frame(c);
                let _ = rtx.send(Done::take(c, frame));
                c.sweep();
            }))
            .ok()?;
            b.pending = Some((std::time::Instant::now(), rrx));
            return frame;
        }
        let frame = self.call(new_frame);
        // (the last call of a frame: the game does not wait for this one)
        if let Some(tx) = self.tx.as_ref().filter(|_| !self.stuck.get()) {
            let _ = tx.send(Box::new(PageCore::sweep));
        }
        frame.flatten()
    }

    fn take_events(&mut self) -> Vec<(String, f32)> {
        if let Some(b) = self.background.as_mut() {
            return std::mem::take(&mut b.done.events);
        }
        self.call(|c| std::mem::take(&mut c.st.borrow_mut().events))
            .unwrap_or_default()
    }

    fn take_triggers(&mut self) -> Vec<String> {
        if let Some(b) = self.background.as_mut() {
            return std::mem::take(&mut b.done.triggers);
        }
        self.call(|c| std::mem::take(&mut c.st.borrow_mut().triggers))
            .unwrap_or_default()
    }

    fn set_asset_dirs(&mut self, dirs: Vec<std::path::PathBuf>) {
        self.call_raw(move |c| {
            let mut st = c.st.borrow_mut();
            st.imgs = Arc::new(ImageStore::new(dirs.clone()));
            st.dirs = dirs;
            st.cache = None;
            c.dirty = true;
        });
    }

    fn set_background(&mut self) {
        self.background.get_or_insert_with(Default::default);
    }

    fn busy(&mut self) -> bool {
        let Some(b) = self.background.as_mut() else {
            return false;
        };
        let Some((start, rx)) = b.pending.as_ref() else {
            return false;
        };
        match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) if start.elapsed() < self.wait => return true,
            Err(mpsc::TryRecvError::Empty) => {
                log::warn!("htmltexture: a background page did not answer in time");
                self.stuck.set(true);
            }
            Err(mpsc::TryRecvError::Disconnected) => self.stuck.set(true),
            Ok(done) => b.done.append(done),
        }
        b.pending = None;
        false
    }

    fn set_depot(&mut self, depot: &omsi_sim::vehicle_api::ApiValue) {
        let depot = depot.clone();
        self.tell(move |c| c.omsi_set("depot", &depot));
    }

    fn take_requests(&mut self) -> Vec<omsi_sim::htmltex::HtmlRequest> {
        if let Some(b) = self.background.as_mut() {
            return std::mem::take(&mut b.done.requests);
        }
        self.call(|c| std::mem::take(&mut c.st.borrow_mut().requests))
            .unwrap_or_default()
    }

    fn set_departures(&mut self, departures: &omsi_sim::vehicle_api::ApiValue) {
        let departures = departures.clone();
        self.tell(move |c| c.omsi_set("departures", &departures));
    }

    fn take_departure_wants(&mut self) -> Vec<String> {
        if let Some(b) = self.background.as_mut() {
            return std::mem::take(&mut b.done.departure_wants);
        }
        self.call(|c| std::mem::take(&mut c.st.borrow_mut().departure_wants))
            .unwrap_or_default()
    }

    // shortcut: without what the scripts themselves hold, count it once Boa tells its heap's size
    fn memory(&self) -> omsi_sim::htmltex::PageMemory {
        self.call(|c| {
            let st = c.st.borrow();
            omsi_sim::htmltex::PageMemory {
                page: st.dom.bytes(),
                pictures: st.imgs.bytes(),
            }
        })
        .unwrap_or_default()
    }
}
