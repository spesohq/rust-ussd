# Rust USSD Toolkit

[![crates.io version](https://img.shields.io/crates/v/rust-ussd)](https://crates.io/crates/rust-ussd)
[![crates.io downloads](https://img.shields.io/crates/d/rust-ussd)](https://crates.io/crates/rust-ussd)
[![Documentation](https://img.shields.io/docsrs/rust-ussd)](https://docs.rs/rust-ussd)
[![Tests](https://github.com/spesohq/rust-ussd/actions/workflows/tests.yml/badge.svg)](https://github.com/spesohq/rust-ussd/actions/workflows/tests.yml)

Build USSD apps in Rust. Each screen is a small struct, and the toolkit remembers where every
customer is.

It works with the [Laravel Rust Web Framework](https://laravel.com/rust), with axum, or with plain
Rust. If your Laravel app is written in PHP, use
[`speso/laravel-ussd`](https://github.com/spesohq/laravel-ussd) instead.

New to USSD? Read [how USSD works](https://docs.speso.co/ussd) first.

## Install

Add `rust-ussd` to `Cargo.toml`, with the feature for your framework.

For the Laravel Rust Web Framework 0.7, on Rust 1.99 or newer:

```toml
rust-ussd = { version = "0.1", features = ["laravel"] }
```

For axum, on Rust 1.88 or newer:

```toml
rust-ussd = { version = "0.1", features = ["axum"] }
```

For another web framework, leave the features out and pass each request to `App::serve`. Add the
`encryption` feature to encrypt answers outside Laravel.

## What a screen looks like

A screen is called a **state**. It says what to show, and where each answer leads.

`.on("1", Airtime)` opens the `Airtime` screen when the customer types `1`. `.otherwise(Welcome)`
matches anything else, and here it shows the same menu again.

```rust
use rust_ussd::prelude::*;

pub struct Welcome;

impl State for Welcome {
    async fn render(&self, _ctx: Context) -> Result<Menu> {
        Ok(Menu::new().line("Welcome to MyApp").text("1. Buy airtime"))
    }

    fn routes(&self) -> Routes {
        Routes::new().on("1", Airtime).otherwise(Welcome)
    }
}

pub struct Airtime;

impl State for Airtime {
    async fn render(&self, _ctx: Context) -> Result<Menu> {
        Ok("Airtime is coming soon.".into())
    }

    fn routes(&self) -> Routes {
        Routes::end()
    }
}
```

`Routes::end()` makes `Airtime` the last screen of the session. In a real app, give each screen its
own file.

## Answer a request

Your USSD provider sends a request each time a customer dials or answers. Connect your first screen
to a route, and the toolkit replies with the next one.

### With the Laravel Rust Web Framework

Put your screens in `src/ussd`, add `pub mod ussd;` to `src/lib.rs`, and register the first one in
`src/app.rs`:

```rust,ignore
use rust_ussd::laravel::UssdServiceProvider;

use crate::ussd::Welcome;

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_providers(|providers| {
            providers.add(UssdServiceProvider::new(Welcome).speso("/ussd"));
        })
    // ... the rest of your application
}
```

Speso can now call `/api/ussd`. Before you deploy, copy your extension's signing secret to
`SPESO_USSD_SECRET` in `.env`. Without it, the app only starts in `local` and `testing`.

### With axum

```rust,ignore
use rust_ussd::Ussd;
use rust_ussd::gateways::Speso;

#[tokio::main]
async fn main() -> rust_ussd::Result<()> {
    let app = Ussd::new(Welcome).build()?;
    let speso = Speso::new(std::env::var("SPESO_USSD_SECRET")?);

    let router = axum::Router::new().route("/ussd", rust_ussd::axum::route(app, speso));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:3000").await?;

    Ok(axum::serve(listener, router).await?)
}
```

Outside Laravel, sessions are kept in memory. If you run more than one server, add a store that they
share, as the guide shows.

### Other providers

The toolkit also supports Africa's Talking, Nsano, Nalo, Moolre and Arkesel, in
`rust_ussd::gateways`. In Laravel, add one with `.route("/ussd/at", AfricasTalking)`. Only Speso's
requests are signed, so protect the other routes yourself.

## Try it without a phone

Run the app in your terminal. Type an answer and press Enter. Type `:exit` to stop.

```bash
cargo run -- ussd:simulate
```

Outside Laravel, add this after `build()`, then use `cargo run -- simulate`:

```rust,ignore
if let Some(status) = rust_ussd::cli::run(&app, std::env::args().skip(1)).await? {
    std::process::exit(status.into());
}
```

To test your endpoint the way a provider calls it, use the
[USSD simulator](https://simulator.speso.co). The
[airtime example](https://github.com/spesohq/rust-ussd/tree/main/examples/airtime) is a full app,
with one file per screen.

## What else it does

- **Go back** to the screen the customer came from, with `.back("0")`.
- **Decide in code** where an answer leads, for example after an HTTP call, with an `Action`.
- **Save answers** for the rest of the session with `ctx.record()`, and encrypt the sensitive
  ones, like PINs.
- **Split long lists** into pages, and cut text that is too long for the screen.
- **Resume a session** when a customer redials after a dropped call.
- **Show menus in the customer's language**, using JSON translation files.
- **Show a friendly message** when your code fails.
- **Test whole conversations** with `rust_ussd::testing::Phone`.
- **Check your app** for dead ends with `lint`, and draw it as a diagram with `graph`.

The [guide](https://github.com/spesohq/rust-ussd/blob/main/GUIDE.md) covers every
feature in depth.

## Change log

See the [changelog](https://github.com/spesohq/rust-ussd/blob/main/CHANGELOG.md) for what has
changed recently.

## Security

If you find a security problem, email services@speso.co instead of opening an issue.

## License

MIT. See the [license file](https://github.com/spesohq/rust-ussd/blob/main/LICENSE) for more information.
