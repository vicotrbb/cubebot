//! Signing in to MCP servers, against a local authorization server that checks what the MCP
//! authorization specification asks of a client. No real vendor is involved.
use crate::{
    personal_access::{Town, only},
    runtime_identity::http_server,
};
use axum::{
    Form, Json, Router,
    extract::{FromRequest, Request, State},
    http::StatusCode,
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use cubebot_orchestrator::{
    agents::AgentId,
    connections::{ConnectError, Connections, Credentials, FinishSignIn, SignInStarted},
    identity::{Actor, Role},
};
use openidconnect::url::Url;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use uuid::Uuid;

type Fields = HashMap<String, String>;

/// What the fake says and does; a test changes it before the step it is about.
#[derive(Clone, Default)]
struct Fake(Arc<Mutex<Says>>);

struct Says {
    origin: String,
    /// Laid over the authorization server's metadata; null removes a field.
    metadata: Value,
    resource: Option<String>,
    /// The protected-resource metadata redirects here.
    moved: Option<String>,
    /// Merged into a token answer.
    token: Value,
    /// Answers refreshes with this error.
    refuses: Option<(u16, &'static str)>,
    slow: Duration,
    challenge: Option<String>,
    issued: u32,
    registered: Vec<Value>,
    tokens: Vec<(Option<String>, Fields)>,
}

impl Default for Says {
    fn default() -> Self {
        Self {
            origin: String::new(),
            metadata: json!({}),
            resource: None,
            moved: None,
            token: json!({}),
            refuses: None,
            slow: Duration::ZERO,
            challenge: None,
            issued: 0,
            registered: Vec::new(),
            tokens: Vec::new(),
        }
    }
}

fn merged(mut into: Value, over: &Value) -> Value {
    for (key, value) in over.as_object().unwrap() {
        if value.is_null() {
            into.as_object_mut().unwrap().remove(key);
        } else {
            into[key] = value.clone();
        }
    }
    into
}

async fn unsigned(State(fake): State<Fake>) -> Response {
    let says = fake.0.lock().unwrap();
    let named = format!(
        r#"Bearer resource_metadata="{}/meta", scope="read write""#,
        says.origin
    );
    let challenge = says.challenge.clone().unwrap_or(named);
    (StatusCode::UNAUTHORIZED, [("www-authenticate", challenge)]).into_response()
}

async fn resource(State(fake): State<Fake>) -> Response {
    let says = fake.0.lock().unwrap();
    if let Some(moved) = &says.moved {
        return Redirect::temporary(moved).into_response();
    }
    let own = format!("{}/mcp", says.origin);
    let named = says.resource.clone().unwrap_or(own);
    let answer = json!({"resource": named, "authorization_servers": [format!("{}/as", says.origin)],
        "scopes_supported": ["read", "write", "admin"]});
    Json(answer).into_response()
}

async fn metadata(State(fake): State<Fake>) -> Json<Value> {
    let says = fake.0.lock().unwrap();
    let at = |path: &str| format!("{}/as{path}", says.origin);
    let own = json!({"issuer": at(""), "authorization_endpoint": at("/authorize"),
        "token_endpoint": at("/token"), "registration_endpoint": at("/register"),
        "code_challenge_methods_supported": ["plain", "S256"],
        "scopes_supported": ["read", "write", "offline_access"],
        "authorization_response_iss_parameter_supported": true,
        "token_endpoint_auth_methods_supported": ["none", "client_secret_basic"]});
    Json(merged(own, &says.metadata))
}

async fn register(State(fake): State<Fake>, Json(asked): Json<Value>) -> (StatusCode, Json<Value>) {
    let mut says = fake.0.lock().unwrap();
    says.registered.push(asked.clone());
    let mut answer = json!({"client_id": format!("client-{}", says.registered.len()),
        "token_endpoint_auth_method": asked["token_endpoint_auth_method"]});
    if asked["token_endpoint_auth_method"] != "none" {
        answer["client_secret"] = "client s3cret/+".into();
    }
    (StatusCode::CREATED, Json(answer))
}

async fn token(State(fake): State<Fake>, request: Request) -> Response {
    let basic = request.headers().get("authorization");
    let basic = basic.map(|value| value.to_str().unwrap().to_owned());
    let form = Form::<Fields>::from_request(request, &()).await;
    let form = form.unwrap().0;
    let slow = {
        let mut says = fake.0.lock().unwrap();
        says.tokens.push((basic, form.clone()));
        says.slow
    };
    tokio::time::sleep(slow).await;
    let mut says = fake.0.lock().unwrap();
    if let Some((status, error)) = says
        .refuses
        .filter(|_| form["grant_type"] == "refresh_token")
    {
        let status = StatusCode::from_u16(status).unwrap();
        return (status, Json(json!({"error": error}))).into_response();
    }
    says.issued += 1;
    let answer = json!({"access_token": format!("access-{}", says.issued), "token_type": "bearer",
        "refresh_token": format!("refresh-{}", says.issued), "expires_in": 3600});
    Json(merged(answer, &says.token)).into_response()
}

impl Fake {
    async fn serve() -> Self {
        let fake = Self::default();
        let router = Router::new()
            .route("/mcp", post(unsigned))
            .route("/meta", get(resource))
            .route("/.well-known/oauth-protected-resource/mcp", get(resource))
            .route("/.well-known/oauth-authorization-server/as", get(metadata))
            .route("/as/register", post(register))
            .route("/as/token", post(token))
            .with_state(fake.clone());
        let (origin, _) = http_server(router).await;
        fake.0.lock().unwrap().origin = origin;
        fake
    }

    fn origin(&self) -> String {
        self.0.lock().unwrap().origin.clone()
    }

    fn says(&self, change: impl FnOnce(&mut Says)) {
        change(&mut self.0.lock().unwrap());
    }

    fn last_token(&self) -> (Option<String>, Fields) {
        self.0.lock().unwrap().tokens.last().unwrap().clone()
    }
}

/// A person with an agent, whose servers sign in at a fake.
struct Desk {
    town: Town,
    /// Allowed to call the loopback fake.
    connections: Connections,
    ada: Actor,
    agent: AgentId,
}

/// A consent page opened, and where it sends the browser back to.
struct Consent {
    sign_in: Uuid,
    url: Url,
    query: Fields,
    redirect: String,
}

impl Consent {
    /// The address the browser lands on, with `over` laid over the usual answer.
    fn landed(&self, over: Value) -> FinishSignIn {
        let origin = self.url.origin().ascii_serialization();
        let own =
            json!({"code": "c0de", "state": self.query["state"], "iss": format!("{origin}/as")});
        let answer = merged(own, &over);
        let fields = answer.as_object().unwrap().iter();
        let fields = fields.map(|(key, value)| (key.as_str(), value.as_str().unwrap()));
        let url = Url::parse_with_params(&self.redirect, fields).unwrap();
        FinishSignIn {
            url: Some(url.into()),
        }
    }
}

impl Desk {
    async fn new() -> Self {
        let town = Town::new().await;
        let ada = town.add("ada", Role::Member).await;
        let agent = town.agent(&ada, "Hers").await;
        let connections = Connections::new(town.pool.clone(), Credentials::new([7; 32]))
            .with_vendor_for_loopback_tests("http://127.0.0.1:9/");
        Self {
            town,
            connections,
            ada,
            agent,
        }
    }

    async fn server(&self, name: &str, fake: &Fake) -> Uuid {
        let url = format!("{}/mcp", fake.origin());
        let new = json!({"name": name, "transport": "http", "url": url, "secrets": {},
            "access": only(&[self.agent])});
        let new = serde_json::from_value(new).unwrap();
        let made = self.connections.create_mcp_server(self.ada.id, &new).await;
        made.unwrap().id
    }

    async fn start(&self, server: Uuid) -> Result<Consent, ConnectError> {
        let started = self
            .connections
            .start_mcp_sign_in(self.ada.id, server, None)
            .await?;
        let SignInStarted::Redirect {
            sign_in,
            url,
            redirect_uri,
        } = started
        else {
            panic!("a redirect sign-in");
        };
        let url = Url::parse(&url).unwrap();
        Ok(Consent {
            sign_in,
            query: url.query_pairs().into_owned().collect(),
            url,
            redirect: redirect_uri,
        })
    }

    async fn finish(&self, consent: &Consent, over: Value) -> Result<(), ConnectError> {
        self.connections
            .finish_mcp_sign_in(self.ada.id, consent.sign_in, consent.landed(over))
            .await
            .map(|_| ())
    }

    async fn sign_in(&self, server: Uuid) {
        let consent = self.start(server).await.unwrap();
        self.finish(&consent, json!({})).await.unwrap();
    }

    /// The headers the agent's next turn gets for each server.
    async fn delivered(&self) -> HashMap<String, Value> {
        let mut tx = self.town.pool.begin().await.unwrap();
        let servers = self.connections.runtime_mcp(&mut tx, self.agent).await;
        let servers = servers.unwrap();
        let servers = servers.iter().map(|server| {
            let sent = serde_json::to_value(server).unwrap();
            (server.name().to_owned(), sent["headers"].clone())
        });
        servers.collect()
    }

    async fn due(&self, server: Uuid) {
        sqlx::query("UPDATE mcp_servers SET refresh_after = clock_timestamp() WHERE id = $1")
            .bind(server)
            .execute(&self.town.pool)
            .await
            .unwrap();
    }

    async fn renew(&self) {
        for renewal in self.connections.renew_mcp_due().await.unwrap() {
            renewal.await.unwrap();
        }
    }

    /// The server as its owner lists it.
    async fn listed(&self, server: Uuid) -> Value {
        let listed = self.connections.mcp_servers(self.ada.id).await.unwrap();
        let listed = listed.into_iter().find(|listed| listed.id == server);
        serde_json::to_value(listed.unwrap()).unwrap()
    }

    async fn renews_at(&self, server: Uuid) -> Option<f64> {
        let left = "SELECT extract(epoch FROM refresh_after - clock_timestamp())::float8 FROM mcp_servers WHERE id = $1";
        let left = sqlx::query_scalar(left).bind(server);
        left.fetch_one(&self.town.pool).await.unwrap()
    }
}

fn why(refused: Result<impl Sized, ConnectError>) -> String {
    match refused.map(|_| ()).unwrap_err() {
        ConnectError::Refused(why) | ConnectError::Invalid(why) => why,
        other => format!("{other:?}"),
    }
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn a_server_is_signed_in_to_and_renewed_and_its_agent_gets_only_the_access_token() {
    let (desk, fake) = (Desk::new().await, Fake::serve().await);
    let server = desk.server("notes", &fake).await;
    let consent = desk.start(server).await.unwrap();
    let origin = fake.origin();
    assert!(
        consent
            .url
            .as_str()
            .starts_with(&format!("{origin}/as/authorize?"))
    );
    let asked = |key: &str| consent.query[key].as_str();
    assert_eq!(asked("response_type"), "code");
    assert_eq!(asked("client_id"), "client-1");
    assert_eq!(asked("code_challenge_method"), "S256");
    assert_eq!(asked("resource"), format!("{origin}/mcp"));
    // The challenge's scope, not every scope the server has, and what a renewal needs.
    assert_eq!(asked("scope"), "read write offline_access");
    assert_eq!(asked("redirect_uri"), consent.redirect);
    assert!(asked("state").len() >= 20);
    let registered = fake.0.lock().unwrap().registered[0].clone();
    assert_eq!(registered["redirect_uris"], json!([consent.redirect]));
    assert_eq!(registered["application_type"], "native");
    assert_eq!(registered["token_endpoint_auth_method"], "none");

    desk.finish(&consent, json!({})).await.unwrap();
    let (basic, sent) = fake.last_token();
    assert_eq!(basic, None);
    assert_eq!(sent["grant_type"], "authorization_code");
    assert_eq!(sent["code"], "c0de");
    assert_eq!(sent["client_id"], "client-1");
    assert_eq!(sent["resource"], format!("{origin}/mcp"));
    assert_eq!(sent["redirect_uri"], consent.redirect);
    let proof = URL_SAFE_NO_PAD.encode(Sha256::digest(&sent["code_verifier"]));
    assert_eq!(proof, consent.query["code_challenge"]);
    // An answer is used once.
    assert!(desk.finish(&consent, json!({})).await.is_err());

    let held = desk.delivered().await;
    assert_eq!(held["notes"], json!({"Authorization": "Bearer access-1"}));
    let listed = desk.listed(server).await;
    assert_eq!(
        (&listed["signed_in"], &listed["problem"]),
        (&json!(true), &Value::Null)
    );
    assert!(!listed.to_string().contains("access-1"));
    let stored = "SELECT oauth_credential, oauth::text FROM mcp_servers";
    let stored: (Vec<u8>, String) = sqlx::query_as(stored)
        .fetch_one(&desk.town.pool)
        .await
        .unwrap();
    let stored = format!("{}{}", String::from_utf8_lossy(&stored.0), stored.1);
    assert!(!stored.contains("access-1") && !stored.contains("refresh-1"));

    // Renewed ahead of its end; a server that sends no new refresh token keeps the old one.
    assert!((2900.0..3100.0).contains(&desk.renews_at(server).await.unwrap()));
    fake.says(|says| says.token = json!({"refresh_token": null}));
    desk.due(server).await;
    desk.renew().await;
    let (_, sent) = fake.last_token();
    assert_eq!(
        (&*sent["refresh_token"], &*sent["resource"]),
        ("refresh-1", &*format!("{origin}/mcp"))
    );
    assert_eq!(
        desk.delivered().await["notes"]["Authorization"],
        "Bearer access-2"
    );
    desk.due(server).await;
    desk.renew().await;
    assert_eq!(fake.last_token().1["refresh_token"], "refresh-1");

    // Another address is another server: the sign-in does not follow it there.
    let moved =
        json!({"name": "notes", "transport": "http", "url": "https://elsewhere.example.com/mcp"});
    let moved = serde_json::from_value(moved).unwrap();
    let moved = desk
        .connections
        .update_mcp_server(server, &moved)
        .await
        .unwrap();
    assert!(!moved.signed_in);
    assert_eq!(desk.delivered().await["notes"], json!({}));
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn a_forged_or_mixed_up_answer_never_reaches_the_token_server() {
    let (desk, fake) = (Desk::new().await, Fake::serve().await);
    let server = desk.server("notes", &fake).await;
    let consent = desk.start(server).await.unwrap();
    // A forged state changes nothing, so the person's own answer still works after it.
    assert!(
        desk.finish(&consent, json!({"state": "forged"}))
            .await
            .is_err()
    );
    assert!(desk.finish(&consent, json!({"state": null})).await.is_err());
    // Nobody else finishes it.
    let bob = desk.town.add("bob", Role::Member).await;
    let landed = consent.landed(json!({}));
    let other = desk
        .connections
        .finish_mcp_sign_in(bob.id, consent.sign_in, landed);
    assert!(other.await.is_err());
    assert!(fake.0.lock().unwrap().tokens.is_empty());
    desk.finish(&consent, json!({})).await.unwrap();

    // Another issuer's answer, or none from a server that says it names itself.
    for (iss, error) in [
        (json!("https://evil.example"), Value::Null),
        (Value::Null, Value::Null),
        (json!("https://evil.example"), json!("access_denied")),
    ] {
        let consent = desk.start(server).await.unwrap();
        let answer = desk
            .finish(&consent, json!({"iss": iss, "error": error}))
            .await;
        assert!(why(answer).contains("another authorization server"));
    }
    let consent = desk.start(server).await.unwrap();
    let denied = desk
        .finish(&consent, json!({"error": "access_denied", "code": null}))
        .await;
    assert!(why(denied).contains("declined"));
    assert_eq!(fake.0.lock().unwrap().tokens.len(), 1);
    // A server that does not say so may leave the issuer out.
    fake.says(|says| {
        says.metadata = json!({"authorization_response_iss_parameter_supported": null})
    });
    let consent = desk.start(server).await.unwrap();
    desk.finish(&consent, json!({"iss": null})).await.unwrap();

    // Whoever loses the server, or their place, while the vendor has them saves nothing.
    let consent = desk.start(server).await.unwrap();
    desk.town.active(&desk.ada, false).await;
    assert!(desk.finish(&consent, json!({})).await.is_err());
    desk.town.active(&desk.ada, true).await;
    // An address changed meanwhile gets no token meant for the old one.
    let consent = desk.start(server).await.unwrap();
    sqlx::query("UPDATE mcp_servers SET url = 'https://elsewhere.example.com/mcp'")
        .execute(&desk.town.pool)
        .await
        .unwrap();
    assert!(why(desk.finish(&consent, json!({})).await).contains("address changed"));

    // Over HTTP a forged callback goes back to the page with nothing done.
    let http = openidconnect::reqwest::Client::builder()
        .redirect(openidconnect::reqwest::redirect::Policy::none())
        .build()
        .unwrap();
    let path = format!(
        "{}/api/mcp-servers/callback?state=forged&code=c",
        desk.town.origin
    );
    let answer = http.get(path).send().await.unwrap();
    let to = answer.headers()["location"].to_str().unwrap();
    assert!(
        to.starts_with("/connections?tab=mcp&sign_in_error="),
        "{to}"
    );
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn a_server_that_would_sign_in_unsafely_is_refused() {
    let (desk, fake) = (Desk::new().await, Fake::serve().await);
    let server = desk.server("notes", &fake).await;
    let private = "https://169.254.169.254/latest";
    type Change = Box<dyn Fn(&mut Says)>;
    let over = |over: Value| -> Change { Box::new(move |says| says.metadata = over.clone()) };
    let cases: Vec<(Change, &str)> = vec![
        (
            over(json!({"code_challenge_methods_supported": null})),
            "PKCE",
        ),
        (
            over(json!({"code_challenge_methods_supported": ["plain"]})),
            "PKCE",
        ),
        (
            over(json!({"issuer": "https://evil.example"})),
            "another issuer",
        ),
        (over(json!({"token_endpoint": private})), "public address"),
        (
            over(json!({"token_endpoint": "http://auth.example.com/token"})),
            "public address",
        ),
        (
            over(json!({"authorization_endpoint": "javascript:alert(1)"})),
            "public address",
        ),
        (
            over(json!({"registration_endpoint": "https://[::ffff:10.0.0.1]/r"})),
            "public address",
        ),
        (
            over(json!({"registration_endpoint": null})),
            "register itself",
        ),
        (
            Box::new(|says| says.resource = Some("https://evil.example/mcp".into())),
            "another server",
        ),
        (
            Box::new(|says| says.moved = Some("https://10.0.0.1/meta".into())),
            "no OAuth sign-in",
        ),
        (
            Box::new(|says| says.moved = Some("http://example.com/meta".into())),
            "no OAuth sign-in",
        ),
        (
            Box::new(|says| {
                says.challenge = Some(r#"Bearer resource_metadata="https://192.168.0.1/m""#.into())
            }),
            "public address",
        ),
    ];
    for (number, (change, expected)) in cases.iter().enumerate() {
        fake.says(|says| {
            says.metadata = json!({});
            (says.resource, says.moved, says.challenge) = (None, None, None);
            change(says);
        });
        let refused = why(desk.start(server).await);
        assert!(refused.contains(expected), "case {number}: {refused}");
    }
    assert!(fake.0.lock().unwrap().tokens.is_empty());
    // Without a challenge the well-known address is read, and the scopes it lists asked for.
    fake.says(|says| {
        says.metadata = json!({});
        says.challenge = Some("Basic".into());
    });
    let consent = desk.start(server).await.unwrap();
    assert_eq!(consent.query["scope"], "read write admin offline_access");

    // Outside tests a loopback or plain address is never called.
    for url in [
        "http://127.0.0.1:9/mcp",
        "https://127.0.0.1/mcp",
        "http://example.com/mcp",
        "https://[::1]/mcp",
    ] {
        let new = json!({"name": "other", "transport": "http", "url": url, "secrets": {}});
        let new = serde_json::from_value(new).unwrap();
        let strict = Connections::new(desk.town.pool.clone(), Credentials::new([7; 32]));
        let made = strict
            .create_mcp_server(desk.ada.id, &new)
            .await
            .unwrap()
            .id;
        let refused = why(strict.start_mcp_sign_in(desk.ada.id, made, None).await);
        assert!(refused.contains("public address"), "{url}: {refused}");
        strict.delete_mcp_server(made).await.unwrap();
    }
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn a_refused_renewal_asks_for_a_new_sign_in_and_an_outage_is_retried() {
    let (desk, fake) = (Desk::new().await, Fake::serve().await);
    let server = desk.server("notes", &fake).await;
    desk.sign_in(server).await;
    // An outage keeps the token, which still works, and tries again.
    fake.says(|says| says.refuses = Some((503, "temporarily_unavailable")));
    desk.due(server).await;
    desk.renew().await;
    let listed = desk.listed(server).await;
    assert!(
        listed["problem"].as_str().unwrap().contains("keeps trying"),
        "{listed}"
    );
    assert_eq!(
        desk.delivered().await["notes"]["Authorization"],
        "Bearer access-1"
    );
    assert!((30.0..90.0).contains(&desk.renews_at(server).await.unwrap()));
    fake.says(|says| says.refuses = None);
    desk.due(server).await;
    desk.renew().await;
    assert_eq!(desk.listed(server).await["problem"], Value::Null);

    // A refusal is the server's last word: no more tries, and the owner is told.
    fake.says(|says| says.refuses = Some((400, "invalid_grant")));
    desk.due(server).await;
    desk.renew().await;
    let listed = desk.listed(server).await;
    assert!(
        listed["problem"]
            .as_str()
            .unwrap()
            .contains("Sign in again"),
        "{listed}"
    );
    assert_eq!(desk.renews_at(server).await, None);
    // Once lapsed the server is left out of turns, and the others still work.
    let other = desk.server("other", &fake).await;
    desk.sign_in(other).await;
    sqlx::query("UPDATE mcp_servers SET expires_at = clock_timestamp() WHERE id = $1")
        .bind(server)
        .execute(&desk.town.pool)
        .await
        .unwrap();
    let held = desk.delivered().await;
    assert_eq!(held.keys().collect::<Vec<_>>(), ["other"]);
    fake.says(|says| says.refuses = None);
    desk.sign_in(server).await;
    assert_eq!(desk.listed(server).await["problem"], Value::Null);
    assert_eq!(desk.delivered().await.len(), 2);

    // A renewal that was under way does not undo a sign-in made meanwhile.
    fake.says(|says| says.slow = Duration::from_millis(400));
    desk.due(server).await;
    let renewals = desk.connections.renew_mcp_due().await.unwrap();
    tokio::time::sleep(Duration::from_millis(150)).await;
    fake.says(|says| says.slow = Duration::ZERO);
    desk.sign_in(server).await;
    let newest = desk.delivered().await["notes"].clone();
    for renewal in renewals {
        renewal.await.unwrap();
    }
    assert_eq!(desk.delivered().await["notes"], newest);
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn a_slow_token_server_delays_no_other_renewal() {
    let desk = Desk::new().await;
    let (slow, quick) = (Fake::serve().await, Fake::serve().await);
    let late = desk.server("late", &slow).await;
    let soon = desk.server("soon", &quick).await;
    desk.sign_in(late).await;
    desk.sign_in(soon).await;
    slow.says(|says| says.slow = Duration::from_secs(4));
    desk.due(late).await;
    sqlx::query("UPDATE mcp_servers SET refresh_after = clock_timestamp() - interval '1 minute' WHERE id = $1")
        .bind(late)
        .execute(&desk.town.pool)
        .await
        .unwrap();
    desk.due(soon).await;
    let began = Instant::now();
    let renewals = desk.connections.renew_mcp_due().await.unwrap();
    assert_eq!(renewals.len(), 2);
    while desk.delivered().await["soon"]["Authorization"] != "Bearer access-2" {
        assert!(
            began.elapsed() < Duration::from_secs(3),
            "the slow server held it up"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    // The slow one is claimed: the next pass neither waits for it nor asks it twice.
    assert!(desk.connections.renew_mcp_due().await.unwrap().is_empty());
    for renewal in renewals {
        renewal.await.unwrap();
    }
    assert_eq!(slow.0.lock().unwrap().tokens.len(), 2);
    assert_eq!(
        desk.delivered().await["late"]["Authorization"],
        "Bearer access-2"
    );
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn a_token_without_an_end_and_a_client_with_a_secret_work_too() {
    let (desk, fake) = (Desk::new().await, Fake::serve().await);
    let server = desk.server("notes", &fake).await;
    fake.says(|says| {
        says.metadata = json!({"token_endpoint_auth_methods_supported": ["client_secret_basic"]});
        says.token = json!({"expires_in": null, "refresh_token": null});
    });
    desk.sign_in(server).await;
    let (basic, sent) = fake.last_token();
    // The secret is form-encoded before Basic encodes it (RFC 6749 section 2.3.1).
    let expected = base64::engine::general_purpose::STANDARD.encode("client-1:client+s3cret%2F%2B");
    assert_eq!(basic, Some(format!("Basic {expected}")));
    assert!(!sent.contains_key("client_secret"));
    let listed = desk.listed(server).await;
    assert_eq!(
        (&listed["signed_in"], &listed["expires_at"]),
        (&json!(true), &Value::Null)
    );
    assert_eq!(desk.renews_at(server).await, None);
    assert_eq!(
        desk.delivered().await["notes"]["Authorization"],
        "Bearer access-1"
    );
    // A pasted header takes over from the sign-in.
    let url = format!("{}/mcp", fake.origin());
    let pasted = json!({"name": "notes", "transport": "http", "url": url,
        "secrets": {"authorization": "Bearer pasted"}});
    let pasted = serde_json::from_value(pasted).unwrap();
    let saved = desk
        .connections
        .update_mcp_server(server, &pasted)
        .await
        .unwrap();
    assert!(!saved.signed_in);
    assert_eq!(
        desk.delivered().await["notes"],
        json!({"authorization": "Bearer pasted"})
    );
}

/// A server that rotates refresh tokens has already dropped the old one when it answers.
#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn a_renewed_token_survives_a_failed_save_and_a_shutdown() {
    let (desk, fake) = (Desk::new().await, Fake::serve().await);
    let server = desk.server("notes", &fake).await;
    desk.sign_in(server).await;
    // The first save of the renewal fails; the sequence keeps count across the rollback.
    for step in [
        "CREATE SEQUENCE saves",
        "CREATE FUNCTION first_fails() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN
            IF nextval('saves') = 1 THEN RAISE EXCEPTION 'no'; END IF; RETURN NEW; END $$",
        "CREATE TRIGGER first_fails BEFORE UPDATE OF oauth_credential ON mcp_servers
            FOR EACH ROW EXECUTE FUNCTION first_fails()",
    ] {
        sqlx::query(step).execute(&desk.town.pool).await.unwrap();
    }
    desk.due(server).await;
    desk.renew().await;
    assert_eq!(
        desk.delivered().await["notes"]["Authorization"],
        "Bearer access-2"
    );

    // Told to stop while the server is still answering, renewal waits for the answer.
    fake.says(|says| says.slow = Duration::from_millis(600));
    desk.due(server).await;
    let (stop, stopping) = tokio::sync::watch::channel(false);
    let keeping = cubebot_orchestrator::connections::keep_fresh(desk.connections.clone(), stopping);
    let keeping = tokio::spawn(keeping);
    while fake.0.lock().unwrap().tokens.len() < 3 {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    stop.send(true).unwrap();
    keeping.await.unwrap();
    assert_eq!(
        desk.delivered().await["notes"]["Authorization"],
        "Bearer access-3"
    );
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn one_person_cannot_use_up_everyones_sign_ins() {
    let (desk, fake) = (Desk::new().await, Fake::serve().await);
    let server = desk.server("notes", &fake).await;
    let bob = desk.town.add("bob", Role::Member).await;
    let new = json!({"name": "his", "transport": "http", "url": format!("{}/mcp", fake.origin()),
        "secrets": {}});
    let new = serde_json::from_value(new).unwrap();
    let his = desk.connections.create_mcp_server(bob.id, &new).await;
    let his = his.unwrap().id;
    let waiting = desk.connections.start_mcp_sign_in(bob.id, his, None).await;
    assert!(waiting.is_ok());
    let first = desk.start(server).await.unwrap();
    let mut last = None;
    for _ in 0..40 {
        last = Some(desk.start(server).await.unwrap());
    }
    // Their own oldest gave way, and Bob's is still there.
    assert!(why(desk.finish(&first, json!({})).await).contains("expired"));
    desk.finish(&last.unwrap(), json!({})).await.unwrap();
    let Ok(SignInStarted::Redirect { sign_in, url, .. }) = waiting else {
        panic!("a redirect sign-in");
    };
    let url = Url::parse(&url).unwrap();
    let query: Fields = url.query_pairs().into_owned().collect();
    let redirect = query["redirect_uri"].clone();
    let consent = Consent {
        sign_in,
        url,
        query,
        redirect,
    };
    let landed = consent.landed(json!({}));
    let finished = desk
        .connections
        .finish_mcp_sign_in(bob.id, sign_in, landed)
        .await;
    assert!(finished.unwrap().signed_in);
}
