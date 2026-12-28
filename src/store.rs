use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::{Error, Result};

/// Where sessions and saved answers are kept.
///
/// [`MemoryStore`] suits one server. Implement this for Redis or a database when several servers
/// answer the same short code.
pub trait Store: Send + Sync + 'static {
    fn get(&self, key: &str) -> impl Future<Output = Result<Option<Value>>> + Send;

    fn set(&self, key: &str, value: Value, ttl: Duration) -> impl Future<Output = Result<()>> + Send;

    fn forget(&self, key: &str) -> impl Future<Output = Result<()>> + Send;

    /// Adds `by` atomically and returns the new number. A missing key starts at 0, and `ttl` counts
    /// from the moment it is created.
    fn increment(&self, key: &str, by: i64, ttl: Duration) -> impl Future<Output = Result<i64>> + Send;
}

pub(crate) type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

pub(crate) trait DynStore: Send + Sync {
    fn get<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Option<Value>>>;
    fn set<'a>(&'a self, key: &'a str, value: Value, ttl: Duration) -> BoxFuture<'a, Result<()>>;
    fn forget<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<()>>;
    fn increment<'a>(&'a self, key: &'a str, by: i64, ttl: Duration) -> BoxFuture<'a, Result<i64>>;
}

impl<S: Store> DynStore for S {
    fn get<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Option<Value>>> {
        Box::pin(Store::get(self, key))
    }

    fn set<'a>(&'a self, key: &'a str, value: Value, ttl: Duration) -> BoxFuture<'a, Result<()>> {
        Box::pin(Store::set(self, key, value, ttl))
    }

    fn forget<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(Store::forget(self, key))
    }

    fn increment<'a>(&'a self, key: &'a str, by: i64, ttl: Duration) -> BoxFuture<'a, Result<i64>> {
        Box::pin(Store::increment(self, key, by, ttl))
    }
}

const WRITES_BETWEEN_SWEEPS: usize = 1024;

/// Keeps everything in this process's memory, and forgets it on restart.
#[derive(Debug, Default)]
pub struct MemoryStore {
    entries: Mutex<Entries>,
}

#[derive(Debug, Default)]
struct Entries {
    values: HashMap<String, Entry>,
    writes: usize,
}

#[derive(Debug)]
struct Entry {
    value: Value,
    expires_at: Option<Instant>,
}

impl Entry {
    fn new(value: Value, ttl: Duration) -> Self {
        Self { value, expires_at: Instant::now().checked_add(ttl) }
    }

    fn is_expired(&self) -> bool {
        self.expires_at.is_some_and(|at| at <= Instant::now())
    }
}

impl MemoryStore {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn with<T>(&self, work: impl FnOnce(&mut Entries) -> T) -> T {
        work(&mut self.entries.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

impl Entries {
    fn live(&mut self, key: &str) -> Option<&mut Entry> {
        if self.values.get(key).is_some_and(Entry::is_expired) {
            self.values.remove(key);
        }

        self.values.get_mut(key)
    }

    fn insert(&mut self, key: &str, entry: Entry) {
        self.writes += 1;

        if self.writes >= WRITES_BETWEEN_SWEEPS.max(self.values.len()) {
            self.writes = 0;
            self.values.retain(|_, entry| !entry.is_expired());
        }

        self.values.insert(key.to_owned(), entry);
    }
}

impl Store for MemoryStore {
    async fn get(&self, key: &str) -> Result<Option<Value>> {
        Ok(self.with(|entries| entries.live(key).map(|entry| entry.value.clone())))
    }

    async fn set(&self, key: &str, value: Value, ttl: Duration) -> Result<()> {
        self.with(|entries| entries.insert(key, Entry::new(value, ttl)));

        Ok(())
    }

    async fn forget(&self, key: &str) -> Result<()> {
        self.with(|entries| entries.values.remove(key));

        Ok(())
    }

    async fn increment(&self, key: &str, by: i64, ttl: Duration) -> Result<i64> {
        self.with(|entries| {
            if let Some(entry) = entries.live(key) {
                let current =
                    entry.value.as_i64().ok_or_else(|| Error::from(format!("`{key}` does not hold a whole number")))?;
                let total = current.saturating_add(by);
                entry.value = total.into();

                return Ok(total);
            }

            entries.insert(key, Entry::new(by.into(), ttl));

            Ok(by)
        })
    }
}
