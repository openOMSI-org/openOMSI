//! The background photos of the openOMSI V2 look, read as the loading screen reads its own.

use crate::core;
use serde_json::json;

/// The next background photo of this launcher session (the openOMSI V2 look), by the loading
/// screen's rules and from its cache: the player's own `LoadingBackgrounds`, else the community
/// catalog, else the bundled photos, each once. The answer is a line of JSON - `type` (MIME)
/// and `credit` (the author, or null) - then the photo's bytes.
pub(crate) fn backdrop_photo() -> Result<Vec<u8>, String> {
    static PHOTOS: std::sync::Mutex<Option<omsi_photos::Photos>> = std::sync::Mutex::new(None);
    let mut photos = PHOTOS.lock().unwrap_or_else(|e| e.into_inner());
    let photos = photos.get_or_insert_with(|| {
        omsi_photos::Photos::new(Some(core::data_dir()), Some(core::cache_dir()))
    });
    let never = std::sync::atomic::AtomicBool::new(false);
    let (format, credit, bytes) = photos
        .next(&never, |photo| {
            photo
                .has_signature()
                .then(|| (photo.format, photo.credit.clone(), photo.bytes.clone()))
        })
        .ok_or_else(|| "no more photos".to_string())?;
    let mut out = serde_json::to_vec(&json!({ "type": format.mime(), "credit": credit }))
        .map_err(|e| e.to_string())?;
    out.push(b'\n');
    out.extend_from_slice(&bytes);
    Ok(out)
}
