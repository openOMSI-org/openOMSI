//! Which players of a session are friends. The friends service knows who is who: the launcher
//! tells it the player's seat, it passes that on to their friends only, and their games look for
//! it among the players. A name proves nothing: anybody can take one.

use sha2::{Digest, Sha256};
use std::path::PathBuf;

/// The player `id` of the session, as told to their friends. A session never gives a number
/// twice.
pub fn seat(session: u64, id: u32) -> String {
    let h = Sha256::new()
        .chain_update(b"openOMSI friend seat v1\0")
        .chain_update(session.to_le_bytes())
        .chain_update(id.to_le_bytes())
        .finalize();
    h[..16].iter().map(|b| format!("{b:02x}")).collect()
}

/// The seats of the friends who play now: the launcher writes them, the games read them.
pub fn file() -> Option<PathBuf> {
    Some(omsi_cfg::folders::user_dir()?.join("friends-online.json"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_seat_names_one_player_of_one_session() {
        let s = seat(7, 2);
        assert_eq!(s.len(), 32);
        assert_eq!(s, seat(7, 2));
        assert_ne!(s, seat(7, 3));
        assert_ne!(s, seat(8, 2));
    }
}
