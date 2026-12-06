//! `OMSI_FFB_HZ=<n>` (default 0 = off): send the steering constant force from a thread of
//! its own at a fixed `n` Hz, interpolating between the last two per-frame samples, instead
//! of once per game frame (the trace shows the per-frame cadence: 17-36 ms, irregular).
//!
//! `OMSI_TRACE_FFB_SEND=<csv>` logs every send actually made (t,force_sent), so the real
//! send cadence can be measured A/B (analyze-trace.ps1) instead of felt.
//!
//! Experimental: the DirectInput effect is updated from a thread other than the one that
//! created it. Off by default; the stock per-frame path in `set_force` is untouched when
//! the flag is unset.

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::Win32::Devices::HumanInterfaceDevice::*;

/// A COM effect pointer used from the sender thread.
struct SendEffect(IDirectInputEffect);
unsafe impl Send for SendEffect {}

struct Reg {
    /// (device name, ff axis offset, constant-force effect)
    effects: Vec<(String, u32, SendEffect)>,
    /// The last two (force, time) samples left by the game loop.
    samples: Vec<(f32, Instant)>,
    focused: bool,
}

static REG: OnceLock<Mutex<Reg>> = OnceLock::new();
static HZ: OnceLock<u32> = OnceLock::new();

fn reg() -> &'static Mutex<Reg> {
    REG.get_or_init(|| {
        Mutex::new(Reg {
            effects: Vec::new(),
            samples: Vec::new(),
            focused: true,
        })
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

/// Called where the constant-force effect is created (dinput.rs, CreateEffect branch).
pub fn register(name: String, axis: u32, e: IDirectInputEffect) {
    if !enabled() {
        return;
    }
    let mut g = reg().lock().unwrap_or_else(|e| e.into_inner());
    g.effects.retain(|(n, _, _)| n != &name);
    g.effects.push((name, axis, SendEffect(e)));
    spawn_once();
}

/// Called every game frame from `set_force` instead of sending the force directly.
pub fn push_sample(f: f32) {
    if !enabled() {
        return;
    }
    let mut g = reg().lock().unwrap_or_else(|e| e.into_inner());
    g.samples.push((f.clamp(-1.0, 1.0), Instant::now()));
    if g.samples.len() > 2 {
        g.samples.remove(0);
    }
}

pub fn set_focused(f: bool) {
    if let Some(r) = REG.get() {
        r.lock().unwrap_or_else(|e| e.into_inner()).focused = f;
    }
}

fn spawn_once() {
    static START: OnceLock<()> = OnceLock::new();
    START.get_or_init(|| {
        let period = Duration::from_millis(1000 / hz().max(1) as u64);
        std::thread::spawn(move || loop {
            std::thread::sleep(period);
            let (f, focused) = {
                let g = reg().lock().unwrap_or_else(|e| e.into_inner());
                if !g.focused || g.samples.is_empty() {
                    (0.0, g.focused)
                } else {
                    let now = Instant::now();
                    let s = &g.samples;
                    let f = if s.len() == 1 {
                        s[0].0
                    } else {
                        let (f0, t0) = s[s.len() - 2];
                        let (f1, t1) = s[s.len() - 1];
                        let span = (t1 - t0).as_secs_f32();
                        if span <= 1e-6 || now >= t1 {
                            f1
                        } else {
                            // linear interpolation between the last two frame samples
                            f0 + (f1 - f0) * ((now - t0).as_secs_f32() / span)
                        }
                    };
                    (f, true)
                }
            };
            if focused {
                send_all(f);
            }
        });
    });
}

fn send_all(f: f32) {
    let list: Vec<(u32, IDirectInputEffect)> = {
        let g = reg().lock().unwrap_or_else(|e| e.into_inner());
        g.effects.iter().map(|(_, axis, e)| (*axis, e.0.clone())).collect()
    };
    for (axis, e) in list {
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
    trace_send(f);
}

fn trace_send(f: f32) {
    use std::io::Write;
    static T: OnceLock<Mutex<Option<(std::fs::File, Instant)>>> = OnceLock::new();
    let Ok(path) = std::env::var("OMSI_TRACE_FFB_SEND") else {
        return;
    };
    let g = T.get_or_init(|| Mutex::new(None));
    let mut g = g.lock().unwrap_or_else(|e| e.into_inner());
    if g.is_none() {
        *g = std::fs::File::create(&path).ok().map(|mut file| {
            let _ = writeln!(file, "t,force_sent");
            (file, Instant::now())
        });
    }
    if let Some((file, t0)) = g.as_mut() {
        let _ = writeln!(file, "{:.3},{:.4}", t0.elapsed().as_secs_f32(), f);
    }
}
