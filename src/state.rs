use std::future::Future;
use std::sync::Arc;

use crate::store::BoxFuture;
use crate::{Context, Decision, Menu, Result, anything};

/// A screen: what to show, and where each answer leads.
///
/// ```
/// use rust_ussd::prelude::*;
///
/// struct Welcome;
///
/// impl State for Welcome {
///     async fn render(&self, _ctx: Context) -> Result<Menu> {
///         Ok(Menu::new().line("Welcome").list(["Buy airtime"]))
///     }
///
///     fn routes(&self) -> Routes {
///         Routes::new().on("1", Goodbye).otherwise(Welcome)
///     }
/// }
///
/// struct Goodbye;
///
/// impl State for Goodbye {
///     async fn render(&self, _ctx: Context) -> Result<Menu> {
///         Ok("Goodbye!".into())
///     }
///
///     fn routes(&self) -> Routes {
///         Routes::end()
///     }
/// }
/// ```
pub trait State: Send + Sync + 'static {
    fn render(&self, ctx: Context) -> impl Future<Output = Result<Menu>> + Send;

    /// Where each answer leads. It is read once, when the app is built. Only the screen that asks
    /// whether to [resume](crate::Resume::confirm) can leave it out.
    fn routes(&self) -> Routes {
        Routes::new()
    }

    /// Names this screen in saved sessions. Two screens must never share a name, and changing it
    /// restarts the sessions that are open on it. The default is the path of the type.
    fn name(&self) -> String {
        std::any::type_name::<Self>().to_owned()
    }
}

/// Code that chooses the next screen, such as an account lookup. It shows nothing itself.
///
/// ```
/// # use rust_ussd::prelude::*;
/// # struct Dashboard;
/// # impl State for Dashboard { async fn render(&self, _: Context) -> Result<Menu> { Ok("".into()) } }
/// # struct Register;
/// # impl State for Register { async fn render(&self, _: Context) -> Result<Menu> { Ok("".into()) } }
/// struct LoadAccount;
///
/// impl Action for LoadAccount {
///     fn opens(&self) -> Opens {
///         Opens::new().or(Dashboard).or(Register)
///     }
///
///     async fn execute(&self, ctx: Context) -> Result<Next> {
///         if ctx.phone_record().has("account").await? {
///             return Ok(go(Dashboard));
///         }
///
///         Ok(go(Register))
///     }
/// }
/// ```
pub trait Action: Send + Sync + 'static {
    /// Every screen [`execute`](Self::execute) may choose. Lint and diagrams follow them, and a
    /// session can only continue on a screen the app knows.
    fn opens(&self) -> Opens;

    fn execute(&self, ctx: Context) -> impl Future<Output = Result<Next>> + Send;

    fn name(&self) -> String {
        std::any::type_name::<Self>().to_owned()
    }
}

pub(crate) trait DynState: Send + Sync {
    fn render(&self, ctx: Context) -> BoxFuture<'_, Result<Menu>>;
    fn routes(&self) -> Routes;
}

impl<S: State> DynState for S {
    fn render(&self, ctx: Context) -> BoxFuture<'_, Result<Menu>> {
        Box::pin(State::render(self, ctx))
    }

    fn routes(&self) -> Routes {
        State::routes(self)
    }
}

pub(crate) trait DynAction: Send + Sync {
    fn execute(&self, ctx: Context) -> BoxFuture<'_, Result<Next>>;
    fn opens(&self) -> Opens;
}

impl<A: Action> DynAction for A {
    fn execute(&self, ctx: Context) -> BoxFuture<'_, Result<Next>> {
        Box::pin(Action::execute(self, ctx))
    }

    fn opens(&self) -> Opens {
        Action::opens(self)
    }
}

/// A screen or an action.
#[derive(Clone)]
pub struct Node {
    pub(crate) name: String,
    pub(crate) kind: NodeKind,
}

#[derive(Clone)]
pub(crate) enum NodeKind {
    State(Arc<dyn DynState>),
    Action(Arc<dyn DynAction>),
}

impl std::fmt::Debug for Node {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Node").field(&self.name).finish()
    }
}

/// Anything a route can lead to: every [`State`] and every [`Action`].
///
/// `Kind` only tells the two apart, and the compiler always works it out.
#[diagnostic::on_unimplemented(message = "`{Self}` is not a `State` or an `Action`")]
pub trait IntoNode<Kind> {
    fn into_node(self) -> Node;
}

#[doc(hidden)]
#[derive(Debug)]
pub struct IsState;

#[doc(hidden)]
#[derive(Debug)]
pub struct IsAction;

#[doc(hidden)]
#[derive(Debug)]
pub struct IsNode;

impl IntoNode<IsNode> for Node {
    fn into_node(self) -> Node {
        self
    }
}

impl<S: State> IntoNode<IsState> for S {
    fn into_node(self) -> Node {
        Node { name: self.name(), kind: NodeKind::State(Arc::new(self)) }
    }
}

impl<A: Action> IntoNode<IsAction> for A {
    fn into_node(self) -> Node {
        Node { name: self.name(), kind: NodeKind::Action(Arc::new(self)) }
    }
}

/// What an [`Action`] chose. Make one with [`go`].
#[derive(Debug, Clone)]
pub struct Next(pub(crate) Node);

/// Opens a screen, or runs another action.
pub fn go<Kind>(next: impl IntoNode<Kind>) -> Next {
    Next(next.into_node())
}

/// The screens an [`Action`] may choose.
#[derive(Debug, Default, Clone)]
pub struct Opens(pub(crate) Vec<Node>);

impl Opens {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn or<Kind>(mut self, next: impl IntoNode<Kind>) -> Self {
        self.0.push(next.into_node());
        self
    }
}

pub(crate) type Callback = Arc<dyn Fn(Context) -> BoxFuture<'static, Result<()>> + Send + Sync>;

/// Where each answer on a screen leads.
///
/// Rules are tried in the order you add them, and the first match wins. Before them come the keys
/// for more text, for other pages, and for going back.
#[derive(Default)]
pub struct Routes {
    pub(crate) rules: Vec<Rule>,
    pub(crate) back: Option<Back>,
    pub(crate) paginate: Option<Paginate>,
    pub(crate) truncate: Option<Truncate>,
    pub(crate) ends: bool,
}

pub(crate) struct Rule {
    pub(crate) decision: Box<dyn Decision>,
    pub(crate) to: Node,
    pub(crate) callback: Option<Callback>,
}

pub(crate) struct Back {
    pub(crate) decision: Box<dyn Decision>,
    pub(crate) callback: Option<Callback>,
}

pub(crate) struct Paginate {
    pub(crate) next: Box<dyn Decision>,
    pub(crate) previous: Box<dyn Decision>,
}

pub(crate) struct Truncate {
    pub(crate) limit: usize,
    pub(crate) ending: String,
    pub(crate) more: Box<dyn Decision>,
}

impl std::fmt::Debug for Routes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_map().entries(self.rules.iter().map(|rule| (rule.decision.describe(), &rule.to.name))).finish()
    }
}

impl Routes {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The last screen of a session. The session ends once it is shown.
    #[must_use]
    pub fn end() -> Self {
        Self { ends: true, ..Self::default() }
    }

    /// Opens `to` when the answer matches.
    #[must_use]
    pub fn on<Kind>(self, decision: impl Decision, to: impl IntoNode<Kind>) -> Self {
        self.rule(decision, to.into_node(), None)
    }

    /// Runs `callback` when the answer matches, then opens `to`. This is the place to save the answer.
    #[must_use]
    pub fn on_with<Kind, F, Fut>(self, decision: impl Decision, to: impl IntoNode<Kind>, callback: F) -> Self
    where
        F: Fn(Context) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<()>> + Send + 'static,
    {
        self.rule(decision, to.into_node(), Some(erase(callback)))
    }

    /// Opens `to` for every other answer. Put it last.
    #[must_use]
    pub fn otherwise<Kind>(self, to: impl IntoNode<Kind>) -> Self {
        self.on(anything(), to)
    }

    /// Runs `callback` for every other answer, then opens `to`. Put it last.
    #[must_use]
    pub fn otherwise_with<Kind, F, Fut>(self, to: impl IntoNode<Kind>, callback: F) -> Self
    where
        F: Fn(Context) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<()>> + Send + 'static,
    {
        self.on_with(anything(), to, callback)
    }

    /// Returns to the screen the customer came from. On the first screen it does not match, so
    /// the answer goes to the other rules.
    #[must_use]
    pub fn back(mut self, decision: impl Decision) -> Self {
        self.back = Some(Back { decision: Box::new(decision), callback: None });
        self
    }

    /// Runs `callback`, then returns to the screen the customer came from.
    #[must_use]
    pub fn back_with<F, Fut>(mut self, decision: impl Decision, callback: F) -> Self
    where
        F: Fn(Context) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<()>> + Send + 'static,
    {
        self.back = Some(Back { decision: Box::new(decision), callback: Some(erase(callback)) });
        self
    }

    /// Turns the pages of the list that the screen shows with [`Context::page`]. `next` does not
    /// match on the last page, nor `previous` on the first.
    #[must_use]
    pub fn paginate(mut self, next: impl Decision, previous: impl Decision) -> Self {
        self.paginate = Some(Paginate { next: Box::new(next), previous: Box::new(previous) });
        self
    }

    /// Splits text longer than `limit` characters into parts. Each part but the last ends with
    /// `ending`, such as `"0. More"`, and the `more` answer opens the next one.
    #[must_use]
    pub fn truncate(mut self, limit: usize, ending: impl Into<String>, more: impl Decision) -> Self {
        self.truncate = Some(Truncate { limit, ending: ending.into(), more: Box::new(more) });
        self
    }

    fn rule(mut self, decision: impl Decision, to: Node, callback: Option<Callback>) -> Self {
        self.rules.push(Rule { decision: Box::new(decision), to, callback });
        self
    }
}

fn erase<F, Fut>(callback: F) -> Callback
where
    F: Fn(Context) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<()>> + Send + 'static,
{
    Arc::new(move |ctx| Box::pin(callback(ctx)))
}

/// A callback that saves the answer in the session's record, for [`Routes::on_with`].
pub fn save_input(key: &'static str) -> impl Fn(Context) -> SaveInput + Send + Sync + 'static {
    move |ctx| Box::pin(async move { ctx.record().set(key, ctx.input().trim()).await })
}

type SaveInput = BoxFuture<'static, Result<()>>;
