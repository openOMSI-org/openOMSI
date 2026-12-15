//! [`EngineRenderer`]: a page on a thread of its own behind the [`HtmlRenderer`] trait.
//!
//! The scripts run in Boa, whose context is not `Send`, so the page (`PageCore`) lives on a
//! worker thread and every call of the trait is a round trip to it: the caller sends what to do
//! and waits for the answer. The caller sees what it saw when the page ran on its own thread.

use super::*;
use crate::page::PageCore;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};

type Job = Box<dyn FnOnce(&mut PageCore) + Send>;

#[derive(Default)]
struct Outbox {
    events: Vec<(String, f32)>,
    triggers: Vec<String>,
    requests: Vec<omsi_sim::htmltex::HtmlRequest>,
    departure_wants: Vec<String>,
}

/// The engine as an [`HtmlRenderer`].
pub struct EngineRenderer {
    tx: Option<mpsc::Sender<Job>>,
    worker: Option<std::thread::JoinHandle<()>>,
    outbox: Arc<Mutex<Outbox>>,
    started: AtomicBool,
    sent_seq: AtomicU64,
    done_seq: Arc<AtomicU64>,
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
        let outbox = Arc::new(Mutex::new(Outbox::default()));
        let outbox_w = Arc::clone(&outbox);
        let done_seq = Arc::new(AtomicU64::new(0));
        let done_seq_w = Arc::clone(&done_seq);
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
                        done_seq_w.fetch_add(1, Ordering::Release);
                        break;
                    }
                    // Publish any script-emitted outputs so the main thread can read them
                    // without extra per-method channel round-trips.
                    let mut st = core.st.borrow_mut();
                    if !st.events.is_empty()
                        || !st.triggers.is_empty()
                        || !st.requests.is_empty()
                        || !st.departure_wants.is_empty()
                    {
                        if let Ok(mut ob) = outbox_w.lock() {
                            ob.events.append(&mut st.events);
                            ob.triggers.append(&mut st.triggers);
                            ob.requests.append(&mut st.requests);
                            ob.departure_wants.append(&mut st.departure_wants);
                        }
                    }
                    drop(st);
                    done_seq_w.fetch_add(1, Ordering::Release);
                }
            })
            .ok();
        let up = worker.is_some() && ready_rx.recv().is_ok();
        EngineRenderer {
            tx: up.then_some(tx),
            worker,
            outbox,
            started: AtomicBool::new(false),
            sent_seq: AtomicU64::new(0),
            done_seq,
        }
    }

    /// Queue `f` on the page's thread without blocking the caller; scripts run first.
    fn send(&self, f: impl FnOnce(&mut PageCore) + Send + 'static) {
        self.started.store(true, Ordering::Release);
        self.send_raw(move |c| {
            c.start();
            f(c);
        });
    }

    /// Queue `f` on the page's thread without blocking the caller, before scripts have run.
    fn send_raw(&self, f: impl FnOnce(&mut PageCore) + Send + 'static) {
        let Some(tx) = self.tx.as_ref() else {
            return;
        };
        self.sent_seq.fetch_add(1, Ordering::Release);
        let _ = tx.send(Box::new(f));
    }

    /// Wait until scripts have started and all queued jobs have published to `outbox`.
    fn flush_outbox(&self) {
        let started = self.started.load(Ordering::Acquire);
        if !started || self.done_seq.load(Ordering::Acquire) < self.sent_seq.load(Ordering::Acquire)
        {
            if !started {
                let _ = self.call(|_| ());
                // Ensure the outbox drain after `call` has published too.
                let _ = self.call_raw(|_| ());
            } else {
                let _ = self.call_raw(|_| ());
            }
        }
    }

    /// Run `f` on the page's thread and wait for its answer; `None` when the page has stopped.
    /// The page's scripts have run by then.
    fn call<R: Send + 'static>(
        &self,
        f: impl FnOnce(&mut PageCore) -> R + Send + 'static,
    ) -> Option<R> {
        self.started.store(true, Ordering::Release);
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
        let tx = self.tx.as_ref()?;
        let (rtx, rrx) = mpsc::channel();
        self.sent_seq.fetch_add(1, Ordering::Release);
        tx.send(Box::new(move |core| {
            let _ = rtx.send(f(core));
        }))
        .ok()?;
        rrx.recv().ok()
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
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
    }
}

impl HtmlRenderer for EngineRenderer {
    fn set_vars(&mut self, num: &[(String, f32)], strs: &[(String, String)]) {
        let (num, strs) = (num.to_vec(), strs.to_vec());
        self.send(move |c| {
            c.clock();
            c.set_vars(&num, &strs);
        });
    }

    fn set_vehicle(&mut self, api: &omsi_sim::vehicle_api::ApiValue) {
        let api = api.clone();
        self.send(move |c| c.omsi_set("vehicle", &api));
    }

    fn set_env(&mut self, env: &omsi_sim::vehicle_api::ApiValue) {
        let env = env.clone();
        self.send(move |c| {
            if matches!(env, omsi_sim::vehicle_api::ApiValue::Map(_)) {
                c.omsi_merge(&env);
            }
        });
    }

    fn pointer(&mut self, x: f32, y: f32, kind: PointerKind) {
        self.send(move |c| {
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
        });
    }

    fn poll_frame(&mut self) -> Option<Vec<u8>> {
        self.call(|c| {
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
        })
        .flatten()
    }

    fn take_events(&mut self) -> Vec<(String, f32)> {
        self.flush_outbox();
        self.outbox
            .lock()
            .map(|mut ob| std::mem::take(&mut ob.events))
            .unwrap_or_default()
    }

    fn take_triggers(&mut self) -> Vec<String> {
        self.flush_outbox();
        self.outbox
            .lock()
            .map(|mut ob| std::mem::take(&mut ob.triggers))
            .unwrap_or_default()
    }

    fn set_asset_dirs(&mut self, dirs: Vec<std::path::PathBuf>) {
        self.send_raw(move |c| {
            let mut st = c.st.borrow_mut();
            st.imgs = Arc::new(ImageStore::new(dirs.clone()));
            st.dirs = dirs;
            st.cache = None;
            c.dirty = true;
        });
    }

    fn set_depot(&mut self, depot: &omsi_sim::vehicle_api::ApiValue) {
        let depot = depot.clone();
        self.send(move |c| c.omsi_set("depot", &depot));
    }

    fn take_requests(&mut self) -> Vec<omsi_sim::htmltex::HtmlRequest> {
        self.flush_outbox();
        self.outbox
            .lock()
            .map(|mut ob| std::mem::take(&mut ob.requests))
            .unwrap_or_default()
    }

    fn set_departures(&mut self, departures: &omsi_sim::vehicle_api::ApiValue) {
        let departures = departures.clone();
        self.send(move |c| c.omsi_set("departures", &departures));
    }

    fn take_departure_wants(&mut self) -> Vec<String> {
        self.flush_outbox();
        self.outbox
            .lock()
            .map(|mut ob| std::mem::take(&mut ob.departure_wants))
            .unwrap_or_default()
    }
}
