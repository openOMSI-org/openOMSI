//! What of the server's own memory is in use, once a minute, and a leak with the code behind it.

pub(crate) fn minute(leaks: &mut omsi_heap::Watch) {
    let used = omsi_heap::live().total();
    let forced = omsi_cfg::flags::OMSI_HEAP_WATCH.is_set();
    log::info!("memory: {} MB in use", used / 1_000_000);
    leaks.minute(used, forced, |text| log::warn!("memory: {text}"));
}
