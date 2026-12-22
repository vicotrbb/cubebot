//! No response carries an environment or header value.
use crate::{
    agents::AgentId,
    connections::{
        AgentMcpServer, ConnectError, Connections, FinishSignIn, Kind, McpServerSummary,
        SaveMcpServer, SignInStarted, mcp_callback_address,
    },
    identity::{
        Actor, Creation, Identity, IdentityError, Role,
        access::{Capability, Scope},
        audit::Event,
    },
};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, RawQuery, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post, put},
};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

#[derive(Clone)]
struct Api {
    identity: Identity,
    connections: Connections,
}

#[derive(Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct McpGrant {
    /// Whether the agent may use the server.
    enabled: bool,
}

#[derive(utoipa::OpenApi)]
#[openapi(paths(list, create, update, delete, sign_in, finish, agent_servers, grant))]
pub(super) struct Doc;

pub(super) fn router(identity: Identity, connections: Connections) -> Router {
    Router::new()
        .route("/api/mcp-servers", get(list).post(create))
        .route("/api/mcp-servers/callback", get(callback))
        .route("/api/mcp-servers/client.json", get(client))
        .route("/api/mcp-servers/sign-ins/{sign_in}", post(finish))
        .route("/api/mcp-servers/{server}", put(update).delete(delete))
        .route("/api/mcp-servers/{server}/sign-in", post(sign_in))
        .route("/api/agents/{id}/mcp-servers", get(agent_servers))
        .route("/api/agents/{id}/mcp-servers/{server}", put(grant))
        .layer(DefaultBodyLimit::max(512 * 1024))
        .with_state(Api {
            identity,
            connections,
        })
}

/// Administrators, and members whom the policy lets connect their own accounts.
async fn adder(api: &Api, headers: &HeaderMap) -> Result<Actor, IdentityError> {
    let actor = super::identity::actor(&api.identity, headers).await?;
    let pool = api.connections.pool();
    crate::identity::members::may_create(pool, actor.id, Creation::Connection).await?;
    Ok(actor)
}

/// Administrators change the shared servers, and everyone only their own.
async fn editor(api: &Api, headers: &HeaderMap, server: Uuid) -> Result<Actor, IdentityError> {
    let actor = super::identity::actor(&api.identity, headers).await?;
    api.connections.manages(actor.id, server).await?;
    Ok(actor)
}

/// The caller's own servers, and the shared ones for administrators.
#[utoipa::path(get, path = "/api/mcp-servers", operation_id = "list_mcp_servers", responses((status = 200, body = Vec<McpServerSummary>)))]
async fn list(
    State(api): State<Api>,
    headers: HeaderMap,
) -> Result<Json<Vec<McpServerSummary>>, IdentityError> {
    let actor = super::identity::actor(&api.identity, &headers).await?;
    Ok(Json(api.connections.mcp_servers(actor.id).await?))
}

/// Adds a server of the caller's own, or a shared one for administrators. 409 when one of the same
/// owner has the name; 422 when an agent already uses a server of that name.
#[utoipa::path(post, path = "/api/mcp-servers", operation_id = "create_mcp_server", request_body = SaveMcpServer, responses((status = 200, body = McpServerSummary), (status = 409), (status = 422)))]
async fn create(
    State(api): State<Api>,
    headers: HeaderMap,
    Json(input): Json<SaveMcpServer>,
) -> Result<Json<McpServerSummary>, ConnectError> {
    let actor = adder(&api, &headers).await?;
    let server = api.connections.create_mcp_server(actor.id, &input).await?;
    audit(&api, &actor, "mcp.create", &server).await;
    Ok(Json(server))
}

/// Names and transports only: a command line or URL may carry a token.
async fn audit(api: &Api, actor: &Actor, kind: &'static str, server: &McpServerSummary) {
    let detail = json!({"name": server.name, "transport": server.transport});
    let event = Event::by(actor.id, kind).on(server.id).detail(detail);
    api.identity.audit(event).await;
}

/// 409 when one of the same owner has the name; 422 when an agent already uses a server of that
/// name.
#[utoipa::path(put, path = "/api/mcp-servers/{server}", operation_id = "update_mcp_server", params(("server" = Uuid, Path)), request_body = SaveMcpServer, responses((status = 200, body = McpServerSummary), (status = 409), (status = 422)))]
async fn update(
    State(api): State<Api>,
    headers: HeaderMap,
    Path(server): Path<Uuid>,
    Json(input): Json<SaveMcpServer>,
) -> Result<Json<McpServerSummary>, ConnectError> {
    let actor = editor(&api, &headers, server).await?;
    let server = api.connections.update_mcp_server(server, &input).await?;
    audit(&api, &actor, "mcp.update", &server).await;
    Ok(Json(server))
}

/// An administrator may delete someone's personal server too.
#[utoipa::path(delete, path = "/api/mcp-servers/{server}", operation_id = "delete_mcp_server", params(("server" = Uuid, Path)), responses((status = 204)))]
async fn delete(
    State(api): State<Api>,
    headers: HeaderMap,
    Path(server): Path<Uuid>,
) -> Result<StatusCode, IdentityError> {
    let actor = super::identity::actor(&api.identity, &headers).await?;
    api.connections.authority(actor.id, server).await?;
    let name = api.connections.delete_mcp_server(server).await?;
    let event = Event::by(actor.id, "mcp.delete").on(server);
    api.identity
        .audit(event.detail(json!({"name": name})))
        .await;
    Ok(StatusCode::NO_CONTENT)
}

/// Starts signing in to an HTTP server with OAuth and answers the consent page to open.
#[utoipa::path(post, path = "/api/mcp-servers/{server}/sign-in", operation_id = "start_mcp_sign_in", params(("server" = Uuid, Path)), responses((status = 200, body = SignInStarted), (status = 400), (status = 422)))]
async fn sign_in(
    State(api): State<Api>,
    headers: HeaderMap,
    Path(server): Path<Uuid>,
) -> Result<Response, ConnectError> {
    let actor = editor(&api, &headers, server).await?;
    let origin = api.identity.browser_origin.as_deref();
    let started = api
        .connections
        .start_mcp_sign_in(actor.id, server, origin)
        .await?;
    Ok(([("cache-control", "no-store")], Json(started)).into_response())
}

/// Finishes with the pasted address the browser landed on.
#[utoipa::path(post, path = "/api/mcp-servers/sign-ins/{sign_in}", operation_id = "finish_mcp_sign_in", params(("sign_in" = Uuid, Path)), request_body = FinishSignIn, responses((status = 200, body = McpServerSummary), (status = 400), (status = 422)))]
async fn finish(
    State(api): State<Api>,
    headers: HeaderMap,
    Path(sign_in): Path<Uuid>,
    Json(input): Json<FinishSignIn>,
) -> Result<Json<McpServerSummary>, ConnectError> {
    let actor = super::identity::actor(&api.identity, &headers).await?;
    let server = api
        .connections
        .finish_mcp_sign_in(actor.id, sign_in, input)
        .await?;
    audit(&api, &actor, "mcp.sign_in", &server).await;
    Ok(Json(server))
}

/// The authorization server sends the browser here; it finishes the sign-in that sent the `state`
/// and returns to the page the server is on.
async fn callback(
    State(api): State<Api>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Redirect {
    let to = |page: &str, query: String| Redirect::to(&format!("{page}?{query}"));
    let refused = |why: &str| to("/connections", format!("tab=mcp&sign_in_error={why}"));
    let (Some(origin), Some(query)) = (api.identity.browser_origin.clone(), query) else {
        return refused("unexpected");
    };
    let Ok(actor) = super::identity::actor(&api.identity, &headers).await else {
        return refused("signed_out");
    };
    // A GET that saves, so the middleware that keeps auditors to reading does not see it.
    if actor.role == Role::Auditor {
        return refused("refused");
    }
    let landed = format!("{}?{query}", mcp_callback_address(&origin));
    let state = super::connectors::url_state(&landed);
    let Some(sign_in) = state.and_then(|state| api.connections.mcp_sign_in_for(&state)) else {
        return refused("expired");
    };
    let input = FinishSignIn { url: Some(landed) };
    match api
        .connections
        .finish_mcp_sign_in(actor.id, sign_in, input)
        .await
    {
        Ok(server) => {
            audit(&api, &actor, "mcp.sign_in", &server).await;
            let connected = format!("connected={}", server.id);
            if server.personal {
                to("/connections", format!("tab=mcp&{connected}"))
            } else {
                to("/platform/mcp", connected)
            }
        }
        Err(_) => refused("refused"),
    }
}

/// This installation as an OAuth client, for authorization servers that read a client's document
/// instead of registering it. Public by design.
async fn client(State(api): State<Api>) -> Result<Json<serde_json::Value>, IdentityError> {
    let origin = api.identity.browser_origin.as_deref();
    let origin = origin.ok_or(IdentityError::NotFound)?;
    Ok(Json(Connections::mcp_client_document(origin)))
}

/// The shared servers and the caller's own with whether this agent may use each, and the names of
/// other people's it was given; needs `agent.manage` on the agent.
#[utoipa::path(get, path = "/api/agents/{id}/mcp-servers", operation_id = "agent_mcp_servers", params(("id" = Uuid, Path)), responses((status = 200, body = Vec<AgentMcpServer>)))]
async fn agent_servers(
    State(api): State<Api>,
    headers: HeaderMap,
    Path(agent): Path<AgentId>,
) -> Result<Json<Vec<AgentMcpServer>>, IdentityError> {
    let actor = super::identity::actor(&api.identity, &headers).await?;
    let scope = Scope::Agent { id: agent.0 };
    api.identity
        .authorize(&actor, scope, Capability::AgentManage)
        .await?;
    Ok(Json(
        api.connections.agent_mcp_servers(actor.id, agent).await?,
    ))
}

/// Grants or withdraws the agent's use of a server with explicit grants: a shared one for
/// administrators, a personal one for its owner, on agents they manage. An administrator may
/// withdraw someone's personal one. 409 for a server every agent may use, whose access is changed on
/// the server; 422 when the agent already uses a server of that name.
#[utoipa::path(put, path = "/api/agents/{id}/mcp-servers/{server}", operation_id = "grant_mcp_server", params(("id" = Uuid, Path), ("server" = Uuid, Path)), request_body = McpGrant, responses((status = 204), (status = 409), (status = 422)))]
async fn grant(
    State(api): State<Api>,
    headers: HeaderMap,
    Path((agent, server)): Path<(AgentId, Uuid)>,
    Json(input): Json<McpGrant>,
) -> Result<StatusCode, ConnectError> {
    let actor = super::identity::actor(&api.identity, &headers).await?;
    api.connections
        .give(actor.id, (Kind::McpServer, server), agent, input.enabled)
        .await?;
    let detail = json!({"agent": agent.0, "enabled": input.enabled});
    let event = Event::by(actor.id, "mcp.grant").on(server).detail(detail);
    api.identity.audit(event).await;
    Ok(StatusCode::NO_CONTENT)
}
