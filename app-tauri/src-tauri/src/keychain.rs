//! The keychain of macOS, or the Secret Service of a Linux desktop.

use offsync_core::session::SecretStore;

pub struct Keychain;

const SERVICE: &str = "nl.megavibe.offsync";
const USER: &str = "youtube";

#[cfg(target_os = "macos")]
fn entry() -> Result<keyring::Entry, String> {
    keyring::Entry::new(SERVICE, USER).map_err(|e| e.to_string())
}

#[cfg(target_os = "macos")]
impl SecretStore for Keychain {
    fn get(&self) -> Result<Option<String>, String> {
        match entry()?.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }
    fn set(&self, secret: &str) -> Result<(), String> {
        entry()?.set_password(secret).map_err(|e| e.to_string())
    }
    fn delete(&self) -> Result<(), String> {
        match entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::{Keychain, SecretStore, SERVICE, USER};
    use dbus_secret_service::{EncryptionType, Error, Item, SecretService};
    use std::collections::HashMap;

    /// As `keyring` wrote them in earlier versions, so that a sign-in from then is found.
    const NAMES: [(&str, &str); 3] =
        [("service", SERVICE), ("username", USER), ("target", "default")];

    /// The secret goes over the session bus encrypted, never as it is.
    fn connect() -> Result<SecretService, Error> {
        SecretService::connect(EncryptionType::Dh)
    }

    /// The one item of OffSync, unlocked. That can ask the user.
    fn item(service: &SecretService) -> Result<Option<Item<'_>>, Error> {
        let found = service.search_items(HashMap::from(NAMES))?;
        if let Some(item) = found.unlocked.into_iter().next() {
            return Ok(Some(item));
        }
        let Some(item) = found.locked.into_iter().next() else { return Ok(None) };
        item.unlock()?;
        Ok(Some(item))
    }

    impl SecretStore for Keychain {
        fn get(&self) -> Result<Option<String>, String> {
            let secret = connect()
                .and_then(|s| item(&s)?.map(|i| i.get_secret()).transpose())
                .map_err(|e| e.to_string())?;
            // The error of this would hold the secret itself.
            secret.map(String::from_utf8).transpose().map_err(|_| "not a text".into())
        }
        fn set(&self, secret: &str) -> Result<(), String> {
            let put = |s: &SecretService| {
                const KIND: &str = "text/plain";
                if let Some(item) = item(s)? {
                    return item.set_secret(secret.as_bytes(), KIND);
                }
                let place = s.get_default_collection()?;
                if place.is_locked()? {
                    place.unlock()?;
                }
                let mut names = HashMap::from(NAMES);
                names.insert("application", "rust-keyring");
                place.create_item("OffSync", names, secret.as_bytes(), true, KIND).map(|_| ())
            };
            connect().and_then(|s| put(&s)).map_err(|e| e.to_string())
        }
        fn delete(&self) -> Result<(), String> {
            connect()
                .and_then(|s| item(&s)?.map_or(Ok(()), |i| i.delete()))
                .map_err(|e| e.to_string())
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// Only against a Secret Service of its own, never the one of the user:
        /// `scripts/test-secret-service.sh`.
        #[test]
        #[ignore = "needs a Secret Service of its own"]
        fn a_sign_in_is_kept_changed_found_and_removed() {
            assert_eq!(std::env::var("OFFSYNC_TEST_SECRETS").as_deref(), Ok("own"));
            let store = Keychain;
            // Put there by the script, with the names of an earlier version.
            assert_eq!(store.get().unwrap().as_deref(), Some("from-before"));
            store.set("made-up é").unwrap();
            assert_eq!(store.get().unwrap().as_deref(), Some("made-up é"));
            assert_eq!(
                connect().unwrap().search_items(HashMap::from(NAMES)).unwrap().unlocked.len(),
                1
            );
            store.delete().unwrap();
            assert_eq!(store.get().unwrap(), None);
            store.delete().unwrap();
            store.set("again").unwrap();
            assert_eq!(store.get().unwrap().as_deref(), Some("again"));
        }
    }
}
