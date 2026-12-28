use std::sync::Arc;
use std::time::Duration;

use crate::gateways::Speso;
use crate::{App, Dial, Gateway, Incoming, IntoNode, Node, Rejected, Reply, Screen, Ussd};
use laravel::config::app::Environment;
use laravel::config::{Config, Env};
use laravel::container::{Container, Inject, Registrar};
use laravel::foundation::ServiceProvider;
use laravel::prelude::{IntoResponse, Request, Response, StatusCode};

use super::bridge::{CacheStore, LaravelCipher};
use super::config::UssdConfig;
use super::events;

type Setup = Box<dyn Fn(Ussd) -> Ussd + Send + Sync>;
type Answer = Arc<dyn Fn(&App, Incoming) -> AnswerFuture + Send + Sync>;
type AnswerFuture = std::pin::Pin<Box<dyn Future<Output = Result<Reply, Rejected>> + Send>>;

/// Adds a USSD app to your application.
///
/// Sessions are kept in your cache, saved answers are encrypted with your `APP_KEY`, and
/// `lang::get!` uses the language of the session.
pub struct UssdServiceProvider {
    first: Node,
    setup: Option<Setup>,
    routes: Vec<(String, Answer)>,
    speso: bool,
}

impl std::fmt::Debug for UssdServiceProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UssdServiceProvider").field("first", &self.first).finish_non_exhaustive()
    }
}

impl UssdServiceProvider {
    /// Starts with the first screen, or the action that chooses it.
    pub fn new<Kind>(first: impl IntoNode<Kind>) -> Self {
        Self { first: first.into_node(), setup: None, routes: Vec::new(), speso: false }
    }

    /// Changes the app before it is built, such as with [`Ussd::resume`] or [`Ussd::on_error`].
    #[must_use]
    pub fn configure(mut self, setup: impl Fn(Ussd) -> Ussd + Send + Sync + 'static) -> Self {
        self.setup = Some(Box::new(setup));
        self
    }

    /// Answers Speso at `path`, after `/api`. Requests must carry the signature of
    /// `SPESO_USSD_SECRET`. You can leave it out in the `local` and `testing` environments.
    #[must_use]
    pub fn speso(mut self, path: &str) -> Self {
        self.speso = true;
        self.route(path, ConfiguredSpeso)
    }

    /// Answers another provider at `path`, after `/api`.
    #[must_use]
    pub fn route(mut self, path: &str, gateway: impl Gateway) -> Self {
        let gateway = Arc::new(gateway);

        let answer: Answer = Arc::new(move |app, incoming| {
            let (app, gateway) = (app.clone(), Arc::clone(&gateway));

            Box::pin(async move { app.serve(&*gateway, &incoming).await })
        });

        self.routes.push((path.to_owned(), answer));
        self
    }
}

impl ServiceProvider for UssdServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut Registrar) {
        let config = app.config().section::<UssdConfig>().clone();

        let defaults = Ussd::new(self.first.clone())
            .store(CacheStore::new(filled(config.store)))
            .session_ttl(Duration::from_secs(config.session_ttl))
            .cipher(LaravelCipher)
            .on_locale(|locale| laravel::lang::set_locale(locale))
            .listen(events::dispatch);

        let ussd = match &self.setup {
            Some(setup) => setup(defaults),
            None => defaults,
        };

        // Built here once, and reported in `boot`, where an error can stop the application.
        let built = ussd.build();
        app.singleton(move |_| {
            let built = built.clone();

            async move { Ok(built?) }
        });

        app.discover(env!("CARGO_CRATE_NAME"));

        for (path, answer) in &self.routes {
            let answer = Arc::clone(answer);

            let path = path.clone();

            app.routing().api(move |route| {
                let post = Arc::clone(&answer);

                route
                    .get(&path, async move |app: Inject<App>, request: Request| respond(&app, &answer, &request).await);
                route.post(&path, async move |app: Inject<App>, request: Request| respond(&app, &post, &request).await);
            });
        }
    }

    async fn boot(&self, app: &Container) -> laravel::Result<()> {
        app.resolve::<App>().await?;

        let config = app.config();

        if self.speso && is_strict(config) && secret(config).is_none() {
            return Err(laravel::Error::msg(
                "Set SPESO_USSD_SECRET to your extension's signing secret, so only Speso can call your USSD endpoint.",
            ));
        }

        Ok(())
    }
}

async fn respond(app: &App, answer: &Answer, request: &Request) -> Response {
    let body = request.content().map(|bytes| bytes.to_vec()).unwrap_or_default();
    let query = request.uri().query().unwrap_or_default().to_owned();

    let incoming =
        request.headers().iter().fold(Incoming::new(&query, body), |incoming, (name, value)| match value.to_str() {
            Ok(value) => incoming.header(name.as_str(), value),
            Err(_) => incoming,
        });

    match answer(app, incoming).await {
        Ok(reply) => ([("content-type", reply.content_type())], reply.into_body()).into_response(),
        Err(rejected) => {
            tracing::warn!(status = rejected.status, reason = rejected.reason, "a USSD request was refused");

            let status = StatusCode::from_u16(rejected.status).unwrap_or(StatusCode::BAD_REQUEST);

            (status, rejected.reason).into_response()
        }
    }
}

/// [`Speso`], with the secret from [`UssdConfig`].
struct ConfiguredSpeso;

impl ConfiguredSpeso {
    fn gateway() -> Speso {
        let config = laravel::config();

        match secret(&config) {
            Some(secret) => Speso::new(secret),
            // An empty secret refuses every request.
            None if is_strict(&config) => Speso::new(""),
            None => Speso::unverified(),
        }
    }
}

impl Gateway for ConfiguredSpeso {
    fn read(&self, incoming: &Incoming) -> Result<Dial, Rejected> {
        Self::gateway().read(incoming)
    }

    fn reply(&self, dial: &Dial, screen: &Screen) -> Reply {
        Speso::unverified().reply(dial, screen)
    }
}

fn is_strict(config: &Config) -> bool {
    !matches!(config.app.env, Environment::Local | Environment::Testing)
}

fn secret(config: &Config) -> Option<String> {
    filled(config.section::<UssdConfig>().speso_secret.clone())
}

/// A setting that is empty in `.env` counts as not set.
fn filled(value: Option<String>) -> Option<String> {
    value.filter(|value| !value.is_empty())
}
