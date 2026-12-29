//! An OMSI 2 plugin that plays the manoeuvres of `docs/CONFORMANCE.md` on the pedals and
//! writes what the bus does to `openomsi-capture/<manoeuvre>-<n>.csv` beside the game's program.
//! It uses the public plugin interface alone.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::sync::Mutex;

// The order of `[varlist]` in openomsi-capture.opl.
const SPEED: usize = 0;
const THROTTLE: usize = 1;
const BRAKE: usize = 2;
const STEER_L: usize = 3;
const STEER_R: usize = 4;
const ACCEL_X: usize = 5;
const GEAR: usize = 6;
const RPM: usize = 7;
const VARS: usize = 8;

const HEADER: &str = "t,speed_kmh,x,y,heading,throttle,brake,steering_deg,gear,rpm";
const TIMEOUT_S: f64 = 180.0;

enum Until {
    Above(f32),
    Below(f32),
    Seconds(f64),
}

enum Pedals {
    Set { throttle: f32, brake: f32 },
    Hold { kmh: f32 },
}

struct Phase(Pedals, Until);

const FULL: Phase = Phase(
    Pedals::Set {
        throttle: 1.0,
        brake: 0.0,
    },
    Until::Above(55.0),
);

/// Started by Ctrl+Alt+1 to Ctrl+Alt+4, in this order. `run_openomsi.py` plays the same.
const MANOEUVRES: [(&str, &[Phase]); 4] = [
    ("accelerate", &[FULL]),
    (
        "brake",
        &[
            FULL,
            Phase(
                Pedals::Set {
                    throttle: 0.0,
                    brake: 1.0,
                },
                Until::Below(0.1),
            ),
        ],
    ),
    (
        "coast",
        &[
            FULL,
            Phase(
                Pedals::Set {
                    throttle: 0.0,
                    brake: 0.0,
                },
                Until::Below(25.0),
            ),
        ],
    ),
    (
        "turn",
        &[Phase(Pedals::Hold { kmh: 15.0 }, Until::Seconds(40.0))],
    ),
];

struct Run {
    manoeuvre: usize,
    phase: usize,
    phase_t: f64,
    t: f64,
    x: f64,
    y: f64,
    heading: f64,
    out: BufWriter<File>,
}

struct Capture {
    folder: PathBuf,
    values: [f32; VARS],
    gap: f32,
    run: Option<Run>,
}

impl Capture {
    fn new(folder: PathBuf) -> Self {
        Capture {
            folder,
            values: [f32::NAN; VARS],
            gap: 0.0,
            run: None,
        }
    }

    /// A frame of `gap` seconds begins: the last one's values are complete. True when a
    /// phase starts or the manoeuvre ends.
    fn frame(&mut self, gap: f32, start: Option<usize>, stop: bool) -> bool {
        let values = std::mem::replace(&mut self.values, [f32::NAN; VARS]);
        let dt = std::mem::replace(&mut self.gap, gap) as f64;
        if let Some(manoeuvre) = start {
            self.run = self.open(manoeuvre);
            return self.run.is_some();
        }
        let Some(run) = self.run.as_mut() else {
            return false;
        };
        if stop || !values[SPEED].is_finite() {
            self.run = None;
            return true;
        }
        if dt.is_nan() || dt <= 0.0 {
            return false;
        }
        run.record(&values, dt);
        let phases = MANOEUVRES[run.manoeuvre].1;
        let done = match phases[run.phase].1 {
            Until::Above(kmh) => values[SPEED] >= kmh,
            Until::Below(kmh) => values[SPEED] <= kmh,
            Until::Seconds(s) => run.phase_t >= s,
        };
        if done {
            run.phase += 1;
            run.phase_t = 0.0;
        }
        if run.phase == phases.len() || run.t > TIMEOUT_S {
            self.run = None;
            return true;
        }
        done
    }

    fn open(&self, manoeuvre: usize) -> Option<Run> {
        std::fs::create_dir_all(&self.folder).ok()?;
        let name = MANOEUVRES[manoeuvre].0;
        let path = (1..)
            .map(|n| self.folder.join(format!("{name}-{n}.csv")))
            .find(|p| !p.exists())?;
        let mut out = BufWriter::new(File::create(path).ok()?);
        writeln!(out, "{HEADER}").ok()?;
        Some(Run {
            manoeuvre,
            phase: 0,
            phase_t: 0.0,
            t: 0.0,
            x: 0.0,
            y: 0.0,
            heading: 0.0,
            out,
        })
    }

    /// The game shows variable `index`; the value to write back, if any.
    fn variable(&mut self, index: usize, value: f32) -> Option<f32> {
        *self.values.get_mut(index)? = value;
        let run = self.run.as_ref()?;
        let (throttle, brake) = match MANOEUVRES[run.manoeuvre].1[run.phase].0 {
            Pedals::Set { throttle, brake } => (throttle, brake),
            Pedals::Hold { kmh } => (((kmh - self.values[SPEED]) / 10.0).clamp(0.0, 1.0), 0.0),
        };
        match index {
            THROTTLE => Some(throttle),
            BRAKE => Some(brake),
            _ => None,
        }
    }
}

impl Run {
    fn record(&mut self, v: &[f32; VARS], dt: f64) {
        self.t += dt;
        self.phase_t += dt;
        // The interface has no position: the heading comes from the lateral acceleration
        // (yaw rate = a / v), the place from the speed along it.
        let speed = v[SPEED] as f64 / 3.6;
        if speed > 1.0 && v[ACCEL_X].is_finite() {
            self.heading += (v[ACCEL_X] as f64 / speed * dt).to_degrees();
        }
        let (sin, cos) = self.heading.to_radians().sin_cos();
        self.x += sin * speed * dt;
        self.y += cos * speed * dt;
        let cell = |x: f32| {
            if x.is_finite() {
                format!("{x:.4}")
            } else {
                String::new()
            }
        };
        let _ = writeln!(
            self.out,
            "{:.4},{},{:.3},{:.3},{:.4},{},{},{},{},{}",
            self.t,
            cell(v[SPEED]),
            self.x,
            self.y,
            self.heading.rem_euclid(360.0),
            cell(v[THROTTLE]),
            cell(v[BRAKE]),
            cell(((v[STEER_L] + v[STEER_R]) / 2.0).to_degrees()),
            cell(v[GEAR]),
            cell(v[RPM]),
        );
    }
}

#[cfg(windows)]
mod keys {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetAsyncKeyState(key: i32) -> i16;
        fn MessageBeep(kind: u32) -> i32;
    }

    fn down(key: i32) -> bool {
        unsafe { GetAsyncKeyState(key) < 0 }
    }

    /// The digit held with Ctrl+Alt.
    pub fn digit() -> Option<usize> {
        const CTRL: i32 = 0x11;
        const ALT: i32 = 0x12;
        if !(down(CTRL) && down(ALT)) {
            return None;
        }
        (0..=4).find(|n| down(0x30 + *n as i32))
    }

    pub fn beep() {
        unsafe { MessageBeep(u32::MAX) };
    }
}

#[cfg(not(windows))]
mod keys {
    pub fn digit() -> Option<usize> {
        None
    }

    pub fn beep() {}
}

static CAPTURE: Mutex<Option<(Capture, Option<usize>)>> = Mutex::new(None);

#[unsafe(no_mangle)]
pub extern "system" fn PluginStart(_owner: *mut std::ffi::c_void) {
    let folder = std::env::current_exe()
        .ok()
        .and_then(|p| Some(p.parent()?.join("openomsi-capture")))
        .unwrap_or_else(|| "openomsi-capture".into());
    *CAPTURE.lock().unwrap_or_else(|e| e.into_inner()) = Some((Capture::new(folder), None));
}

#[unsafe(no_mangle)]
pub extern "system" fn PluginFinalize() {
    *CAPTURE.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// # Safety
/// `value` and `write` point to a Single and a Boolean, as OMSI passes them.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn AccessSystemVariable(_index: u16, value: *mut f32, _write: *mut u8) {
    let mut c = CAPTURE.lock().unwrap_or_else(|e| e.into_inner());
    let Some((capture, held)) = c.as_mut() else {
        return;
    };
    let digit = keys::digit();
    let pressed = digit.filter(|_| *held != digit);
    *held = digit;
    let start = pressed.and_then(|n| n.checked_sub(1));
    if capture.frame(unsafe { *value }, start, pressed == Some(0)) {
        keys::beep();
    }
}

/// # Safety
/// As `AccessSystemVariable`.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn AccessVariable(index: u16, value: *mut f32, write: *mut u8) {
    let mut c = CAPTURE.lock().unwrap_or_else(|e| e.into_inner());
    let Some((capture, _)) = c.as_mut() else {
        return;
    };
    unsafe {
        if let Some(new) = capture.variable(index as usize, *value) {
            *value = new;
            *write = 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn capture(name: &str) -> Capture {
        let folder = std::env::temp_dir().join(format!("{name}-{}", std::process::id()));
        Capture::new(folder)
    }

    /// One frame as the game plays it: the system variable, then the vehicle's.
    fn play(c: &mut Capture, start: Option<usize>, v: [f32; VARS]) -> (f32, f32) {
        c.frame(1.0 / 30.0, start, false);
        let written: Vec<_> = (0..VARS).map(|i| c.variable(i, v[i])).collect();
        let or = |i: usize| written[i].unwrap_or(v[i]);
        (or(THROTTLE), or(BRAKE))
    }

    fn rows(c: &Capture, name: &str) -> Vec<Vec<String>> {
        let text = std::fs::read_to_string(c.folder.join(name)).unwrap();
        text.lines()
            .map(|l| l.split(',').map(String::from).collect())
            .collect()
    }

    #[test]
    fn the_opl_lists_the_variables_in_the_code_s_order() {
        let opl: Vec<&str> = include_str!("../openomsi-capture.opl").lines().collect();
        let at = opl.iter().position(|l| *l == "[varlist]").unwrap() + 1;
        assert_eq!(opl[at], VARS.to_string());
        assert_eq!(opl[at + 1 + SPEED], "Velocity_Ground");
        assert_eq!(opl[at + 1 + THROTTLE], "Throttle");
        assert_eq!(opl[at + 1 + BRAKE], "Brake");
        assert_eq!(opl[at + 1 + STEER_L], "Axle_Steering_0_L");
        assert_eq!(opl[at + 1 + STEER_R], "Axle_Steering_0_R");
        assert_eq!(opl[at + 1 + ACCEL_X], "A_Trans_X");
        assert_eq!(opl[at + 1 + GEAR], "antrieb_getr_aktugang");
        assert_eq!(opl[at + 1 + RPM], "engine_n");
        assert_eq!(opl[at + 1 + VARS], "");
    }

    #[test]
    fn braking_goes_from_full_throttle_to_full_brake_and_lets_go_at_the_stop() {
        let mut c = capture("brake");
        let mut v = [0.0; VARS];
        assert_eq!(play(&mut c, None, v), (0.0, 0.0));
        assert_eq!(play(&mut c, Some(1), v), (1.0, 0.0));
        v[SPEED] = 55.0;
        play(&mut c, None, v);
        assert_eq!(play(&mut c, None, v), (0.0, 1.0));
        v[SPEED] = 0.0;
        play(&mut c, None, v);
        v[BRAKE] = 0.3;
        assert_eq!(play(&mut c, None, v), (0.0, 0.3));
        assert!(c.run.is_none());
        let rows = rows(&c, "brake-1.csv");
        assert_eq!(rows[0].join(","), HEADER);
        assert_eq!(rows.len(), 5);
        std::fs::remove_dir_all(&c.folder).unwrap();
    }

    #[test]
    fn a_manoeuvre_played_again_keeps_the_first_recording() {
        let mut c = capture("again");
        play(&mut c, Some(0), [0.0; VARS]);
        play(&mut c, None, [1.0; VARS]);
        play(&mut c, Some(0), [2.0; VARS]);
        c.run = None;
        assert_eq!(rows(&c, "accelerate-1.csv").len(), 2);
        assert_eq!(rows(&c, "accelerate-2.csv").len(), 1);
        std::fs::remove_dir_all(&c.folder).unwrap();
    }

    #[test]
    fn a_steady_bend_is_drawn_from_the_lateral_acceleration() {
        let mut c = capture("turn");
        let mut v = [0.0; VARS];
        // 5 m/s round a 10 m circle to the right: 2.5 m/s2, once round in 4 pi seconds
        v[SPEED] = 18.0;
        v[ACCEL_X] = 2.5;
        v[GEAR] = f32::NAN;
        play(&mut c, Some(3), v);
        for _ in 0..(4.0 * std::f32::consts::PI * 30.0 / 2.0).round() as usize {
            play(&mut c, None, v);
        }
        c.run = None;
        let rows = rows(&c, "turn-1.csv");
        let last = rows.last().unwrap();
        let cell = |k: usize| last[k].parse::<f64>().unwrap();
        assert!((cell(2) - 20.0).abs() < 0.3, "half round: {last:?}");
        assert!((cell(4) - 180.0).abs() < 1.5, "{last:?}");
        assert_eq!(last[8], "");
        std::fs::remove_dir_all(&c.folder).unwrap();
    }
}
