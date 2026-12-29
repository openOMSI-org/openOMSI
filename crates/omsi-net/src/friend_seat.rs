//! Which players of a session are friends. The friends service knows who is who: the launcher
//! tells it the player's seat, it passes that on to their friends only, and their games look for
//! it among the players. A name proves nothing: anybody can take one.

use crate::{LanSession, Role};
use sha2::{Digest, Sha256};
use std::path::PathBuf;

/// The player `id` of the host with this public key, as told to their friends. The whole key, as
/// the session's 48 bits can be found by trying, and lead to the host.
fn seat(host_key: &[u8], id: u32) -> String {
    let h = Sha256::new()
        .chain_update(b"openOMSI friend seat v1\0")
        .chain_update(host_key)
        .chain_update(id.to_le_bytes())
        .finalize();
    h[..16].iter().map(|b| format!("{b:02x}")).collect()
}

impl LanSession {
    /// The seat of the player `id`; none before the host's key is known.
    pub fn friend_seat(&self, id: u32) -> Option<String> {
        if id == 0 {
            return None;
        }
        match self.role {
            Role::Host => Some(seat(self.host_key.as_ref()?.public(), id)),
            Role::Client => Some(seat(self.secure.borrow().met()?, id)),
        }
    }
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
        let s = seat(&[7; 32], 2);
        assert_eq!(s.len(), 32);
        assert_eq!(s, seat(&[7; 32], 2));
        assert_ne!(s, seat(&[7; 32], 3));
        assert_ne!(s, seat(&[8; 32], 2));
    }

    #[test]
    fn only_a_known_host_key_gives_a_seat() {
        let world = crate::WorldInfo::default();
        let a = LanSession::host(0, "a", world.clone(), true).unwrap();
        let b = LanSession::host(0, "b", world.clone(), true).unwrap();
        assert!(a.friend_seat(1).is_some());
        assert_ne!(a.friend_seat(1), b.friend_seat(1));
        assert_eq!(a.friend_seat(0), None);
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], a.local_addr().unwrap().port()));
        let joining = LanSession::join_addr(vec![addr], None, "c", world).unwrap();
        assert_eq!(joining.friend_seat(1), None);
    }
}
