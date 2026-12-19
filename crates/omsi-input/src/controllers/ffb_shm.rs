//! FFB v4 - the state the game hands to the external "brain" program.
//!
//! `OMSI_FFB_BRAIN=1` (set in the same window that starts the game, like
//! `OMSI_TRACE_FFB`) turns the game into a host: every frame it writes its
//! force-feedback state - speed, the wheel's position, the real front-tyre
//! state - into a small state file, and the force the wheel feels comes from
//! the brain's force file. The brain owns the MODEL and the force values; the
//! wheel itself is still driven by this process alone: on Windows a device's
//! force feedback is exclusive to the process that acquired it, so an
//! external program must not (and here does not) touch the wheel. The game's
//! own sender (`ffb_hz`, `OMSI_FFB_HZ`) carries the brain's force to the
//! motor at its own rate, with its own interpolation - the pipeline that is
//! already proven at the wheel.
//!
//! Safety: a brain force file that is missing, torn, wrong-versioned or older
//! than `FORCE_STALE` is simply not used - the game's own force goes out that
//! frame, bit for bit. Kill the brain process at any time and the wheel
//! returns to the v3 feel without a restart.
//!
//! The files live in the temp directory (same user, same machine):
//!   openomsi-ffb.state   the game -> the brain, written every frame
//!   openomsi-ffb.force   the brain -> the game, written at the brain's rate
//! `OMSI_FFB_STATE=path` and `OMSI_FFB_FORCE=path` override the locations.
//! Both are little-endian, versioned, and closed by an FNV-1a checksum: a
//! reader that catches a half-written file drops it and tries the next frame
//! instead of using a torn value.
//!
//! State file (148 bytes): magic "OMS1", u16 version, u16 flags (bit 0: the
//! tyre state is live, bit 1: the driver is at the wheel), u32 seq, u32 spare,
//! 32 x f32 (dt, kmh, x, x0, force, lateral_accel, micro, wheel_bump,
//! curb_kick, vib_amp, engine_rpm, street_cond, tyre_present, steer_l,
//! steer_r, latdefl_l, latdefl_r, load_l, load_r, rest_load_l, rest_load_r,
//! rated_l, rated_r, radius_l, radius_r, mu_l, mu_r, on_ground bits,
//! slipping bits, locked bits, yaw_rate, kappa), u32 FNV-1a of the 144 bytes
//! before it.
//!
//! Force file (28 bytes): magic "OMF1", u16 version, u16 flags, u32 seq,
//! f32 force, f32 base (the game force it was built on), f32 extra (what the
//! brain added on top of base), u32 FNV-1a of the 24 bytes before it.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::OnceLock;
use std::time::Duration;

use super::ffb::FfInput;

pub const STATE_MAGIC: &[u8; 4] = b"OMS1";
pub const FORCE_MAGIC: &[u8; 4] = b"OMF1";
pub const STATE_VERSION: u16 = 1;
pub const FORCE_VERSION: u16 = 1;
/// f32 fields in the state file, from offset 16 on.
pub const STATE_F32: usize = 32;
/// magic + version + flags + seq + spare + fields + checksum
pub const STATE_LEN: usize = 16 + STATE_F32 * 4 + 4;
/// magic + version + flags + seq + force + base + extra + checksum
pub const FORCE_LEN: usize = 28;
/// a brain force older than this falls back to the game's own force: at the
/// game's frame rate this is many frames, at the brain's rate a very long
/// silence - both mean "nobody is at the wheel's model".
const FORCE_STALE: Duration = Duration::from_millis(250);

/// Whether the brain is enabled. Read once: the variable must sit in the
/// environment the game was started from, which is also how `OMSI_TRACE_FFB`
/// and `OMSI_FFB_HZ` are already handled.
fn enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| {
        match std::env::var("OMSI_FFB_BRAIN") {
            Ok(v) => {
                let v = v.trim().to_ascii_lowercase();
                !v.is_empty() && v != "0" && v != "off" && v != "false"
            }
            Err(_) => false,
        }
    })
}

fn state_path() -> PathBuf {
    std::env::var("OMSI_FFB_STATE")
        .ok()
        .filter(|p| !p.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("openomsi-ffb.state"))
}

fn force_path() -> PathBuf {
    std::env::var("OMSI_FFB_FORCE")
        .ok()
        .filter(|p| !p.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("openomsi-ffb.force"))
}

/// FNV-1a, the same checksum on both sides of the files.
fn fnv1a(bytes: &[u8]) -> u32 {
    let mut hash: u32 = 0x811c_9dc5;
    for &b in bytes {
        hash ^= u32::from(b);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash
}

fn put_f32(buf: &mut [u8], index: usize, v: f32) {
    let off = 16 + index * 4;
    buf[off..off + 4].copy_from_slice(&v.to_le_bytes());
}

fn bits2(on: [bool; 2]) -> f32 {
    (on[0] as i32 | ((on[1] as i32) << 1)) as f32
}

/// The game's own state, written every frame the wheel's force is computed.
/// Cheap by design: one small file write, and nothing at all when the brain
/// is not enabled.
pub fn export(f: &FfInput, x: f32, x0: f32, force: f32) {
    if !enabled() {
        return;
    }
    static SEQ: AtomicU32 = AtomicU32::new(0);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let mut buf = [0u8; STATE_LEN];
    buf[0..4].copy_from_slice(STATE_MAGIC);
    buf[4..6].copy_from_slice(&STATE_VERSION.to_le_bytes());
    let mut flags: u16 = 0;
    if f.tyre.live {
        flags |= 1;
    }
    if f.on {
        flags |= 2;
    }
    buf[6..8].copy_from_slice(&flags.to_le_bytes());
    buf[8..12].copy_from_slice(&seq.to_le_bytes());
    // buf[12..16] stays zero: spare, for a later field without a new version.
    put_f32(&mut buf, 0, f.dt);
    put_f32(&mut buf, 1, f.kmh);
    put_f32(&mut buf, 2, x);
    put_f32(&mut buf, 3, x0);
    put_f32(&mut buf, 4, force);
    put_f32(&mut buf, 5, f.lateral_accel);
    put_f32(&mut buf, 6, f.micro);
    put_f32(&mut buf, 7, f.wheel_bump);
    put_f32(&mut buf, 8, f.curb_kick);
    put_f32(&mut buf, 9, f.vib_amp);
    put_f32(&mut buf, 10, f.engine_rpm);
    put_f32(&mut buf, 11, f.street_cond);
    put_f32(&mut buf, 12, f.tyre.present as f32);
    put_f32(&mut buf, 13, f.tyre.steer[0]);
    put_f32(&mut buf, 14, f.tyre.steer[1]);
    put_f32(&mut buf, 15, f.tyre.lat_defl[0]);
    put_f32(&mut buf, 16, f.tyre.lat_defl[1]);
    put_f32(&mut buf, 17, f.tyre.load[0]);
    put_f32(&mut buf, 18, f.tyre.load[1]);
    put_f32(&mut buf, 19, f.tyre.rest_load[0]);
    put_f32(&mut buf, 20, f.tyre.rest_load[1]);
    put_f32(&mut buf, 21, f.tyre.rated[0]);
    put_f32(&mut buf, 22, f.tyre.rated[1]);
    put_f32(&mut buf, 23, f.tyre.radius[0]);
    put_f32(&mut buf, 24, f.tyre.radius[1]);
    put_f32(&mut buf, 25, f.tyre.mu[0]);
    put_f32(&mut buf, 26, f.tyre.mu[1]);
    put_f32(&mut buf, 27, bits2(f.tyre.on_ground));
    put_f32(&mut buf, 28, bits2(f.tyre.slipping));
    put_f32(&mut buf, 29, bits2(f.tyre.locked));
    put_f32(&mut buf, 30, f.tyre.yaw_rate);
    put_f32(&mut buf, 31, f.tyre.kappa);
    let sum = fnv1a(&buf[..STATE_LEN - 4]);
    buf[STATE_LEN - 4..STATE_LEN].copy_from_slice(&sum.to_le_bytes());
    static WARNED: OnceLock<()> = OnceLock::new();
    if let Err(err) = std::fs::write(state_path(), buf) {
        WARNED.get_or_init(|| log::warn!("FFB brain state file: {err}"));
    }
}

/// The force to send to the wheel: the brain's while its file is fresh, the
/// game's own the moment it is not - no jump, no stuck value, no restart.
pub fn brain_force(game_force: f32) -> f32 {
    if !enabled() {
        return game_force;
    }
    let path = force_path();
    let buf = match std::fs::read(&path) {
        Ok(buf) if buf.len() == FORCE_LEN => buf,
        _ => return game_force,
    };
    if buf[0..4] != *FORCE_MAGIC {
        return game_force;
    }
    let version = u16::from_le_bytes([buf[4], buf[5]]);
    if version != FORCE_VERSION {
        return game_force;
    }
    let sum = u32::from_le_bytes([
        buf[FORCE_LEN - 4],
        buf[FORCE_LEN - 3],
        buf[FORCE_LEN - 2],
        buf[FORCE_LEN - 1],
    ]);
    if fnv1a(&buf[..FORCE_LEN - 4]) != sum {
        return game_force;
    }
    // staleness: the file's own clock is the one clock both processes share
    let fresh = std::fs::metadata(&path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .map(|age| age <= FORCE_STALE)
        .unwrap_or(false);
    if !fresh {
        return game_force;
    }
    let force = f32::from_le_bytes([buf[12], buf[13], buf[14], buf[15]]);
    if force.is_finite() && force.abs() <= 1.5 {
        force.clamp(-1.0, 1.0)
    } else {
        game_force
    }
}
