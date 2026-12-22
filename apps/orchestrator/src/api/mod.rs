mod access;
mod activity;
mod agents;
mod apps;
mod backup;
mod browser;
mod calendar;
mod calls;
mod connections;
mod connectors;
mod creations;
mod desktop;
mod directory;
mod files;
mod identity;
mod installation;
mod invitations;
mod knowledge_base;
mod mcp;
mod meetings;
mod members;
mod memories;
mod oidc;
mod public;
mod push;
mod rooms;
mod routines;
mod runtime;
mod skills;
mod tasks;
mod teams;
mod usage;
mod vault;
mod wakes;
mod watchdog;
mod work;

use axum::{Json, Router, routing::get};
use cubebot_protocol::{Liveness, LivenessStatus};
pub use installation::Installation;
pub use watchdog::watched;

#[derive(utoipa::OpenApi)]
#[openapi(paths(liveness, readiness))]
struct HealthDoc;

pub fn router() -> Router {
    Router::new().route("/api/health/live", get(liveness))
}

/// Spans name the matched route template, never the raw path, query or headers.
pub fn traced(router: Router) -> Router {
    router.layer(axum::middleware::from_fn(request_span))
}

async fn request_span(
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    use crate::operations::telemetry;
    use tracing::{Instrument, field::Empty};
    let route = request
        .extensions()
        .get::<axum::extract::MatchedPath>()
        .map_or("unmatched", |path| path.as_str())
        .to_owned();
    // Probes arrive every few seconds and would be most of what is exported.
    if route.starts_with("/api/health") {
        return next.run(request).await;
    }
    // A client can send any token as a method; the metric keeps the standard ones apart.
    const METHODS: [&str; 7] = ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"];
    let sent = request.method().as_str();
    let method = METHODS
        .into_iter()
        .find(|known| *known == sent)
        .unwrap_or("_OTHER");
    let span = tracing::info_span!(
        "http.request",
        otel.name = format!("{method} {route}"),
        otel.kind = "server",
        otel.status_code = Empty,
        http.request.method = method,
        http.route = route,
        http.response.status_code = Empty,
    );
    telemetry::continue_trace(&span, request.headers());
    let started = std::time::Instant::now();
    let response = next.run(request).instrument(span.clone()).await;
    let status = response.status();
    span.record("http.response.status_code", i64::from(status.as_u16()));
    if status.is_server_error() {
        span.record("otel.status_code", "ERROR");
    }
    telemetry::http_served(method, &route, status.as_u16(), started.elapsed());
    response
}

/// Process liveness only.
#[utoipa::path(get, path = "/api/health/live", responses((status = 200, body = Liveness)))]
async fn liveness() -> Json<Liveness> {
    Json(Liveness {
        status: LivenessStatus::Alive,
    })
}

pub fn openapi() -> String {
    use utoipa::OpenApi;
    let mut doc = identity::Doc::openapi();
    doc.merge(HealthDoc::openapi());
    doc.merge(invitations::Doc::openapi());
    doc.merge(members::Doc::openapi());
    doc.merge(directory::Doc::openapi());
    doc.merge(access::Doc::openapi());
    doc.merge(oidc::Doc::openapi());
    doc.merge(installation::Doc::openapi());
    doc.merge(backup::Doc::openapi());
    doc.merge(activity::Doc::openapi());
    doc.merge(push::Doc::openapi());
    doc.merge(agents::Doc::openapi());
    doc.merge(apps::Doc::openapi());
    doc.merge(connections::Doc::openapi());
    doc.merge(work::Doc::openapi());
    doc.merge(desktop::Doc::openapi());
    doc.merge(creations::Doc::openapi());
    doc.merge(calls::Doc::openapi());
    doc.merge(calendar::Doc::openapi());
    doc.merge(meetings::Doc::openapi());
    doc.merge(public::Doc::openapi());
    doc.merge(rooms::Doc::openapi());
    doc.merge(teams::Doc::openapi());
    doc.merge(memories::Doc::openapi());
    doc.merge(skills::Doc::openapi());
    doc.merge(vault::Doc::openapi());
    doc.merge(mcp::Doc::openapi());
    doc.merge(connectors::Doc::openapi());
    doc.merge(files::Doc::openapi());
    doc.merge(knowledge_base::Doc::openapi());
    doc.merge(routines::Doc::openapi());
    doc.merge(wakes::Doc::openapi());
    doc.merge(tasks::Doc::openapi());
    doc.merge(usage::Doc::openapi());
    doc.merge(watchdog::Doc::openapi());
    doc.to_pretty_json().unwrap_or_default()
}

fn refused(reason: &str) -> axum::response::Response {
    use axum::response::IntoResponse;
    let body = Json(serde_json::json!({ "error": reason }));
    (axum::http::StatusCode::CONFLICT, body).into_response()
}

fn bearer(headers: &axum::http::HeaderMap) -> Option<&str> {
    headers
        .get(axum::http::header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
}

pub fn public_host(router: Router, console: Option<&str>, meetings: Option<&str>) -> Router {
    public::guarded(router, console, meetings)
}

pub fn calls_router(pool: sqlx::PgPool, origin: &str, speech: crate::speech::Speech) -> Router {
    let mut identity = crate::identity::Identity::new(pool.clone());
    identity.browser_origin = Some(origin.to_owned());
    calls::router(pool, identity, speech, None)
}

pub fn meetings_router(
    pool: sqlx::PgPool,
    origin: &str,
    meetings: crate::meetings::Meetings,
) -> Router {
    let mut identity = crate::identity::Identity::new(pool.clone());
    identity.browser_origin = Some(origin.to_owned());
    public::router(&identity, meetings.clone()).merge(meetings::router(pool, identity, meetings))
}

pub fn identity_router(pool: sqlx::PgPool, identity: crate::identity::Identity) -> Router {
    router()
        .merge(agents::router(pool.clone(), identity.clone()))
        .merge(installation::router(pool.clone(), identity.clone()))
        .merge(backup::router(pool.clone(), identity.clone()))
        .merge(activity::router(pool.clone(), identity.clone()))
        .merge(push::router(pool.clone(), identity.clone()))
        .merge(desktop::router(pool.clone(), identity.clone()))
        .merge(creations::router(pool.clone(), identity.clone()))
        .merge(work::router(pool.clone(), identity.clone()))
        .merge(rooms::router(pool.clone(), identity.clone()))
        .merge(teams::router(pool.clone(), identity.clone()))
        .merge(routines::router(pool.clone(), identity.clone()))
        .merge(wakes::router(pool.clone(), identity.clone()))
        .merge(tasks::router(pool.clone(), identity.clone()))
        .merge(usage::router(pool.clone(), identity.clone()))
        .merge(watchdog::router(pool.clone(), identity.clone()))
        .merge(memories::router(pool.clone(), identity.clone()))
        .merge(skills::router(pool.clone(), identity.clone()))
        .merge(files::router(identity.clone()))
        .merge(knowledge_base::router(identity.clone(), pool.clone()))
        .merge(identity::router(identity.clone()))
        .merge(invitations::router(identity.clone()))
        .merge(members::router(identity.clone()))
        .merge(access::router(identity))
        .route("/api/health/ready", get(readiness).with_state(pool))
}

pub async fn configured_router(
    pool: sqlx::PgPool,
    origin: Option<String>,
    config: Option<(crate::identity::oidc::Config, Option<String>)>,
    desktop: Option<crate::agents::sandbox::Desktop>,
    apps: Option<crate::apps::Apps>,
    storage: Option<crate::storage::Storage>,
) -> Result<Router, crate::identity::IdentityError> {
    let credentials = std::env::var_os("CUBEBOT_CREDENTIAL_KEY_FILE")
        .map(|path| crate::connections::Credentials::from_file(std::path::Path::new(&path)))
        .transpose()
        .map_err(|error| {
            crate::identity::IdentityError::CredentialUnavailable(Some(error.into()))
        })?;
    assembled(pool, origin, config, credentials, desktop, apps, storage).await
}

pub async fn configured_router_with_credentials(
    pool: sqlx::PgPool,
    origin: Option<String>,
    config: Option<(crate::identity::oidc::Config, Option<String>)>,
    credentials: Option<crate::connections::Credentials>,
) -> Result<Router, crate::identity::IdentityError> {
    assembled(pool, origin, config, credentials, None, None, None).await
}

async fn assembled(
    pool: sqlx::PgPool,
    origin: Option<String>,
    config: Option<(crate::identity::oidc::Config, Option<String>)>,
    credentials: Option<crate::connections::Credentials>,
    desktop: Option<crate::agents::sandbox::Desktop>,
    apps: Option<crate::apps::Apps>,
    storage: Option<crate::storage::Storage>,
) -> Result<Router, crate::identity::IdentityError> {
    let mut identity = crate::identity::Identity::new(pool.clone());
    if let Some(origin) = origin {
        identity.browser_origin = Some(crate::identity::oidc::Config::public_origin(&origin)?);
    }
    if let Some((config, _)) = &config
        && identity.browser_origin.is_some()
        && identity.browser_origin != Some(config.origin()?)
    {
        return Err(crate::identity::IdentityError::InvalidInput);
    }
    identity.credentials = credentials.clone().map(std::sync::Arc::new);
    let sso =
        crate::identity::oidc::SingleSignOn::start(identity, config, credentials.clone()).await?;
    let identity = sso.identity();
    let apps = apps.unwrap_or_else(|| crate::apps::Apps::new(pool.clone(), identity.clone()));
    let mut routes = identity_router(pool.clone(), identity.clone())
        .merge(apps::router(apps.clone(), identity.clone()))
        .merge(self::oidc::router(sso));
    routes = routes.merge(directory::router(
        identity.clone(),
        crate::identity::google::GoogleDirectory::new(pool.clone(), credentials.clone()),
    ));
    let connections = credentials
        .map(|credentials| crate::connections::Connections::new(pool.clone(), credentials));
    let speech = crate::speech::Speech::environment(connections.clone());
    let events = crate::calendar::Calendar::new(pool.clone(), connections.clone());
    routes = routes.merge(calendar::router(identity.clone(), events));
    let meetings = crate::meetings::Meetings::environment(
        pool.clone(),
        connections.clone(),
        identity.browser_origin.clone(),
    )?
    .with_speech(speech.clone())
    .with_desktop(desktop)
    .with_recordings(crate::meetings::Recordings::new(pool.clone(), storage));
    meetings
        .close_open()
        .await
        .inspect_err(|error| tracing::error!(?error, "live meetings could not be closed"))?;
    routes = routes
        .merge(public::router(&identity, meetings.clone()))
        .merge(meetings::router(pool.clone(), identity.clone(), meetings));
    routes = routes.merge(calls::router(
        pool.clone(),
        identity.clone(),
        speech,
        connections.clone(),
    ));
    if let Some(connections) = connections {
        routes = routes
            .merge(connections::router(identity.clone(), connections.clone()))
            .merge(vault::router(identity.clone(), connections.clone(), pool))
            .merge(mcp::router(identity.clone(), connections.clone()))
            .merge(connectors::router(identity.clone(), connections));
    }
    Ok(routes
        .layer(axum::Extension(apps.clone()))
        .layer(axum::middleware::from_fn_with_state(
            identity.clone(),
            browser::auditors_read,
        ))
        .layer(axum::middleware::from_fn_with_state(
            identity,
            browser::csrf,
        ))
        .merge(apps::relay(apps)))
}

/// Proxies that buffer responses, such as nginx, would hold event streams back.
const STREAM_HEADERS: [(&str, &str); 2] =
    [("cache-control", "no-store"), ("x-accel-buffering", "no")];

/// Firefox reports an EventSource open only once body bytes arrive, and the console loads history
/// on open, so a quiet stream would otherwise wait 15 s for its first keep-alive.
fn opening(mut first: Vec<axum::response::sse::Event>) -> Vec<axum::response::sse::Event> {
    first.insert(0, axum::response::sse::Event::default().comment("open"));
    first
}

/// The configured database answers; 503 otherwise.
#[utoipa::path(get, path = "/api/health/ready", responses((status = 200), (status = 503)))]
async fn readiness(
    axum::extract::State(pool): axum::extract::State<sqlx::PgPool>,
) -> axum::http::StatusCode {
    match sqlx::query!("SELECT 1 AS one").fetch_one(&pool).await {
        Ok(_) => axum::http::StatusCode::OK,
        Err(_) => axum::http::StatusCode::SERVICE_UNAVAILABLE,
    }
}

pub fn runtime_router(identity: crate::agents::runtime::RuntimeIdentity) -> Router {
    let pool = identity.pool.clone();
    runtime::router(identity.clone()).merge(knowledge_base::runtime_router(identity, pool))
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_committed_browser_api_document_is_current() {
        let committed: serde_json::Value =
            serde_json::from_str(include_str!("../../../web/src/api/openapi.json")).unwrap();
        let current: serde_json::Value = serde_json::from_str(&super::openapi()).unwrap();
        assert!(committed == current, "run `just api` and commit the result");
    }
}
