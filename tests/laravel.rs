use std::io::Write;
use std::time::Duration;

use laravel::event;
use laravel::foundation::ApplicationBuilder;
use laravel::lang;
use laravel::testing::prelude::*;
use rust_ussd::gateways::AfricasTalking;
use rust_ussd::laravel::UssdServiceProvider;
use rust_ussd::laravel::events::{ScreenShown, SessionEnded};
use rust_ussd::prelude::*;
use rust_ussd::testing::Phone;
use rust_ussd::{App, Resume};

struct Welcome;

impl State for Welcome {
    async fn render(&self, _ctx: Context) -> Result<Menu> {
        Ok(Menu::new().line(lang::get!("Welcome")).list(["PIN", "Français", "Laravel error"]))
    }

    fn routes(&self) -> Routes {
        Routes::new()
            .on("1", Pin)
            .on_with("2", Welcome, async |ctx: Context| {
                ctx.set_locale("fr");
                Ok(())
            })
            .on("3", Fails)
            .otherwise(Welcome)
    }
}

struct Pin;

impl State for Pin {
    async fn render(&self, _ctx: Context) -> Result<Menu> {
        Ok("Enter PIN".into())
    }

    fn routes(&self) -> Routes {
        Routes::new().on_with(length(4), Bye, save_pin).otherwise(Pin)
    }
}

async fn save_pin(ctx: Context) -> Result<()> {
    ctx.record().set_encrypted("pin", ctx.input()).await?;
    ctx.phone_record().increment("visits", 1).await?;

    Ok(())
}

struct Bye;

impl State for Bye {
    async fn render(&self, ctx: Context) -> Result<Menu> {
        let raw: String = ctx.record().require("pin").await?;
        assert!(!raw.contains("4321"));

        let pin: Option<String> = ctx.record().get_encrypted("pin").await?;
        let visits: i64 = ctx.phone_record().require("visits").await?;

        Ok(format!("PIN has {} digits, visit {visits}", pin.unwrap_or_default().len()).into())
    }

    fn routes(&self) -> Routes {
        Routes::end()
    }
}

struct Fails;

impl State for Fails {
    async fn render(&self, _ctx: Context) -> Result<Menu> {
        failing_laravel_call()?;

        Ok("unreachable".into())
    }

    fn routes(&self) -> Routes {
        Routes::end()
    }
}

fn failing_laravel_call() -> laravel::Result<()> {
    Err(laravel::Error::msg("the database is down"))
}

fn configure() -> ApplicationBuilder {
    Application::configure().for_testing(env!("CARGO_MANIFEST_DIR")).with_providers(|providers| {
        providers.add(
            UssdServiceProvider::new(Welcome)
                .configure(|ussd| ussd.resume(Resume::directly(Duration::from_secs(60))))
                .speso("/ussd")
                .route("/ussd/africas-talking", AfricasTalking),
        );
    })
}

fn create() -> Application {
    configure().create()
}

fn signed() -> Application {
    configure().with_env("SPESO_USSD_SECRET", "secret").create()
}

fn speso(input: &str, kind: &str) -> serde_json::Value {
    json!({ "session_id": "s1", "msisdn": "233200000000", "network": "MTN", "input": input, "type": kind })
}

#[laravel::test(app = create)]
async fn speso_talks_to_the_api_route(app: Application) {
    app.post("/api/ussd")
        .json(speso("", "initiation"))
        .await
        .assert_ok()
        .assert_json(json!({ "message": "Welcome\n1. PIN\n2. Français\n3. Laravel error", "action": "prompt" }));

    app.post("/api/ussd").json(speso("1", "response")).await.assert_ok().assert_see("Enter PIN");

    app.post("/api/ussd")
        .json(speso("4321", "response"))
        .await
        .assert_json(json!({ "message": "PIN has 4 digits, visit 1", "action": "end" }));
}

#[laravel::test(app = create)]
async fn another_provider_shares_the_app(app: Application) {
    app.get("/api/ussd/africas-talking?sessionId=a&phoneNumber=%2B233&text=")
        .await
        .assert_ok()
        .assert_header("content-type", "text/plain; charset=utf-8")
        .assert_see("CON Welcome");

    app.post("/api/ussd/africas-talking")
        .form([("sessionId", "a"), ("phoneNumber", "+233"), ("text", "9*1")])
        .await
        .assert_see("CON Enter PIN");
}

#[laravel::test(app = signed)]
async fn unsigned_requests_are_refused(app: Application) {
    app.post("/api/ussd").json(speso("", "initiation")).await.assert_status(401);
}

#[laravel::test(app = create)]
async fn incomplete_requests_are_refused(app: Application) {
    app.post("/api/ussd").json(json!({ "input": "1" })).await.assert_status(400);
}

#[laravel::test(app = create)]
async fn sessions_live_in_the_cache_and_resume(_app: Application) -> laravel::Result<()> {
    let ussd = laravel::resolve::<App>().await?;
    let mut phone = Phone::new(&ussd);

    phone.dial().await.assert_see("Welcome");
    phone.answer("1").await.assert_see("Enter PIN");
    phone.dial().await.assert_see("Enter PIN");

    laravel::cache::flush().await?;
    phone.answer("4321").await.assert_see("Welcome");

    Ok(())
}

#[laravel::test(app = create)]
async fn a_laravel_error_becomes_a_friendly_message(_app: Application) -> laravel::Result<()> {
    let ussd = laravel::resolve::<App>().await?;
    let mut phone = Phone::new(&ussd);

    phone.dial().await;
    phone.answer("3").await.assert_see("Something went wrong").assert_ended();

    Ok(())
}

fn french() -> Application {
    let directory = tempfile::tempdir().unwrap().keep();
    std::fs::create_dir(directory.join("lang")).unwrap();
    std::fs::File::create(directory.join("lang/fr.json")).unwrap().write_all(br#"{"Welcome": "Bienvenue"}"#).unwrap();

    Application::configure()
        .for_testing(directory.to_str().unwrap())
        .with_providers(|providers| {
            providers.add(UssdServiceProvider::new(Welcome).speso("/ussd"));
        })
        .create()
}

#[laravel::test(app = french)]
async fn laravel_translations_follow_the_session(app: Application) {
    app.post("/api/ussd").json(speso("", "initiation")).await.assert_see("Welcome");
    app.post("/api/ussd").json(speso("2", "response")).await.assert_see("Bienvenue");
    app.post("/api/ussd").json(speso("x", "response")).await.assert_see("Bienvenue");

    let other = json!({ "session_id": "s2", "msisdn": "233", "input": "", "type": "initiation" });
    app.post("/api/ussd").json(other).await.assert_see("Welcome");
}

#[laravel::test(app = create)]
async fn dispatches_laravel_events(_app: Application) -> laravel::Result<()> {
    let events = event::fake();
    let ussd = laravel::resolve::<App>().await?;
    let mut phone = Phone::new(&ussd);

    phone.dial().await;
    phone.answer("3").await;

    let shown = events.dispatched::<ScreenShown>();
    assert_eq!(shown.len(), 1);
    assert!(shown[0].screen.ends_with("::Welcome"));
    assert!(events.dispatched::<SessionEnded>()[0].failed);

    Ok(())
}

#[laravel::test(app = create)]
async fn lints_and_draws_the_flow(app: Application) {
    app.command("ussd:lint --strict").await.assert_successful().assert_error_output_contains("No problems found.");
    app.command("ussd:graph").await.assert_successful().assert_output_contains("stateDiagram-v2");
}

fn empty_project() -> Application {
    let directory = tempfile::tempdir().unwrap().keep();

    Application::configure()
        .for_testing(directory.to_str().unwrap())
        .with_providers(|providers| {
            providers.add(UssdServiceProvider::new(Welcome));
        })
        .create()
}

#[laravel::test(app = empty_project)]
async fn creates_screens_and_actions(app: Application) {
    let file = |name: &str| laravel::config().app.base_path.join("src/ussd").join(name);

    app.command("make:ussd-state BuyAirtime").await.assert_successful();
    assert!(std::fs::read_to_string(file("buy_airtime.rs")).unwrap().contains("impl State for BuyAirtime"));

    app.command("make:ussd-state BuyAirtime").await.assert_exit_code(1);
    app.command("make:ussd-state ../evil").await.assert_exit_code(1);

    app.command("make:ussd-action LoadAccount").await.assert_successful();
    assert!(std::fs::read_to_string(file("load_account.rs")).unwrap().contains("impl Action for LoadAccount"));
}
