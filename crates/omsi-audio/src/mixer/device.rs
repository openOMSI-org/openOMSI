//! The output device's thread: it owns the cpal stream (on some platforms a stream may not
//! leave the thread that made it, and the engine must be free to move to the simulation's
//! thread), opens it again when asked, and looks every two seconds whether the system's
//! default output changed.

use super::headset::is_headset;
use super::render::{MixerCell, Reverb, Shared};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::str::FromStr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// What the callback last saw: frames per call, and how long from the call to the sound
/// leaving the device (cpal's timestamps), written once to the log.
static CALL_FRAMES: AtomicU32 = AtomicU32::new(0);
static OUT_LATENCY_US: AtomicU32 = AtomicU32::new(0);
static AWAY: AtomicBool = AtomicBool::new(false);

/// A phone put the app into the background, or brought it back: Android goes on playing
/// an app it no longer shows.
pub fn set_away(away: bool) {
    AWAY.store(away, Ordering::Relaxed);
}

/// What the device plays: the mix, or silence while the app is away or the mixer is held.
fn fill<R>(data: &mut [f32], away: bool, mix: impl FnOnce(&mut [f32]) -> Option<R>) {
    if away || mix(data).is_none() {
        data.fill(0.0);
    }
}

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
        output_id: Arc<parking_lot::Mutex<String>>,
    ) -> Option<DeviceThread> {
        let (open_tx, open_rx) = mpsc::channel::<()>();
        let (done_tx, done_rx) = mpsc::channel();
        let join = std::thread::Builder::new()
            .name("audio device".into())
            .spawn(move || run(open_rx, done_tx, &shared, &mixer, &reopen, &output_id))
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
        if !self.request_open() {
            return None;
        }
        self.opened.recv().ok().flatten()
    }

    pub(super) fn request_open(&self) -> bool {
        self.open
            .as_ref()
            .is_some_and(|sender| sender.send(()).is_ok())
    }

    pub(super) fn try_opened(&self) -> std::task::Poll<Option<String>> {
        match self.opened.try_recv() {
            Ok(name) => std::task::Poll::Ready(name),
            Err(mpsc::TryRecvError::Empty) => std::task::Poll::Pending,
            Err(mpsc::TryRecvError::Disconnected) => std::task::Poll::Ready(None),
        }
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
    output_id: &Arc<parking_lot::Mutex<String>>,
) {
    let mut stream: Option<cpal::Stream> = None;
    // The default device's name the watcher saw last (from the first stream on; no stream
    // at the start, no watching).
    let mut watched: Option<String> = None;
    let mut retry = Retry::default();
    let mut next_look = Instant::now() + Duration::from_secs(2);
    let mut latency_written = false;
    let mut selected_available = false;
    let mut using_default = true;
    let mut retry_selected_at = None;
    loop {
        match open.recv_timeout(next_look.saturating_duration_since(Instant::now())) {
            Ok(()) => {
                // (the old stream first: some drivers give a device to one stream at a time)
                stream = None;
                CALL_FRAMES.store(0, Ordering::Relaxed);
                latency_written = false;
                let selected = output_id.lock().clone();
                let selected_exists = !selected.is_empty() && output_device(&selected).is_some();
                let name = match open_device(shared, mixer, reopen, &selected) {
                    Ok((s, name, fell_back)) => {
                        let failed = retry.opened();
                        if failed > 0 {
                            log::info!("audio: output back after {failed} failed attempts");
                        }
                        stream = Some(s);
                        using_default = fell_back || selected.is_empty();
                        retry_selected_at = (fell_back && selected_exists)
                            .then(|| Instant::now() + Duration::from_secs(30));
                        Some(name)
                    }
                    Err(why) => {
                        // (at the start, no device: nothing played, nothing to try again)
                        let write = retry.failed(Instant::now());
                        if write {
                            log::warn!("audio: {why}");
                        } else {
                            log::debug!("audio: {why}");
                        }
                        None
                    }
                };
                if name.is_some() {
                    watched = default_output_key();
                    next_look = Instant::now() + Duration::from_secs(2);
                }
                selected_available = selected_exists;
                let _ = opened.send(name);
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                next_look = Instant::now() + Duration::from_secs(2);
                let frames = CALL_FRAMES.load(Ordering::Relaxed);
                if !latency_written && frames > 0 {
                    latency_written = true;
                    let rate = shared.sample_rate.load(Ordering::Relaxed).max(1);
                    log::info!(
                        "audio: {frames} frames per call ({:.1} ms), output latency {:.1} ms",
                        frames as f64 * 1000.0 / rate as f64,
                        OUT_LATENCY_US.load(Ordering::Relaxed) as f64 / 1000.0
                    );
                }
                // (the device went away and opening failed: tried again, less and less often)
                if retry.due(Instant::now()) {
                    reopen.store(true, Ordering::Relaxed);
                }
                let selected = output_id.lock().clone();
                let current_default = default_output_key();
                let default_changed = current_default != watched;
                if default_changed {
                    watched = current_default;
                }
                if !selected.is_empty() {
                    let available = output_device(&selected).is_some();
                    if should_reopen(
                        selected_available,
                        available,
                        using_default,
                        default_changed,
                    ) {
                        reopen.store(true, Ordering::Relaxed);
                    }
                    selected_available = available;
                    if using_default
                        && available
                        && retry_selected_at.is_some_and(|at| Instant::now() >= at)
                    {
                        reopen.store(true, Ordering::Relaxed);
                        retry_selected_at = Some(Instant::now() + Duration::from_secs(30));
                    }
                }
                if selected.is_empty()
                    && should_reopen(false, false, using_default, default_changed)
                {
                    reopen.store(true, Ordering::Relaxed);
                }
                if selected.is_empty() || using_default {
                    let device = cpal::default_host().default_output_device();
                    // (headphones in the same device's socket keep its name)
                    let headset = device.as_ref().is_some_and(is_headset);
                    shared.headset.store(headset, Ordering::Relaxed);
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    drop(stream);
}

fn should_reopen(
    was_selected_available: bool,
    selected_available: bool,
    using_default: bool,
    default_changed: bool,
) -> bool {
    was_selected_available != selected_available || (using_default && default_changed)
}

/// A stream on the system's default output device, mixing from `mixer`, with the device's
/// name; why there is none (written by the caller, which knows whether it is news).
fn open_device(
    shared: &Arc<Shared>,
    mixer: &Arc<MixerCell>,
    reopen: &Arc<AtomicBool>,
    selected: &str,
) -> Result<(cpal::Stream, String, bool), String> {
    let host = cpal::default_host();
    let chosen = (!selected.is_empty())
        .then(|| cpal::DeviceId::from_str(selected).ok())
        .flatten()
        .and_then(|id| host.device_by_id(&id));
    let default = host.default_output_device();
    let selected_set = !selected.is_empty();
    if chosen.is_none() && default.is_none() {
        return Err("no output device".into());
    }
    let chosen_id = chosen.as_ref().and_then(chosen_device_id);
    let default = default.filter(|device| {
        chosen_id
            .as_ref()
            .is_none_or(|id| chosen_device_id(device).as_ref() != Some(id))
    });
    try_selected_then_default(chosen, default, |device| {
        open_stream(shared, mixer, reopen, device)
    })
    .map(|((stream, name), fell_back)| (stream, name, selected_set && fell_back))
}

fn try_selected_then_default<T, R>(
    selected: Option<T>,
    default: Option<T>,
    mut open: impl FnMut(T) -> Result<R, String>,
) -> Result<(R, bool), String> {
    let mut failures = Vec::new();
    if let Some(device) = selected {
        match open(device) {
            Ok(result) => return Ok((result, false)),
            Err(error) => failures.push(error),
        }
    }
    if let Some(device) = default {
        match open(device) {
            Ok(result) => return Ok((result, true)),
            Err(error) => failures.push(error),
        }
    }
    Err(if failures.is_empty() {
        "no output device".into()
    } else {
        failures.join("; ")
    })
}

fn chosen_device_id(device: &cpal::Device) -> Option<String> {
    device.id().ok().map(|id| id.to_string())
}

fn default_output_key() -> Option<String> {
    cpal::default_host()
        .default_output_device()
        .and_then(|device| chosen_device_id(&device))
}

fn open_stream(
    shared: &Arc<Shared>,
    mixer: &Arc<MixerCell>,
    reopen: &Arc<AtomicBool>,
    dev: cpal::Device,
) -> Result<(cpal::Stream, String), String> {
    let host = cpal::default_host();
    // cpal's own default device cannot be opened again after a change (RustAudio/cpal#1402)
    #[cfg(windows)]
    let dev = dev
        .id()
        .ok()
        .and_then(|id| host.device_by_id(&id))
        .unwrap_or(dev);
    let name = dev
        .description()
        .map(|d| d.name().to_string())
        .unwrap_or_default();
    let cfg = dev
        .default_output_config()
        .map_err(|e| format!("no output config on {name}: {e}"))?;
    let (rate, ch) = (cfg.sample_rate(), cfg.channels().max(1) as usize);
    shared.sample_rate.store(rate, Ordering::Relaxed);
    shared.channels.store(ch, Ordering::Relaxed);
    let headset = is_headset(&dev);
    shared.headset.store(headset, Ordering::Relaxed);
    let cell = mixer.clone();
    let lost = reopen.clone();
    let mut errors = StreamErrors::new(Instant::now());
    // (the echo's delay lines for this device's format, made here: the callback allocates
    // nothing; the mixer's old ones are let go of with the stream)
    let mut spare = Reverb::ready(rate, ch);
    let mut space = super::space::Space::ready(rate);
    let stream = dev.build_output_stream(
        cfg.config(),
        move |data: &mut [f32], info: &cpal::OutputCallbackInfo| {
            let t = info.timestamp();
            if let Some(d) = t.playback.checked_duration_since(t.callback) {
                OUT_LATENCY_US.store(d.as_micros() as u32, Ordering::Relaxed);
            }
            CALL_FRAMES.store((data.len() / ch) as u32, Ordering::Relaxed);
            // shortcut: the stream runs on in silence, pause it once a phone is there to try it
            fill(data, AWAY.load(Ordering::Relaxed), |data| {
                cell.try_with(|m| {
                    m.adopt(&mut spare, &mut space);
                    m.render(data)
                })
            });
        },
        move |e| {
            // (cpal grows a low-latency stream's buffer after an underrun itself: opening the
            // stream again would start it small again)
            if e.kind() == cpal::ErrorKind::Xrun {
                log::debug!("audio: {e}");
                return;
            }
            let step = errors.on(
                Instant::now(),
                matches!(
                    e.kind(),
                    cpal::ErrorKind::DeviceNotAvailable | cpal::ErrorKind::StreamInvalidated
                ),
            );
            if step.lost {
                lost.store(true, Ordering::Relaxed);
            }
            match step.log {
                Some(0) => log::warn!("audio stream error: {e}"),
                Some(n) => log::warn!("audio stream error: {e} ({n} more not written)"),
                None => {}
            }
            if step.burst {
                log::warn!("audio: the stream keeps failing, opening it again");
            }
        },
        None,
    );
    match stream {
        Ok(s) => {
            s.play()
                .map_err(|e| format!("cannot start stream on {name}: {e}"))?;
            log::info!(
                "audio: playing on {name} ({} Hz, {} channels{})",
                rate,
                cfg.channels(),
                if headset { ", headphones" } else { "" }
            );
            Ok((s, name))
        }
        Err(e) => Err(format!("cannot open stream on {name}: {e}")),
    }
}

fn output_device(id: &str) -> Option<cpal::Device> {
    let id = cpal::DeviceId::from_str(id).ok()?;
    cpal::default_host().device_by_id(&id)
}

pub(super) fn output_devices() -> Vec<(String, String)> {
    cpal::default_host()
        .output_devices()
        .into_iter()
        .flatten()
        .filter_map(|device| {
            Some((
                device.id().ok()?.to_string(),
                device.description().ok()?.name().to_string(),
            ))
        })
        .collect()
}

/// The first try again this long after opening failed...
const RETRY_FIRST: Duration = Duration::from_secs(2);
/// ...each one twice as long after the one before, up to this.
const RETRY_MOST: Duration = Duration::from_secs(30);

/// Opening the output again after the device that played went away and opening failed (it
/// was not back yet, #4598): nothing else would ask while the system's default output keeps
/// its name. Tried again after [`RETRY_FIRST`], then less and less often up to
/// [`RETRY_MOST`]; only the first failure is written.
#[derive(Default)]
struct Retry {
    /// Failed openings one after another.
    failures: u32,
    /// When to try again; `None`: nothing to try.
    at: Option<Instant>,
}

impl Retry {
    /// Opening failed at `now`: whether to write why (the first failure only).
    fn failed(&mut self, now: Instant) -> bool {
        let wait = RETRY_FIRST
            .saturating_mul(1 << self.failures.min(16))
            .min(RETRY_MOST);
        self.failures = self.failures.saturating_add(1);
        self.at = Some(now + wait);
        self.failures == 1
    }

    /// A stream plays: how many openings had failed before it.
    fn opened(&mut self) -> u32 {
        self.at = None;
        std::mem::take(&mut self.failures)
    }

    /// Whether to try again at `now` (once per failure).
    fn due(&mut self, now: Instant) -> bool {
        if self.at.is_some_and(|t| now >= t) {
            self.at = None;
            return true;
        }
        false
    }
}

/// Errors written at most this often, the ones in between counted.
const LOG_EVERY: Duration = Duration::from_secs(5);
/// Errors this close together are one burst...
const BURST_GAP: Duration = Duration::from_secs(1);
/// ...and a burst of this many is a stream that will not play again by itself.
const BURST_LOST: u32 = 50;

/// One stream's errors as they come. A driver can fail on every poll once its device went
/// away for a moment (ALSA's `poll()` returning POLLERR): the error callback then runs
/// thousands of times a second and the stream stays silent for good (#4598). The first
/// error is written, the ones after it only counted and written with the next one after
/// [`LOG_EVERY`]; a burst of them asks for a new stream, as a lost device does. A few
/// errors here and there (a driver's hiccups) are not worth a new stream.
struct StreamErrors {
    /// When an error was written last, `None` before the first.
    written: Option<Instant>,
    /// Errors since that one, not written.
    unwritten: u32,
    /// The last error, and how many came one after another without a [`BURST_GAP`].
    last: Instant,
    burst: u32,
    /// The burst already asked for a new stream.
    burst_told: bool,
}

/// What to do about one error.
#[derive(Debug, PartialEq)]
struct ErrorStep {
    /// Write it, with how many were not written since the last one; `None`: count it only.
    log: Option<u32>,
    /// Ask for a new stream.
    lost: bool,
    /// It is the error that made the burst ask for one.
    burst: bool,
}

impl StreamErrors {
    fn new(now: Instant) -> StreamErrors {
        StreamErrors {
            written: None,
            unwritten: 0,
            last: now,
            burst: 0,
            burst_told: false,
        }
    }

    /// An error at `now`; `device_gone`: the device is no longer there.
    fn on(&mut self, now: Instant, device_gone: bool) -> ErrorStep {
        if now.saturating_duration_since(self.last) > BURST_GAP {
            self.burst = 0;
        }
        self.last = now;
        self.burst = self.burst.saturating_add(1);
        let burst = !self.burst_told && self.burst >= BURST_LOST;
        self.burst_told |= burst;
        let log = match self.written {
            Some(t) if now.saturating_duration_since(t) < LOG_EVERY => {
                self.unwritten = self.unwritten.saturating_add(1);
                None
            }
            _ => {
                self.written = Some(now);
                Some(std::mem::take(&mut self.unwritten))
            }
        };
        ErrorStep {
            log,
            lost: device_gone || burst,
            burst,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selected_stream_failure_uses_the_default_device() {
        let mut tried = Vec::new();
        let opened = try_selected_then_default(Some("selected"), Some("default"), |device| {
            tried.push(device);
            if device == "selected" {
                Err("cannot open selected".into())
            } else {
                Ok("stream")
            }
        });
        assert_eq!(tried, ["selected", "default"]);
        assert_eq!(opened, Ok(("stream", true)));
    }

    #[test]
    fn the_system_default_is_opened_when_no_device_is_selected() {
        let opened = try_selected_then_default(None, Some("default"), |device| Ok(device));
        assert_eq!(opened, Ok(("default", true)));
    }

    #[test]
    fn the_default_is_reopened_while_a_selected_device_is_missing() {
        assert!(should_reopen(false, false, true, true));
    }

    #[test]
    fn a_selected_device_unplug_and_replug_both_reopen_the_stream() {
        assert!(should_reopen(true, false, false, false));
        assert!(should_reopen(false, true, true, false));
        assert!(!should_reopen(true, true, false, true));
    }

    #[test]
    fn a_slow_device_does_not_hold_the_frame_or_lose_a_second_change() {
        let engine = super::super::AudioEngine::silent();
        let (request, requests) = mpsc::channel();
        let (reply, replies) = mpsc::channel();
        let ready = || Instant::now() - Duration::from_secs(2);
        {
            let mut state = engine.device.lock();
            state.thread = Some(DeviceThread {
                open: Some(request),
                opened: replies,
                join: None,
            });
            state.opened = ready();
        }
        engine.reopen.store(true, Ordering::Relaxed);
        // Withhold the device reply until the frame returns. On a regression,
        // drop the reply sender on timeout so the worker can exit.
        let (done, frame) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            engine.follow_device();
            done.send(()).unwrap();
            engine
        });
        requests.recv_timeout(Duration::from_secs(5)).unwrap();
        frame.recv_timeout(Duration::from_secs(5)).unwrap();
        let engine = worker.join().unwrap();
        assert!(engine.device.lock().opening);
        engine.reopen.store(true, Ordering::Relaxed);
        engine.device.lock().opened = ready();
        engine.follow_device();
        assert!(requests.try_recv().is_err());
        reply.send(Some("headphones".into())).unwrap();
        engine.follow_device();
        assert_eq!(engine.device.lock().name, "headphones");
        assert!(engine.reopen.load(Ordering::Relaxed));
        engine.follow_device();
        requests.try_recv().unwrap();
        reply.send(None).unwrap();
        engine.follow_device();
        assert!(!engine.device.lock().playing);
        assert!(!engine.device.lock().opening);
        engine.reopen.store(true, Ordering::Relaxed);
        engine.follow_device();
        assert!(requests.try_recv().is_err());
        engine.device.lock().opened = ready();
        engine.follow_device();
        requests.try_recv().unwrap();
        drop(reply);
        engine.follow_device();
        assert!(!engine.device.lock().opening);
        assert!(!engine.device.lock().playing);
    }

    #[test]
    fn an_app_in_the_background_is_silent_and_mixes_nothing() {
        let (mut data, mixed) = ([0.5f32; 4], std::cell::Cell::new(0));
        let mix = |d: &mut [f32]| {
            mixed.set(mixed.get() + 1);
            d.fill(1.0);
            Some(())
        };
        fill(&mut data, true, mix);
        assert_eq!((data, mixed.get()), ([0.0; 4], 0));
        fill(&mut data, false, mix);
        assert_eq!((data, mixed.get()), ([1.0; 4], 1));
    }

    /// A driver failing on every poll for two seconds, 20 000 times a second, as in #4598:
    /// one line, the count with the next one five seconds on, and one request for a new
    /// stream.
    #[test]
    fn a_flood_of_errors_is_counted_and_asks_for_a_new_stream_once() {
        let t0 = Instant::now();
        let mut e = StreamErrors::new(t0);
        let mut lines = Vec::new();
        let mut lost = 0;
        for i in 0..40_000u32 {
            let s = e.on(t0 + Duration::from_micros(50 * u64::from(i)), false);
            lines.extend(s.log);
            lost += u32::from(s.lost);
            assert_eq!(s.lost, s.burst);
        }
        assert_eq!(lines, vec![0]);
        assert_eq!(lost, 1);
        let s = e.on(t0 + Duration::from_secs(6), false);
        assert_eq!(s.log, Some(39_999));
        assert!(!s.lost);
    }

    /// Errors a few seconds apart are a driver's hiccups: each written, no new stream.
    #[test]
    fn errors_now_and_then_are_written_and_keep_the_stream() {
        let t0 = Instant::now();
        let mut e = StreamErrors::new(t0);
        for i in 1..=200u64 {
            let s = e.on(t0 + Duration::from_secs(6 * i), false);
            assert_eq!(s.log, Some(0));
            assert!(!s.lost);
        }
    }

    /// A short burst, under the threshold, ends with a pause and starts counting again.
    #[test]
    fn short_bursts_apart_do_not_add_up() {
        let t0 = Instant::now();
        let mut e = StreamErrors::new(t0);
        for b in 0..10u64 {
            for i in 0..u64::from(BURST_LOST - 1) {
                let at = t0 + Duration::from_secs(3 * b) + Duration::from_millis(i);
                assert!(!e.on(at, false).lost);
            }
        }
    }

    /// The device not back yet: tried again after 2, 4, 8, 16 s, then every 30 s, each
    /// failure written only the first time; once it plays, a new failure starts over.
    #[test]
    fn opening_is_tried_again_less_and_less_often() {
        let t0 = Instant::now();
        let mut r = Retry::default();
        assert!(!r.due(t0 + Duration::from_secs(3600)));
        let mut now = t0;
        let mut waits = Vec::new();
        for i in 0..7 {
            assert_eq!(r.failed(now), i == 0);
            let mut t = now;
            while !r.due(t) {
                t += Duration::from_secs(1);
            }
            assert!(!r.due(t));
            waits.push((t - now).as_secs());
            now = t;
        }
        assert_eq!(waits, vec![2, 4, 8, 16, 30, 30, 30]);
        assert_eq!(r.opened(), 7);
        assert!(!r.due(now + Duration::from_secs(3600)));
        assert!(r.failed(now));
        assert!(r.due(now + RETRY_FIRST));
    }

    /// A lost device asks for a new stream every time it is told, as before.
    #[test]
    fn a_lost_device_always_asks_for_a_new_stream() {
        let t0 = Instant::now();
        let mut e = StreamErrors::new(t0);
        for i in 0..3u64 {
            let s = e.on(t0 + Duration::from_millis(i), true);
            assert!(s.lost);
            assert!(!s.burst);
        }
    }
}
