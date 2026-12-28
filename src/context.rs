use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::Record;
use crate::app::Core;
use crate::decision::parse_choice;
use crate::flow::{Session, Spot};

/// One request from a provider: a customer who dialed or answered.
#[derive(Debug, Clone, Default)]
pub struct Dial {
    pub(crate) session_id: String,
    pub(crate) phone: String,
    pub(crate) input: String,
    pub(crate) network: Option<String>,
    pub(crate) starts: Option<bool>,
    pub(crate) extra: HashMap<String, String>,
}

impl Dial {
    /// `session_id` changes each time the customer dials, `phone` stays the same, and `input` is
    /// only what the customer typed last.
    pub fn new(session_id: impl Into<String>, phone: impl Into<String>, input: impl Into<String>) -> Self {
        Self { session_id: session_id.into(), phone: phone.into(), input: input.into(), ..Self::default() }
    }

    #[must_use]
    pub fn network(mut self, network: impl Into<String>) -> Self {
        self.network = Some(network.into());
        self
    }

    /// Says whether this request opens the session, for providers that tell. Without it, the
    /// first request with a new session ID does.
    #[must_use]
    pub fn starts(mut self, starts: bool) -> Self {
        self.starts = Some(starts);
        self
    }

    /// Adds a value that screens can read with [`Context::get`].
    #[must_use]
    pub fn with(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.extra.insert(key.into(), value.into());
        self
    }

    #[must_use]
    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    #[must_use]
    pub fn phone(&self) -> &str {
        &self.phone
    }

    #[must_use]
    pub fn input(&self) -> &str {
        &self.input
    }

    #[must_use]
    pub fn get(&self, key: &str) -> Option<&str> {
        self.extra.get(key).map(String::as_str)
    }
}

/// What every screen, action and callback receives. Cloning it is cheap.
#[derive(Clone)]
pub struct Context(Arc<Inner>);

struct Inner {
    core: Arc<Core>,
    dial: Dial,
    record_id: String,
    live: Mutex<Live>,
}

pub(crate) struct Live {
    pub(crate) screen: String,
    pub(crate) session: Session,
}

impl fmt::Debug for Context {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The answer is left out, because it may be a PIN.
        f.debug_struct("Context")
            .field("session_id", &self.session_id())
            .field("phone", &self.phone())
            .finish_non_exhaustive()
    }
}

impl Context {
    pub(crate) fn new(core: Arc<Core>, dial: Dial, session: Session) -> Self {
        Self(Arc::new(Inner {
            core,
            dial,
            record_id: session.record_id.clone(),
            live: Mutex::new(Live { screen: session.screen.clone(), session }),
        }))
    }

    /// The provider's ID for this session. It changes when the customer dials again, even when
    /// they resume.
    #[must_use]
    pub fn session_id(&self) -> &str {
        &self.0.dial.session_id
    }

    #[must_use]
    pub fn phone(&self) -> &str {
        &self.0.dial.phone
    }

    /// What the customer typed for this request.
    #[must_use]
    pub fn input(&self) -> &str {
        &self.0.dial.input
    }

    /// The customer's network, such as `MTN`, when the provider sends it.
    #[must_use]
    pub fn network(&self) -> Option<&str> {
        self.0.dial.network.as_deref()
    }

    /// Reads a value added with [`Dial::with`].
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&str> {
        self.0.dial.get(key)
    }

    /// Answers saved for this session. They are still there after the customer resumes it.
    #[must_use]
    pub fn record(&self) -> Record {
        self.0.core.clone().session_record(&self.0.record_id)
    }

    /// Names this session's [`record`](Self::record). Pass it to a queued job, which can open the
    /// record again with [`App::record`](crate::App::record).
    #[must_use]
    pub fn record_id(&self) -> &str {
        &self.0.record_id
    }

    /// Answers saved for this phone number, which outlive the session.
    #[must_use]
    pub fn phone_record(&self) -> Record {
        self.0.core.clone().phone_record(self.phone())
    }

    /// The language of this session, or `None` until a screen or callback sets one.
    #[must_use]
    pub fn locale(&self) -> Option<String> {
        self.live().session.locale.clone()
    }

    /// Shows the rest of this session in another language, starting with the next screen.
    pub fn set_locale(&self, locale: impl Into<String>) {
        let locale = locale.into();

        self.0.core.apply_locale(&locale);
        self.live().session.locale = Some(locale);
    }

    /// Translates `text` into the session's language, and replaces each `:name` with its value.
    #[must_use]
    pub fn translate(&self, text: &str, values: &[(&str, &str)]) -> String {
        self.0.core.translations.translate(self.locale().as_deref(), text, values)
    }

    /// Cuts a long list to the page the customer is on. Pair it with
    /// [`Routes::paginate`](crate::Routes::paginate), which says how to turn the page.
    #[must_use]
    pub fn page<'a, T>(&self, items: &'a [T], per_page: usize) -> Page<'a, T> {
        let per_page = per_page.max(1);
        let last = items.len().div_ceil(per_page).max(1);

        let mut live = self.live();
        let spot = live.spot();
        spot.last_page = last;
        spot.page = spot.page.clamp(1, last);

        let offset = (spot.page - 1) * per_page;
        let end = items.len().min(offset + per_page);

        Page { items: &items[offset..end], offset, number: spot.page, last }
    }

    /// The item whose number the customer typed, counting from 1 over the whole list.
    #[must_use]
    pub fn choice<'a, T>(&self, items: &'a [T]) -> Option<&'a T> {
        items.get(parse_choice(self.input())? - 1)
    }

    pub(crate) fn live(&self) -> MutexGuard<'_, Live> {
        self.0.live.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Live {
    pub(crate) fn spot(&mut self) -> &mut Spot {
        self.session.spots.entry(self.screen.clone()).or_default()
    }
}

/// One page of a list. See [`Context::page`].
#[derive(Debug, Clone, Copy)]
pub struct Page<'a, T> {
    items: &'a [T],
    offset: usize,
    number: usize,
    last: usize,
}

impl<'a, T> Page<'a, T> {
    #[must_use]
    pub fn items(&self) -> &'a [T] {
        self.items
    }

    /// How many items come before this page.
    #[must_use]
    pub fn offset(&self) -> usize {
        self.offset
    }

    /// The page the customer is on, counting from 1.
    #[must_use]
    pub fn number(&self) -> usize {
        self.number
    }

    #[must_use]
    pub fn last(&self) -> usize {
        self.last
    }

    #[must_use]
    pub fn has_next(&self) -> bool {
        self.number < self.last
    }

    #[must_use]
    pub fn has_previous(&self) -> bool {
        self.number > 1
    }
}
