//! `_cubebot/fetch` (docs/adr/identity.md#apps-send-vault-secrets-through-the-runtime): an app's
//! HTTPS request that carries vault secrets. This process swaps each `{{vault:name}}` in, sends
//! the request and strikes the secrets from the answer, so the tool user never holds one.
use super::{
    Apps,
    server::{Body, json, refusal, viewer},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use cubebot_protocol::{apps::AppSpec, runtime::AppSecrets};
use http_body_util::{BodyExt, Limited};
use hyper::{
    Method, Request, Response, StatusCode,
    body::Incoming,
    header::{CONTENT_ENCODING, CONTENT_TYPE, HOST},
};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde_json::{Value, json as value};
use std::{collections::BTreeMap, time::Duration};

const REQUEST_LIMIT: usize = 1024 * 1024;
const ANSWER_LIMIT: usize = 8 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(60);
const OPEN: &str = "{{vault:";
const CLOSE: &str = "}}";
const STRUCK: &[u8] = b"[redacted]";
/// The client writes the first two itself. A compressed or partial answer would carry an echoed
/// secret past the strike.
const WITHHELD: [&str; 4] = ["host", "content-length", "accept-encoding", "range"];

/// A name and its secret.
type Secrets = [(String, String)];

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Fetch {
    url: String,
    #[serde(default)]
    method: Option<String>,
    #[serde(default)]
    headers: BTreeMap<String, String>,
    #[serde(default)]
    body: Option<String>,
}

impl Fetch {
    /// Every secret the request names, once.
    fn names(&self) -> Vec<String> {
        let mut found: Vec<String> = Vec::new();
        let texts = [&self.url]
            .into_iter()
            .chain(self.headers.values())
            .chain(&self.body);
        for text in texts {
            let mut rest = text.as_str();
            while let Some((name, after)) = rest
                .split_once(OPEN)
                .and_then(|(_, after)| after.split_once(CLOSE))
            {
                if !found.iter().any(|known| known == name) {
                    found.push(name.to_owned());
                }
                rest = after;
            }
        }
        found
    }
}

/// A redirect would carry the secret to a host nobody allowed, so the app gets the 3xx itself.
pub(super) fn client() -> Option<reqwest::Client> {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(TIMEOUT)
        .build()
        .ok()
}

/// In an address the secret is percent-encoded, so it can never add a host, a path or a parameter.
fn filled(text: &str, secrets: &Secrets, address: bool) -> String {
    secrets
        .iter()
        .fold(text.to_owned(), |text, (name, secret)| {
            let encoded = utf8_percent_encode(secret, NON_ALPHANUMERIC).to_string();
            let secret = if address { &encoded } else { secret };
            text.replace(&format!("{OPEN}{name}{CLOSE}"), secret)
        })
}

fn target(url: &str) -> Result<reqwest::Url, &'static str> {
    let url = reqwest::Url::parse(url).map_err(|_| "url is not a valid address")?;
    let secure = url.scheme() == "https" || (cfg!(test) && url.scheme() == "http");
    if !secure || url.host_str().is_none() {
        return Err("a request that carries a vault secret goes to an https address");
    }
    Ok(url)
}

/// Longest first: a short secret the agent saved itself must not break up a longer one's match.
fn struck(bytes: &[u8], secrets: &Secrets) -> Vec<u8> {
    let mut out = bytes.to_vec();
    let mut longest: Vec<_> = secrets.iter().collect();
    longest.sort_by_key(|(_, secret)| std::cmp::Reverse(secret.len()));
    for (_, secret) in longest {
        let encoded = utf8_percent_encode(secret, NON_ALPHANUMERIC).to_string();
        for form in [secret.as_bytes(), encoded.as_bytes()] {
            out = replaced(&out, form);
        }
    }
    out
}

fn replaced(bytes: &[u8], needle: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if !needle.is_empty() && bytes[at..].starts_with(needle) {
            out.extend_from_slice(STRUCK);
            at += needle.len();
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    out
}

pub(super) async fn fetch(
    apps: &Apps,
    spec: &AppSpec,
    request: Request<Incoming>,
) -> Response<Body> {
    if request.method() != Method::POST {
        return refusal(StatusCode::METHOD_NOT_ALLOWED, "fetches are POST requests");
    }
    // A page open in the agent's browser must not spend a secret at its site. Under its own name
    // it can post only plain text unasked, since JSON needs a preflight this server never grants;
    // rebound to this address it still names itself in Host. The orchestrator sends localhost.
    let host = request.headers().get(HOST);
    let host = host.and_then(|host| host.to_str().ok()).unwrap_or_default();
    if !matches!(host.split(':').next(), Some("localhost" | "127.0.0.1")) {
        return refusal(StatusCode::FORBIDDEN, "fetches come from this machine");
    }
    let kind = request.headers().get(CONTENT_TYPE);
    let kind = kind.and_then(|kind| kind.to_str().ok()).unwrap_or_default();
    if !kind
        .trim_start()
        .to_ascii_lowercase()
        .starts_with("application/json")
    {
        return refusal(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "send the request with content-type application/json",
        );
    }
    let viewer = viewer(&request);
    let Ok(body) = Limited::new(request.into_body(), REQUEST_LIMIT)
        .collect()
        .await
    else {
        return refusal(StatusCode::BAD_REQUEST, "the request must be at most 1 MiB");
    };
    let Ok(fetch) = serde_json::from_slice::<Fetch>(&body.to_bytes()) else {
        return refusal(
            StatusCode::BAD_REQUEST,
            "the request must be { url, method, headers, body }",
        );
    };
    match brokered(apps, spec, &fetch, viewer).await {
        Ok(answer) => json(StatusCode::OK, answer),
        Err(reason) => refusal(StatusCode::OK, &reason),
    }
}

async fn brokered(
    apps: &Apps,
    spec: &AppSpec,
    fetch: &Fetch,
    viewer: Option<uuid::Uuid>,
) -> Result<Value, String> {
    let names = fetch.names();
    if names.is_empty() {
        return Err("name a vault secret as {{vault:name}} in the url, a header or the body; a request without one does not need this".into());
    }
    // The host is read with every secret blanked, so a secret can never choose where it goes.
    let blank: Vec<_> = names
        .iter()
        .map(|name| (name.clone(), "x".into()))
        .collect();
    let host = target(&filled(&fetch.url, &blank, true))?
        .host_str()
        .unwrap_or_default()
        .to_owned();
    let client = apps.client.as_ref().ok_or("no orchestrator to ask")?;
    let http = apps
        .http
        .as_ref()
        .ok_or("this agent cannot send requests")?;
    let ask = AppSecrets {
        app: spec.slug.clone(),
        host: host.clone(),
        names: names.clone(),
        viewer,
    };
    let released = client
        .app_secrets(&ask)
        .await
        .map_err(|_| "the orchestrator could not be reached")??;
    let secrets: Vec<_> = names.into_iter().zip(released).collect();
    carry(http, fetch, &host, &secrets).await
}

async fn carry(
    http: &reqwest::Client,
    fetch: &Fetch,
    host: &str,
    secrets: &Secrets,
) -> Result<Value, String> {
    let url = target(&filled(&fetch.url, secrets, true))?;
    if url.host_str() != Some(host) {
        return Err("a vault secret cannot be part of the address's host".into());
    }
    let method = fetch
        .method
        .as_deref()
        .unwrap_or("GET")
        .to_ascii_uppercase();
    let method = reqwest::Method::from_bytes(method.as_bytes())
        .map_err(|_| "method is not an HTTP method")?;
    let mut request = http.request(method, url);
    for (name, value) in &fetch.headers {
        if !WITHHELD.iter().any(|held| name.eq_ignore_ascii_case(held)) {
            request = request.header(name, filled(value, secrets, false));
        }
    }
    if let Some(body) = &fetch.body {
        request = request.body(filled(body, secrets, false));
    }
    // The error's own text can hold the address, and with it a secret.
    let response = request.send().await.map_err(|error| match () {
        () if error.is_timeout() => "the host did not answer in time",
        () if error.is_builder() => "a header or the address is not valid",
        () => "the host could not be reached",
    })?;
    answered(response, secrets).await
}

async fn answered(mut response: reqwest::Response, secrets: &Secrets) -> Result<Value, String> {
    let encoded = response.headers().get(CONTENT_ENCODING);
    if encoded.is_some_and(|encoding| encoding != "identity") {
        return Err("the host answered compressed, which cannot be checked for the secret".into());
    }
    let status = response.status().as_u16();
    let headers: serde_json::Map<String, Value> = response
        .headers()
        .iter()
        .filter_map(|(name, text)| {
            let text = String::from_utf8(struck(text.as_bytes(), secrets)).ok()?;
            Some((name.as_str().to_owned(), Value::String(text)))
        })
        .collect();
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "the answer was cut off")?
    {
        if body.len() + chunk.len() > ANSWER_LIMIT {
            return Err("the answer is larger than 8 MiB".into());
        }
        body.extend_from_slice(&chunk);
    }
    Ok(match String::from_utf8(struck(&body, secrets)) {
        Ok(text) => value!({"ok": true, "status": status, "headers": headers, "body": text}),
        Err(binary) => {
            let base64 = STANDARD.encode(binary.as_bytes());
            value!({"ok": true, "status": status, "headers": headers, "base64": base64})
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Router, http::HeaderMap, routing::any};

    fn fetch(request: Value) -> Fetch {
        serde_json::from_value(request).unwrap()
    }

    fn secrets() -> Vec<(String, String)> {
        vec![("stripe".into(), "sk_live/9+z=".into())]
    }

    #[test]
    fn names_are_found_once_wherever_they_appear() {
        let request = fetch(value!({
            "url": "https://api.stripe.com/v1?key={{vault:query key}}",
            "headers": {"authorization": "Bearer {{vault:stripe}}", "x-again": "{{vault:stripe}}"},
            "body": "{\"token\":\"{{vault:body}}\",\"open\":\"{{vault:never closed\"}",
        }));
        assert_eq!(request.names(), ["query key", "stripe", "body"]);
        assert!(
            fetch(value!({"url": "https://api.stripe.com/"}))
                .names()
                .is_empty()
        );
    }

    #[test]
    fn a_secret_never_chooses_the_host() {
        let blank = vec![("stripe".to_owned(), "x".to_owned())];
        let host = |url: &str| {
            let url = target(&filled(url, &blank, true)).ok()?;
            url.host_str().map(str::to_owned)
        };
        assert_eq!(host("https://{{vault:stripe}}/"), Some("x".into()));
        assert_eq!(
            host("https://api.stripe.com@{{vault:stripe}}/"),
            Some("x".into())
        );
        assert_eq!(host("file:///etc/passwd?{{vault:stripe}}"), None);
        let address = "https://api.stripe.com/?k={{vault:stripe}}";
        assert_eq!(host(address), Some("api.stripe.com".into()));
        assert_eq!(
            filled(address, &secrets(), true),
            "https://api.stripe.com/?k=sk%5Flive%2F9%2Bz%3D"
        );
        assert_eq!(
            filled("Bearer {{vault:stripe}}", &secrets(), false),
            "Bearer sk_live/9+z="
        );
    }

    #[test]
    fn secrets_are_struck_plain_and_encoded() {
        let echoed = b"key sk_live/9+z= and sk%5Flive%2F9%2Bz%3D\xff";
        assert_eq!(
            struck(echoed, &secrets()),
            b"key [redacted] and [redacted]\xff"
        );
        // A one-letter secret named first would otherwise cut the long one into unstruck pieces.
        let mut both = vec![("mine".to_owned(), "l".to_owned())];
        both.extend(secrets());
        assert_eq!(struck(b"sk_live/9+z=", &both), b"[redacted]");
    }

    #[tokio::test]
    async fn the_request_carries_the_secret_and_the_answer_does_not() {
        let echo = |headers: HeaderMap, uri: axum::http::Uri, body: String| async move {
            let auth = headers["authorization"].to_str().unwrap().to_owned();
            ([("x-echo", auth.clone())], format!("{auth} {uri} {body}"))
        };
        let moved = || async { axum::response::Redirect::temporary("http://elsewhere.test/") };
        let router = Router::new()
            .route("/echo", any(echo))
            .route("/moved", any(moved));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move { axum::serve(listener, router).await });

        let request = fetch(value!({
            "url": format!("http://127.0.0.1:{port}/echo?k={{{{vault:stripe}}}}"),
            "method": "post",
            "headers": {"Authorization": "Bearer {{vault:stripe}}", "Host": "evil.test", "Accept-Encoding": "gzip", "Range": "bytes=0-9"},
            "body": "token={{vault:stripe}}",
        }));
        let answer = carry(&client().unwrap(), &request, "127.0.0.1", &secrets())
            .await
            .unwrap();
        assert_eq!(answer["status"], 200);
        assert_eq!(answer["headers"]["x-echo"], "Bearer [redacted]");
        assert_eq!(
            answer["body"],
            "Bearer [redacted] /echo?k=[redacted] token=[redacted]"
        );

        let basic = fetch(
            value!({"url": format!("http://ada:{{{{vault:stripe}}}}@127.0.0.1:{port}/echo")}),
        );
        let answer = carry(&client().unwrap(), &basic, "127.0.0.1", &secrets())
            .await
            .unwrap();
        let sent = STANDARD.encode("ada:sk_live/9+z=");
        assert_eq!(answer["headers"]["x-echo"], format!("Basic {sent}"));

        let moved =
            fetch(value!({"url": format!("http://127.0.0.1:{port}/moved?k={{{{vault:stripe}}}}")}));
        let answer = carry(&client().unwrap(), &moved, "127.0.0.1", &secrets())
            .await
            .unwrap();
        assert_eq!(answer["status"], 307);

        let wrong = carry(&client().unwrap(), &request, "api.stripe.com", &secrets()).await;
        assert!(wrong.unwrap_err().contains("host"));
    }
}
