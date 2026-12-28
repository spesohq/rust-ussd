//! Connects the toolkit to Laravel's cache and encrypter.

use std::time::Duration;

use crate::{Cipher, Result, Store};
use laravel::{cache, crypt};
use serde_json::Value;

/// Keeps sessions and saved answers in one of your application's cache stores.
#[derive(Debug, Clone, Default)]
pub struct CacheStore {
    name: Option<String>,
}

impl CacheStore {
    /// Uses the store named `name`, or your default store.
    #[must_use]
    pub fn new(name: Option<String>) -> Self {
        Self { name }
    }

    fn repository(&self) -> laravel::Result<cache::Repository> {
        match &self.name {
            Some(name) => cache::store(name),
            None => cache::manager().default_store(),
        }
    }
}

impl Store for CacheStore {
    async fn get(&self, key: &str) -> Result<Option<Value>> {
        Ok(self.repository()?.get(key).await?)
    }

    async fn set(&self, key: &str, value: Value, ttl: Duration) -> Result<()> {
        Ok(self.repository()?.put(key, value, ttl).await?)
    }

    async fn forget(&self, key: &str) -> Result<()> {
        self.repository()?.forget(key).await?;

        Ok(())
    }

    async fn increment(&self, key: &str, by: i64, ttl: Duration) -> Result<i64> {
        Ok(self.repository()?.increment_or_add(key, by, ttl).await?)
    }
}

/// Encrypts saved answers with your application's `APP_KEY`.
#[derive(Debug, Clone, Copy, Default)]
pub struct LaravelCipher;

impl Cipher for LaravelCipher {
    fn encrypt(&self, plain: &str) -> Result<String> {
        Ok(crypt::encrypt_string(plain)?)
    }

    fn decrypt(&self, encrypted: &str) -> Result<String> {
        Ok(crypt::decrypt_string(encrypted)?)
    }
}
