use std::fs;
use std::path::{Path, PathBuf};

use crate::App;
use laravel::console::{Console, command};
use laravel::container::Inject;

/// Use your USSD app in the terminal, like a phone.
#[command("ussd:simulate")]
pub async fn simulate(
    /// The phone number to dial from.
    #[arg(long)]
    phone: Option<String>,
    app: Inject<App>,
) -> laravel::Result<u8> {
    crate::cli::simulate(&app, phone.as_deref()).await.map_err(from_box)
}

/// Find problems in your USSD app.
#[command("ussd:lint")]
pub async fn lint(
    /// Fail when there are warnings.
    #[arg(long)]
    strict: bool,
    app: Inject<App>,
    console: &mut Console,
) -> u8 {
    let warnings = app.lint();

    if warnings.is_empty() {
        console.success("No problems found.");

        return 0;
    }

    for warning in warnings {
        console.line(format!("! {warning}"));
    }

    u8::from(strict)
}

/// Draw your USSD app as a Mermaid diagram.
#[command("ussd:graph")]
pub async fn graph(
    /// Write the diagram to this file.
    #[arg(long)]
    output: Option<PathBuf>,
    app: Inject<App>,
    console: &mut Console,
) -> laravel::Result<()> {
    let Some(path) = output else {
        console.line(app.graph());

        return Ok(());
    };

    fs::write(&path, app.graph() + "\n")?;
    console.success(format!("Diagram written to `{}`.", path.display()));

    Ok(())
}

/// Create a USSD screen.
#[command("make:ussd-state")]
pub async fn make_state(
    /// The name of the screen, such as `BuyAirtime`.
    name: String,
    /// Create the last screen of a session.
    #[arg(long)]
    end: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    let routes = if end { "Routes::end()" } else { "Routes::new().back(\"0\").otherwise(Self)" };

    make(&name, &STATE.replace("ROUTES", routes), console)
}

/// Create a USSD action, which chooses the next screen in code.
#[command("make:ussd-action")]
pub async fn make_action(
    /// The name of the action, such as `LoadAccount`.
    name: String,
    console: &mut Console,
) -> laravel::Result<u8> {
    make(&name, ACTION, console)
}

const STATE: &str = r#"use rust_ussd::prelude::*;

pub struct NAME;

impl State for NAME {
    async fn render(&self, _ctx: Context) -> Result<Menu> {
        Ok(Menu::new().text("NAME"))
    }

    fn routes(&self) -> Routes {
        ROUTES
    }
}
"#;

const ACTION: &str = r#"use rust_ussd::prelude::*;

pub struct NAME;

impl Action for NAME {
    fn opens(&self) -> Opens {
        Opens::new() // Add every screen that `execute` may choose, such as `.or(Welcome)`.
    }

    async fn execute(&self, _ctx: Context) -> Result<Next> {
        todo!("choose the next screen, such as `Ok(go(Welcome))`")
    }
}
"#;

fn make(name: &str, template: &str, console: &mut Console) -> laravel::Result<u8> {
    let is_type_name =
        name.starts_with(|c: char| c.is_ascii_uppercase()) && name.chars().all(|c| c.is_ascii_alphanumeric());

    if !is_type_name {
        console.error(format!("`{name}` is not a type name. Write it like `BuyAirtime`."));

        return Ok(1);
    }

    let module = snake_case(name);
    let path = Path::new("src/ussd").join(format!("{module}.rs"));
    let file = laravel::config().app.base_path.join(&path);

    if file.exists() {
        console.error(format!("`{}` already exists.", path.display()));

        return Ok(1);
    }

    if let Some(directory) = file.parent() {
        fs::create_dir_all(directory)?;
    }

    fs::write(&file, template.replace("NAME", name))?;

    console.success(format!("Created `{}`.", path.display()));
    console.info(format!("Add `mod {module};` and `pub use {module}::{name};` to `src/ussd/mod.rs`."));

    Ok(0)
}

fn snake_case(name: &str) -> String {
    name.char_indices().fold(String::new(), |mut snake, (at, c)| {
        if at > 0 && c.is_ascii_uppercase() {
            snake.push('_');
        }

        snake.push(c.to_ascii_lowercase());
        snake
    })
}

fn from_box(error: crate::Error) -> laravel::Error {
    laravel::Error::msg(error.to_string())
}
