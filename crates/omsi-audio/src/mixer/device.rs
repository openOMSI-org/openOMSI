//! The output device's thread: it owns the cpal stream (on some platforms a stream may not
//! leave the thread that made it, and the engine must be free to move to the simulation's
//! thread), opens it again when asked, and looks every two seconds whether the system's
//! default output changed.

use super::render::{MixerCell, Reverb, Shared};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// The engine's end of the device thread.
pub(super) struct DeviceThread {
    open: Option<mpsc::Sender<()>>,
    opened: mpsc::Receiver<Option<String>>,
    join: Option<std::thread::JoinHandle<()>>,
}

impl DeviceThread {
    /// The thread, with the stream opened on the default device: `None` when no thread
    /// could be started.
    pub(super) fn start(
        shared: Arc<Shared>,
        mixer: Arc<MixerCell>,
        reopen: Arc<AtomicBool>,
    ) -> Option<DeviceThread> {
        let (open_tx, open_rx) = mpsc::channel::<()>();
        let (done_tx, done_rx) = mpsc::channel();
        let join = std::thread::Builder::new()
            .name("audio device".into())
            .spawn(move || run(open_rx, done_tx, &shared, &mixer, &reopen))
            .ok()?;
        Some(DeviceThread {
            open: Some(open_tx),
            opened: done_rx,
            join: Some(join),
        })
    }

    /// Play on the system's default output device from now on: the name of the device
    /// played on, `None` when no stream plays.
    pub(super) fn open(&self) -> Option<String> {
        self.open.as_ref()?.send(()).ok()?;
        self.opened.recv().ok().flatten()
    }
}

impl Drop for DeviceThread {
    /// The stream is closed before the engine is gone (playback stops when it is dropped).
    fn drop(&mut self) {
        self.open.take();
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

fn run(
    open: mpsc::Receiver<()>,
    opened: mpsc::Sender<Option<String>>,
    shared: &Arc<Shared>,
    mixer: &Arc<MixerCell>,
    reopen: &Arc<AtomicBool>,
) {
    let mut stream: Option<cpal::Stream> = None;
    // The default device's name the watcher saw last (from the first stream on; no stream
    // at the start, no watching).
    let mut watched: Option<String> = None;
    let mut next_look = Instant::now() + Duration::from_secs(2);
    loop {
        match open.recv_timeout(next_look.saturating_duration_since(Instant::now())) {
            Ok(()) => {
                // (the old stream first: some drivers give a device to one stream at a time)
                stream = None;
                let name = open_default(shared, mixer, reopen).map(|(s, name)| {
                    stream = Some(s);
                    name
                });
                if watched.is_none() {
                    if let Some(n) = &name {
                        watched = Some(n.clone());
                        next_look = Instant::now() + Duration::from_secs(2);
                    }
                }
                let _ = opened.send(name);
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                next_look = Instant::now() + Duration::from_secs(2);
                if let Some(current) = watched.as_mut() {
                    let name = cpal::default_host()
                        .default_output_device()
                        .and_then(|d| d.name().ok())
                        .unwrap_or_default();
                    if name != *current {
                        *current = name;
                        reopen.store(true, Ordering::Relaxed);
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    drop(stream);
}

/// A stream on the system's default output device, mixing from `mixer`, with the device's
/// name.
fn open_default(
    shared: &Arc<Shared>,
    mixer: &Arc<MixerCell>,
    reopen: &Arc<AtomicBool>,
) -> Option<(cpal::Stream, String)> {
    let host = cpal::default_host();
    let Some(dev) = host.default_output_device() else {
        log::warn!("audio: no output device");
        return None;
    };
    let name = dev.name().unwrap_or_default();
    let cfg = match dev.default_output_config() {
        Ok(c) => c,
        Err(e) => {
            log::warn!("audio: no output config on {name}: {e}");
            return None;
        }
    };
    let (rate, ch) = (cfg.sample_rate().0, cfg.channels().max(1) as usize);
    shared.sample_rate.store(rate, Ordering::Relaxed);
    shared.channels.store(ch, Ordering::Relaxed);
    let cell = mixer.clone();
    let lost = reopen.clone();
    // (the echo's delay lines for this device's format, made here: the callback allocates
    // nothing; the mixer's old ones are let go of with the stream)
    let mut spare = Reverb::ready(rate, ch);
    let mut errors = StreamErrors::default();
    let stream = dev.build_output_stream(
        &cfg.config(),
        move |data: &mut [f32], _| {
            let mixed = cell.try_with(|m| {
                m.adopt_reverb(&mut spare);
                m.render(data)
            });
            if mixed.is_none() {
                data.fill(0.0);
            }
        },
        move |e| {
            let now = Instant::now();
            // (a lost device, or one that keeps failing: a driver's hiccups are not worth a
            // new stream)
            if errors.note(now) || matches!(e, cpal::StreamError::DeviceNotAvailable) {
                lost.store(true, Ordering::Relaxed);
            }
            match errors.report(now) {
                Report::Now => log::warn!("audio stream error: {e}"),
                Report::Repeated(n) => {
                    log::warn!("audio stream error, {n} more times since: {e}")
                }
                Report::Quiet => {}
            }
        },
        None,
    );
    match stream {
        Ok(s) => {
            if let Err(e) = s.play() {
                log::warn!("audio: cannot start stream: {e}");
            }
            log::info!(
                "audio: playing on {name} ({} Hz, {} channels)",
                rate,
                cfg.channels()
            );
            Some((s, name))
        }
        Err(e) => {
            log::warn!("audio: cannot open stream on {name}: {e}");
            None
        }
    }
}

/// How long errors must keep coming before the stream is given up and opened again.
const FAILING_FOR: Duration = Duration::from_secs(1);
/// At most one log line per this long about the errors of one stream.
const LOG_EVERY: Duration = Duration::from_secs(5);

/// What to write in the log about an error.
#[derive(Debug, PartialEq)]
enum Report {
    /// The error itself.
    Now,
    /// The error, with how many more came since the last line.
    Repeated(u64),
    /// Nothing: a line was written a moment ago.
    Quiet,
}

/// The errors of one stream. A device that drops out for a moment can leave its stream
/// failing for good (ALSA's poll() returning POLLERR), and cpal then reports the same error
/// hundreds of thousands of times a second: written each time, it filled the log with
/// a million lines and stalled the game (#4598).
#[derive(Default)]
struct StreamErrors {
    /// When the current run of errors started and when its last one came.
    run: Option<(Instant, Instant)>,
    /// When the last line was written.
    logged: Option<Instant>,
    /// Errors not written since then.
    unlogged: u64,
}

impl StreamErrors {
    /// Count an error: whether the stream has been failing long enough to be opened again
    /// (errors more than `FAILING_FOR` apart are separate hiccups).
    fn note(&mut self, now: Instant) -> bool {
        let start = match self.run {
            Some((start, last)) if now.saturating_duration_since(last) < FAILING_FOR => start,
            _ => now,
        };
        self.run = Some((start, now));
        now.saturating_duration_since(start) >= FAILING_FOR
    }

    /// What to log about an error that came at `now`.
    fn report(&mut self, now: Instant) -> Report {
        match self.logged {
            Some(t) if now.saturating_duration_since(t) < LOG_EVERY => {
                self.unlogged += 1;
                Report::Quiet
            }
            _ => {
                self.logged = Some(now);
                match std::mem::take(&mut self.unlogged) {
                    0 => Report::Now,
                    n => Report::Repeated(n),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stream failing 1000 times a second for 12 s writes three lines, not 12 000, and
    /// asks to be opened again once it has failed for a second.
    #[test]
    fn a_flood_of_errors_writes_a_few_lines_and_reopens() {
        let t0 = Instant::now();
        let mut errs = StreamErrors::default();
        let (mut lines, mut reopen_at) = (Vec::new(), None);
        for i in 0..12_000u64 {
            let now = t0 + Duration::from_millis(i);
            if errs.note(now) && reopen_at.is_none() {
                reopen_at = Some(i);
            }
            match errs.report(now) {
                Report::Quiet => {}
                r => lines.push(r),
            }
        }
        assert_eq!(
            lines,
            [Report::Now, Report::Repeated(4999), Report::Repeated(4999)]
        );
        assert_eq!(reopen_at, Some(1000));
    }

    /// Hiccups seconds apart are each written and never reopen the stream.
    #[test]
    fn hiccups_are_logged_and_keep_the_stream() {
        let t0 = Instant::now();
        let mut errs = StreamErrors::default();
        for i in 0..5 {
            let now = t0 + Duration::from_secs(6 * i);
            assert!(!errs.note(now));
            assert_eq!(errs.report(now), Report::Now);
        }
    }
}
