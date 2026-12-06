//! `OMSI_FFB_HZ=<n>` (default 0 = off): send the steering constant force from a thread of
//! its own at a fixed `n` Hz, interpolating between the last two per-frame samples, instead
//! of once per game frame (the trace shows the per-frame cadence: 17-36 ms, irregular).
//!
//! `OMSI_TRACE_FFB_SEND=<csv>` logs every send actually made (t,force_sent,device), so the
//! real send cadence can be measured A/B (analyze-trace.ps1) instead of felt.
//!
//! Threading (PR #4603 review): a DirectInput effect is apartment-bound to the thread
//! that created it, so the raw `IDirectInputEffect` never crosses threads. At registration
//! the effect is marshalled with `CoMarshalInterThreadInterfaceInStream` (the supported
//! cross-thread path); the stream crosses to the sender thread exactly once and is revived
//! there with `CoGetInterfaceAndReleaseStream`, which hands out a COM proxy whose calls are
//! marshalled back to the owning apartment. Samples are tagged with the device name and
//! only that device's effect is updated, so with two FFB devices connected, selecting one
//! wheel no longer drives the other.

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::Win32::Devices::HumanInterfaceDevice::*;
use windows::Win32::System::Com::{CoInitializeEx, IStream, COINIT_MULTITHREADED};
use windows::Win32::System::Com::Marshal::{
    CoGetInterfaceAndReleaseStream, CoMarshalInterThreadInterfaceInStream,
};
use windows::core::{Interface, IUnknown};

/// A marshalled effect stream. `IStream` is not `Send`, but a stream produced by
/// `CoMarshalInterThreadInterfaceInStream` exists precisely to cross threads once: it is
/// moved through `TX` before use and revived on the sender thread with
/// `CoGetInterfaceAndReleaseStream`.
struct SendStream(IStream);
unsafe impl Send for SendStream {}

struct Reg {
    /// (device name, ff axis offset) of every registered effect.
    devices: Vec<(String, u32)>,
    /// The last two (device, force, time) samples left by the game loop.
    samples: Vec<(String, f32, Instant)>,
    focused: bool,
}

static REG: OnceLock<Mutex<Reg>> = OnceLock::new();
static TX: OnceLock<Sender<(String, u32, SendStream)>> = OnceLock::new();
static RX: OnceLock<Mutex<Receiver<(String, u32, SendStream)>>> = OnceLock::new();
static HZ: OnceLock<u32> = OnceLock::new();

fn reg() -> &'static Mutex<Reg> {
    REG.get_or_init(|| {
        Mutex::new(Reg {
            devices: Vec::new(),
            samples: Vec::new(),
            focused: true,
        })
    })
}

fn tx() -> &'static Sender<(String, u32, SendStream)> {
    TX.get_or_init(|| {
        let (tx, rx) = channel();
        let _ = RX.set(Mutex::new(rx));
        tx
    })
}

fn hz() -> u32 {
    *HZ.get_or_init(|| {
        std::env::var("OMSI_FFB_HZ")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0)
    })
}

pub fn enabled() -> bool {
    hz() > 0
}

/// Called where the constant-force effect is created (dinput.rs, CreateEffect branch),
/// on the thread that owns the effect's COM apartment.
pub fn register(name: String, axis: u32, e: IDirectInputEffect) {
    if !enabled() {
        return;
    }
    unsafe {
        // Marshal the effect for cross-thread use; the raw pointer never crosses threads.
        let Ok(unk) = e.cast::<IUnknown>() else {
            return;
        };
        let mut stream: Option<IStream> = None;
        if CoMarshalInterThreadInterfaceInStream(&IDirectInputEffect::IID, Some(&unk), &mut stream)
            .is_err()
        {
            log::warn!("{name}: force feedback effect could not be marshalled for the sender thread");
            return;
        }
        let Some(stream) = stream else { return };
        {
            let mut g = reg().lock().unwrap_or_else(|e| e.into_inner());
            g.devices.retain(|(n, _)| n != &name);
            g.devices.push((name.clone(), axis));
        }
        let _ = tx().send((name, axis, SendStream(stream)));
    }
    spawn_once();
}

/// Called every game frame from `set_force` instead of sending the force directly.
pub fn push_sample(device: &str, f: f32) {
    if !enabled() {
        return;
    }
    let mut g = reg().lock().unwrap_or_else(|e| e.into_inner());
    g.samples
        .push((device.to_string(), f.clamp(-1.0, 1.0), Instant::now()));
    // keep only the last two samples of this device
    while g.samples.iter().filter(|(n, _, _)| n == device).count() > 2 {
        match g.samples.iter().position(|(n, _, _)| n == device) {
            Some(pos) => {
                g.samples.remove(pos);
            }
            None => break,
        }
    }
}

pub fn set_focused(f: bool) {
    if let Some(r) = REG.get() {
        r.lock().unwrap_or_else(|e| e.into_inner()).focused = f;
    }
}

/// The interpolated force for `device` at `now`, from its last two samples.
fn sample_for(samples: &[(String, f32, Instant)], device: &str, now: Instant) -> Option<f32> {
    let mut it = samples.iter().filter(|(n, _, _)| n == device);
    let (_, f1, t1) = it.next_back()?;
    let f = match it.next_back() {
        None => *f1,
        Some((_, f0, t0)) => {
            let span = (*t1 - *t0).as_secs_f32();
            if span <= 1e-6 || now >= *t1 {
                *f1
            } else {
                // linear interpolation between the last two frame samples
                f0 + (f1 - f0) * ((now - *t0).as_secs_f32() / span)
            }
        }
    };
    Some(f.clamp(-1.0, 1.0))
}

fn spawn_once() {
    static START: OnceLock<()> = OnceLock::new();
    START.get_or_init(|| {
        let period = Duration::from_millis(1000 / hz().max(1) as u64);
        std::thread::spawn(move || {
            // COM apartment for the unmarshalled proxies; each proxy marshals its calls
            // back to the thread that created the effect.
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            // (device name, axis, effect proxy) revived on this thread
            let mut proxies: Vec<(String, u32, IDirectInputEffect)> = Vec::new();
            loop {
                std::thread::sleep(period);
                // pick up effects registered since the last tick
                if let Some(rx) = RX.get() {
                    let mut g = rx.lock().unwrap_or_else(|e| e.into_inner());
                    while let Ok((name, axis, s)) = g.try_recv() {
                        unsafe {
                            let mut p: *mut core::ffi::c_void = std::ptr::null_mut();
                            if CoGetInterfaceAndReleaseStream(
                                Some(s.0),
                                &IDirectInputEffect::IID,
                                &mut p,
                            )
                            .is_ok()
                                && !p.is_null()
                            {
                                proxies.retain(|(n, _, _)| n != &name);
                                proxies.push((name, axis, IDirectInputEffect::from_raw(p)));
                            }
                        }
                    }
                }
                let (focused, samples) = {
                    let g = reg().lock().unwrap_or_else(|e| e.into_inner());
                    (g.focused, g.samples.clone())
                };
                if !focused {
                    continue;
                }
                let now = Instant::now();
                for (name, axis, e) in &proxies {
                    let Some(f) = sample_for(&samples, name, now) else {
                        continue;
                    };
                    send_one(*axis, e, f);
                    trace_send(f, name);
                }
            }
        });
    });
}

fn send_one(axis: u32, e: &IDirectInputEffect, f: f32) {
    let mut axes = [axis; 1];
    let mut dirs = [0i32; 1];
    let mut cf = DICONSTANTFORCE {
        lMagnitude: (f.clamp(-1.0, 1.0) * DI_FFNOMINALMAX as f32) as i32,
    };
    let mut eff = DIEFFECT {
        dwSize: std::mem::size_of::<DIEFFECT>() as u32,
        dwFlags: DIEFF_CARTESIAN | DIEFF_OBJECTOFFSETS,
        cAxes: 1,
        rgdwAxes: axes.as_mut_ptr(),
        rglDirection: dirs.as_mut_ptr(),
        cbTypeSpecificParams: std::mem::size_of::<DICONSTANTFORCE>() as u32,
        lpvTypeSpecificParams: &mut cf as *mut _ as *mut core::ffi::c_void,
        ..Default::default()
    };
    unsafe {
        // no DIEP_START: restarting the effect on every update makes a Logitech
        // driver jerk (see set_force); the effect is started once, at creation.
        let _ = e.SetParameters(&mut eff, DIEP_TYPESPECIFICPARAMS);
    }
}

fn trace_send(f: f32, device: &str) {
    use std::io::Write;
    static T: OnceLock<Mutex<Option<(std::fs::File, Instant)>>> = OnceLock::new();
    let Ok(path) = std::env::var("OMSI_TRACE_FFB_SEND") else {
        return;
    };
    let g = T.get_or_init(|| Mutex::new(None));
    let mut g = g.lock().unwrap_or_else(|e| e.into_inner());
    if g.is_none() {
        *g = std::fs::File::create(&path).ok().map(|mut file| {
            let _ = writeln!(file, "t,force_sent,device");
            (file, Instant::now())
        });
    }
    if let Some((file, t0)) = g.as_mut() {
        let _ = writeln!(file, "{:.3},{:.4},{}", t0.elapsed().as_secs_f32(), f, device);
    }
}
