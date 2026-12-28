//! Serve an app with [axum](https://docs.rs/axum).

use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::RawQuery;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{MethodRouter, get};

use crate::{App, Gateway, Incoming};

/// Answers a provider's `GET` and `POST` requests.
///
/// ```no_run
/// # use rust_ussd::prelude::*;
/// # struct Welcome;
/// # impl State for Welcome {
/// #     async fn render(&self, _: Context) -> Result<Menu> { Ok("Hi".into()) }
/// #     fn routes(&self) -> Routes { Routes::end() }
/// # }
/// # fn main() -> Result<()> {
/// use rust_ussd::Ussd;
/// use rust_ussd::gateways::AfricasTalking;
///
/// let app = Ussd::new(Welcome).build()?;
/// let router: axum::Router = axum::Router::new().route("/ussd", rust_ussd::axum::route(app, AfricasTalking));
/// # Ok(())
/// # }
/// ```
pub fn route<S: Clone + Send + Sync + 'static>(app: App, gateway: impl Gateway) -> MethodRouter<S> {
    let gateway = Arc::new(gateway);

    let handler = move |RawQuery(query): RawQuery, headers: HeaderMap, body: Bytes| {
        let (app, gateway) = (app.clone(), Arc::clone(&gateway));

        async move { respond(&app, &*gateway, query.as_deref().unwrap_or_default(), &headers, &body).await }
    };

    get(handler.clone()).post(handler)
}

/// Answers one request, for a handler of your own.
pub async fn respond(app: &App, gateway: &impl Gateway, query: &str, headers: &HeaderMap, body: &[u8]) -> Response {
    let incoming = headers.iter().fold(Incoming::new(query, body), |incoming, (name, value)| match value.to_str() {
        Ok(value) => incoming.header(name.as_str(), value),
        Err(_) => incoming,
    });

    match app.serve(gateway, &incoming).await {
        Ok(reply) => ([(header::CONTENT_TYPE, reply.content_type())], reply.into_body()).into_response(),
        Err(rejected) => {
            let status = StatusCode::from_u16(rejected.status).unwrap_or(StatusCode::BAD_REQUEST);

            (status, rejected.reason).into_response()
        }
    }
}
