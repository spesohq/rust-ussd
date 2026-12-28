//! A small airtime shop.
//!
//! ```bash
//! cargo run --example airtime --features axum               # serve it on port 3000
//! cargo run --example airtime --features axum -- simulate   # use it in the terminal
//! ```

mod screens;

use std::time::Duration;

use rust_ussd::gateways::{AfricasTalking, Speso};
use rust_ussd::prelude::*;
use rust_ussd::{Resume, Ussd};

use screens::{AskToResume, Welcome};

#[tokio::main]
async fn main() -> Result<()> {
    let app = Ussd::new(Welcome)
        .resume(Resume::confirm(Duration::from_secs(300), AskToResume, "1"))
        .on_error(|error| {
            eprintln!("{error}");
            "Sorry, something went wrong. Please try again.".to_owned()
        })
        .build()?;

    if let Some(status) = rust_ussd::cli::run(&app, std::env::args().skip(1)).await? {
        std::process::exit(status.into());
    }

    let speso = match std::env::var("SPESO_USSD_SECRET") {
        Ok(secret) => Speso::new(secret),
        Err(_) => Speso::unverified(),
    };

    let router = axum::Router::new()
        .route("/ussd/speso", rust_ussd::axum::route(app.clone(), speso))
        .route("/ussd/africas-talking", rust_ussd::axum::route(app, AfricasTalking));

    let listener = tokio::net::TcpListener::bind("127.0.0.1:3000").await?;
    println!("Listening on http://{}", listener.local_addr()?);

    Ok(axum::serve(listener, router).await?)
}
