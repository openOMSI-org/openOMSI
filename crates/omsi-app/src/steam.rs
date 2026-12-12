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
