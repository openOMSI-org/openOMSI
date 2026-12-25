use super::*;

/// How many changes of a device's axes and buttons DirectInput keeps between two frames.
pub(super) const BUFFERED: usize = 256;

/// Take what DirectInput kept since the last call; 0 where the device gives none.
pub(super) fn drain(
    dev: &IDirectInputDevice8W,
    data: &mut [DIDEVICEOBJECTDATA; BUFFERED],
) -> usize {
    let mut count = BUFFERED as u32;
    let size = std::mem::size_of::<DIDEVICEOBJECTDATA>() as u32;
    match unsafe { dev.GetDeviceData(size, data.as_mut_ptr(), &mut count, 0) } {
        Ok(()) => (count as usize).min(BUFFERED),
        Err(_) => 0,
    }
}

/// The buttons a device moved since the last read, in their order and report by report: a press
/// shorter than a frame is in no state read once per frame. `state` follows them.
pub(super) fn buffered_events(
    name: &str,
    guid: &str,
    state: &mut RawState,
    data: &[DIDEVICEOBJECTDATA],
) -> Vec<(String, String, usize, bool)> {
    let mut out = Vec::new();
    for report in data.chunk_by(|a, b| a.dwSequence == b.dwSequence) {
        let mut next = *state;
        for item in report {
            match item.dwOfs as usize {
                at @ 32..48 => next.pov[(at - 32) / 4] = item.dwData,
                at @ 48..176 => next.buttons[at - 48] = item.dwData as u8,
                _ => {}
            }
        }
        let mut moved = state_change_events(name, guid, state, &next, false);
        order_button_events(&mut moved);
        out.append(&mut moved);
        *state = next;
    }
    out
}

/// The buttons moved between two reads of a device, then its hat switches as buttons after
/// the 128 (up, right, down, left of each): the D-pad of a wheel rim - Moza's among others -
/// is a hat, and could not be given a key. On a device's first read (`first`) a button
/// found down is no press: it was down before the game started, as a latching switch left
/// in with the bus it works saved on. Pressed then, it switched that bus off as the
/// situation loaded and stood in against it from then on (#3861); its release still comes.
pub(super) fn state_change_events(
    name: &str,
    guid: &str,
    was: &RawState,
    now: &RawState,
    first: bool,
) -> Vec<(String, String, usize, bool)> {
    let mut out = Vec::new();
    let mut moved = |button: usize, was: bool, now: bool| {
        if was != now && !(first && now) {
            out.push((name.to_string(), guid.to_string(), button, now));
        }
    };
    for b in 0..128 {
        moved(b, was.buttons[b] & 0x80 != 0, now.buttons[b] & 0x80 != 0);
    }
    for k in 0..4 {
        let (was, now) = (pov_dirs(was.pov[k]), pov_dirs(now.pov[k]));
        for dir in 0..4 {
            moved(
                crate::controllers::HAT_BUTTONS + k * 4 + dir,
                was[dir],
                now[dir],
            );
        }
    }
    out
}

/// State snapshots have no chronological ordering between buttons. Release old gears
/// before selecting new ones, even when the new gear has the lower button number.
pub(super) fn order_button_events(events: &mut [(String, String, usize, bool)]) {
    events.sort_by_key(|(_, _, _, down)| *down);
}
