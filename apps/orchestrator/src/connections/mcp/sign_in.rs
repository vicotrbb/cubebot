//! Signing in to an MCP server with OAuth (docs/adr/identity.md#mcp-servers-sign-in-with-oauth):
//! PKCE S256, a random state, the resource indicator on every request and the issuer check of
//! RFC 9207. The orchestrator holds the tokens and renews them; an agent gets the access token as
//! its `Authorization` header with each turn.
use super::super::{
    ConnectError, Connections, FinishSignIn, SignInStarted,
    native::LOOPBACK,
    subscriptions::{self, Failure, Flow, SignInError, code, returned, token_valid},
    vault::sealing_context,
};
use super::{
    McpServerSummary,
    discovery::{Found, answered, refused},
};
use crate::identity::IdentityError;
use openidconnect::{CsrfToken, PkceCodeChallenge, url::form_urlencoded};
use reqwest::Url;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};
use uuid::Uuid;

/// Finding the way in and registering, however many addresses that takes.
const ASKING: Duration = Duration::from_secs(45);
/// Waits between tries at saving a renewal, whose old refresh token may no longer work.
const SAVING: [Duration; 3] = [
    Duration::from_millis(200),
    Duration::from_secs(1),
    Duration::from_secs(5),
];
/// A renewal gets this long, within the two minutes it is claimed for.
const RENEWAL: Duration = Duration::from_secs(60);
/// A token whose server names no lifetime but gives a way to renew is renewed hourly.
const UNNAMED: i64 = 3600;
const AGAIN: &str = "The server no longer accepts this sign-in. Sign in again.";

/// How this installation proves which client it is at the token endpoint.
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Method {
    None,
    ClientSecretPost,
    ClientSecretBasic,
}

impl Method {
    fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::ClientSecretPost => "client_secret_post",
            Self::ClientSecretBasic => "client_secret_basic",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        [Self::None, Self::ClientSecretPost, Self::ClientSecretBasic]
            .into_iter()
            .find(|method| method.as_str() == text)
    }

    /// The first the server offers, a public client before one with a secret to keep.
    fn offered(methods: &[String]) -> Self {
        [Self::None, Self::ClientSecretPost, Self::ClientSecretBasic]
            .into_iter()
            .find(|method| methods.iter().any(|offered| offered == method.as_str()))
            .unwrap_or(Self::None)
    }
}

/// The server's `oauth` column: what renewing needs that is not secret.
#[derive(Clone, Serialize, Deserialize)]
struct Settings {
    issuer: String,
    token: String,
    client: String,
    method: Method,
    resource: String,
}

/// The server's `oauth_credential`, sealed; never logged or returned.
#[derive(Clone, Serialize, Deserialize)]
struct Sealed {
    access_token: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    refresh_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    client_secret: Option<String>,
}

struct Tokens {
    access: String,
    refresh: Option<String>,
    /// Seconds; `None` for a token that names no lifetime and has no way to renew.
    lasts: Option<i64>,
}

#[derive(Deserialize)]
struct TokenAnswer {
    access_token: String,
    token_type: String,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    expires_in: Option<i64>,
}

/// A sign-in in progress, held with the others (`subscriptions::Pending`).
#[derive(Clone)]
pub(in crate::connections) struct SignIn {
    server: Uuid,
    /// The address signed in to: tokens for it are dropped when it changed meanwhile.
    url: String,
    verifier: String,
    state: String,
    redirect: Url,
    names_issuer: bool,
    settings: Settings,
    client_secret: Option<String>,
}

/// Where a sign-in lands when the installation's address can take it.
pub fn callback(origin: &str) -> String {
    format!("{}/api/mcp-servers/callback", origin.trim_end_matches('/'))
}

/// The document that describes this installation as an OAuth client; its address is the client id.
fn document(origin: &str) -> String {
    format!(
        "{}/api/mcp-servers/client.json",
        origin.trim_end_matches('/')
    )
}

/// Authorization servers send people back to HTTPS or the person's own machine only.
fn landing(origin: Option<&str>) -> Result<Url, ConnectError> {
    let own = origin.map(callback).and_then(|url| Url::parse(&url).ok());
    let taken = own.filter(|url| {
        url.scheme() == "https" || matches!(url.host_str(), Some("127.0.0.1" | "localhost"))
    });
    match taken {
        Some(own) => Ok(own),
        None => Url::parse(LOOPBACK).map_err(|_| ConnectError::Invalid("a bad address".into())),
    }
}

/// What a registration or a client document says about this installation.
fn client(redirect: &str, method: Method) -> Value {
    let native = !redirect.starts_with("https://");
    json!({
        "client_name": "Cubebot",
        "client_uri": "https://github.com/vicotrbb/cubebot",
        "redirect_uris": [redirect],
        "grant_types": ["authorization_code", "refresh_token"],
        "response_types": ["code"],
        "token_endpoint_auth_method": method.as_str(),
        "application_type": if native { "native" } else { "web" },
    })
}

impl Connections {
    /// The client document, for an installation at a public address.
    pub fn mcp_client_document(origin: &str) -> Value {
        let mut described = client(&callback(origin), Method::None);
        described["client_id"] = document(origin).into();
        described
    }

    /// Starts signing in to an HTTP server and answers the consent page's address. Callers check
    /// that `actor` manages the server.
    #[tracing::instrument(skip_all, fields(actor = %actor, server = %server))]
    pub async fn start_mcp_sign_in(
        &self,
        actor: Uuid,
        server: Uuid,
        origin: Option<&str>,
    ) -> Result<SignInStarted, ConnectError> {
        let url = sqlx::query_scalar!("SELECT url FROM mcp_servers WHERE id = $1", server)
            .fetch_optional(&self.pool)
            .await?
            .ok_or(IdentityError::NotFound)?
            .ok_or_else(|| ConnectError::Invalid("only an HTTP server signs in".into()))?;
        let redirect = landing(origin)?;
        let server_url = self.callable(&url)?;
        let asking = async {
            let found = self.discover(&server_url).await?;
            let client = self.registered(&found, &redirect, origin).await?;
            Ok::<_, ConnectError>((found, client))
        };
        let (found, (id, method, client_secret)) = tokio::time::timeout(ASKING, asking)
            .await
            .map_err(|_| refused("The server took too long to say how to sign in; try again."))??;
        let (challenge, verifier) = PkceCodeChallenge::new_random_sha256();
        let state = CsrfToken::new_random().secret().clone();
        let consent = consent(&found, &id, &redirect, (&state, challenge.as_str()));
        let flow = SignIn {
            server,
            url,
            verifier: verifier.secret().clone(),
            state,
            redirect: redirect.clone(),
            names_issuer: found.names_issuer,
            settings: Settings {
                issuer: found.issuer,
                token: found.token.into(),
                client: id,
                method,
                resource: found.resource,
            },
            client_secret,
        };
        let sign_in = self.sign_ins.start(subscriptions::SignIn {
            actor,
            until: Instant::now() + Duration::from_secs(15 * 60),
            flow: Flow::Mcp(Box::new(flow)),
        })?;
        Ok(SignInStarted::Redirect {
            sign_in,
            url: consent.into(),
            redirect_uri: redirect.into(),
        })
    }

    /// This installation as a client of the authorization server: registered with it (RFC 7591),
    /// or named by its own document where the server takes one and registers nobody.
    async fn registered(
        &self,
        found: &Found,
        redirect: &Url,
        origin: Option<&str>,
    ) -> Result<(String, Method, Option<String>), ConnectError> {
        let Some(registration) = &found.registration else {
            let public = origin.filter(|origin| found.documents && origin.starts_with("https://"));
            return public
                .map(|origin| (document(origin), Method::None, None))
                .ok_or_else(|| {
                    refused("The server does not let Cubebot register itself. Paste a token as a header instead.")
                });
        };
        let asked = Method::offered(&found.methods);
        let request = cubebot_connectors::public_http()
            .post(registration.clone())
            .json(&client(redirect.as_str(), asked));
        let answer = answered(request).await.ok_or_else(|| {
            refused("The server refused to register Cubebot. Paste a token as a header instead.")
        })?;
        let field = |key: &str| {
            answer[key]
                .as_str()
                .filter(|text| (1..=2048).contains(&text.len()) && text.bytes().all(printable))
                .map(str::to_owned)
        };
        let id = field("client_id")
            .ok_or_else(|| refused("The server's registration named no client."))?;
        let secret = field("client_secret");
        let given = answer["token_endpoint_auth_method"].as_str();
        let method = match given {
            Some(given) => Method::parse(given).ok_or_else(|| {
                refused("The server wants a kind of client Cubebot is not. Paste a token as a header instead.")
            })?,
            None => asked,
        };
        if method != Method::None && secret.is_none() {
            return Err(refused("The server's registration gave no client secret."));
        }
        Ok((id, method, secret.filter(|_| method != Method::None)))
    }

    /// The sign-in a callback's `state` belongs to.
    pub fn mcp_sign_in_for(&self, state: &str) -> Option<Uuid> {
        self.sign_ins
            .find(|flow| matches!(flow, Flow::Mcp(flow) if flow.state == state))
    }

    /// Finishes with the address the browser landed on: trades the code for tokens and seals them
    /// to the server.
    #[tracing::instrument(skip_all, fields(actor = %actor, sign_in = %id))]
    pub async fn finish_mcp_sign_in(
        &self,
        actor: Uuid,
        id: Uuid,
        input: FinishSignIn,
    ) -> Result<McpServerSummary, ConnectError> {
        let landed = input.url.unwrap_or_default();
        let step = |pending: &mut subscriptions::SignIn| match &pending.flow {
            Flow::Mcp(flow) => advance(flow, &landed),
            _ => (false, Err(SignInError::Refused("sign_in_expired"))),
        };
        let (flow, code) = self
            .sign_ins
            .with(id, actor, step)
            .map_err(said)?
            .map_err(said)?;
        self.manages(actor, flow.server).await?;
        let form = [
            ("grant_type", "authorization_code"),
            ("code", code.as_str()),
            ("redirect_uri", flow.redirect.as_str()),
            ("code_verifier", flow.verifier.as_str()),
        ];
        let secret = flow.client_secret.as_deref();
        let tokens = self
            .tokens(&flow.settings, secret, &form)
            .await
            .map_err(|failure| said(failure.into()))?;
        let sealed = Sealed {
            access_token: tokens.access,
            refresh_token: tokens.refresh,
            client_secret: flow.client_secret,
        };
        let saved = self
            .keep(
                flow.server,
                (&flow.url, None),
                (&flow.settings, &sealed),
                tokens.lasts,
            )
            .await?;
        if !saved {
            return Err(refused(
                "The server's address changed while you signed in. Sign in again.",
            ));
        }
        Ok(self.mcp_summary(flow.server).await?)
    }

    /// A token request, naming the client and the server the token is for.
    async fn tokens(
        &self,
        settings: &Settings,
        secret: Option<&str>,
        form: &[(&str, &str)],
    ) -> Result<Tokens, Failure> {
        let url = self
            .callable(&settings.token)
            .map_err(|_| Failure::Unavailable(None))?;
        let mut form = form.to_vec();
        form.push(("resource", &settings.resource));
        let mut request = cubebot_connectors::public_http().post(url);
        match (settings.method, secret) {
            (Method::ClientSecretBasic, Some(secret)) => {
                request = request.basic_auth(escaped(&settings.client), Some(escaped(secret)));
            }
            (_, secret) => {
                form.push(("client_id", &settings.client));
                form.extend(secret.map(|secret| ("client_secret", secret)));
            }
        }
        // The server is a stranger's choice and may echo what it was sent, so its words are dropped.
        let body =
            subscriptions::posted(request, &form)
                .await
                .map_err(|failure| match failure {
                    Failure::Oauth { code, .. } => Failure::Oauth { code, detail: None },
                    other => other,
                })?;
        let answer: TokenAnswer = serde_json::from_slice(&body)
            .map_err(|_| Failure::Unavailable(Some("the token answer was malformed".into())))?;
        let valid = answer.token_type.eq_ignore_ascii_case("bearer")
            && token_valid(&answer.access_token)
            && answer.refresh_token.as_deref().is_none_or(token_valid);
        if !valid {
            return Err(Failure::Unavailable(Some(
                "the token answer was not a bearer token".into(),
            )));
        }
        let renews =
            answer.refresh_token.is_some() || form.iter().any(|(key, _)| *key == "refresh_token");
        Ok(Tokens {
            access: answer.access_token,
            refresh: answer.refresh_token,
            lasts: answer
                .expires_in
                .map(|seconds| seconds.clamp(60, 366 * 24 * 3600))
                .or(renews.then_some(UNNAMED)),
        })
    }

    /// Seals tokens to a server whose address is still `url` and, for a renewal, whose sealed
    /// tokens are still `before`; false when either changed, so a new sign-in is never undone.
    async fn keep(
        &self,
        server: Uuid,
        (url, before): (&str, Option<&[u8]>),
        (settings, sealed): (&Settings, &Sealed),
        lasts: Option<i64>,
    ) -> Result<bool, IdentityError> {
        let invalid = |error: serde_json::Error| IdentityError::Invalid(error.into());
        let context = sealing_context(&self.pool, "mcp-oauth", server).await?;
        let plain = serde_json::to_vec(sealed).map_err(invalid)?;
        let credential = self
            .credentials
            .encrypt(&plain, &context)
            .map_err(|error| IdentityError::CredentialUnavailable(Some(error.into())))?;
        let done = sqlx::query!(
            r#"
            UPDATE mcp_servers
            SET oauth = $2, oauth_credential = $3, problem = NULL, updated_at = clock_timestamp(),
                expires_at = clock_timestamp() + make_interval(secs => $4),
                refresh_after = CASE WHEN $5 THEN clock_timestamp() + make_interval(secs => $4 - LEAST(600, $4 / 2)) END
            WHERE id = $1 AND url = $6 AND ($7::bytea IS NULL OR oauth_credential = $7)
            "#,
            server,
            serde_json::to_value(settings).map_err(invalid)?,
            credential,
            lasts.map(|seconds| seconds as f64),
            sealed.refresh_token.is_some(),
            url,
            before,
        )
        .execute(&self.pool)
        .await?;
        Ok(done.rows_affected() == 1)
    }

    async fn unsealed<'e>(
        &self,
        db: impl sqlx::PgExecutor<'e>,
        server: Uuid,
        credential: &[u8],
    ) -> Result<Sealed, IdentityError> {
        let context = sealing_context(db, "mcp-oauth", server).await?;
        let plain = self
            .credentials
            .decrypt(credential, &context)
            .map_err(|error| IdentityError::CredentialUnavailable(Some(error.into())))?;
        serde_json::from_slice(&plain).map_err(|_| IdentityError::CredentialUnavailable(None))
    }

    /// The server's current access token, for a turn. Never log it.
    pub(super) async fn mcp_token<'e>(
        &self,
        db: impl sqlx::PgExecutor<'e>,
        server: Uuid,
        credential: &[u8],
    ) -> Result<String, IdentityError> {
        Ok(self.unsealed(db, server, credential).await?.access_token)
    }

    /// Starts renewing the sign-ins about to lapse. Each renewal is its own task, so a slow token
    /// server delays neither the others nor the next pass.
    pub async fn renew_mcp_due(&self) -> Result<Vec<tokio::task::JoinHandle<()>>, IdentityError> {
        let due = sqlx::query_scalar!(
            "SELECT id FROM mcp_servers WHERE refresh_after <= clock_timestamp() ORDER BY refresh_after LIMIT 64"
        )
        .fetch_all(&self.pool)
        .await?;
        let renew = |server: Uuid| {
            let connections = self.clone();
            tokio::spawn(async move {
                if let Err(error) = connections.renew_mcp(server).await {
                    tracing::warn!(?error, %server, "MCP sign-in renewal failed");
                }
            })
        };
        Ok(due.into_iter().map(renew).collect())
    }

    /// Renews one sign-in. Moving its time on claims it, so nothing is locked while the server
    /// answers and no second renewal starts meanwhile.
    #[tracing::instrument(skip_all, fields(server = %server))]
    async fn renew_mcp(&self, server: Uuid) -> Result<(), IdentityError> {
        let claimed = sqlx::query!(
            r#"
            UPDATE mcp_servers SET refresh_after = clock_timestamp() + interval '2 minutes'
            WHERE id = $1 AND refresh_after <= clock_timestamp()
            RETURNING oauth AS "oauth!", oauth_credential AS "credential!", url AS "url!"
            "#,
            server,
        )
        .fetch_optional(&self.pool)
        .await?;
        let Some(row) = claimed else {
            return Ok(());
        };
        let settings: Settings = serde_json::from_value(row.oauth)
            .map_err(|_| IdentityError::CredentialUnavailable(None))?;
        let mut sealed = self.unsealed(&self.pool, server, &row.credential).await?;
        let refresh = sealed.refresh_token.clone().unwrap_or_default();
        let form = [
            ("grant_type", "refresh_token"),
            ("refresh_token", &*refresh),
        ];
        let secret = sealed.client_secret.clone();
        let renewal = self.tokens(&settings, secret.as_deref(), &form);
        let renewed = tokio::time::timeout(RENEWAL, renewal)
            .await
            .unwrap_or(Err(Failure::Unavailable(None)));
        match renewed {
            Ok(tokens) => {
                sealed.access_token = tokens.access;
                sealed.refresh_token = tokens.refresh.or(sealed.refresh_token);
                let before = (row.url.as_str(), Some(row.credential.as_slice()));
                let keep = || self.keep(server, before, (&settings, &sealed), tokens.lasts);
                let mut saved = keep().await;
                for wait in SAVING {
                    if saved.is_ok() {
                        break;
                    }
                    tokio::time::sleep(wait).await;
                    saved = keep().await;
                }
                saved.map(|_| ())
            }
            Err(failure) => {
                self.not_renewed(server, &row.credential, &failure).await?;
                Ok(())
            }
        }
    }

    /// A refused renewal waits for a person; an unanswered one is tried again, ever less often
    /// once the token has lapsed.
    async fn not_renewed(
        &self,
        server: Uuid,
        before: &[u8],
        failure: &Failure,
    ) -> Result<(), sqlx::Error> {
        let final_word = matches!(failure, Failure::Oauth { code, .. }
            if !matches!(code.as_str(), "temporarily_unavailable" | "server_error" | "slow_down"));
        let problem = if final_word {
            AGAIN
        } else {
            "The server did not renew the sign-in. Cubebot keeps trying."
        };
        sqlx::query!(
            r#"
            UPDATE mcp_servers
            SET problem = $2, refresh_after = CASE WHEN $3 THEN clock_timestamp()
                + LEAST(interval '1 hour', GREATEST(interval '1 minute', clock_timestamp() - expires_at)) END
            WHERE id = $1 AND oauth_credential = $4
            "#,
            server,
            problem,
            !final_word,
            before,
        )
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}

/// What a client id or secret may hold (RFC 6749 appendix A), spaces included.
fn printable(byte: u8) -> bool {
    byte == b' ' || byte.is_ascii_graphic()
}

/// RFC 6749 encodes a client's id and secret before Basic authentication does.
fn escaped(text: &str) -> String {
    form_urlencoded::byte_serialize(text.as_bytes()).collect()
}

fn said(error: SignInError) -> ConnectError {
    match error {
        SignInError::Identity(error) => error.into(),
        SignInError::Refused("sign_in_expired") => refused("The sign-in expired; start again."),
        SignInError::Refused("sign_in_denied") => refused("The sign-in was declined."),
        SignInError::Refused("sign_in_mismatch") => refused(
            "The answer came from another authorization server, so it was not used. Start again.",
        ),
        SignInError::Refused(_) => refused("The server refused the sign-in."),
        SignInError::Unreachable(_) => {
            refused("The server could not be reached or its answer made no sense; try again.")
        }
    }
}

/// Takes the code from a landed address under the sign-in's lock. A mistyped or forged address
/// changes nothing; an answer from the server settles the sign-in.
fn advance(flow: &SignIn, landed: &str) -> (bool, Result<(SignIn, String), SignInError>) {
    let fields = match returned(landed, &flow.redirect, &flow.state) {
        Ok(fields) => fields,
        Err(error) => return (false, Err(error)),
    };
    (true, issued(flow, &fields).map(|code| (flow.clone(), code)))
}

/// The code, once the answer is shown to come from the authorization server asked (RFC 9207):
/// nothing else in an answer from another one is read, its errors included.
fn issued(flow: &SignIn, fields: &HashMap<String, String>) -> Result<String, SignInError> {
    let from = fields.get("iss");
    if from.map_or(flow.names_issuer, |from| *from != flow.settings.issuer) {
        return Err(SignInError::Refused("sign_in_mismatch"));
    }
    if fields.contains_key("error") {
        return Err(SignInError::Refused("sign_in_denied"));
    }
    code(fields)
}

fn consent(found: &Found, client: &str, redirect: &Url, (state, challenge): (&str, &str)) -> Url {
    let mut consent = found.authorization.clone();
    consent
        .query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("client_id", client)
        .append_pair("redirect_uri", redirect.as_str())
        .append_pair("state", state)
        .append_pair("code_challenge", challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("resource", &found.resource)
        .extend_pairs(found.scope.iter().map(|scope| ("scope", scope)));
    consent
}
