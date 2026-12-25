//! The keys of the person, in the macOS keychain. Never in a file, a log or the window.
//!
//! A key is kept under the address of its service. Another address has another key, so a key can
//! never be sent to a service it was not given for.

use std::collections::HashMap;

use anyhow::Result;
use parking_lot::Mutex;
use security_framework::item::{ItemClass, ItemSearchOptions};

const KEYCHAIN_ITEM: &str = "GHZ Voice API key";

pub trait Keys: Send + Sync {
    /// Is there a key? The window asks this often: it does not read the key, and macOS shows no
    /// question.
    fn has(&self, url: &str) -> bool;
    fn get(&self, url: &str) -> Result<Option<String>>;
    fn set(&self, url: &str, key: &str) -> Result<()>;
    fn remove(&self, url: &str) -> Result<()>;
}

#[derive(Default)]
pub struct Keychain {
    /// The keys that were read since the app started. macOS can ask the person each time a key is
    /// read, and one dictation needs it several times.
    read: Mutex<HashMap<String, String>>,
}

impl Keys for Keychain {
    fn has(&self, url: &str) -> bool {
        ItemSearchOptions::new()
            .class(ItemClass::generic_password())
            .service(KEYCHAIN_ITEM)
            .account(url)
            .load_attributes(true)
            .search()
            .is_ok_and(|found| !found.is_empty())
    }

    fn get(&self, url: &str) -> Result<Option<String>> {
        let mut read = self.read.lock();
        if let Some(key) = read.get(url) {
            return Ok(Some(key.clone()));
        }
        match keyring::Entry::new(KEYCHAIN_ITEM, url)?.get_password() {
            Ok(key) => {
                read.insert(url.into(), key.clone());
                Ok(Some(key))
            }
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    fn set(&self, url: &str, key: &str) -> Result<()> {
        self.read.lock().remove(url);
        Ok(keyring::Entry::new(KEYCHAIN_ITEM, url)?.set_password(key)?)
    }

    fn remove(&self, url: &str) -> Result<()> {
        self.read.lock().remove(url);
        match keyring::Entry::new(KEYCHAIN_ITEM, url)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(error.into()),
        }
    }
}

/// For the tests: they never open the real keychain.
#[cfg(test)]
#[derive(Default)]
pub struct InMemory(Mutex<HashMap<String, String>>);

#[cfg(test)]
impl Keys for InMemory {
    fn has(&self, url: &str) -> bool {
        self.0.lock().contains_key(url)
    }

    fn get(&self, url: &str) -> Result<Option<String>> {
        Ok(self.0.lock().get(url).cloned())
    }

    fn set(&self, url: &str, key: &str) -> Result<()> {
        self.0.lock().insert(url.into(), key.into());
        Ok(())
    }

    fn remove(&self, url: &str) -> Result<()> {
        self.0.lock().remove(url);
        Ok(())
    }
}
