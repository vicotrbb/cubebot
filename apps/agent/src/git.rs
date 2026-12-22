//! Shell git (docs/adr/identity.md#shell-git-through-a-credential-proxy): the tool user's git commits as
//! the agent and reaches github.com through this loopback proxy, which adds a GitHub connection's
//! token, so the token never enters the tool user's processes or the model's context. A push waits
//! for a person unless the connection runs freely (docs/adr/identity.md#a-person-approves-sends-and-deletes).
use crate::connections::Connections;
use cubebot_protocol::runtime::Committer;
use futures_util::TryStreamExt;
use http_body_util::{BodyDataStream, BodyExt, Full, StreamBody, combinators::BoxBody};
use hyper::{
    HeaderMap, Method, Request, Response, StatusCode, Uri,
    body::{Bytes, Frame, Incoming},
    header::{self, HeaderName},
};
use std::{
    convert::Infallible,
    io,
    os::unix::fs::OpenOptionsExt,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

/// Every git the tool user runs reads this through the image's /etc/gitconfig include.
pub const CONFIG: &str = "/run/cubebot.gitconfig";
pub const GITHUB: &str = "https://github.com";
/// Git's smart HTTP headers, passed both ways; nothing else, so no cookie or credential crosses.
const PASSED: [HeaderName; 4] = [
    header::CONTENT_TYPE,
    header::CONTENT_ENCODING,
    header::ACCEPT,
    header::CACHE_CONTROL,
];
const PROTOCOL: &str = "git-protocol";
/// The bash call running git, which its environment sets (crate::tools::Sandbox); never forwarded.
pub const CALL: &str = "x-cubebot-call";

type Body = BoxBody<Bytes, io::Error>;

pub struct Git {
    shared: Arc<Shared>,
    base: String,
    config: PathBuf,
    gid: Option<u32>,
    written: Mutex<Option<Option<Committer>>>,
}

struct Shared {
    /// In every proxied URL, so only a reader of the config, the tool user, can use the proxy.
    key: String,
    upstream: String,
    client: reqwest::Client,
    connections: Mutex<Arc<Connections>>,
}

impl Git {
    /// `gid` is the tool user's group, which alone may read the config; `None` only in tests.
    pub async fn start(config: PathBuf, gid: Option<u32>, upstream: &str) -> io::Result<Self> {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let key = uuid::Uuid::new_v4().simple().to_string();
        let base = format!("http://{}/{key}/", listener.local_addr()?);
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .connect_timeout(Duration::from_secs(30))
            .build()
            .map_err(io::Error::other)?;
        let shared = Arc::new(Shared {
            key,
            upstream: upstream.into(),
            client,
            connections: Mutex::new(Arc::new(Connections::new(None, &[]))),
        });
        tokio::spawn(serve(listener, shared.clone()));
        let git = Self {
            shared,
            base,
            config,
            gid,
            written: Mutex::default(),
        };
        git.write(None)?;
        Ok(git)
    }

    /// Each turn brings the agent's current connections and name.
    pub fn turn(&self, connections: Connections, committer: Option<&Committer>) {
        *lock(&self.shared.connections) = Arc::new(connections);
        if let Err(error) = self.write(committer) {
            eprintln!("Shell git config not written: {error}");
        }
    }

    fn write(&self, committer: Option<&Committer>) -> io::Result<()> {
        let mut written = lock(&self.written);
        if written
            .as_ref()
            .is_some_and(|last| last.as_ref() == committer)
        {
            return Ok(());
        }
        // Replaced whole, so a git reading it never sees half a file.
        let partial = self.config.with_extension("partial");
        let _ = std::fs::remove_file(&partial);
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true).mode(0o640);
        std::io::Write::write_all(
            &mut options.open(&partial)?,
            render(&self.base, committer).as_bytes(),
        )?;
        if let Some(gid) = self.gid {
            std::os::unix::fs::chown(&partial, None, Some(gid))?;
        }
        std::fs::rename(&partial, &self.config)?;
        *written = Some(committer.cloned());
        Ok(())
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The system level, so the agent's own ~/.gitconfig or a repository's config still wins.
fn render(base: &str, committer: Option<&Committer>) -> String {
    let user = committer.map_or_else(String::new, |committer| {
        format!(
            "[user]\n\tname = {}\n\temail = {}\n",
            quoted(&committer.name),
            quoted(&committer.email)
        )
    });
    format!("{user}[url \"{base}\"]\n\tinsteadOf = {GITHUB}/\n\tinsteadOf = git@github.com:\n")
}

fn quoted(value: &str) -> String {
    let plain: String = value.chars().filter(|c| !c.is_control()).collect();
    format!("\"{}\"", plain.replace('\\', "\\\\").replace('"', "\\\""))
}

async fn serve(listener: tokio::net::TcpListener, shared: Arc<Shared>) {
    loop {
        let Ok((stream, _)) = listener.accept().await else {
            continue;
        };
        let shared = shared.clone();
        tokio::spawn(async move {
            let service =
                hyper::service::service_fn(move |request| handle(shared.clone(), request));
            let io = hyper_util::rt::TokioIo::new(stream);
            let _ = hyper::server::conn::http1::Builder::new()
                .serve_connection(io, service)
                .await;
        });
    }
}

async fn handle(
    shared: Arc<Shared>,
    request: Request<Incoming>,
) -> Result<Response<Body>, Infallible> {
    // A web page in the agent's browser can reach loopback too; browsers mark their requests.
    let headers = request.headers();
    if headers.contains_key(header::ORIGIN) || headers.contains_key("sec-fetch-mode") {
        return Ok(refused(
            StatusCode::FORBIDDEN,
            "Browsers may not use this proxy.",
        ));
    }
    let Some((path, push)) = route(&shared.key, request.uri()) else {
        return Ok(refused(
            StatusCode::NOT_FOUND,
            "Only github.com repositories go through here.",
        ));
    };
    let connections = lock(&shared.connections).clone();
    let token = match connections.git_token(push).await {
        Ok(token) => token,
        Err(problem) => return Ok(refused(StatusCode::FORBIDDEN, &problem)),
    };
    if push
        && request.method() == Method::POST
        && connections.push_asks()
        && let Err(problem) = gate(&connections, &path, request.headers()).await
    {
        return Ok(refused(StatusCode::FORBIDDEN, &problem));
    }
    Ok(forward(&shared, request, &path, token)
        .await
        .unwrap_or_else(|error| {
            let problem = format!("GitHub could not be reached: {error}");
            refused(StatusCode::BAD_GATEWAY, &problem)
        }))
}

/// `/<key>/<owner>/<repo>/<endpoint>` as its github.com path, and whether it pushes.
fn route(key: &str, uri: &Uri) -> Option<(String, bool)> {
    let rest = uri
        .path()
        .strip_prefix('/')?
        .strip_prefix(key)?
        .strip_prefix('/')?;
    let mut parts = rest.splitn(3, '/');
    let (owner, repo, endpoint) = (parts.next()?, parts.next()?, parts.next()?);
    let query = uri.query();
    let push = match (endpoint, query) {
        ("info/refs", Some("service=git-upload-pack")) | ("git-upload-pack", None) => false,
        ("info/refs", Some("service=git-receive-pack")) | ("git-receive-pack", None) => true,
        _ => return None,
    };
    let name = |part: &str| {
        !part.is_empty()
            && !part.starts_with('.')
            && part
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
    };
    let query = query.map_or_else(String::new, |query| format!("?{query}"));
    (name(owner) && name(repo)).then(|| (format!("/{owner}/{repo}/{endpoint}{query}"), push))
}

/// Lets a push go ahead once a person approved pushing to this repository.
async fn gate(connections: &Connections, path: &str, headers: &HeaderMap) -> Result<(), String> {
    let repo = path
        .trim_start_matches('/')
        .trim_end_matches("/git-receive-pack")
        .trim_end_matches(".git");
    let call = headers
        .get(CALL)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse().ok());
    connections.push_gate(repo, call).await
}

async fn forward(
    shared: &Shared,
    request: Request<Incoming>,
    path: &str,
    token: Option<String>,
) -> Result<Response<Body>, reqwest::Error> {
    let (parts, body) = request.into_parts();
    let mut upstream = shared
        .client
        .request(parts.method, format!("{}{path}", shared.upstream))
        .body(reqwest::Body::wrap_stream(BodyDataStream::new(body)));
    for name in PASSED.iter().chain([&header::USER_AGENT]) {
        if let Some(value) = parts.headers.get(name) {
            upstream = upstream.header(name, value);
        }
    }
    if let Some(value) = parts.headers.get(PROTOCOL) {
        upstream = upstream.header(PROTOCOL, value);
    }
    if let Some(token) = token {
        upstream = upstream.basic_auth("x-access-token", Some(token));
    }
    let answer = upstream.send().await?;
    // Git would ask for a password it cannot be given; say why instead.
    if answer.status() == StatusCode::UNAUTHORIZED {
        return Ok(refused(
            StatusCode::FORBIDDEN,
            "GitHub refused: reaching this repository needs a GitHub connection that covers it.",
        ));
    }
    let mut response = Response::builder().status(answer.status());
    for name in &PASSED {
        if let Some(value) = answer.headers().get(name) {
            response = response.header(name, value);
        }
    }
    let stream = answer
        .bytes_stream()
        .map_ok(Frame::data)
        .map_err(io::Error::other);
    Ok(response
        .body(BoxBody::new(StreamBody::new(stream)))
        .unwrap_or_else(|_| refused(StatusCode::BAD_GATEWAY, "GitHub's answer was malformed.")))
}

/// Git shows a plain-text error body to the person as `remote: ...`.
fn refused(status: StatusCode, message: &str) -> Response<Body> {
    let mut response = Response::new(
        Full::new(Bytes::from(format!("{message}\n")))
            .map_err(|never| match never {})
            .boxed(),
    );
    *response.status_mut() = status;
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        header::HeaderValue::from_static("text/plain; charset=utf-8"),
    );
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::MemoryClient;
    use cubebot_connectors::Credential;
    use cubebot_protocol::runtime::Connection;

    fn uri(path: &str) -> Uri {
        path.parse().unwrap()
    }

    #[test]
    fn only_smart_http_paths_of_a_repository_are_routed() {
        let route = |path: &str| route("k", &uri(path));
        assert_eq!(
            route("/k/acme/api.git/info/refs?service=git-upload-pack"),
            Some((
                "/acme/api.git/info/refs?service=git-upload-pack".into(),
                false
            ))
        );
        assert_eq!(
            route("/k/acme/api/info/refs?service=git-receive-pack"),
            Some(("/acme/api/info/refs?service=git-receive-pack".into(), true))
        );
        assert_eq!(
            route("/k/acme/api/git-receive-pack").map(|r| r.1),
            Some(true)
        );
        assert_eq!(
            route("/k/acme/api/git-upload-pack").map(|r| r.1),
            Some(false)
        );
        for refused in [
            "/other/acme/api/git-upload-pack",
            "/k/acme/../git-upload-pack",
            "/k/../api/git-upload-pack",
            "/k/acme/api/info/refs",
            "/k/acme/api/info/refs?service=other",
            "/k/acme/api/git-upload-pack?x=1",
            "/k/acme/api/releases",
            "/k/acme/api",
            "/k/ac%2Fme/api/git-upload-pack",
        ] {
            assert_eq!(route(refused), None, "{refused}");
        }
    }

    #[test]
    fn the_config_names_the_agent_and_rewrites_github_through_the_proxy() {
        let committer = Committer {
            name: "Ada \"the\" \\bot\n[core]".into(),
            email: "ada@cubebot.lan".into(),
        };
        let text = render("http://127.0.0.1:9/k/", Some(&committer));
        assert_eq!(
            text,
            "[user]\n\tname = \"Ada \\\"the\\\" \\\\bot[core]\"\n\temail = \"ada@cubebot.lan\"\n\
             [url \"http://127.0.0.1:9/k/\"]\n\tinsteadOf = https://github.com/\n\tinsteadOf = git@github.com:\n"
        );
        assert!(!render("http://127.0.0.1:9/k/", None).contains("[user]"));
    }

    /// A stand-in for github.com that answers each request with what it received.
    async fn upstream() -> String {
        use axum::{Router, http::HeaderMap, routing::any};
        let echo = |uri: axum::http::Uri, headers: HeaderMap, body: String| async move {
            let auth = headers
                .get("authorization")
                .map_or("none", |value| value.to_str().unwrap())
                .to_owned();
            let cookie = headers.contains_key("cookie");
            let status = if uri.path().starts_with("/private") {
                401
            } else {
                200
            };
            (
                axum::http::StatusCode::from_u16(status).unwrap(),
                [("content-type", "application/x-git-upload-pack-result")],
                format!("{uri} {auth} cookie={cookie} {body}"),
            )
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            axum::serve(listener, Router::new().fallback(any(echo)))
                .await
                .unwrap()
        });
        origin
    }

    /// An orchestrator that hands out one token until the grant is `withdrawn`.
    async fn orchestrator(withdrawn: Arc<std::sync::atomic::AtomicBool>) -> MemoryClient {
        use axum::{Json, Router, routing::get};
        let credential = move || async move {
            if withdrawn.load(std::sync::atomic::Ordering::SeqCst) {
                return Err(axum::http::StatusCode::NOT_FOUND);
            }
            let credential = Credential::Token {
                token: "ghs_secret".into(),
            };
            Ok(Json(
                serde_json::json!({"credential": credential, "expires_at": null}),
            ))
        };
        let path = "/api/runtime/connections/{id}/credential";
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let router = Router::new().route(path, get(credential));
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        MemoryClient::at(&origin)
    }

    fn github(level: &str) -> Connection {
        Connection {
            id: uuid::Uuid::new_v4(),
            connector: "github".into(),
            slug: "github".into(),
            account: None,
            config: serde_json::json!({}),
            level: level.into(),
            disabled_tools: Vec::new(),
            free: level == "full",
        }
    }

    async fn started() -> (Git, PathBuf, reqwest::Client) {
        let dir = std::env::temp_dir().join(format!("cubebot-git-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let config = dir.join("gitconfig");
        let git = Git::start(config.clone(), None, &upstream().await)
            .await
            .unwrap();
        (git, config, reqwest::Client::new())
    }

    #[tokio::test]
    async fn without_a_connection_fetches_go_anonymously_and_pushes_are_refused() {
        let (git, config, client) = started().await;
        let text = std::fs::read_to_string(&config).unwrap();
        assert!(text.contains(&format!("[url \"{}\"]", git.base)), "{text}");
        let fetch = format!("{}acme/api.git/git-upload-pack", git.base);
        let answer = client
            .post(&fetch)
            .header("cookie", "a=b")
            .body("want")
            .send()
            .await
            .unwrap();
        assert_eq!(answer.status(), 200);
        let text = answer.text().await.unwrap();
        assert_eq!(text, "/acme/api.git/git-upload-pack none cookie=false want");
        let push = format!("{}acme/api/info/refs?service=git-receive-pack", git.base);
        let answer = client.get(&push).send().await.unwrap();
        assert_eq!(answer.status(), 403);
        assert!(
            answer
                .text()
                .await
                .unwrap()
                .contains("No GitHub connection lets you push")
        );
        let private = format!("{}private/repo/git-upload-pack", git.base);
        let answer = client.post(&private).send().await.unwrap();
        assert_eq!(
            answer.status(),
            403,
            "git is told why, not asked for a password"
        );
        let from_a_page = client
            .post(&fetch)
            .header("origin", "https://evil.example")
            .send();
        assert_eq!(from_a_page.await.unwrap().status(), 403);
        let elsewhere = format!("{}acme/api/releases", git.base);
        assert_eq!(client.get(&elsewhere).send().await.unwrap().status(), 404);
        std::fs::remove_dir_all(config.parent().unwrap()).unwrap();
    }

    #[tokio::test]
    async fn the_connection_token_is_added_and_a_push_needs_the_send_level() {
        let (git, config, client) = started().await;
        let withdrawn = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let client_of = orchestrator(withdrawn.clone()).await;
        let full = Connections::new(Some(client_of.clone()), &[github("full")]);
        let committer = Committer {
            name: "Ada".into(),
            email: "ada@cubebot.lan".into(),
        };
        git.turn(full, Some(&committer));
        assert!(
            std::fs::read_to_string(&config)
                .unwrap()
                .contains("name = \"Ada\"")
        );
        let push = format!("{}acme/api/git-receive-pack", git.base);
        let text = client
            .post(&push)
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        // x-access-token:ghs_secret
        assert!(
            text.contains("Basic eC1hY2Nlc3MtdG9rZW46Z2hzX3NlY3JldA=="),
            "{text}"
        );
        let write = Connections::new(Some(client_of), &[github("write")]);
        git.turn(write, Some(&committer));
        let answer = client.post(&push).send().await.unwrap();
        assert_eq!(answer.status(), 403, "write level offers no push_files");
        let fetch = format!("{}acme/api/git-upload-pack", git.base);
        let text = client
            .post(&fetch)
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        assert!(
            text.contains("Basic "),
            "a fetch still uses the read credential: {text}"
        );
        // Withdrawn after the turn: a git left running gets nothing more.
        withdrawn.store(true, std::sync::atomic::Ordering::SeqCst);
        let answer = client.post(&fetch).send().await.unwrap();
        assert_eq!(answer.status(), 403);
        assert!(answer.text().await.unwrap().contains("no longer use it"));
        std::fs::remove_dir_all(config.parent().unwrap()).unwrap();
    }

    #[tokio::test]
    async fn a_push_through_a_connection_that_asks_waits_for_a_person() {
        let (git, config, client) = started().await;
        let mut asking = github("full");
        asking.free = false;
        let orchestrator = orchestrator(Arc::default()).await;
        git.turn(Connections::new(Some(orchestrator), &[asking]), None);
        let push = format!("{}acme/api/git-receive-pack", git.base);
        let answer = client
            .post(&push)
            .header(CALL, uuid::Uuid::new_v4().to_string())
            .body("0000PACK")
            .send()
            .await
            .unwrap();
        assert_eq!(answer.status(), 403);
        let text = answer.text().await.unwrap();
        assert!(
            text.contains("did not run"),
            "nothing reaches GitHub unasked: {text}"
        );
        std::fs::remove_dir_all(config.parent().unwrap()).unwrap();
    }
}
