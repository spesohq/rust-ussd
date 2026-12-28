//! USSD providers: how to read their requests, and how to format your replies.

use std::fmt;

use hmac::{Hmac, Mac};
use serde_json::{Value, json};
use sha2::Sha256;

use crate::{Dial, Incoming, Screen};

/// Turns a provider's request into a [`Dial`], and a [`Screen`] into its reply.
pub trait Gateway: Send + Sync + 'static {
    /// # Errors
    ///
    /// Returns [`Rejected`] when the request is not one from this provider.
    fn read(&self, incoming: &Incoming) -> Result<Dial, Rejected>;

    fn reply(&self, dial: &Dial, screen: &Screen) -> Reply;
}

/// The body of a reply.
#[derive(Debug, Clone, PartialEq)]
pub enum Reply {
    Json(Value),
    Text(String),
}

impl Reply {
    #[must_use]
    pub fn content_type(&self) -> &'static str {
        match self {
            Self::Json(_) => "application/json",
            Self::Text(_) => "text/plain; charset=utf-8",
        }
    }

    #[must_use]
    pub fn into_body(self) -> String {
        match self {
            Self::Json(value) => value.to_string(),
            Self::Text(text) => text,
        }
    }
}

/// A request that was refused before it reached a screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rejected {
    /// The HTTP status to answer with.
    pub status: u16,
    pub reason: String,
}

impl Rejected {
    #[must_use]
    pub fn missing(field: &str) -> Self {
        Self { status: 400, reason: format!("the `{field}` field is missing") }
    }

    #[must_use]
    pub fn unauthorized(reason: &str) -> Self {
        Self { status: 401, reason: reason.to_owned() }
    }
}

impl fmt::Display for Rejected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.reason)
    }
}

impl std::error::Error for Rejected {}

fn required(incoming: &Incoming, field: &str) -> Result<String, Rejected> {
    incoming.text(field).filter(|value| !value.is_empty()).ok_or_else(|| Rejected::missing(field))
}

fn dial(incoming: &Incoming, session: &str, phone: &str, input: &str, network: &str) -> Result<Dial, Rejected> {
    let dial =
        Dial::new(required(incoming, session)?, required(incoming, phone)?, incoming.text(input).unwrap_or_default());

    Ok(with_network(dial, incoming, network))
}

fn with_network(dial: Dial, incoming: &Incoming, field: &str) -> Dial {
    match incoming.text(field) {
        Some(network) => dial.network(network),
        None => dial,
    }
}

fn starts(dial: Dial, starts: Option<bool>) -> Dial {
    match starts {
        Some(starts) => dial.starts(starts),
        None => dial,
    }
}

/// [Speso](https://docs.speso.co/ussd).
#[derive(Clone)]
pub struct Speso {
    secret: Option<String>,
}

impl fmt::Debug for Speso {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Speso").field("verifies", &self.secret.is_some()).finish()
    }
}

impl Speso {
    /// Refuses requests that Speso did not sign. Copy the secret from your extension's page.
    #[must_use]
    pub fn new(secret: impl Into<String>) -> Self {
        Self { secret: Some(secret.into()) }
    }

    /// Accepts requests from anyone. Use it only for local testing.
    #[must_use]
    pub fn unverified() -> Self {
        Self { secret: None }
    }

    fn verify(&self, incoming: &Incoming) -> Result<(), Rejected> {
        let Some(secret) = &self.secret else {
            return Ok(());
        };

        let refused = || Rejected::unauthorized("the X-Speso-Signature header is missing or wrong");

        // Anyone can sign with an empty secret, so a missing setting must not open the endpoint.
        if secret.is_empty() {
            return Err(refused());
        }

        let signature = incoming
            .header_value("x-speso-signature")
            .and_then(|header| header.strip_prefix("sha256="))
            .and_then(|digest| hex::decode(digest).ok())
            .ok_or_else(refused)?;

        let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("HMAC accepts a key of any length");
        mac.update(incoming.body());
        mac.verify_slice(&signature).map_err(|_| refused())
    }
}

impl Gateway for Speso {
    fn read(&self, incoming: &Incoming) -> Result<Dial, Rejected> {
        self.verify(incoming)?;

        let initiates = incoming.text("type").map(|kind| kind == "initiation");

        Ok(starts(dial(incoming, "session_id", "msisdn", "input", "network")?, initiates))
    }

    fn reply(&self, _dial: &Dial, screen: &Screen) -> Reply {
        Reply::Json(json!({ "message": screen.message, "action": if screen.ended { "end" } else { "prompt" } }))
    }
}

/// [Africa's Talking](https://africastalking.com).
#[derive(Debug, Clone, Copy, Default)]
pub struct AfricasTalking;

impl Gateway for AfricasTalking {
    fn read(&self, incoming: &Incoming) -> Result<Dial, Rejected> {
        let mut dial = dial(incoming, "sessionId", "phoneNumber", "text", "networkCode")?;

        // Every answer so far arrives joined with `*`, such as `1*10`.
        if let Some((_, last)) = dial.input.rsplit_once('*') {
            dial.input = last.to_owned();
        }

        Ok(dial)
    }

    fn reply(&self, _dial: &Dial, screen: &Screen) -> Reply {
        let prefix = if screen.ended { "END" } else { "CON" };

        Reply::Text(format!("{prefix} {}", screen.message))
    }
}

/// [Arkesel](https://arkesel.com).
#[derive(Debug, Clone, Copy, Default)]
pub struct Arkesel;

impl Gateway for Arkesel {
    fn read(&self, incoming: &Incoming) -> Result<Dial, Rejected> {
        let dial = dial(incoming, "sessionID", "msisdn", "userData", "network")?
            .with("userID", incoming.text("userID").unwrap_or_default());

        Ok(starts(dial, incoming.flag("newSession")))
    }

    fn reply(&self, dial: &Dial, screen: &Screen) -> Reply {
        Reply::Json(json!({
            "sessionID": dial.session_id(),
            "userID": dial.get("userID"),
            "msisdn": dial.phone(),
            "message": screen.message,
            "continueSession": !screen.ended,
        }))
    }
}

/// [Nalo](https://www.nalosolutions.com).
///
/// `USERID` names your account and not the call, so a session is known by `SESSIONID`, or by the
/// phone number when Nalo does not send one.
#[derive(Debug, Clone, Copy, Default)]
pub struct Nalo;

impl Gateway for Nalo {
    fn read(&self, incoming: &Incoming) -> Result<Dial, Rejected> {
        let phone = required(incoming, "MSISDN")?;
        let session_id = incoming.text("SESSIONID").filter(|id| !id.is_empty()).unwrap_or_else(|| phone.clone());

        let dial = Dial::new(session_id, phone, incoming.text("USERDATA").unwrap_or_default())
            .with("USERID", incoming.text("USERID").unwrap_or_default());

        Ok(starts(with_network(dial, incoming, "NETWORK"), incoming.flag("MSGTYPE")))
    }

    fn reply(&self, dial: &Dial, screen: &Screen) -> Reply {
        Reply::Json(json!({
            "USERID": dial.get("USERID"),
            "MSISDN": dial.phone(),
            "USERDATA": dial.input(),
            "MSG": screen.message,
            "MSGTYPE": !screen.ended,
        }))
    }
}

/// [Nsano](https://nsano.com).
#[derive(Debug, Clone, Copy, Default)]
pub struct Nsano;

impl Gateway for Nsano {
    fn read(&self, incoming: &Incoming) -> Result<Dial, Rejected> {
        dial(incoming, "UserSessionID", "msisdn", "msg", "network")
    }

    fn reply(&self, _dial: &Dial, screen: &Screen) -> Reply {
        // Nsano's "prompt" only shows the message, and its "input" waits for an answer.
        let action = if screen.ended { "prompt" } else { "input" };

        Reply::Json(json!({ "USSDResp": { "action": action, "menus": "", "title": screen.message } }))
    }
}

/// [Moolre](https://moolre.com).
#[derive(Debug, Clone, Copy, Default)]
pub struct Moolre;

impl Gateway for Moolre {
    fn read(&self, incoming: &Incoming) -> Result<Dial, Rejected> {
        // `data` holds the digits dialed after the extension, such as `11005` in `*203*109*11005#`.
        let dial = ["extension", "data"]
            .into_iter()
            .filter_map(|field| Some((field, incoming.text(field)?)))
            .fold(dial(incoming, "sessionId", "msisdn", "message", "network")?, |dial, (field, value)| {
                dial.with(field, value)
            });

        Ok(starts(dial, incoming.flag("new")))
    }

    fn reply(&self, _dial: &Dial, screen: &Screen) -> Reply {
        Reply::Json(json!({ "message": screen.message, "reply": !screen.ended }))
    }
}
