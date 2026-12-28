#![cfg(feature = "axum")]

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use hmac::{Hmac, Mac};
use rust_ussd::gateways::{AfricasTalking, Arkesel, Gateway, Moolre, Nalo, Nsano, Speso};
use rust_ussd::prelude::*;
use rust_ussd::{Incoming, Reply, Ussd};
use serde_json::{Value, json};
use sha2::Sha256;
use tower::ServiceExt;

struct Welcome;

impl State for Welcome {
    async fn render(&self, _ctx: Context) -> Result<Menu> {
        Ok(Menu::new().line("Welcome").text("1. Leave"))
    }

    fn routes(&self) -> Routes {
        Routes::new().on("1", Bye).otherwise(Welcome)
    }
}

struct Bye;

impl State for Bye {
    async fn render(&self, ctx: Context) -> Result<Menu> {
        Ok(format!("Bye {} {}", ctx.phone(), ctx.network().unwrap_or("?")).into())
    }

    fn routes(&self) -> Routes {
        Routes::end()
    }
}

async fn converse(gateway: impl Gateway, requests: [Value; 2]) -> Vec<Value> {
    let app = Ussd::new(Welcome).build().unwrap();
    let mut replies = Vec::new();

    for request in requests {
        match app.serve(&gateway, &Incoming::new("", request.to_string())).await.unwrap() {
            Reply::Json(value) => replies.push(value),
            Reply::Text(text) => replies.push(text.into()),
        }
    }

    replies
}

#[tokio::test]
async fn speso() {
    let request = |input: &str, kind: &str| json!({ "session_id": "a", "msisdn": "233", "network": "MTN", "input": input, "type": kind });

    assert_eq!(
        converse(Speso::unverified(), [request("", "initiation"), request("1", "response")]).await,
        [
            json!({ "message": "Welcome\n1. Leave", "action": "prompt" }),
            json!({ "message": "Bye 233 MTN", "action": "end" })
        ]
    );
}

#[tokio::test]
async fn africas_talking_uses_only_the_last_answer() {
    let request = |text: &str| json!({ "sessionId": "a", "phoneNumber": "+233", "networkCode": "62001", "text": text });

    assert_eq!(
        converse(AfricasTalking, [request(""), request("5*2*1")]).await,
        ["CON Welcome\n1. Leave", "END Bye +233 62001"]
    );
}

#[tokio::test]
async fn arkesel() {
    let request = |data: &str, new: bool| json!({ "sessionID": "a", "userID": "U1", "newSession": new, "msisdn": "233", "userData": data, "network": "MTN" });
    let replies = converse(Arkesel, [request("*928#", true), request("1", false)]).await;

    assert_eq!(replies[0]["continueSession"], true);
    assert_eq!(
        replies[1],
        json!({ "sessionID": "a", "userID": "U1", "msisdn": "233", "message": "Bye 233 MTN", "continueSession": false })
    );
}

#[tokio::test]
async fn nalo_without_a_session_id() {
    let request = |data: &str, new: Value| json!({ "USERID": "nalo", "MSISDN": "233", "USERDATA": data, "MSGTYPE": new, "NETWORK": "MTN" });
    let replies = converse(Nalo, [request("", json!(1)), request("1", json!(false))]).await;

    assert_eq!(replies[0]["MSGTYPE"], true);
    assert_eq!(
        replies[1],
        json!({ "USERID": "nalo", "MSISDN": "233", "USERDATA": "1", "MSG": "Bye 233 MTN", "MSGTYPE": false })
    );
}

#[tokio::test]
async fn nsano() {
    let request = |msg: &str| json!({ "UserSessionID": "a", "msisdn": "233", "network": "MTN", "msg": msg });

    assert_eq!(
        converse(Nsano, [request(""), request("1")]).await,
        [
            json!({ "USSDResp": { "action": "input", "menus": "", "title": "Welcome\n1. Leave" } }),
            json!({ "USSDResp": { "action": "prompt", "menus": "", "title": "Bye 233 MTN" } }),
        ]
    );
}

#[tokio::test]
async fn moolre() {
    let request = |message: &str, new: bool| json!({ "sessionId": "a", "new": new, "msisdn": "233", "network": 3, "message": message, "extension": "109", "data": "" });

    assert_eq!(
        converse(Moolre, [request("", true), request("1", false)]).await,
        [json!({ "message": "Welcome\n1. Leave", "reply": true }), json!({ "message": "Bye 233 3", "reply": false })]
    );
}

fn router(gateway: impl Gateway) -> Router {
    Router::new().route("/ussd", rust_ussd::axum::route(Ussd::new(Welcome).build().unwrap(), gateway))
}

async fn send(router: &Router, request: Request<Body>) -> (StatusCode, String) {
    let response = router.clone().oneshot(request).await.unwrap();
    let status = response.status();

    (status, String::from_utf8(to_bytes(response.into_body(), 4096).await.unwrap().to_vec()).unwrap())
}

#[tokio::test]
async fn axum_reads_forms_and_query_strings() {
    let router = router(AfricasTalking);
    let form = Request::post("/ussd")
        .header("content-type", "application/x-www-form-urlencoded")
        .body(Body::from("sessionId=a&phoneNumber=%2B233&text="))
        .unwrap();
    let query = Request::get("/ussd?sessionId=a&phoneNumber=%2B233&text=1").body(Body::empty()).unwrap();

    assert_eq!(send(&router, form).await, (StatusCode::OK, "CON Welcome\n1. Leave".to_owned()));
    assert_eq!(send(&router, query).await, (StatusCode::OK, "END Bye +233 ?".to_owned()));

    let empty = Request::post("/ussd").body(Body::empty()).unwrap();
    assert_eq!(send(&router, empty).await.0, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn speso_requests_must_be_signed() {
    let body = json!({ "session_id": "a", "msisdn": "233", "input": "", "type": "initiation" }).to_string();
    let sign = |secret: &str| {
        let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).unwrap();
        mac.update(body.as_bytes());
        format!("sha256={}", hex::encode(mac.finalize().into_bytes()))
    };
    let request = |signature: Option<String>| {
        let mut request = Request::post("/ussd");
        if let Some(signature) = signature {
            request = request.header("X-Speso-Signature", signature);
        }
        request.body(Body::from(body.clone())).unwrap()
    };

    let secured = router(Speso::new("secret"));
    assert_eq!(send(&secured, request(Some(sign("secret")))).await.0, StatusCode::OK);
    assert_eq!(send(&secured, request(Some(sign("wrong")))).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(send(&secured, request(Some("sha256=zz".into()))).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(send(&secured, request(None)).await.0, StatusCode::UNAUTHORIZED);

    // A secret that was never set must not let everyone in.
    assert_eq!(send(&router(Speso::new("")), request(Some(sign("")))).await.0, StatusCode::UNAUTHORIZED);
}
