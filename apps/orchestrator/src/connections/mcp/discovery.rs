//! Finding how an MCP server signs people in: its protected-resource metadata (RFC 9728), then its
//! authorization server's (RFC 8414 or OpenID discovery), as the MCP authorization specification
//! asks. Every address is a person's or a stranger's choice, so only public HTTPS ones are called,
//! each redirect is checked again, and answers are bounded.
use super::super::{ConnectError, Connections, subscriptions};
use reqwest::{RequestBuilder, Response, Url, header};
use serde_json::{Value, json};
use std::time::Duration;

const ANSWER: Duration = Duration::from_secs(20);
const REDIRECTS: usize = 5;
/// The MCP version the probe names; servers answer 401 before they read it.
const VERSION: &str = "2025-11-25";

/// What a server and its authorization server say about signing in.
#[derive(Debug, PartialEq)]
pub(super) struct Found {
    /// The server as its metadata names it: the resource indicator (RFC 8707).
    pub resource: String,
    pub scope: Option<String>,
    pub issuer: String,
    /// The authorization server says it names itself when it sends the browser back (RFC 9207).
    pub names_issuer: bool,
    pub authorization: Url,
    pub token: Url,
    pub registration: Option<Url>,
    /// It accepts a client described by a document at its own address instead of a registration.
    pub documents: bool,
    /// How clients may authenticate, when it says.
    pub methods: Vec<String>,
}

/// A refusal the person reads.
pub(super) fn refused(text: &str) -> ConnectError {
    ConnectError::Refused(text.into())
}

impl Connections {
    /// An address the orchestrator may call for a sign-in: public and HTTPS, or a test's loopback.
    pub(super) fn callable(&self, url: &str) -> Result<Url, ConnectError> {
        let url = Url::parse(url).map_err(|_| refused("The server named an invalid address."))?;
        let test = self.controlled() && url.host_str() == Some("127.0.0.1");
        let public = url.scheme() == "https" && !cubebot_connectors::private_literal(&url);
        let plain = url.username().is_empty() && url.password().is_none();
        if (test || public) && plain {
            return Ok(url);
        }
        Err(refused(
            "Cubebot signs in only over HTTPS to a public address.",
        ))
    }

    /// Asks the server how to sign in, then its authorization server.
    pub(super) async fn discover(&self, server: &Url) -> Result<Found, ConnectError> {
        let challenge = self.challenged(server).await?;
        let addresses = match &challenge.resource_metadata {
            Some(named) => vec![self.callable(named)?],
            None => resource_addresses(server),
        };
        let resource = self.first_document(&addresses).await.ok_or_else(|| {
            refused("The server publishes no OAuth sign-in. Paste a token as a header instead.")
        })?;
        let name = resource["resource"]
            .as_str()
            .filter(|name| covers(name, server))
            .ok_or_else(|| refused("The server's sign-in metadata names another server."))?;
        let issuer = resource["authorization_servers"][0]
            .as_str()
            .ok_or_else(|| refused("The server names no authorization server."))?;
        let addresses = issuer_addresses(&self.callable(issuer)?);
        let metadata = self
            .first_document(&addresses)
            .await
            .ok_or_else(|| refused("The authorization server publishes no metadata."))?;
        let scope = challenge
            .scope
            .or_else(|| listed(&resource["scopes_supported"]));
        self.read(&metadata, issuer, name, scope)
    }

    /// An unsigned request, which a server that signs people in answers with 401 and a challenge.
    async fn challenged(&self, server: &Url) -> Result<Challenge, ConnectError> {
        let hello = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "protocolVersion": VERSION, "capabilities": {},
            "clientInfo": {"name": "cubebot", "version": env!("CARGO_PKG_VERSION")}}});
        let answer = cubebot_connectors::public_http()
            .post(server.clone())
            .timeout(ANSWER)
            .header(header::ACCEPT, "application/json, text/event-stream")
            .json(&hello)
            .send()
            .await
            .map_err(|_| {
                refused("The server could not be reached at a public address; try again.")
            })?;
        Ok(answer
            .headers()
            .get_all(header::WWW_AUTHENTICATE)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .find_map(challenge)
            .unwrap_or_default())
    }

    /// The first address that answers a JSON object, tried in order.
    async fn first_document(&self, addresses: &[Url]) -> Option<Value> {
        for address in addresses {
            if let Some(found) = self.document(address.clone()).await {
                return Some(found);
            }
        }
        None
    }

    async fn document(&self, mut address: Url) -> Option<Value> {
        for _ in 0..=REDIRECTS {
            let request = cubebot_connectors::public_http()
                .get(address.clone())
                .timeout(ANSWER)
                .header(header::ACCEPT, "application/json");
            let answer = request.send().await.ok()?;
            if answer.status().is_redirection() {
                let next = answer.headers().get(header::LOCATION)?.to_str().ok()?;
                address = self.callable(address.join(next).ok()?.as_str()).ok()?;
                continue;
            }
            return json_object(answer).await;
        }
        None
    }

    /// Checks the authorization server's metadata: it names the issuer asked for and offers PKCE
    /// with S256, without which a stolen code could be used.
    fn read(
        &self,
        metadata: &Value,
        issuer: &str,
        resource: &str,
        scope: Option<String>,
    ) -> Result<Found, ConnectError> {
        let named = metadata["issuer"]
            .as_str()
            .filter(|named| named.trim_end_matches('/') == issuer.trim_end_matches('/'))
            .ok_or_else(|| refused("The authorization server's metadata names another issuer."))?;
        let methods = strings(&metadata["code_challenge_methods_supported"]);
        if !methods.iter().any(|method| method == "S256") {
            return Err(refused(
                "The authorization server does not offer PKCE with S256, so signing in would not be safe. Paste a token as a header instead.",
            ));
        }
        let endpoint = |key: &str| {
            metadata[key]
                .as_str()
                .map(|url| self.callable(url))
                .transpose()
        };
        let missing = || refused("The authorization server's metadata is incomplete.");
        Ok(Found {
            resource: resource.to_owned(),
            scope: scope.map(|scope| lasting(scope, &metadata["scopes_supported"])),
            issuer: named.to_owned(),
            names_issuer: metadata["authorization_response_iss_parameter_supported"] == true,
            authorization: endpoint("authorization_endpoint")?.ok_or_else(missing)?,
            token: endpoint("token_endpoint")?.ok_or_else(missing)?,
            registration: endpoint("registration_endpoint")?,
            documents: metadata["client_id_metadata_document_supported"] == true,
            methods: strings(&metadata["token_endpoint_auth_methods_supported"]),
        })
    }
}

/// Sends a request and reads its JSON object, however large the answer claims to be.
pub(super) async fn answered(request: RequestBuilder) -> Option<Value> {
    json_object(request.timeout(ANSWER).send().await.ok()?).await
}

async fn json_object(answer: Response) -> Option<Value> {
    if !answer.status().is_success() {
        return None;
    }
    let body = subscriptions::bounded(answer).await.ok()?;
    serde_json::from_slice(&body).ok().filter(Value::is_object)
}

/// What a `WWW-Authenticate: Bearer` challenge names.
#[derive(Debug, Default, PartialEq)]
struct Challenge {
    resource_metadata: Option<String>,
    scope: Option<String>,
}

fn challenge(header: &str) -> Option<Challenge> {
    let (scheme, mut rest) = header.trim().split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }
    let mut found = Challenge::default();
    while let Some((name, after)) = rest.split_once('=') {
        let (value, left) = parameter(after.trim_start());
        let name = name.trim_matches([',', ' ', '\t']);
        if name.eq_ignore_ascii_case("resource_metadata") {
            found.resource_metadata = Some(value);
        } else if name.eq_ignore_ascii_case("scope") && !value.is_empty() {
            found.scope = Some(value);
        }
        rest = left;
    }
    Some(found)
}

/// One parameter's value, quoted or bare, and what follows it.
fn parameter(text: &str) -> (String, &str) {
    let Some(quoted) = text.strip_prefix('"') else {
        let end = text.find(',').unwrap_or(text.len());
        return (text[..end].trim().to_owned(), &text[end..]);
    };
    let mut value = String::new();
    let mut escaped = false;
    for (at, c) in quoted.char_indices() {
        match c {
            '\\' if !escaped => escaped = true,
            '"' if !escaped => return (value, &quoted[at + 1..]),
            c => {
                value.push(c);
                escaped = false;
            }
        }
    }
    (value, "")
}

fn strings(list: &Value) -> Vec<String> {
    let list = list.as_array().into_iter().flatten();
    list.filter_map(Value::as_str).map(str::to_owned).collect()
}

fn listed(scopes: &Value) -> Option<String> {
    let scopes = strings(scopes);
    (!scopes.is_empty()).then(|| scopes.join(" "))
}

/// Asks for `offline_access` too where the authorization server offers it: without it some never
/// give a refresh token.
fn lasting(scope: String, supported: &Value) -> String {
    const OFFLINE: &str = "offline_access";
    let offered = strings(supported).iter().any(|scope| scope == OFFLINE);
    if offered && !scope.split(' ').any(|asked| asked == OFFLINE) {
        return format!("{scope} {OFFLINE}");
    }
    scope
}

fn at(address: &Url, path: &str) -> Url {
    let mut url = address.clone();
    url.set_query(None);
    url.set_fragment(None);
    url.set_path(path);
    url
}

/// RFC 9728's addresses: the server's path after the well-known one, then the root.
fn resource_addresses(server: &Url) -> Vec<Url> {
    const WELL_KNOWN: &str = "/.well-known/oauth-protected-resource";
    let path = server.path().trim_end_matches('/');
    let mut found = vec![at(server, &format!("{WELL_KNOWN}{path}"))];
    if !path.is_empty() {
        found.push(at(server, WELL_KNOWN));
    }
    found
}

/// RFC 8414's address, then OpenID discovery's two.
fn issuer_addresses(issuer: &Url) -> Vec<Url> {
    let path = issuer.path().trim_end_matches('/');
    let mut found = vec![
        at(
            issuer,
            &format!("/.well-known/oauth-authorization-server{path}"),
        ),
        at(issuer, &format!("/.well-known/openid-configuration{path}")),
    ];
    if !path.is_empty() {
        let appended = format!("{path}/.well-known/openid-configuration");
        found.push(at(issuer, &appended));
    }
    found
}

/// The metadata names this server, or an address on its origin that its path is under.
fn covers(resource: &str, server: &Url) -> bool {
    let Ok(resource) = Url::parse(resource) else {
        return false;
    };
    let (above, path) = (
        resource.path().trim_end_matches('/'),
        server.path().trim_end_matches('/'),
    );
    resource.origin() == server.origin()
        && resource.fragment().is_none()
        && (path == above || path.starts_with(&format!("{above}/")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(text: &str) -> Url {
        Url::parse(text).unwrap()
    }

    #[test]
    fn a_challenge_names_the_metadata_and_scope() {
        let header = r#"Bearer error="invalid_token", error_description="say \"hi\", now", resource_metadata="https://mcp.example/.well-known/oauth-protected-resource?a=b", scope="read write""#;
        assert_eq!(
            challenge(header),
            Some(Challenge {
                resource_metadata: Some(
                    "https://mcp.example/.well-known/oauth-protected-resource?a=b".into()
                ),
                scope: Some("read write".into()),
            })
        );
        assert_eq!(
            challenge("bearer scope=read, realm=x"),
            Some(Challenge {
                resource_metadata: None,
                scope: Some("read".into())
            })
        );
        for none in ["Basic realm=\"x\"", "Bearer", ""] {
            assert_eq!(challenge(none), None, "{none}");
        }
        assert!(challenge(r#"Bearer scope="unfinished"#).is_some());
    }

    #[test]
    fn metadata_is_looked_for_where_the_specification_says() {
        let texts = |found: Vec<Url>| found.iter().map(Url::to_string).collect::<Vec<_>>();
        assert_eq!(
            texts(resource_addresses(&url("https://mcp.example/a/mcp/?x=1"))),
            [
                "https://mcp.example/.well-known/oauth-protected-resource/a/mcp",
                "https://mcp.example/.well-known/oauth-protected-resource",
            ]
        );
        assert_eq!(
            texts(resource_addresses(&url("https://mcp.example"))).len(),
            1
        );
        assert_eq!(
            texts(issuer_addresses(&url("https://auth.example/tenant"))),
            [
                "https://auth.example/.well-known/oauth-authorization-server/tenant",
                "https://auth.example/.well-known/openid-configuration/tenant",
                "https://auth.example/tenant/.well-known/openid-configuration",
            ]
        );
        assert_eq!(
            texts(issuer_addresses(&url("https://auth.example/"))).len(),
            2
        );
    }

    #[test]
    fn metadata_speaks_for_its_own_server_only() {
        let server = url("https://mcp.example/team/mcp");
        for own in [
            "https://mcp.example",
            "https://mcp.example/team/",
            "https://mcp.example/team/mcp",
        ] {
            assert!(covers(own, &server), "{own}");
        }
        for other in [
            "https://evil.example/team/mcp",
            "http://mcp.example/team/mcp",
            "https://mcp.example/te",
            "https://mcp.example/team/mcp/more",
            "https://mcp.example/team/mcp#x",
            "nothing",
        ] {
            assert!(!covers(other, &server), "{other}");
        }
    }

    #[test]
    fn offline_access_is_added_only_where_offered() {
        let offered = json!(["read", "offline_access"]);
        assert_eq!(lasting("read".into(), &offered), "read offline_access");
        assert_eq!(lasting("offline_access".into(), &offered), "offline_access");
        assert_eq!(lasting("read".into(), &json!(["read"])), "read");
    }
}
