//! Linux: the keys of the person, in the keyring of the desktop (GNOME Keyring, KWallet), with
//! `secret-tool`. Never in a file, a log, the window, or the arguments of a program.

use std::collections::HashMap;

use anyhow::{ensure, Result};
use parking_lot::Mutex;

use crate::tools_linux::run;

const ITEM: &str = "GHZ Voice API key";

/// The same as in `keys.rs`.
pub trait Keys: Send + Sync {
    fn has(&self, url: &str) -> bool;
    fn get(&self, url: &str) -> Result<Option<String>>;
    fn set(&self, url: &str, key: &str) -> Result<()>;
    fn remove(&self, url: &str) -> Result<()>;
}

#[derive(Default)]
pub struct Keychain {
    /// The keys that were read since the app started: one dictation needs one several times.
    read: Mutex<HashMap<String, String>>,
}

impl Keys for Keychain {
    fn has(&self, url: &str) -> bool {
        self.get(url).is_ok_and(|key| key.is_some())
    }

    fn get(&self, url: &str) -> Result<Option<String>> {
        let mut read = self.read.lock();
        if let Some(key) = read.get(url) {
            return Ok(Some(key.clone()));
        }
        let output = run(
            "secret-tool",
            &["lookup", "service", ITEM, "account", url],
            None,
        )?;
        let key = String::from_utf8(output.stdout)?;
        if !output.ok || key.is_empty() {
            return Ok(None);
        }
        read.insert(url.into(), key.clone());
        Ok(Some(key))
    }

    fn set(&self, url: &str, key: &str) -> Result<()> {
        self.read.lock().remove(url);
        let args = ["store", "--label", ITEM, "service", ITEM, "account", url];
        ensure!(
            run("secret-tool", &args, Some(key.as_bytes()))?.ok,
            "the keyring refused the key"
        );
        Ok(())
    }

    fn remove(&self, url: &str) -> Result<()> {
        self.read.lock().remove(url);
        run(
            "secret-tool",
            &["clear", "service", ITEM, "account", url],
            None,
        )?;
        ensure!(self.get(url)?.is_none(), "the keyring kept the key");
        Ok(())
    }
}

/// For the tests: they never open the real keyring.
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
