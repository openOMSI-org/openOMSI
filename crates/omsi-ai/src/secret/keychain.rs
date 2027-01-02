use super::Secret;
use crate::AiError;
use security_framework::passwords;

const SERVICE: &str = "org.openomsi.ai";

pub fn save(account: &str, key: &Secret) -> Result<(), AiError> {
    passwords::set_generic_password(SERVICE, account, key.reveal().as_bytes())
        .map_err(|e| AiError::Setup(format!("the keychain did not keep the API key: {e}")))
}

pub fn load(account: &str) -> Option<Secret> {
    let bytes = passwords::get_generic_password(SERVICE, account).ok()?;
    Secret::new(std::str::from_utf8(&bytes).ok()?).ok()
}

pub fn clear(account: &str) {
    let _ = passwords::delete_generic_password(SERVICE, account);
}
