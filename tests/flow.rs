use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rust_ussd::prelude::*;
use rust_ussd::testing::Phone;
use rust_ussd::{Dial, Error, Event, MemoryStore, Resume, Store, Translations, Ussd};

const ITEMS: [&str; 7] = ["one", "two", "three", "four", "five", "six", "seven"];
const MINUTE: Duration = Duration::from_secs(60);

macro_rules! screen {
    ($name:ident, $ctx:ident => $menu:expr, $routes:expr) => {
        struct $name;

        impl State for $name {
            async fn render(&self, $ctx: Context) -> Result<Menu> {
                let _ = &$ctx;
                Ok(Menu::from($menu.to_string()))
            }

            fn routes(&self) -> Routes {
                $routes
            }
        }
    };
}

screen!(Welcome, _ctx => "Welcome", Routes::new()
    .on("1", Amount)
    .on("2", List)
    .on("3", LongText)
    .on("4", Lookup)
    .on("5", Breaks)
    .on("6", Panics)
    .on("7", French)
    .on("8", Pin)
    .on("9", Undeclared)
    .otherwise(Invalid));

screen!(Invalid, _ctx => "Not valid", Routes::new().back(anything()));

screen!(Amount, _ctx => "Enter amount", Routes::new()
    .back("0")
    .on_with(between(1, 100), Confirm, save_input("amount"))
    .otherwise(Invalid));

struct Confirm;

impl State for Confirm {
    async fn render(&self, ctx: Context) -> Result<Menu> {
        let amount: String = ctx.record().require("amount").await?;

        Ok(Menu::new().line(format!("Pay {amount}?")).text("1. Yes"))
    }

    fn routes(&self) -> Routes {
        Routes::new().back("0").on("1", Done).otherwise(Invalid)
    }
}

screen!(Done, _ctx => "Thank you", Routes::end());

screen!(List, ctx => {
    let page = ctx.page(&ITEMS, 3);
    Menu::new().page(&page).when(page.has_next(), |menu| menu.text("#. More"))
}, Routes::new().paginate("#", "*").back("0").on_with(choice(7), Picked, pick).otherwise(Invalid));

async fn pick(ctx: Context) -> Result<()> {
    ctx.record().set("picked", ctx.choice(&ITEMS).ok_or("no such item")?).await
}

struct Picked;

impl State for Picked {
    async fn render(&self, ctx: Context) -> Result<Menu> {
        Ok(format!("Picked {}", ctx.record().require::<String>("picked").await?).into())
    }

    fn routes(&self) -> Routes {
        Routes::new().back("0").otherwise(Done)
    }
}

screen!(LongText, _ctx => "the quick brown fox jumps over", Routes::new()
    .truncate(20, "0. More", "0")
    .back("b")
    .otherwise(Done));

struct Lookup;

impl Action for Lookup {
    fn opens(&self) -> Opens {
        Opens::new().or(Done).or(Amount)
    }

    async fn execute(&self, ctx: Context) -> Result<Next> {
        if ctx.phone_record().has("customer").await? {
            return Ok(go(Done));
        }

        Ok(go(Amount))
    }
}

struct Undeclared;

impl Action for Undeclared {
    fn opens(&self) -> Opens {
        Opens::new().or(Done)
    }

    async fn execute(&self, _ctx: Context) -> Result<Next> {
        Ok(go(Hidden))
    }
}

screen!(Hidden, _ctx => "Hidden", Routes::end());

struct Breaks;

impl State for Breaks {
    async fn render(&self, _ctx: Context) -> Result<Menu> {
        Err("the database is down".into())
    }

    fn routes(&self) -> Routes {
        Routes::end()
    }
}

struct Panics;

impl State for Panics {
    async fn render(&self, _ctx: Context) -> Result<Menu> {
        panic!("boom")
    }

    fn routes(&self) -> Routes {
        Routes::end()
    }
}

screen!(French, _ctx => "Language", Routes::new().on_with("1", Greeting, async |ctx: Context| {
    ctx.set_locale("fr");
    Ok(())
}).otherwise(Greeting));

screen!(Greeting, ctx => ctx.translate("Hello :name", &[("name", "Ama :name")]), Routes::new().otherwise(Greeting));

screen!(Pin, _ctx => "Enter PIN", Routes::new().on("0", Done).on_with(length(4), Pin, async |ctx: Context| {
    ctx.record().set_encrypted("pin", ctx.input()).await
}).otherwise(Invalid));

fn app() -> rust_ussd::App {
    Ussd::new(Welcome).build().unwrap()
}

#[tokio::test]
async fn walks_through_a_session() {
    let mut phone = Phone::new(&app());

    phone.dial().await.assert_see("Welcome").assert_open();
    phone.answer("1").await.assert_see("Enter amount");
    phone.answer("50").await.assert_see("Pay 50?");
    phone.answer("1").await.assert_see("Thank you").assert_ended();
}

#[tokio::test]
async fn an_ended_session_shows_its_last_screen_again() {
    let mut phone = Phone::new(&app());

    phone.dial().await;
    phone.answer("1").await;
    phone.answer("50").await;
    phone.answer("1").await.assert_ended();
    phone.answer("1").await.assert_see("Thank you").assert_ended();
}

#[tokio::test]
async fn the_first_input_is_never_an_answer() {
    let screen = app().handle(Dial::new("s1", "233", "1")).await;

    assert_eq!(screen.message, "Welcome");
}

#[tokio::test]
async fn customers_do_not_share_a_session() {
    let app = app();
    let (mut ama, mut kofi) = (Phone::new(&app), Phone::new(&app));

    ama.dial().await;
    kofi.dial().await;
    ama.answer("1").await.assert_see("Enter amount");
    kofi.answer("2").await.assert_see("1. one");
    ama.answer("5").await.assert_see("Pay 5?");
}

#[tokio::test]
async fn goes_back_through_every_screen() {
    let mut phone = Phone::new(&app());

    phone.dial().await;
    phone.answer("1").await;
    phone.answer("abc").await.assert_see("Not valid");
    phone.answer("x").await.assert_see("Enter amount");
    phone.answer("50").await.assert_see("Pay 50?");
    phone.answer("0").await.assert_see("Enter amount");
    phone.answer("0").await.assert_see("Welcome");
}

#[tokio::test]
async fn pages_through_a_list_and_picks_from_a_later_page() {
    let mut phone = Phone::new(&app());

    phone.dial().await;
    phone.answer("2").await.assert_see("1. one\n2. two\n3. three\n#. More");
    phone.answer("#").await.assert_see("4. four").assert_dont_see("1. one");
    phone.answer("*").await.assert_see("1. one");
    phone.answer("#").await;
    phone.answer("#").await.assert_see("7. seven").assert_dont_see("More");
    phone.answer("#").await.assert_see("Not valid");
    phone.answer("x").await.assert_see("7. seven");
    phone.answer("7").await.assert_see("Picked seven");
    phone.answer("0").await.assert_see("7. seven");
}

#[tokio::test]
async fn a_list_opened_again_starts_at_its_first_page() {
    let mut phone = Phone::new(&app());

    phone.dial().await;
    phone.answer("2").await;
    phone.answer("#").await.assert_see("4. four");
    phone.answer("0").await.assert_see("Welcome");
    phone.answer("2").await.assert_see("1. one");
}

#[tokio::test]
async fn splits_long_text() {
    let mut phone = Phone::new(&app());

    phone.dial().await;
    assert_eq!(phone.answer("3").await.message(), "the quick\n0. More");
    assert_eq!(phone.answer("0").await.message(), "brown fox\n0. More");
    assert_eq!(phone.answer("0").await.message(), "jumps over");
    phone.answer("0").await.assert_see("Thank you");
}

#[tokio::test]
async fn an_action_chooses_the_next_screen() {
    let app = app();
    let mut phone = Phone::new(&app);

    phone.dial().await;
    phone.answer("4").await.assert_see("Enter amount");

    phone.phone_record().set("customer", true).await.unwrap();
    phone.dial().await;
    phone.answer("4").await.assert_see("Thank you").assert_ended();
}

#[tokio::test]
async fn an_action_can_start_a_flow() {
    let app = Ussd::new(Lookup).build().unwrap();

    Phone::new(&app).dial().await.assert_see("Enter amount");
}

#[tokio::test]
async fn an_action_must_declare_what_it_opens() {
    let message = Arc::new(Mutex::new(String::new()));
    let seen = Arc::clone(&message);
    let app = Ussd::new(Welcome)
        .on_error(move |error: &Error| {
            *seen.lock().unwrap() = error.to_string();
            "Sorry".to_owned()
        })
        .build()
        .unwrap();
    let mut phone = Phone::new(&app);

    phone.dial().await;
    phone.answer("9").await.assert_see("Sorry").assert_ended();
    assert!(message.lock().unwrap().contains("missing from its `opens`"));
}

#[tokio::test]
async fn errors_and_panics_end_the_session_with_a_friendly_message() {
    let app = app();

    for answer in ["5", "6"] {
        let mut phone = Phone::new(&app);
        phone.dial().await;
        phone.answer(answer).await.assert_see("Something went wrong").assert_dont_see("database").assert_ended();
    }

    assert!(app.handle(Dial::new("", "233", "")).await.ended);
}

#[tokio::test]
async fn a_dial_starts_again_without_resume() {
    let mut phone = Phone::new(&app());

    phone.dial().await;
    phone.answer("1").await;
    phone.dial().await.assert_see("Welcome");
}

#[tokio::test]
async fn resumes_directly_with_the_saved_answers() {
    let app = Ussd::new(Welcome).resume(Resume::directly(MINUTE)).build().unwrap();
    let mut phone = Phone::new(&app);

    phone.dial().await;
    phone.answer("1").await;
    phone.answer("50").await.assert_see("Pay 50?");

    phone.dial().await.assert_see("Pay 50?");
    phone.dial().await.assert_see("Pay 50?");
    phone.answer("0").await.assert_see("Enter amount");
    phone.answer("60").await.assert_see("Pay 60?");
    phone.answer("1").await.assert_ended();

    phone.dial().await.assert_see("Welcome");
}

screen!(AskToResume, _ctx => "Carry on?", Routes::new());

#[tokio::test]
async fn asks_before_resuming() {
    let app = Ussd::new(Welcome).resume(Resume::confirm(MINUTE, AskToResume, "1")).build().unwrap();
    let mut phone = Phone::new(&app);

    phone.dial().await.assert_see("Welcome");
    phone.answer("1").await.assert_see("Enter amount");

    // The "yes" is not used as the amount.
    phone.dial().await.assert_see("Carry on?").assert_open();
    phone.answer("1").await.assert_see("Enter amount");
    phone.answer("20").await.assert_see("Pay 20?");

    // A call that drops while the question is open can still be resumed.
    phone.dial().await.assert_see("Carry on?");
    phone.dial().await.assert_see("Carry on?");
    phone.answer("1").await.assert_see("Pay 20?");

    phone.dial().await;
    phone.answer("2").await.assert_see("Welcome");
    phone.answer("1").await.assert_see("Enter amount");
}

#[tokio::test]
async fn a_session_can_not_be_resumed_after_an_error() {
    let app = Ussd::new(Welcome).resume(Resume::directly(MINUTE)).build().unwrap();
    let mut phone = Phone::new(&app);

    phone.dial().await;
    phone.answer("5").await.assert_ended();
    phone.dial().await.assert_see("Welcome");
}

#[tokio::test]
async fn sessions_expire() {
    let app = Ussd::new(Welcome).session_ttl(Duration::from_millis(40)).build().unwrap();
    let mut phone = Phone::new(&app);

    phone.dial().await;
    phone.answer("1").await.assert_see("Enter amount");
    tokio::time::sleep(Duration::from_millis(60)).await;
    phone.answer("50").await.assert_see("Welcome");
}

#[tokio::test]
async fn a_reused_session_id_starts_again_with_an_empty_record() {
    let app = app();
    let dial = |input: &str, starts| Dial::new("same", "233", input).starts(starts);

    app.handle(dial("", true)).await;
    app.handle(dial("1", false)).await;
    assert_eq!(app.handle(dial("50", false)).await.message, "Pay 50?\n1. Yes");

    assert_eq!(app.handle(dial("", true)).await.message, "Welcome");
    app.handle(dial("2", false)).await;
    assert_eq!(app.handle(dial("3", false)).await.message, "Picked three");
}

#[tokio::test]
async fn a_reused_session_id_can_be_resumed() {
    let app = Ussd::new(Welcome).resume(Resume::confirm(MINUTE, AskToResume, "1")).build().unwrap();
    let dial = |input: &str, starts| Dial::new("same", "233", input).starts(starts);

    app.handle(dial("", true)).await;
    app.handle(dial("1", false)).await;
    assert_eq!(app.handle(dial("", true)).await.message, "Carry on?");
    assert_eq!(app.handle(dial("1", false)).await.message, "Enter amount");
}

#[tokio::test]
async fn keeps_the_language_of_a_session() {
    let hooked = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&hooked);
    let app = Ussd::new(Welcome)
        .translations(Translations::new().add("fr", r#"{"Hello :name": "Bonjour :name"}"#).unwrap())
        .on_locale(move |locale| {
            assert_eq!(locale, "fr");
            count.fetch_add(1, Ordering::Relaxed);
        })
        .build()
        .unwrap();
    let mut phone = Phone::new(&app);

    phone.dial().await;
    phone.answer("7").await;
    assert_eq!(phone.answer("1").await.message(), "Bonjour Ama :name");
    phone.answer("x").await.assert_see("Bonjour");
    assert_eq!(hooked.load(Ordering::Relaxed), 2);

    phone.dial().await;
    phone.answer("7").await;
    phone.answer("2").await.assert_see("Hello Ama");
}

#[tokio::test]
async fn announces_screens_and_the_end() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&events);
    let app = Ussd::new(Welcome)
        .listen(move |event| {
            seen.lock().unwrap().push(event);
            async {}
        })
        .listen(|_| async { panic!("a listener must not break the session") })
        .build()
        .unwrap();
    let mut phone = Phone::new(&app);

    phone.dial().await.assert_see("Welcome");
    phone.answer("5").await;

    let events = events.lock().unwrap();
    assert!(matches!(&events[0], Event::ScreenShown { screen, .. } if screen.ends_with("::Welcome")));
    assert!(matches!(&events[1], Event::SessionEnded { failed: true, .. }));
    assert_eq!(events.len(), 2);
}

#[tokio::test]
async fn records_count_and_forget() {
    let record = app().record("job");

    assert_eq!(record.increment("tries", 1).await.unwrap(), 1);
    assert_eq!(record.increment("tries", 2).await.unwrap(), 3);
    assert_eq!(record.increment("tries", -1).await.unwrap(), 2);
    record.forget("tries").await.unwrap();
    assert_eq!(record.get::<i64>("tries").await.unwrap(), None);

    record.set("pin", "1234").await.unwrap();
    let error = record.get::<bool>("pin").await.unwrap_err().to_string();
    assert!(!error.contains("1234"), "{error}");
}

#[cfg(feature = "encryption")]
#[tokio::test]
async fn encrypts_saved_answers() {
    let app = Ussd::new(Welcome).cipher(rust_ussd::AesCipher::new("a long random key")).build().unwrap();
    let record = app.record("pin");

    record.set_encrypted("pin", "1234").await.unwrap();
    let stored: String = record.get("pin").await.unwrap().unwrap();

    assert!(!stored.contains("1234"));
    assert_eq!(record.get_encrypted::<String>("pin").await.unwrap().unwrap(), "1234");

    record.set("pin", stored.replace(&stored[20..22], "zz")).await.unwrap();
    assert!(record.get_encrypted::<String>("pin").await.is_err());
}

#[tokio::test]
async fn encrypting_needs_a_cipher() {
    let mut phone = Phone::new(&app());

    phone.dial().await;
    phone.answer("8").await.assert_see("Enter PIN");
    phone.answer("0000").await.assert_see("Something went wrong").assert_ended();
}

#[tokio::test]
async fn counters_keep_their_first_time_to_live() {
    let store = MemoryStore::new();

    store.increment("key", 1, Duration::from_millis(40)).await.unwrap();
    store.increment("key", 1, MINUTE).await.unwrap();
    tokio::time::sleep(Duration::from_millis(60)).await;

    assert_eq!(store.increment("key", 1, MINUTE).await.unwrap(), 1);
}

screen!(DeadEnd, _ctx => "Stuck", Routes::new());
screen!(ToDeadEnd, _ctx => "Hi", Routes::new().otherwise(DeadEnd));

#[test]
fn a_dead_end_does_not_build() {
    let error = Ussd::new(ToDeadEnd).build().unwrap_err().to_string();

    assert!(error.contains("`DeadEnd` has no routes"), "{error}");
}

screen!(Sloppy, _ctx => "Hi", Routes::new().on("1", Done).on("1", Sloppy).otherwise(Done).on("2", Unsure));
screen!(Unsure, _ctx => "Hi", Routes::new().on("1", Done));

#[test]
fn lint_finds_rules_that_never_match() {
    let warnings = Ussd::new(Sloppy).build().unwrap().lint();

    assert_eq!(warnings.len(), 3, "{warnings:#?}");
    assert!(warnings[0].contains("an earlier rule has the same answer"));
    assert!(warnings[1].contains("after a rule that matches every answer"));
    assert!(warnings[2].contains("`Unsure` has no `otherwise`"));
    assert!(app().lint().is_empty());
}

#[test]
fn draws_the_flow_through_actions() {
    let graph = app().graph();

    assert!(graph.starts_with("stateDiagram-v2\n[*] --> flow__Welcome"));
    assert!(graph.contains("flow__Welcome --> flow__Amount : '1'"));
    assert!(
        graph.contains("flow__Lookup : Lookup (action)\nflow__Lookup --> flow__Done\nflow__Lookup --> flow__Amount")
    );
    assert!(graph.contains("flow__Amount --> previous : '0'"));
    assert!(graph.contains("flow__Done --> [*]"));
}
