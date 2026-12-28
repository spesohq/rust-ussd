//! Walk through a conversation in a test, one screen at a time.

use std::sync::atomic::{AtomicU64, Ordering};

use crate::{App, Dial, Record, Screen};

/// A customer with a phone.
///
/// ```
/// # use rust_ussd::prelude::*;
/// # use rust_ussd::Ussd;
/// # struct Welcome;
/// # impl State for Welcome {
/// #     async fn render(&self, _: Context) -> Result<Menu> { Ok(Menu::new().line("Welcome").text("1. Leave")) }
/// #     fn routes(&self) -> Routes { Routes::new().on("1", Goodbye).otherwise(Welcome) }
/// # }
/// # struct Goodbye;
/// # impl State for Goodbye {
/// #     async fn render(&self, _: Context) -> Result<Menu> { Ok("Goodbye!".into()) }
/// #     fn routes(&self) -> Routes { Routes::end() }
/// # }
/// use rust_ussd::testing::Phone;
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<()> {
/// let app = Ussd::new(Welcome).build()?;
/// let mut phone = Phone::new(&app);
///
/// phone.dial().await.assert_see("Welcome").assert_open();
/// phone.answer("1").await.assert_see("Goodbye!").assert_ended();
/// # Ok(())
/// # }
/// ```
#[derive(Debug)]
pub struct Phone {
    app: App,
    number: String,
    network: Option<String>,
    extra: Vec<(String, String)>,
    session_id: String,
}

impl Phone {
    /// Each phone gets a number of its own.
    #[must_use]
    pub fn new(app: &App) -> Self {
        Self::numbered(app, format!("233{:09}", next_number()))
    }

    #[must_use]
    pub fn numbered(app: &App, number: impl Into<String>) -> Self {
        Self { app: app.clone(), number: number.into(), network: None, extra: Vec::new(), session_id: new_session_id() }
    }

    #[must_use]
    pub fn network(mut self, network: impl Into<String>) -> Self {
        self.network = Some(network.into());
        self
    }

    /// Adds a value that screens can read with [`Context::get`](crate::Context::get).
    #[must_use]
    pub fn with(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.extra.push((key.into(), value.into()));
        self
    }

    /// Dials the short code. Dialing again before the session ends is a call that dropped.
    pub async fn dial(&mut self) -> Seen {
        self.session_id = new_session_id();

        self.send("").await
    }

    pub async fn answer(&mut self, input: impl AsRef<str>) -> Seen {
        self.send(input.as_ref()).await
    }

    #[must_use]
    pub fn number(&self) -> &str {
        &self.number
    }

    #[must_use]
    pub fn phone_record(&self) -> Record {
        self.app.phone_record(&self.number)
    }

    async fn send(&self, input: &str) -> Seen {
        let mut dial = Dial::new(&self.session_id, &self.number, input);
        dial.network.clone_from(&self.network);
        dial.extra.extend(self.extra.iter().cloned());

        Seen(self.app.handle(dial).await)
    }
}

/// What the customer sees.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seen(pub Screen);

impl Seen {
    #[must_use]
    pub fn message(&self) -> &str {
        &self.0.message
    }

    /// # Panics
    ///
    /// Panics when the screen does not show `text`.
    #[track_caller]
    #[allow(clippy::must_use_candidate, clippy::return_self_not_must_use)]
    pub fn assert_see(self, text: &str) -> Self {
        assert!(self.message().contains(text), "expected to see `{text}` on this screen:\n{}", self.message());
        self
    }

    /// # Panics
    ///
    /// Panics when the screen shows `text`.
    #[track_caller]
    #[allow(clippy::must_use_candidate, clippy::return_self_not_must_use)]
    pub fn assert_dont_see(self, text: &str) -> Self {
        assert!(!self.message().contains(text), "expected not to see `{text}` on this screen:\n{}", self.message());
        self
    }

    /// # Panics
    ///
    /// Panics when the session can go on.
    #[track_caller]
    #[allow(clippy::must_use_candidate, clippy::return_self_not_must_use)]
    pub fn assert_ended(self) -> Self {
        assert!(self.0.ended, "expected the session to end on this screen:\n{}", self.message());
        self
    }

    /// # Panics
    ///
    /// Panics when the session is over.
    #[track_caller]
    #[allow(clippy::must_use_candidate, clippy::return_self_not_must_use)]
    pub fn assert_open(self) -> Self {
        assert!(!self.0.ended, "expected the session to go on after this screen:\n{}", self.message());
        self
    }
}

fn next_number() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(200_000_000);

    NEXT.fetch_add(1, Ordering::Relaxed)
}

fn new_session_id() -> String {
    format!("test-{}", next_number())
}
