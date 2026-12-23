//! Ids for companies, fleet entries and lines: 16 hex digits that only have to differ from
//! one another on this computer (a company is not signed yet).

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};

pub fn new() -> String {
    static N: AtomicU64 = AtomicU64::new(0);
    // (`RandomState` is seeded by the system at random: the time and a count only keep two ids
    // made at once apart)
    let mut h = RandomState::new().build_hasher();
    h.write_u64(N.fetch_add(1, Ordering::Relaxed));
    h.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0),
    );
    format!("{:016x}", h.finish())
}
