//! What a call gets: the connection's settings, its short-lived credential and an HTTP client
//! whose failures never carry a URL, which can hold a token or a search.
use crate::Error;
use base64::Engine;
use reqwest::{Method, RequestBuilder, Response, StatusCode, Url};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    sync::{Arc, LazyLock},
    time::Duration,
};

/// A tool result holding this key is a file: the agent saves it in its workspace and answers
/// with the path, so the model never reads raw bytes.
pub const FILE: &str = "$file";
/// A tool input property naming a workspace file to upload. The agent replaces the path with an
/// [`Attachment`] holding its bytes, read as the tool user, so a call reaches only what `bash` can.
pub const ATTACH: &str = "workspace_file";
/// The most a JSON answer, a download or an upload may hold.
pub const LARGEST: usize = 25 * 1024 * 1024;
const RETRIES: u32 = 2;
const LONGEST_WAIT: Duration = Duration::from_secs(10);

/// A workspace file the agent attached under [`ATTACH`].
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Attachment {
    /// The file's name, without its folder.
    pub name: String,
    base64: String,
}

impl Attachment {
    pub fn new(name: &str, bytes: &[u8]) -> Self {
        Self {
            name: name.into(),
            base64: base64::engine::general_purpose::STANDARD.encode(bytes),
        }
    }

    pub fn bytes(&self) -> Result<Vec<u8>, Error> {
        base64::engine::general_purpose::STANDARD
            .decode(&self.base64)
            .map_err(|_| Error::Invalid(format!("{ATTACH} must be a path in the workspace")))
    }
}

/// One connection's credential as an agent holds it; never logged, journaled or shown to the model.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Credential {
    /// An OAuth access token or a minted installation token, sent as a bearer token.
    Token { token: String },
    /// Pasted secrets by field key, such as `token` or `password`.
    Fields { fields: BTreeMap<String, String> },
}

impl std::fmt::Debug for Credential {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Credential { .. }")
    }
}

impl Credential {
    /// Strikes every secret from `text`, so even a vendor echoing one cannot leak it to the model.
    pub fn redact(&self, text: &str) -> String {
        let secrets: Vec<&str> = match self {
            Self::Token { token } => vec![token],
            Self::Fields { fields } => fields.values().map(String::as_str).collect(),
        };
        // Short values such as a port would strike ordinary text; secrets are longer.
        secrets
            .into_iter()
            .filter(|secret| secret.len() >= 6)
            .fold(text.to_owned(), |text, secret| {
                text.replace(secret, "[credential]")
            })
    }
}

pub struct Context {
    config: Value,
    credential: Credential,
    http: reqwest::Client,
    /// Tests send every vendor URL here, with the vendor's host as the first path segment.
    origin: Option<Url>,
    public: bool,
}

fn builder(public: bool) -> reqwest::ClientBuilder {
    let builder = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(60))
        .user_agent(concat!("cubebot/", env!("CARGO_PKG_VERSION")));
    if public {
        builder.dns_resolver(Arc::new(PublicOnly))
    } else {
        builder
    }
}

// Without a usable TLS stack nothing can be reached; each call reports that.
static HTTP: LazyLock<reqwest::Client> =
    LazyLock::new(|| builder(false).build().unwrap_or_default());
static PUBLIC_HTTP: LazyLock<reqwest::Client> =
    LazyLock::new(|| builder(true).build().unwrap_or_default());

const PRIVATE: &str =
    "that address is private; only a connection shared with everyone may reach it";

/// A client for an address a person chose, such as their MCP server's sign-in: names that resolve
/// to a private address are refused, and redirects are not followed. Names only: check a literal
/// address with [`private_literal`].
pub fn public_http() -> reqwest::Client {
    PUBLIC_HTTP.clone()
}

/// The URL names a private address literally, which no resolver sees.
pub fn private_literal(url: &Url) -> bool {
    url.host_str()
        .map(|host| host.trim_start_matches('[').trim_end_matches(']'))
        .and_then(|host| host.parse::<IpAddr>().ok())
        .is_some_and(|ip| !public(ip))
}

fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => public_v4(v4),
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or_else(|| public_v6(v6), public_v4),
    }
}

fn public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    let reserved = a == 0
        || a >= 240
        || (a == 100 && (64..128).contains(&b))
        || (a == 198 && (18..20).contains(&b))
        || (a, b, c) == (192, 0, 0);
    !(reserved
        || ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_documentation()
        || ip.is_multicast())
}

fn public_v6(ip: Ipv6Addr) -> bool {
    // NAT64, 6to4, Teredo and the old IPv4-compatible form carry an IPv4 address that a gateway
    // would reach; fec0::/10 is the old site-local range.
    let carries_v4 = matches!(
        ip.segments(),
        [0x64, 0xff9b, ..]
            | [0x2002, ..]
            | [0x2001, 0, ..]
            | [0xfec0..=0xfeff, ..]
            | [0, 0, 0, 0, 0, 0, ..]
    );
    !(carries_v4
        || ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        || ip.is_unique_local()
        || ip.is_unicast_link_local())
}

struct PublicOnly;

impl reqwest::dns::Resolve for PublicOnly {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        Box::pin(async move {
            let found = resolve(name.as_str(), 0, true).await?;
            Ok(Box::new(found.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

async fn resolve(host: &str, port: u16, public_only: bool) -> Result<Vec<SocketAddr>, Error> {
    let found: Vec<SocketAddr> = tokio::net::lookup_host((host, port))
        .await
        .map_err(|_| Error::Unavailable(format!("{host} could not be found")))?
        .collect();
    if found.is_empty() {
        return Err(Error::Unavailable(format!("{host} could not be found")));
    }
    if public_only && found.iter().any(|addr| !public(addr.ip())) {
        return Err(Error::Invalid(PRIVATE.into()));
    }
    Ok(found)
}

impl Context {
    pub fn new(config: Value, credential: Credential) -> Self {
        Self {
            config,
            credential,
            http: HTTP.clone(),
            origin: None,
            public: false,
        }
    }

    pub fn public_only(mut self) -> Self {
        self.http = PUBLIC_HTTP.clone();
        self.public = true;
        self
    }

    pub async fn addresses(&self, host: &str, port: u16) -> Result<Vec<SocketAddr>, Error> {
        resolve(host, port, self.public).await
    }

    pub async fn reachable(&self, host: &str) -> Result<(), Error> {
        if self.public {
            resolve(host, 0, true).await?;
        }
        Ok(())
    }

    /// Sends vendor URLs to a loopback fixture server instead; addresses already on loopback,
    /// such as a CalDAV server in a test, are left alone.
    pub fn with_origin(mut self, origin: &str) -> Self {
        let origin = Url::parse(origin)
            .ok()
            .filter(|url| url.host_str() == Some("127.0.0.1"));
        assert!(origin.is_some(), "a loopback origin");
        self.origin = origin;
        self
    }

    /// The same call, but trusting only the server certificate whose SHA-256 fingerprint is
    /// `fingerprint` (hex, colons allowed): for a server with a self-signed certificate, such as
    /// Proxmox's, without trusting every certificate.
    pub fn pinned(&self, fingerprint: &str) -> Result<Self, Error> {
        let pin = pin::parse(fingerprint).ok_or_else(|| {
            Error::Invalid("the certificate fingerprint is not 64 hexadecimal digits".into())
        })?;
        let http = builder(self.public)
            .use_preconfigured_tls(pin::config(pin))
            .build()
            .map_err(|_| Error::Unavailable("no TLS client could be made".into()))?;
        Ok(Self {
            config: self.config.clone(),
            credential: self.credential.clone(),
            http,
            origin: self.origin.clone(),
            public: self.public,
        })
    }

    pub fn config(&self) -> &Value {
        &self.config
    }

    /// A non-empty text setting.
    pub fn setting(&self, key: &str) -> Option<&str> {
        self.config[key]
            .as_str()
            .filter(|value| !value.trim().is_empty())
    }

    pub(crate) fn server(&self) -> Result<&str, Error> {
        self.setting("url")
            .map(|url| url.trim_end_matches('/'))
            .ok_or_else(|| Error::Invalid("the connection has no server address".into()))
    }

    pub fn credential(&self) -> &Credential {
        &self.credential
    }

    pub fn token(&self) -> Result<&str, Error> {
        match &self.credential {
            Credential::Token { token } => Ok(token),
            Credential::Fields { fields } => fields
                .get("token")
                .map(String::as_str)
                .ok_or(Error::Unauthorized),
        }
    }

    pub fn secret(&self, key: &str) -> Result<&str, Error> {
        match &self.credential {
            Credential::Fields { fields } => fields.get(key).map(String::as_str),
            Credential::Token { .. } => None,
        }
        .ok_or(Error::Unauthorized)
    }

    pub fn url(&self, url: &str) -> Result<Url, Error> {
        let parsed = Url::parse(url).map_err(|_| Error::Invalid("not a valid address".into()))?;
        if self.public && private_literal(&parsed) {
            return Err(Error::Invalid(PRIVATE.into()));
        }
        let Some(origin) = self.origin.as_ref() else {
            return Ok(parsed);
        };
        if parsed.host_str() == Some("127.0.0.1") {
            return Ok(parsed);
        }
        let mut rerooted = origin.clone();
        let host = parsed.host_str().unwrap_or_default();
        rerooted.set_path(&format!("/{host}{}", parsed.path()));
        rerooted.set_query(parsed.query());
        Ok(rerooted)
    }

    /// A request to `url`, with the bearer token when the credential is one.
    pub fn request(&self, method: Method, url: &str) -> Result<RequestBuilder, Error> {
        let request = self.http.request(method, self.url(url)?);
        Ok(match &self.credential {
            Credential::Token { token } => request.bearer_auth(token),
            Credential::Fields { .. } => request,
        })
    }

    pub fn get(&self, url: &str) -> Result<RequestBuilder, Error> {
        self.request(Method::GET, url)
    }

    pub fn post(&self, url: &str) -> Result<RequestBuilder, Error> {
        self.request(Method::POST, url)
    }

    /// Sends, waiting out short rate limits, and maps a refusal to an [`Error`].
    pub async fn send(&self, request: RequestBuilder) -> Result<Response, Error> {
        let (response, reading) = self.answer(request).await?;
        refused(response, reading).await
    }

    /// [`Context::send`] for a write made conditional on what was read: a 412 is `changed`.
    pub(crate) async fn send_unchanged(
        &self,
        request: RequestBuilder,
        changed: &str,
    ) -> Result<Response, Error> {
        let (response, reading) = self.answer(request).await?;
        if response.status() == StatusCode::PRECONDITION_FAILED {
            return Err(Error::Invalid(changed.into()));
        }
        refused(response, reading).await
    }

    /// The answer after waiting out short rate limits, and whether the request was a read.
    async fn answer(&self, request: RequestBuilder) -> Result<(Response, bool), Error> {
        let request = request
            .build()
            .map_err(|_| Error::Invalid("the request could not be built".into()))?;
        let reading = request.method() == Method::GET;
        let mut current = request;
        for attempt in 0.. {
            let retry = current.try_clone().filter(|_| attempt < RETRIES);
            let response = self
                .http
                .execute(current)
                .await
                .map_err(|error| failed(&error, reading))?;
            match (retry, wait(&response)) {
                (Some(next), Some(delay)) => {
                    tokio::time::sleep(delay).await;
                    current = next;
                }
                _ => return Ok((response, reading)),
            }
        }
        unreachable!("the attempts are unbounded until one returns")
    }

    /// The JSON answer; an empty body is `null`.
    pub async fn json(&self, request: RequestBuilder) -> Result<Value, Error> {
        let (body, _) = self.bytes(request).await?;
        if body.is_empty() {
            return Ok(Value::Null);
        }
        serde_json::from_slice(&body)
            .map_err(|_| Error::Unavailable("the answer was not valid JSON".into()))
    }

    /// The raw answer and its content type, bounded.
    pub async fn bytes(&self, request: RequestBuilder) -> Result<(Vec<u8>, Option<String>), Error> {
        let mut response = self.send(request).await?;
        let kind = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|kind| kind.to_str().ok())
            .map(str::to_owned);
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| Error::Uncertain)? {
            if body.len() + chunk.len() > LARGEST {
                return Err(Error::Rejected("the answer is larger than 25 MiB".into()));
            }
            body.extend_from_slice(&chunk);
        }
        Ok((body, kind))
    }
}

/// Typed tool input; the message names what is wrong for the model to correct.
pub fn input<T: DeserializeOwned>(value: Value) -> Result<T, Error> {
    serde_json::from_value(value).map_err(|error| Error::Invalid(error.to_string()))
}

/// A file as a tool result; see [`FILE`].
pub fn file(name: &str, content_type: Option<&str>, bytes: &[u8]) -> Value {
    let data = base64::engine::general_purpose::STANDARD.encode(bytes);
    json!({FILE: {"name": name, "content_type": content_type, "base64": data}})
}

/// A request that failed without an answer. One that was never sent did nothing; a read did
/// nothing either way; anything else may have taken effect.
fn failed(error: &reqwest::Error, reading: bool) -> Error {
    if error.is_connect() || error.is_builder() || reading {
        let what = if error.is_timeout() {
            "timed out"
        } else {
            "could not connect"
        };
        return Error::Unavailable(what.into());
    }
    Error::Uncertain
}

/// How long a rate limit or brief outage asks to wait, when short enough to wait here.
fn wait(response: &Response) -> Option<Duration> {
    if !matches!(
        response.status(),
        StatusCode::TOO_MANY_REQUESTS | StatusCode::SERVICE_UNAVAILABLE
    ) {
        return None;
    }
    let seconds = response
        .headers()
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(1);
    Some(Duration::from_secs(seconds)).filter(|delay| *delay <= LONGEST_WAIT)
}

async fn refused(response: Response, reading: bool) -> Result<Response, Error> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    let message = message(&response.bytes().await.unwrap_or_default());
    Err(match status {
        StatusCode::UNAUTHORIZED => Error::Unauthorized,
        StatusCode::FORBIDDEN => Error::Forbidden(message),
        StatusCode::NOT_FOUND | StatusCode::GONE => Error::NotFound(message),
        StatusCode::TOO_MANY_REQUESTS => Error::Unavailable(format!("rate limited: {message}")),
        StatusCode::GATEWAY_TIMEOUT if !reading => Error::Uncertain,
        status if status.is_server_error() => Error::Unavailable(message),
        _ => Error::Rejected(message),
    })
}

/// The vendor's own words from an error body, bounded and on one line.
fn message(body: &[u8]) -> String {
    let parsed: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    let candidates = [
        &parsed["error"]["message"],
        &parsed["message"],
        &parsed["error_description"],
        &parsed["description"],
        // Django REST framework's, such as Readwise's.
        &parsed["detail"],
        // Gotify's, whose `error` is only the status's name.
        &parsed["errorDescription"],
        &parsed["error"],
        // GraphQL and Atlassian error bodies.
        &parsed["errors"][0]["message"],
        &parsed["errorMessages"][0],
        // Pushover's.
        &parsed["errors"][0],
    ];
    let text = candidates
        .into_iter()
        .find_map(Value::as_str)
        .map(str::to_owned)
        .unwrap_or_else(|| String::from_utf8_lossy(&body[..body.len().min(300)]).into_owned());
    let mut text: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(300)
        .collect();
    if text.trim().is_empty() {
        text = "no reason given".into();
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Exchange, Fixture};

    fn token() -> Credential {
        Credential::Token {
            token: "secret-token".into(),
        }
    }

    #[test]
    fn redaction_strikes_every_secret_but_not_short_values() {
        let fields = Credential::Fields {
            fields: [
                ("password".into(), "hunter22".into()),
                ("pin".into(), "42".into()),
            ]
            .into(),
        };
        assert_eq!(
            fields.redact("pw hunter22 pin 42"),
            "pw [credential] pin 42"
        );
        assert_eq!(token().redact("Bearer secret-token"), "Bearer [credential]");
        assert_eq!(format!("{:?}", token()), "Credential { .. }");
    }

    #[test]
    fn an_attachment_carries_its_bytes_and_a_bare_path_is_refused() {
        let attached = serde_json::to_value(Attachment::new("a.pdf", b"%PDF")).unwrap();
        let read: Attachment = input(attached).unwrap();
        assert_eq!(
            (read.name.as_str(), read.bytes().unwrap()),
            ("a.pdf", b"%PDF".to_vec())
        );
        assert!(input::<Attachment>(json!("notes/a.pdf")).is_err());
    }

    #[test]
    fn tests_reroot_vendor_urls_but_not_loopback_ones() {
        let cx = Context::new(json!({}), token()).with_origin("http://127.0.0.1:9/");
        let url = cx.url("https://api.example.com/v1/items?q=a").unwrap();
        assert_eq!(
            url.as_str(),
            "http://127.0.0.1:9/api.example.com/v1/items?q=a"
        );
        let local = cx.url("http://127.0.0.1:5232/dav/").unwrap();
        assert_eq!(local.as_str(), "http://127.0.0.1:5232/dav/");
    }

    #[tokio::test]
    async fn a_public_only_call_refuses_private_addresses_typed_or_resolved() {
        let cx = Context::new(json!({}), token()).public_only();
        for url in [
            "http://169.254.169.254/latest/meta-data/",
            "http://10.0.0.1/",
            "http://[::1]/",
            "http://[::ffff:192.168.1.1]/",
            "http://100.64.0.1/",
            "http://[64:ff9b::a00:1]/",
            "http://[2002:a00:1::]/",
            "http://[::10.0.0.1]/",
            "http://[2001:0:a00:1::]/",
            "http://[fec0::1]/",
            "http://198.18.0.1/",
            "http://192.0.0.1/",
        ] {
            assert_eq!(cx.url(url), Err(Error::Invalid(PRIVATE.into())), "{url}");
        }
        assert!(cx.url("https://1.1.1.1/").is_ok());
        assert_eq!(
            cx.addresses("localhost", 80).await,
            Err(Error::Invalid(PRIVATE.into()))
        );
        assert_eq!(
            cx.reachable("localhost").await,
            Err(Error::Invalid(PRIVATE.into()))
        );
        let localhost = cx.get("http://localhost:9/").unwrap();
        assert!(matches!(
            cx.json(localhost).await,
            Err(Error::Unavailable(_))
        ));
        let open = Context::new(json!({}), token());
        assert!(open.addresses("localhost", 80).await.is_ok());
        assert!(open.reachable("no-such-host.invalid").await.is_ok());
    }

    #[tokio::test]
    async fn refusals_map_to_errors_with_the_vendors_words_and_a_short_rate_limit_is_waited_out() {
        let fixture = Fixture::start(vec![
            Exchange::new(
                "GET",
                "/api.example.com/a",
                401,
                json!({"message": "bad token"}),
            ),
            Exchange::new(
                "GET",
                "/api.example.com/b",
                404,
                json!({"error": {"message": "no such item"}}),
            ),
            Exchange::new("GET", "/api.example.com/c", 429, json!({})).header("retry-after", "0"),
            Exchange::new("GET", "/api.example.com/c", 200, json!({"ok": true})),
            Exchange::new(
                "POST",
                "/api.example.com/d",
                422,
                json!({"error_description": "line\nbreak"}),
            ),
        ])
        .await;
        let cx = Context::new(json!({}), token()).with_origin(&fixture.origin());
        let get = |path: &str| cx.get(&format!("https://api.example.com/{path}")).unwrap();
        assert_eq!(cx.json(get("a")).await, Err(Error::Unauthorized));
        assert_eq!(
            cx.json(get("b")).await,
            Err(Error::NotFound("no such item".into()))
        );
        assert_eq!(cx.json(get("c")).await, Ok(json!({"ok": true})));
        let post = cx.post("https://api.example.com/d").unwrap();
        assert_eq!(
            cx.json(post).await,
            Err(Error::Rejected("line break".into()))
        );
        let seen = fixture.finish().await;
        assert_eq!(seen[0].header("authorization"), Some("Bearer secret-token"));
    }

    #[tokio::test]
    async fn a_write_that_got_no_answer_is_uncertain_but_an_unreachable_one_did_nothing() {
        let cx = Context::new(json!({}), token());
        let unreachable = cx.post("http://127.0.0.1:9/never").unwrap();
        assert!(matches!(
            cx.json(unreachable).await,
            Err(Error::Unavailable(_))
        ));
        let fixture = Fixture::silent().await;
        let cx = Context::new(json!({}), token());
        let request = cx
            .post(&format!("{}hang", fixture.origin()))
            .unwrap()
            .timeout(Duration::from_millis(200));
        assert_eq!(cx.json(request).await, Err(Error::Uncertain));
    }
}

/// Trust in one certificate by its SHA-256 fingerprint, instead of in certificate authorities.
mod pin {
    use rustls::{
        DigitallySignedStruct, SignatureScheme,
        client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
        crypto::{self, CryptoProvider},
        pki_types::{CertificateDer, ServerName, UnixTime},
    };
    use sha2::{Digest, Sha256};
    use std::sync::Arc;

    pub(super) fn parse(text: &str) -> Option<[u8; 32]> {
        let hex: String = text
            .chars()
            .filter(|c| *c != ':' && !c.is_whitespace())
            .collect();
        let mut pin = [0; 32];
        if hex.len() != 64 {
            return None;
        }
        for (at, byte) in pin.iter_mut().enumerate() {
            *byte = u8::from_str_radix(hex.get(at * 2..at * 2 + 2)?, 16).ok()?;
        }
        Some(pin)
    }

    pub(super) fn config(pin: [u8; 32]) -> rustls::ClientConfig {
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        rustls::ClientConfig::builder_with_provider(provider.clone())
            .with_safe_default_protocol_versions()
            .expect("ring supports the default protocol versions")
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(Pinned { pin, provider }))
            .with_no_client_auth()
    }

    #[derive(Debug)]
    struct Pinned {
        pin: [u8; 32],
        provider: Arc<CryptoProvider>,
    }

    impl ServerCertVerifier for Pinned {
        fn verify_server_cert(
            &self,
            end_entity: &CertificateDer<'_>,
            _intermediates: &[CertificateDer<'_>],
            _server_name: &ServerName<'_>,
            _ocsp_response: &[u8],
            _now: UnixTime,
        ) -> Result<ServerCertVerified, rustls::Error> {
            // The pin names the exact certificate, so its name and dates add nothing.
            match Sha256::digest(end_entity.as_ref()).as_slice() == self.pin {
                true => Ok(ServerCertVerified::assertion()),
                false => Err(rustls::Error::General(
                    "the server's certificate does not match the pinned fingerprint".into(),
                )),
            }
        }

        fn verify_tls12_signature(
            &self,
            message: &[u8],
            cert: &CertificateDer<'_>,
            dss: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, rustls::Error> {
            let algorithms = &self.provider.signature_verification_algorithms;
            crypto::verify_tls12_signature(message, cert, dss, algorithms)
        }

        fn verify_tls13_signature(
            &self,
            message: &[u8],
            cert: &CertificateDer<'_>,
            dss: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, rustls::Error> {
            let algorithms = &self.provider.signature_verification_algorithms;
            crypto::verify_tls13_signature(message, cert, dss, algorithms)
        }

        fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
            self.provider
                .signature_verification_algorithms
                .supported_schemes()
        }
    }

    #[cfg(test)]
    mod tests {
        use crate::{Context, Credential, Error};
        use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
        use serde_json::json;
        use std::sync::Arc;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        /// A self-signed certificate for `pve.lan` and the fingerprint `openssl x509 -fingerprint
        /// -sha256` prints for it.
        const FINGERPRINT: &str = "34:81:96:33:64:B0:DF:A6:1E:54:A4:D7:15:40:39:1F:16:0A:C0:B5:33:EE:81:66:C9:88:E0:24:18:21:71:BF";

        /// A TLS server with that certificate that answers one request with `{}`.
        async fn server() -> u16 {
            let read = |name: &str| {
                std::fs::read(format!(
                    "{}/fixtures/pinned/{name}",
                    env!("CARGO_MANIFEST_DIR")
                ))
                .unwrap()
            };
            let certificate = CertificateDer::from(read("cert.der"));
            let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(read("key.der")));
            let provider = Arc::new(rustls::crypto::ring::default_provider());
            let config = rustls::ServerConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .unwrap()
                .with_no_client_auth()
                .with_single_cert(vec![certificate], key)
                .unwrap();
            let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config));
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = listener.local_addr().unwrap().port();
            tokio::spawn(async move {
                while let Ok((socket, _)) = listener.accept().await {
                    let Ok(mut tls) = acceptor.accept(socket).await else {
                        continue;
                    };
                    let mut buffer = [0; 4096];
                    let _ = tls.read(&mut buffer).await;
                    let answer = "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{}";
                    let _ = tls.write_all(answer.as_bytes()).await;
                    let _ = tls.shutdown().await;
                }
            });
            port
        }

        #[tokio::test]
        async fn only_the_pinned_certificate_is_trusted() {
            let port = server().await;
            let url = format!("https://127.0.0.1:{port}/");
            let cx = Context::new(
                json!({}),
                Credential::Fields {
                    fields: Default::default(),
                },
            );
            let unpinned = cx.json(cx.get(&url).unwrap()).await;
            assert!(
                matches!(unpinned, Err(Error::Unavailable(_))),
                "{unpinned:?}"
            );
            let pinned = cx.pinned(FINGERPRINT).unwrap();
            assert_eq!(pinned.json(pinned.get(&url).unwrap()).await, Ok(json!({})));
            let other = cx.pinned(&"AB".repeat(32)).unwrap();
            let refused = other.json(other.get(&url).unwrap()).await;
            assert!(matches!(refused, Err(Error::Unavailable(_))), "{refused:?}");
        }

        #[test]
        fn a_fingerprint_reads_with_or_without_colons() {
            let colons = "AB:".repeat(31) + "CD";
            let pin = super::parse(&colons).unwrap();
            assert_eq!((pin[0], pin[31]), (0xab, 0xcd));
            assert_eq!(super::parse(&colons.replace(':', "")), Some(pin));
            assert_eq!(super::parse("AB:CD"), None);
            assert_eq!(super::parse(&"zz".repeat(32)), None);
        }
    }
}
