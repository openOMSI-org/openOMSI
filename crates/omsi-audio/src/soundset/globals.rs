/// How bright an outside sound comes into the cab through what is open (`open` as
/// `Snd_OutsideVol`, 0..1): through closed doors and windows (0) only what is under some
/// 500 Hz, with more open the corner rising (evenly in octaves) to the whole range, which
/// is reached at 0.95 - from there on no filter at all.
pub fn cab_lowpass_hz(open: f32) -> f32 {
    const OPEN: f32 = 0.95;
    if !(open < OPEN) {
        return 0.0;
    }
    500.0 * (20_000.0f32 / 500.0).powf(open.max(0.0) / OPEN)
}

/// Whether an entry with `[viewpoint] vp` is heard in `view` (0x750462): when it names the
/// view, names none, or is an outside sound of the player's bus heard from its cab while
/// `Snd_OutsideVol` is over 0.01 (doors or a window open).
pub(super) fn passes(vp: i32, view: i32) -> bool {
    vp == 0 || vp & view != 0 || (vp & 2 == 0 && view == 2 && outside_vol() > 0.01)
}

/// How far a walker is inside the player's bus (bits of an f32; NaN: nobody walking about
/// it, see [`set_cab_amount`]).
static CAB_AMOUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x7fc0_0000);

/// How far a walker's eyes are inside the player's bus (0..1), or None while nobody walks
/// about it (the camera is then in a cab or not, as the views say). While it is given the
/// player's bus is heard by that much from inside ([`crate::SoundSet::set_inside_amount`]) and
/// the traffic's sets heard from a cab (`set_muffled`) are only as muffled as that.
pub fn set_cab_amount(v: Option<f32>) {
    let v = match v {
        Some(x) if x > 0.0 => x.min(1.0),
        Some(_) => 0.0,
        None => f32::NAN,
    };
    CAB_AMOUNT.store(v.to_bits(), std::sync::atomic::Ordering::Relaxed);
}

/// What [`set_cab_amount`] was given last.
pub fn walker_cab_amount() -> Option<f32> {
    let v = f32::from_bits(CAB_AMOUNT.load(std::sync::atomic::Ordering::Relaxed));
    (!v.is_nan()).then_some(v)
}

/// How muffled a cab makes the traffic: all the way unless a walker is on the way in.
pub(super) fn cab_amount() -> f32 {
    walker_cab_amount().unwrap_or(1.0)
}

static MASTER_VOLUME: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3f80_0000);

pub fn set_master_volume(v: f32) {
    let bits = v.clamp(0.0, 1.0).to_bits();
    MASTER_VOLUME.store(bits, std::sync::atomic::Ordering::Relaxed);
}

pub(super) fn master_volume() -> f32 {
    f32::from_bits(MASTER_VOLUME.load(std::sync::atomic::Ordering::Relaxed)).max(1.0e-3)
}

/// `Snd_OutsideVol` of the player's bus (bits of an f32): Omsi.exe's 0x859a04, 1 while the
/// player has no vehicle.
static OUTSIDE_VOL: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3f80_0000);

/// Set the player's bus's `Snd_OutsideVol` (0 for a bus whose scripts never write it), or
/// `None` without a bus of one's own.
pub fn set_outside_open(v: Option<f32>) {
    let v = v.map_or(1.0, |x| if x.is_finite() { x } else { 0.0 });
    OUTSIDE_VOL.store(v.to_bits(), std::sync::atomic::Ordering::Relaxed);
}

pub(crate) fn outside_vol() -> f32 {
    f32::from_bits(OUTSIDE_VOL.load(std::sync::atomic::Ordering::Relaxed))
}
