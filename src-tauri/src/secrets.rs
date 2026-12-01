//! The Groq API key, kept in the system keychain (Keychain on macOS, Credential Manager
//! on Windows, Secret Service on Linux). It is never written to a file.

use std::sync::Mutex;

const SERVICE: &str = "ai.hashtrust.hashtype";
const ACCOUNT: &str = "groq-api-key";

/// Remembers the key after the first read so the keychain is not asked on every use.
#[derive(Default)]
pub struct KeyCache(Mutex<Option<String>>);

fn entry() -> Result<keyring::Entry, String> {
    keyring::Entry::new(SERVICE, ACCOUNT).map_err(|e| format!("Keychain is not available: {e}"))
}

impl KeyCache {
    pub fn get(&self) -> Option<String> {
        let mut cached = self.0.lock().unwrap();
        if cached.is_none() {
            *cached = entry().ok()?.get_password().ok().filter(|k| !k.is_empty());
        }
        cached.clone()
    }

    pub fn set(&self, key: &str) -> Result<(), String> {
        let key = key.trim();
        if key.is_empty() {
            return Err("The key is empty.".into());
        }
        entry()?
            .set_password(key)
            .map_err(|e| format!("Could not save the key: {e}"))?;
        *self.0.lock().unwrap() = Some(key.to_string());
        Ok(())
    }

    pub fn delete(&self) -> Result<(), String> {
        *self.0.lock().unwrap() = None;
        match entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(format!("Could not remove the key: {e}")),
        }
    }
}
