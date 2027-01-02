use super::Secret;
use std::io::Write;
use std::process::{Command, Stdio};

/// The Secret Service (GNOME Keyring, KWallet) through `secret-tool`, where it is installed.
fn tool(verb: &str, account: &str) -> Command {
    let mut command = Command::new("secret-tool");
    command.arg(verb);
    if verb == "store" {
        command.arg("--label=openOMSI AI");
    }
    command
        .args(["application", "openomsi-ai", "account", account])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

pub fn save(account: &str, key: &Secret) -> bool {
    let Ok(mut child) = tool("store", account).stdin(Stdio::piped()).spawn() else {
        return false;
    };
    let written = child
        .stdin
        .take()
        .is_some_and(|mut pipe| pipe.write_all(key.reveal().as_bytes()).is_ok());
    child.wait().is_ok_and(|s| s.success()) && written && load(account).as_ref() == Some(key)
}

pub fn load(account: &str) -> Option<Secret> {
    let out = tool("lookup", account)
        .stdout(Stdio::piped())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Secret::new(std::str::from_utf8(&out.stdout).ok()?).ok()
}

pub fn clear(account: &str) {
    let _ = tool("clear", account).status();
}
