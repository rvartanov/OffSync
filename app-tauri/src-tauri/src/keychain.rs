//! The keychain of macOS, or the Secret Service of a Linux desktop.

use keyring::{Entry, Error};
use offsync_core::session::SecretStore;

pub struct Keychain;

fn entry() -> Result<Entry, String> {
    Entry::new("nl.megavibe.offsync", "youtube").map_err(|e| e.to_string())
}

impl SecretStore for Keychain {
    fn get(&self) -> Result<Option<String>, String> {
        match entry()?.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(Error::NoEntry) => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }
    fn set(&self, secret: &str) -> Result<(), String> {
        entry()?.set_password(secret).map_err(|e| e.to_string())
    }
    fn delete(&self) -> Result<(), String> {
        match entry()?.delete_credential() {
            Ok(()) | Err(Error::NoEntry) => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}
