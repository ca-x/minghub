//! Storage is opt-in. Never fall back to a plaintext file.
#[cfg(not(target_os = "android"))]
use anyhow::Result;

#[cfg(not(target_os = "android"))]
fn entry() -> Result<keyring::Entry> {
    Ok(keyring::Entry::new("app.minghub.ming", "session-v1")?)
}

#[cfg(not(target_os = "android"))]
pub fn read() -> Result<Option<String>> {
    match entry()?.get_password() {
        Ok(data) => Ok(Some(data)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(err) => Err(err.into()),
    }
}

#[cfg(not(target_os = "android"))]
pub fn write(data: Option<&str>) -> Result<()> {
    match data {
        Some(v) => entry()?.set_password(v)?,
        None => match entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => (),
            Err(e) => return Err(e.into()),
        },
    }
    Ok(())
}

#[cfg(target_os = "android")]
pub use crate::android::{read, write};
