# Guide

How each feature works, in the Laravel Rust Web Framework, axum and plain Rust. New here? Start with the [README](README.md).

With the Laravel Rust Web Framework, encryption, sessions in your cache, `lang` files and the terminal commands are already set up. Put any other setting in `UssdServiceProvider::configure`, such as `.configure(|ussd| ussd.resume(Resume::directly(within)))`.

## Linking menus

A screen opens another by naming it in `routes`. For example, `.on("1", Amount)` opens `Amount`, and `.back("0")` returns to the screen before.

In a real app, give each screen its own file and list them in `screens/mod.rs`. Any screen can then link to any other:

```text
src/
  main.rs
  screens/
    mod.rs        mod welcome; pub use welcome::Welcome; ...
    welcome.rs    use super::Amount;
    amount.rs     use super::Bye;
    bye.rs
```

## Choosing the next screen

Routes are tried in order, so put `otherwise` last.

| Decision | Matches |
|---|---|
| `"1"` | Exactly that text |
| `equal`, `not_equal`, `one_of`, `not_one_of` | A number or text |
| `between`, `not_between`, `more_than`, `at_least`, `less_than`, `at_most` | A number in a range |
| `choice(n)` | A whole number from 1 to `n`, for lists |
| `numeric`, `length(n)`, `matches(regex)` | The shape of the answer |
| `anything()`, `when(label, \|input\| ..)` | Everything, or your own rule |

When code has to choose, use an `Action`:

```rust,ignore
struct Pay;

impl Action for Pay {
    fn opens(&self) -> Opens {
        Opens::new().or(Done).or(AlreadyPaid)
    }

    async fn execute(&self, ctx: Context) -> Result<Next> {
        if ctx.record().increment("payments", 1).await? > 1 {
            return Ok(go(AlreadyPaid));
        }

        Ok(go(Done))
    }
}
```

Providers only wait a few seconds (Speso waits 8), so hand slow work to a background task.

## Saving answers

- `ctx.record()` lasts for the session, and `ctx.phone_record()` belongs to the phone number.
- Both have `get`, `require`, `has`, `set`, `increment` and `forget`, and keep values for 24 hours. Change that with `Ussd::record_ttl`, or for one record with `.ttl(..)`.
- `set_encrypted` and `get_encrypted` protect PINs. In plain Rust, turn on the `encryption` feature and pass `Ussd::cipher(AesCipher::new(key))`.

In plain Rust, everything is kept in memory by default, so it is lost on restart. **With more than one server, implement `Store`** for a database or Redis that they share. No Redis store is included.

## More

- **Lists:** `ctx.page(&items, 5)` with `Routes::paginate("#", "*")`. `ctx.choice(&items)` finds what was picked.
- **Long texts:** `Routes::truncate(limit, ending, more)` splits a screen into parts.
- **Dropped calls:** `Ussd::resume(Resume::directly(..))` continues, and `Resume::confirm(..)` asks first.
- **Languages:** `Ussd::translations(..)`, `ctx.set_locale("fr")` and `ctx.translate(..)`.
- **Errors:** the customer sees a short message and the error is logged. Change it with `Ussd::on_error`.
- **Analytics:** `Ussd::listen` receives an event for each screen and each ended session, never the answers.

## In your terminal

For plain Rust. In Laravel, use the `ussd:` commands.

`rust_ussd::cli::run(&app, args)` adds three commands to your program:

- `simulate` uses your app like a phone, without a server.
- `lint` finds problems, such as screens with no way forward.
- `graph` draws your flow as a Mermaid diagram.

## With the Laravel Rust Web Framework

| `.env` | What it does |
|---|---|
| `SPESO_USSD_SECRET` | Your extension's signing secret. Required outside `local` and `testing`. |
| `USSD_STORE` | The cache store for sessions. Your default store when empty. With several servers, choose one they share. |
| `USSD_SESSION_TTL` | How many seconds a session lasts with no answer. 300 by default. |

Answers saved with `set_encrypted` use your `APP_KEY`. To log or count sessions, listen to the `ScreenShown`
and `SessionEnded` events.

| Command | What it does |
|---|---|
| `ussd:simulate --phone 233200000000` | Runs your app in the terminal, without a server |
| `ussd:lint --strict` | Finds problems in your flow, for example in CI |
| `ussd:graph --output flow.mmd` | Draws your flow as a Mermaid diagram |
| `make:ussd-state Name` | Creates a screen in `src/ussd`. Add `--end` for a last screen |
| `make:ussd-action Name` | Creates an action in `src/ussd` |

An application holds one USSD app. Clearing the cache ends open sessions. To test a conversation:

```rust,ignore
use laravel::testing::prelude::*;
use rust_ussd::App;
use rust_ussd::testing::Phone;

#[laravel::test(app = app::create)]
async fn greets_the_customer(_app: Application) -> laravel::Result<()> {
    let ussd = laravel::resolve::<App>().await?;
    let mut phone = Phone::new(&ussd);

    phone.dial().await.assert_see("Welcome");
    phone.answer("1").await.assert_see("Airtime").assert_ended();

    Ok(())
}
```

## Coming from the PHP or Elixir toolkit

| | PHP and Elixir | Here |
|---|---|---|
| A screen | `State` class or module | A struct with `impl State` |
| Code that picks the next screen | `Action` | `impl Action`, which also lists the screens it can open |
| Saved answers | `Record` | `ctx.record()`, and `ctx.phone_record()` across sessions |
| Validating input | Decisions | The same, as functions: `between(1, 100)`, `one_of([..])` |
| Long lists and texts | Pagination, truncation | `ctx.page(..)` with `paginate`, and `truncate` |
| Going back, resuming, languages, encryption | Yes | Yes |
| Trying it in the terminal | `ussd:simulate`, `mix ussd.simulate` | `ussd:simulate`, or `rust_ussd::cli` in plain Rust |

Four things behave differently:

- Text answers match exactly: `"0"` does not match `0000`. Use `equal(0)` to compare numbers.
- An action must list what it `opens`. This lets `lint` and `graph` see your whole flow.
- A screen is saved under its Rust path. If you rename or move one while customers are using it, their sessions start again. Return a fixed `name()` to avoid that.
- A mistake in the flow, such as two screens with the same name, stops the app from building instead of failing during a call.
