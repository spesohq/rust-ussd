use std::any::Any;
use std::collections::HashMap;
use std::fmt;
use std::future::{Future, poll_fn};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::pin::pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::task::Poll;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::flow::Shown;
use crate::gateways::{Gateway, Rejected, Reply};
use crate::inspect;
use crate::state::{Node, NodeKind};
use crate::store::{BoxFuture, DynStore};
use crate::{
    BuildError, Cipher, Decision, Dial, Error, Incoming, IntoNode, MemoryStore, Record, Result, Routes, State, Store,
    Translations,
};

const DEFAULT_SESSION_TTL: Duration = Duration::from_secs(5 * 60);
const DEFAULT_RECORD_TTL: Duration = Duration::from_secs(24 * 60 * 60);
const DEFAULT_ERROR_MESSAGE: &str = "Something went wrong. Please try again.";

/// What the customer sees next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Screen {
    pub message: String,
    /// Whether the session is over, so the customer can't answer.
    pub ended: bool,
}

/// Something that happened in a session, for logging and analytics. It never holds an answer.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Event {
    ScreenShown {
        session_id: String,
        phone: String,
        /// The [name](State::name) of the screen.
        screen: String,
    },
    SessionEnded {
        session_id: String,
        phone: String,
        /// Whether an error ended it.
        failed: bool,
    },
}

/// What happens when a customer whose call dropped dials again.
pub struct Resume {
    pub(crate) within: Duration,
    pub(crate) mode: ResumeMode,
}

pub(crate) enum ResumeMode {
    Continue,
    Confirm { screen: Node, yes: Box<dyn Decision> },
}

impl fmt::Debug for Resume {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Resume").field("within", &self.within).finish_non_exhaustive()
    }
}

impl Resume {
    /// Carries on without asking, for `within` after the last answer.
    #[must_use]
    pub fn directly(within: Duration) -> Self {
        Self { within, mode: ResumeMode::Continue }
    }

    /// Shows `screen` first, and carries on when the answer matches `yes`. Any other answer starts
    /// a new session. The screen needs no routes, and its records are those of the old session.
    #[must_use]
    pub fn confirm(within: Duration, screen: impl State, yes: impl Decision) -> Self {
        Self { within, mode: ResumeMode::Confirm { screen: screen.into_node(), yes: Box::new(yes) } }
    }
}

type ErrorHandler = Box<dyn Fn(&Error) -> String + Send + Sync>;
type LocaleHook = Box<dyn Fn(&str) + Send + Sync>;
type Listener = Box<dyn Fn(Event) -> BoxFuture<'static, ()> + Send + Sync>;

/// Sets up an [`App`].
pub struct Ussd {
    first: Node,
    store: Arc<dyn DynStore>,
    session_ttl: Duration,
    record_ttl: Duration,
    resume: Option<Resume>,
    cipher: Option<Box<dyn Cipher>>,
    translations: Translations,
    on_error: Option<ErrorHandler>,
    on_locale: Option<LocaleHook>,
    listeners: Vec<Listener>,
}

impl fmt::Debug for Ussd {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Ussd").field("first", &self.first).finish_non_exhaustive()
    }
}

impl Ussd {
    /// Starts with the first screen, or the action that chooses it.
    pub fn new<Kind>(first: impl IntoNode<Kind>) -> Self {
        Self {
            first: first.into_node(),
            store: Arc::new(MemoryStore::new()),
            session_ttl: DEFAULT_SESSION_TTL,
            record_ttl: DEFAULT_RECORD_TTL,
            resume: None,
            cipher: None,
            translations: Translations::new(),
            on_error: None,
            on_locale: None,
            listeners: Vec::new(),
        }
    }

    /// Where sessions are kept. The default is a [`MemoryStore`], which suits one server.
    #[must_use]
    pub fn store(mut self, store: impl Store) -> Self {
        self.store = Arc::new(store);
        self
    }

    /// How long a session lasts with no answer. The default is 5 minutes.
    #[must_use]
    pub fn session_ttl(mut self, ttl: Duration) -> Self {
        self.session_ttl = ttl;
        self
    }

    /// How long a [`Record`] keeps its values, unless it says otherwise. The default is 24 hours.
    #[must_use]
    pub fn record_ttl(mut self, ttl: Duration) -> Self {
        self.record_ttl = ttl;
        self
    }

    /// Lets customers pick up where a dropped call stopped. By default, each dial starts again.
    #[must_use]
    pub fn resume(mut self, resume: Resume) -> Self {
        self.resume = Some(resume);
        self
    }

    /// Needed for [`Record::set_encrypted`].
    #[must_use]
    pub fn cipher(mut self, cipher: impl Cipher) -> Self {
        self.cipher = Some(Box::new(cipher));
        self
    }

    /// Used by [`Context::translate`](crate::Context::translate).
    #[must_use]
    pub fn translations(mut self, translations: Translations) -> Self {
        self.translations = translations;
        self
    }

    /// Chooses the message the customer sees after an error or a panic, before the session ends.
    ///
    /// Without it, the error is logged. An error may repeat what the customer typed, such as a
    /// PIN, so take care when you log it yourself.
    #[must_use]
    pub fn on_error(mut self, handler: impl Fn(&Error) -> String + Send + Sync + 'static) -> Self {
        self.on_error = Some(Box::new(handler));
        self
    }

    /// Runs when a request uses a session with a language, or sets one, so another translation
    /// library can switch too.
    #[must_use]
    pub fn on_locale(mut self, hook: impl Fn(&str) + Send + Sync + 'static) -> Self {
        self.on_locale = Some(Box::new(hook));
        self
    }

    /// Runs after each screen and at the end of each session. The customer waits for it, so hand
    /// slow work to a background task.
    #[must_use]
    pub fn listen<F, Fut>(mut self, listener: F) -> Self
    where
        F: Fn(Event) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        self.listeners.push(Box::new(move |event| Box::pin(listener(event))));
        self
    }

    /// Applies setup that several apps share.
    #[must_use]
    pub fn configure(self, setup: impl FnOnce(Self) -> Self) -> Self {
        setup(self)
    }

    /// Follows every route from the first screen, and checks the flow.
    ///
    /// # Errors
    ///
    /// Returns every dead end, so a broken flow stops your app from starting instead of reaching
    /// a customer.
    pub fn build(self) -> Result<App, BuildError> {
        let mut nodes = HashMap::new();
        let mut order = Vec::new();
        discover(self.first.clone(), &mut nodes, &mut order);

        let core = Core {
            first: self.first.name,
            nodes,
            order,
            store: self.store,
            session_ttl: self.session_ttl,
            record_ttl: self.record_ttl,
            resume: self.resume,
            cipher: self.cipher,
            translations: self.translations,
            on_error: self.on_error,
            on_locale: self.on_locale,
            listeners: self.listeners,
        };

        let problems = inspect::problems(&core);

        if !problems.is_empty() {
            return Err(BuildError { problems });
        }

        Ok(App { core: Arc::new(core) })
    }
}

pub(crate) struct Core {
    pub(crate) first: String,
    pub(crate) nodes: HashMap<String, Known>,
    /// The names in `nodes`, in the order the flow reaches them.
    pub(crate) order: Vec<String>,
    pub(crate) store: Arc<dyn DynStore>,
    pub(crate) session_ttl: Duration,
    pub(crate) record_ttl: Duration,
    pub(crate) resume: Option<Resume>,
    cipher: Option<Box<dyn Cipher>>,
    pub(crate) translations: Translations,
    on_error: Option<ErrorHandler>,
    on_locale: Option<LocaleHook>,
    listeners: Vec<Listener>,
}

/// A screen or action the flow reaches.
pub(crate) struct Known {
    pub(crate) node: Node,
    /// `None` for an action.
    pub(crate) routes: Option<Routes>,
    /// What an action may open. Empty for a screen.
    pub(crate) opens: Vec<String>,
}

fn discover(first: Node, nodes: &mut HashMap<String, Known>, order: &mut Vec<String>) {
    let mut waiting = vec![first];

    while let Some(node) = waiting.pop() {
        if nodes.contains_key(&node.name) {
            continue;
        }

        let (routes, opens) = match &node.kind {
            NodeKind::State(state) => (Some(state.routes()), Vec::new()),
            NodeKind::Action(action) => (None, action.opens().0),
        };

        // Reversed, so the first route is followed first.
        waiting.extend(opens.iter().rev().cloned());
        waiting.extend(routes.iter().flat_map(|routes| routes.rules.iter().rev().map(|rule| rule.to.clone())));

        order.push(node.name.clone());
        let opens = opens.into_iter().map(|node| node.name).collect();
        nodes.insert(node.name.clone(), Known { node, routes, opens });
    }
}

impl Core {
    pub(crate) fn cipher(&self) -> Result<&dyn Cipher> {
        self.cipher
            .as_deref()
            .ok_or_else(|| Error::from("set a cipher with `Ussd::cipher` before saving encrypted values"))
    }

    pub(crate) fn apply_locale(&self, locale: &str) {
        if let Some(hook) = &self.on_locale {
            hook(locale);
        }
    }

    pub(crate) fn session_record(self: Arc<Self>, record_id: &str) -> Record {
        Record::new(self, format!("record:{record_id}"))
    }

    pub(crate) fn phone_record(self: Arc<Self>, phone: &str) -> Record {
        Record::new(self, format!("phone:{phone}"))
    }

    /// A session has to outlive `session_ttl` when a redial may still resume it.
    pub(crate) fn lifetime(&self) -> Duration {
        self.resume.as_ref().map_or(self.session_ttl, |resume| resume.within.max(self.session_ttl))
    }

    /// Unique even when a provider uses a session ID again, so a new session never sees old answers.
    pub(crate) fn new_record_id(&self, session_id: &str) -> String {
        static COUNTER: AtomicU64 = AtomicU64::new(0);

        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
        let count = COUNTER.fetch_add(1, Ordering::Relaxed);

        format!("{session_id}:{now:x}{count:x}")
    }
}

/// A USSD app, ready to answer requests. Cloning it is cheap.
#[derive(Clone)]
pub struct App {
    pub(crate) core: Arc<Core>,
}

impl fmt::Debug for App {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("App").field("screens", &self.core.order).finish_non_exhaustive()
    }
}

impl App {
    /// Answers one request. An error or a panic in your code becomes a message for the customer,
    /// and ends the session.
    pub async fn handle(&self, dial: Dial) -> Screen {
        let outcome = match catch(self.run(&dial)).await {
            Ok(result) => result,
            Err(panic) => Err(panic.into()),
        };

        match outcome {
            Ok(Shown { screen, name }) => {
                self.announce(&dial, Some(name), screen.ended, false).await;

                screen
            }
            Err(error) => {
                let message = self.explain(&error, &dial);
                self.abandon(&dial).await;
                self.announce(&dial, None, true, true).await;

                Screen { message, ended: true }
            }
        }
    }

    /// Reads a provider's request, answers it, and formats the reply.
    ///
    /// # Errors
    ///
    /// Returns [`Rejected`], with an HTTP status, when the request is not one from this provider.
    pub async fn serve(&self, gateway: &impl Gateway, incoming: &Incoming) -> Result<Reply, Rejected> {
        let dial = gateway.read(incoming)?;
        let screen = self.handle(dial.clone()).await;

        Ok(gateway.reply(&dial, &screen))
    }

    /// Opens a session's record outside a request, such as in a queued job. `id` comes from
    /// [`Context::record_id`](crate::Context::record_id).
    #[must_use]
    pub fn record(&self, id: &str) -> Record {
        Arc::clone(&self.core).session_record(id)
    }

    /// Opens a phone number's record outside a request.
    #[must_use]
    pub fn phone_record(&self, phone: &str) -> Record {
        Arc::clone(&self.core).phone_record(phone)
    }

    /// Finds routes that can never match, and screens that can fail on an unexpected answer.
    #[must_use]
    pub fn lint(&self) -> Vec<String> {
        inspect::warnings(&self.core)
    }

    /// Draws the flow as a [Mermaid](https://mermaid.js.org) diagram.
    #[must_use]
    pub fn graph(&self) -> String {
        inspect::graph(&self.core)
    }

    fn explain(&self, error: &Error, dial: &Dial) -> String {
        let Some(handler) = &self.core.on_error else {
            tracing::error!(error = hide_input(error, dial.input()), "a USSD session ended because of an error");

            return DEFAULT_ERROR_MESSAGE.to_owned();
        };

        catch_unwind(AssertUnwindSafe(|| handler(error))).unwrap_or_else(|_| {
            tracing::error!("the USSD error handler panicked");

            DEFAULT_ERROR_MESSAGE.to_owned()
        })
    }

    /// A store that is down must not replace the message the customer is about to see.
    async fn abandon(&self, dial: &Dial) {
        if let Err(error) = self.forget_dropped(dial.phone()).await {
            tracing::error!(%error, "a failed USSD session may still be resumed");
        }
    }

    async fn announce(&self, dial: &Dial, shown: Option<String>, ended: bool, failed: bool) {
        let (session_id, phone) = (&dial.session_id, &dial.phone);

        let shown =
            shown.map(|screen| Event::ScreenShown { session_id: session_id.clone(), phone: phone.clone(), screen });
        let ended = ended.then(|| Event::SessionEnded { session_id: session_id.clone(), phone: phone.clone(), failed });

        for event in shown.into_iter().chain(ended) {
            for listener in &self.core.listeners {
                if let Err(panic) = catch(async { listener(event.clone()).await }).await {
                    tracing::error!(panic, "a USSD listener panicked");
                }
            }
        }
    }
}

/// Runs a future, and returns the message of a panic instead of unwinding.
async fn catch<T>(future: impl Future<Output = T>) -> Result<T, String> {
    let mut future = pin!(future);

    poll_fn(|cx| match catch_unwind(AssertUnwindSafe(|| future.as_mut().poll(cx))) {
        Ok(Poll::Pending) => Poll::Pending,
        Ok(Poll::Ready(value)) => Poll::Ready(Ok(value)),
        Err(panic) => Poll::Ready(Err(panic_message(&*panic))),
    })
    .await
}

fn panic_message(panic: &(dyn Any + Send)) -> String {
    panic
        .downcast_ref::<&str>()
        .map(ToString::to_string)
        .or_else(|| panic.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "a screen panicked".to_owned())
}

/// Some errors repeat what the customer typed, which may be a PIN.
fn hide_input(error: &Error, input: &str) -> String {
    let message = error.to_string();

    // A shorter answer, such as "1", would hide unrelated parts of the message.
    if input.chars().count() >= 4 {
        return message.replace(input, "[FILTERED]");
    }

    if input.is_empty() {
        return message;
    }

    message.replace(&format!("{input:?}"), "[FILTERED]")
}
