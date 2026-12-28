//! Adds a USSD app to the [Laravel Rust Web Framework](https://laravel.com/rust), with the `laravel` feature.
//!
//! Register [`UssdServiceProvider`] with your first screen. Sessions go in your cache, and the
//! `ussd:simulate`, `ussd:lint`, `ussd:graph`, `make:ussd-state` and `make:ussd-action` commands
//! are added to your application.

mod bridge;
mod config;
mod console;
mod provider;

pub mod events;

pub use bridge::{CacheStore, LaravelCipher};
pub use config::UssdConfig;
pub use provider::UssdServiceProvider;
