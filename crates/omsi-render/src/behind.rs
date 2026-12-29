//! The end of a window's frame - its commands finished, submitted and shown - on a thread of
//! its own, while the game prepares the next frame. wgpu holds back whatever would slip into
//! the queue before it (`wgpu::behind`), so the picture stays the one drawn in turn.

use std::sync::{Mutex, OnceLock, mpsc};

type Job = (wgpu::behind::Behind, Box<dyn FnOnce() + Send>);

/// A panic of that thread, for the next frame to end the game with as if it were its own.
static PANIC: Mutex<Option<Box<dyn std::any::Any + Send>>> = Mutex::new(None);

fn thread() -> Option<&'static mpsc::Sender<Job>> {
    static THREAD: OnceLock<Option<mpsc::Sender<Job>>> = OnceLock::new();
    THREAD
        .get_or_init(|| {
            let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
            if cores < 3 || omsi_cfg::flags::OMSI_NO_FRAME_THREAD.is_set() {
                return None;
            }
            let (send, jobs) = mpsc::channel::<Job>();
            std::thread::Builder::new()
                .name("end of the frame".into())
                .spawn(move || {
                    for (behind, job) in jobs {
                        let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            behind.run(job)
                        }));
                        if let Err(panic) = done {
                            *PANIC.lock().unwrap_or_else(|e| e.into_inner()) = Some(panic);
                        }
                    }
                })
                .ok()
                .map(|_| send)
        })
        .as_ref()
}

pub(crate) fn available() -> bool {
    thread().is_some()
}

/// Does `job` after those handed over before it: on the thread, or here where there is none.
pub(crate) fn hand_over(job: impl FnOnce() + Send + 'static) {
    if let Some(panic) = PANIC.lock().unwrap_or_else(|e| e.into_inner()).take() {
        std::panic::resume_unwind(panic);
    }
    match thread() {
        Some(send) => {
            let _ = send.send((wgpu::behind::Behind::new(), Box::new(job)));
        }
        None => job(),
    }
}
