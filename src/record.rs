use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::app::Core;
use crate::{Error, Result};

/// Answers saved for later screens.
///
/// [`Context::record`](crate::Context::record) belongs to one session.
/// [`Context::phone_record`](crate::Context::phone_record) belongs to the phone number, so it is
/// still there when the customer dials again.
#[derive(Clone)]
pub struct Record {
    core: Arc<Core>,
    scope: String,
    ttl: Duration,
}

impl fmt::Debug for Record {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Record").field("scope", &self.scope).field("ttl", &self.ttl).finish()
    }
}

impl Record {
    pub(crate) fn new(core: Arc<Core>, scope: String) -> Self {
        let ttl = core.record_ttl;

        Self { core, scope, ttl }
    }

    /// How long the values saved through the returned record are kept.
    #[must_use]
    pub fn ttl(mut self, ttl: Duration) -> Self {
        self.ttl = ttl;
        self
    }

    /// Reads a value, or `None` when it was never saved or has expired.
    ///
    /// # Errors
    ///
    /// Returns an error when the store fails, or the saved value is not a `T`.
    pub async fn get<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        let Some(value) = self.core.store.get(&self.key(key)).await? else {
            return Ok(None);
        };

        // serde's own message repeats the value, which may be a PIN.
        serde_json::from_value(value)
            .map(Some)
            .map_err(|_| Error::from(format!("the saved `{key}` is not a {}", std::any::type_name::<T>())))
    }

    /// Reads a value that an earlier screen must have saved.
    ///
    /// # Errors
    ///
    /// Returns an error when the value is missing, as well as when [`get`](Self::get) does.
    pub async fn require<T: DeserializeOwned>(&self, key: &str) -> Result<T> {
        self.get(key).await?.ok_or_else(|| Error::from(format!("no `{key}` is saved in this record")))
    }

    /// # Errors
    ///
    /// Returns an error when the store fails.
    pub async fn has(&self, key: &str) -> Result<bool> {
        Ok(self.core.store.get(&self.key(key)).await?.is_some())
    }

    /// # Errors
    ///
    /// Returns an error when the store fails, or the value can't be turned into JSON.
    pub async fn set(&self, key: &str, value: impl Serialize) -> Result<()> {
        self.core.store.set(&self.key(key), serde_json::to_value(value)?, self.ttl).await
    }

    /// Encrypts a value before saving it. Use it for PINs and account numbers.
    ///
    /// # Errors
    ///
    /// Returns an error when the app has no [cipher](crate::Ussd::cipher), as well as when
    /// [`set`](Self::set) does.
    pub async fn set_encrypted(&self, key: &str, value: impl Serialize) -> Result<()> {
        let encrypted = self.core.cipher()?.encrypt(&serde_json::to_string(&value)?)?;

        self.set(key, encrypted).await
    }

    /// Reads a value that [`set_encrypted`](Self::set_encrypted) saved.
    ///
    /// # Errors
    ///
    /// Returns an error when the app has no cipher, or the value can't be decrypted.
    pub async fn get_encrypted<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        let Some(encrypted) = self.get::<String>(key).await? else {
            return Ok(None);
        };

        let plain = self.core.cipher()?.decrypt(&encrypted)?;

        serde_json::from_str(&plain)
            .map(Some)
            .map_err(|_| Error::from(format!("the encrypted `{key}` is not a {}", std::any::type_name::<T>())))
    }

    /// Adds `by`, which may be negative, and returns the new number. A missing key starts at 0.
    ///
    /// The time to live counts from the moment the key is created. Later calls do not extend it.
    ///
    /// # Errors
    ///
    /// Returns an error when the store fails, or the saved value is not a whole number.
    pub async fn increment(&self, key: &str, by: i64) -> Result<i64> {
        self.core.store.increment(&self.key(key), by, self.ttl).await
    }

    /// # Errors
    ///
    /// Returns an error when the store fails.
    pub async fn forget(&self, key: &str) -> Result<()> {
        self.core.store.forget(&self.key(key)).await
    }

    fn key(&self, key: &str) -> String {
        format!("ussd:{}:{key}", self.scope)
    }
}
