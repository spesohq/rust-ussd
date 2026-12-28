//! Try, check and draw a flow in the terminal.
//!
//! These commands run screens directly, with no server. To test your real endpoint, with a
//! provider's requests, use the [USSD simulator](https://simulator.speso.co).

use std::io::{self, BufRead, Write};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::{App, Dial, Result, wrap};

const SCREEN_WIDTH: usize = 40;
const NARROWEST_SCREEN: usize = 20;

const USAGE: &str = "Commands:
  simulate [phone]   Use the app like a phone
  lint [--strict]    Find problems in the flow
  graph              Print the flow as a Mermaid diagram";

/// Runs the command in `args`, such as `std::env::args().skip(1)`. Returns the exit status, or
/// `None` when there is no command, so your program can start its server.
///
/// # Errors
///
/// Returns an error when the terminal can't be read or written.
pub async fn run(app: &App, args: impl IntoIterator<Item = String>) -> Result<Option<u8>> {
    let args: Vec<String> = args.into_iter().collect();
    let mut out = io::stdout();

    let status = match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        [] => return Ok(None),
        ["simulate"] => simulate(app, None).await?,
        ["simulate", phone] => simulate(app, Some(phone)).await?,
        ["lint"] => lint(app, false, &mut out)?,
        ["lint", "--strict"] => lint(app, true, &mut out)?,
        ["graph"] => {
            writeln!(out, "{}", app.graph())?;
            0
        }
        _ => {
            writeln!(io::stderr(), "{USAGE}")?;
            2
        }
    };

    Ok(Some(status))
}

/// Prints the [warnings](App::lint). With `strict`, they return 1.
///
/// # Errors
///
/// Returns an error when `out` can't be written.
pub fn lint(app: &App, strict: bool, out: &mut impl Write) -> Result<u8> {
    let warnings = app.lint();

    if warnings.is_empty() {
        writeln!(out, "No problems found.")?;

        return Ok(0);
    }

    for warning in &warnings {
        writeln!(out, "! {warning}")?;
    }

    Ok(u8::from(strict))
}

/// Uses the app from the terminal until the customer types `:exit`.
///
/// # Errors
///
/// Returns an error when the terminal can't be read or written.
pub async fn simulate(app: &App, phone: Option<&str>) -> Result<u8> {
    // Not locked, because a lock can't be held while a screen runs.
    simulate_with(app, phone, || io::stdin().lock().lines().next(), &mut io::stdout()).await
}

pub(crate) async fn simulate_with(
    app: &App,
    phone: Option<&str>,
    mut read: impl FnMut() -> Option<io::Result<String>>,
    out: &mut impl Write,
) -> Result<u8> {
    let phone = phone.unwrap_or("233200000000");
    let mut calls = 0;

    writeln!(out, "Type :restart to drop the call, or :exit to hang up.")?;

    'call: loop {
        calls += 1;
        let session_id = format!("simulator-{}-{calls}", SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos());
        let mut input = String::new();
        let mut answers: Vec<String> = Vec::new();

        loop {
            let screen = app.handle(Dial::new(&session_id, phone, &input)).await;
            draw(&screen.message, &answers, out)?;

            if screen.ended {
                writeln!(out, "The session ended. Press Enter to dial again, or type :exit.")?;
            }

            write!(out, "> ")?;
            out.flush()?;

            let Some(line) = read() else {
                writeln!(out)?;

                return Ok(0);
            };

            input = line?.trim().to_owned();

            match input.as_str() {
                ":exit" => return Ok(0),
                ":restart" => continue 'call,
                _ if screen.ended => continue 'call,
                _ => answers.push(input.clone()),
            }
        }
    }
}

fn draw(message: &str, answers: &[String], out: &mut impl Write) -> io::Result<()> {
    let lines: Vec<String> = message.lines().flat_map(|line| wrap::parts(line, SCREEN_WIDTH)).collect();
    let width = lines.iter().map(|line| wrap::size(line)).max().unwrap_or(0).max(NARROWEST_SCREEN);
    let border = format!("+{}+", "-".repeat(width + 2));

    writeln!(out)?;

    if !answers.is_empty() {
        writeln!(out, "*{}#", answers.join("*"))?;
    }

    writeln!(out, "{border}")?;

    for line in lines {
        writeln!(out, "| {line:width$} |")?;
    }

    writeln!(out, "{border}")
}
