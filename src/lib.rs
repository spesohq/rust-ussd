#![doc = include_str!("../README.md")]

mod app;
mod cipher;
mod context;
mod decision;
mod error;
mod flow;
mod incoming;
mod inspect;
mod menu;
mod record;
mod state;
mod store;
mod translations;
mod wrap;

#[cfg(feature = "axum")]
pub mod axum;
pub mod cli;
pub mod gateways;
#[cfg(feature = "laravel")]
pub mod laravel;
pub mod testing;

pub use app::{App, Event, Resume, Screen, Ussd};
#[cfg(feature = "encryption")]
pub use cipher::AesCipher;
pub use cipher::Cipher;
pub use context::{Context, Dial, Page};
pub use decision::{
    Check, Decision, Operand, anything, at_least, at_most, between, choice, equal, length, less_than, matches,
    more_than, not_between, not_equal, not_one_of, numeric, one_of, when,
};
pub use error::{BuildError, Error, Result};
pub use gateways::{Gateway, Rejected, Reply};
pub use incoming::Incoming;
pub use menu::Menu;
pub use record::Record;
pub use state::{Action, IntoNode, Next, Node, Opens, Routes, State, go, save_input};
pub use store::{MemoryStore, Store};
pub use translations::Translations;

/// Everything a file of screens needs.
pub mod prelude {
    pub use crate::{
        Action, Context, Menu, Next, Opens, Result, Routes, State, anything, at_least, at_most, between, choice, equal,
        go, length, less_than, matches, more_than, not_between, not_equal, not_one_of, numeric, one_of, save_input,
        when,
    };
}
