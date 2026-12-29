//! Steamworks API layer for displaying in-game status using steam's presence

pub struct Steam {
    pub client: steamworks::Client,
}

impl Steam {
    pub fn start() -> Option<Steam> {
        match steamworks::Client::init_app(252530) {
            Ok(client) => {
                log::info!("Steam: Connected");
                Some(Steam { client })
            }
            Err(error) => {
                log::warn!("Steam: initialization failed; integration unavailable: {error:?}");
                None
            }
        }
    }
}

/// `openomsi --steam-ticket`: Steam's signed statement that the player owns OMSI 2, for the
/// launcher (`omsi_launcher_api::friends`), in hex on a line of its own.
pub fn print_ticket() -> anyhow::Result<()> {
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
    // (kept: dropping it shuts Steam's library down)
    let client = steamworks::Client::init_app(252530)?;
    let end = Instant::now() + Duration::from_secs(20);
    // (Steam first gives the one it kept, which may be out of date, and fetches a new one meanwhile)
    let owned = loop {
        let owned = ownership_ticket();
        let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
        if owned.as_deref().and_then(expires).is_some_and(|t| t > now) || Instant::now() > end {
            break owned;
        }
        client.run_callbacks();
        std::thread::sleep(Duration::from_millis(500));
    }
    .ok_or_else(|| anyhow::anyhow!("Steam gave no ticket"))?;
    let hex: String = owned.iter().map(|b| format!("{b:02x}")).collect();
    println!("{hex}");
    Ok(())
}

/// Until when the ownership part of a ticket counts, in seconds since 1970.
fn expires(owned: &[u8]) -> Option<u64> {
    Some(u32::from_le_bytes(owned.get(36..40)?.try_into().ok()?).into())
}

fn ownership_ticket() -> Option<Vec<u8>> {
    use steamworks::sys;
    // (not the crate's own call: its 1024 bytes are too few for an account with many add-ons)
    let mut ticket = vec![0u8; 8192];
    let mut len = 0;
    // SAFETY: Steam is initialised, and it writes at most the length it is given
    unsafe {
        let user = sys::SteamAPI_SteamUser_v023();
        let handle = sys::SteamAPI_ISteamUser_GetAuthSessionTicket(
            user,
            ticket.as_mut_ptr().cast(),
            ticket.len() as i32,
            &mut len,
            std::ptr::null(),
        );
        sys::SteamAPI_ISteamUser_CancelAuthTicket(user, handle);
    }
    ownership_part(&ticket[..(len as usize).min(ticket.len())]).map(<[u8]>::to_vec)
}

/// The part of a session ticket that says who owns what. The rest would let whoever holds it
/// pass for the player on a server, and never leaves this program.
fn ownership_part(ticket: &[u8]) -> Option<&[u8]> {
    // (u32 20 and 20 bytes, u32 24 and 24 bytes, then the length of the part)
    const HEAD: usize = 56;
    let word = |at: usize| Some(u32::from_le_bytes(ticket.get(at..at + 4)?.try_into().ok()?));
    let owned = ticket.get(HEAD..)?;
    (word(0)? == 20 && word(24)? == 24 && word(HEAD - 4)? as usize == owned.len()).then_some(owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_ownership_part_of_a_ticket_is_given() {
        let mut ticket = [
            &20u32.to_le_bytes()[..],
            &[1; 20],
            &24u32.to_le_bytes(),
            &[2; 24],
        ]
        .concat();
        ticket.extend(5u32.to_le_bytes());
        ticket.extend([3; 5]);
        assert_eq!(ownership_part(&ticket), Some(&[3u8; 5][..]));
        ticket.push(0);
        assert_eq!(ownership_part(&ticket), None);
        assert_eq!(ownership_part(&[]), None);
        let mut owned = [0; 60];
        owned[36..40].copy_from_slice(&1_798_569_388u32.to_le_bytes());
        assert_eq!(expires(&owned), Some(1_798_569_388));
        assert_eq!(expires(&owned[..39]), None);
    }
}
