//! No response carries a secret.
use crate::{
    agents::{AgentId, sandbox::Desktop},
    connections::{
        AgentVaultItem, ConnectError, Connections, ImportVault, ItemScope, Kind, MOST_IMPORTED,
        SaveVaultItem, VaultImported, VaultSummary,
    },
    identity::{
        Actor, Identity, IdentityError, Role,
        access::{Capability, Scope},
        audit::Event,
    },
    work::{DeclineCardFill, Work},
};
use axum::{
    Extension, Json, Router,
    extract::{DefaultBodyLimit, Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use cubebot_protocol::runtime::VaultField;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

#[derive(Clone)]
struct Api {
    identity: Identity,
    connections: Connections,
    work: Work,
}

#[derive(Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct FillVaultItem {
    field: VaultField,
}

#[derive(Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct VaultGrant {
    /// Whether the agent may use the item.
    enabled: bool,
}

#[derive(utoipa::OpenApi)]
#[openapi(paths(
    list,
    create,
    import,
    update,
    delete,
    agent_items,
    grant,
    fill,
    approve_card,
    decline_card
))]
pub(super) struct Doc;

pub(super) fn router(identity: Identity, connections: Connections, pool: sqlx::PgPool) -> Router {
    Router::new()
        .route("/api/vault", get(list).post(create))
        .route(
            "/api/vault/import",
            post(import).layer(DefaultBodyLimit::max(MOST_IMPORTED * 2048)),
        )
        .route("/api/vault/{item}", put(update).delete(delete))
        .route("/api/agents/{id}/vault", get(agent_items))
        .route("/api/agents/{id}/vault/{item}", put(grant))
        .route("/api/agents/{id}/vault/{item}/fill", post(fill))
        .route(
            "/api/agents/{id}/card-fills/{request}/approve",
            post(approve_card),
        )
        .route(
            "/api/agents/{id}/card-fills/{request}/decline",
            post(decline_card),
        )
        .layer(DefaultBodyLimit::max(16 * 1024))
        .with_state(Api {
            identity,
            connections,
            work: Work::new(pool),
        })
}

async fn allowed(
    api: &Api,
    actor: &Actor,
    agent: AgentId,
    capability: Capability,
) -> Result<(), IdentityError> {
    let scope = Scope::Agent { id: agent.0 };
    api.identity.authorize(actor, scope, capability).await
}

/// Whoever controls an agent's desktop changes its own items, administrators the shared ones and
/// everyone their personal ones.
async fn editor(api: &Api, actor: &Actor, item: Uuid) -> Result<ItemScope, IdentityError> {
    let scope = api.connections.vault_scope(item).await?;
    match scope {
        ItemScope::Agent(agent) => {
            allowed(api, actor, agent, Capability::BrowserControl).await?;
        }
        ItemScope::Shared | ItemScope::Personal(_) => {
            api.connections.manages(actor.id, item).await?;
        }
    }
    Ok(scope)
}

/// Members and administrators keep items of their own; guests and auditors none.
fn keeper(actor: &Actor) -> Result<(), IdentityError> {
    matches!(actor.role, Role::Administrator | Role::Member)
        .then_some(())
        .ok_or(IdentityError::Forbidden)
}

/// The caller's own items, and the shared ones for administrators.
#[utoipa::path(get, path = "/api/vault", operation_id = "list_vault", responses((status = 200, body = Vec<VaultSummary>)))]
async fn list(
    State(api): State<Api>,
    headers: HeaderMap,
) -> Result<Json<Vec<VaultSummary>>, IdentityError> {
    let actor = super::identity::actor(&api.identity, &headers).await?;
    Ok(Json(api.connections.vault(actor.id).await?))
}

/// Saves an item of the caller's own, an agent's, or a shared one for administrators. 409 when
/// one of the same owner has the name; 422 when an agent already uses a secret of that name.
#[utoipa::path(post, path = "/api/vault", operation_id = "create_vault_item", request_body = SaveVaultItem, responses((status = 200, body = VaultSummary), (status = 409), (status = 422)))]
async fn create(
    State(api): State<Api>,
    headers: HeaderMap,
    Json(input): Json<SaveVaultItem>,
) -> Result<Json<VaultSummary>, ConnectError> {
    let actor = super::identity::actor(&api.identity, &headers).await?;
    match input.agent {
        Some(agent) => {
            allowed(&api, &actor, AgentId(agent), Capability::BrowserControl).await?;
        }
        None => keeper(&actor)?,
    }
    let item = api.connections.create_vault_item(actor.id, &input).await?;
    audit(&api, &actor, "vault.create", &item).await;
    Ok(Json(item))
}

#[utoipa::path(post, path = "/api/vault/import", operation_id = "import_vault", request_body = ImportVault, responses((status = 200, body = VaultImported), (status = 400)))]
async fn import(
    State(api): State<Api>,
    headers: HeaderMap,
    Json(input): Json<ImportVault>,
) -> Result<Json<VaultImported>, IdentityError> {
    let actor = super::identity::actor(&api.identity, &headers).await?;
    keeper(&actor)?;
    let done = api.connections.import_vault_items(actor.id, &input).await?;
    let detail = json!({"imported": done.imported, "skipped": done.skipped});
    let event = Event::by(actor.id, "vault.import").detail(detail);
    api.identity.audit(event).await;
    Ok(Json(done))
}

/// Administrators and auditors read this, so a personal item's site stays out.
async fn audit(api: &Api, actor: &Actor, kind: &'static str, item: &VaultSummary) {
    let mut detail = json!({"name": item.name, "kind": item.kind, "agent": item.agent});
    if !item.personal {
        detail["site"] = json!(item.site);
    }
    let event = Event::by(actor.id, kind).on(item.id).detail(detail);
    api.identity.audit(event).await;
}

#[utoipa::path(put, path = "/api/vault/{item}", operation_id = "update_vault_item", params(("item" = Uuid, Path)), request_body = SaveVaultItem, responses((status = 200, body = VaultSummary), (status = 409), (status = 422)))]
async fn update(
    State(api): State<Api>,
    headers: HeaderMap,
    Path(item): Path<Uuid>,
    Json(input): Json<SaveVaultItem>,
) -> Result<Json<VaultSummary>, ConnectError> {
    let actor = super::identity::actor(&api.identity, &headers).await?;
    editor(&api, &actor, item).await?;
    let item = api.connections.update_vault_item(item, &input).await?;
    audit(&api, &actor, "vault.update", &item).await;
    Ok(Json(item))
}

/// An administrator may delete someone's personal item too.
#[utoipa::path(delete, path = "/api/vault/{item}", operation_id = "delete_vault_item", params(("item" = Uuid, Path)), responses((status = 204)))]
async fn delete(
    State(api): State<Api>,
    headers: HeaderMap,
    Path(item): Path<Uuid>,
) -> Result<StatusCode, IdentityError> {
    let actor = super::identity::actor(&api.identity, &headers).await?;
    let agent = match api.connections.vault_scope(item).await? {
        ItemScope::Personal(_) => {
            api.connections.authority(actor.id, item).await?;
            None
        }
        _ => match editor(&api, &actor, item).await? {
            ItemScope::Agent(agent) => Some(agent.0),
            _ => None,
        },
    };
    let name = api.connections.delete_vault_item(item).await?;
    let detail = json!({"name": name, "agent": agent});
    let event = Event::by(actor.id, "vault.delete").on(item).detail(detail);
    api.identity.audit(event).await;
    Ok(StatusCode::NO_CONTENT)
}

/// The agent's own items, the shared and personal ones it was given, and those the caller could
/// give it. Someone else's personal item is only named.
#[utoipa::path(get, path = "/api/agents/{id}/vault", operation_id = "agent_vault", params(("id" = Uuid, Path)), responses((status = 200, body = Vec<AgentVaultItem>)))]
async fn agent_items(
    State(api): State<Api>,
    headers: HeaderMap,
    Path(agent): Path<AgentId>,
) -> Result<Json<Vec<AgentVaultItem>>, IdentityError> {
    let actor = super::identity::actor(&api.identity, &headers).await?;
    let views = allowed(&api, &actor, agent, Capability::BrowserView)
        .await
        .is_ok();
    if !views {
        api.identity.operates(&actor, agent.0).await?;
    }
    let mut listed = api.connections.agent_vault(agent, Some(actor.id)).await?;
    // An administrator hands out the shared items; the agent's own are its owner's business.
    listed.retain(|item| views || !item.own);
    Ok(Json(listed))
}

/// Gives the agent an item with explicit grants or takes it away: a shared one for
/// administrators, a personal one for its owner, on agents they manage. An administrator may take
/// someone's personal one away. 409 for an item every agent may use, whose access is changed on
/// the item; 422 when the agent already uses a secret of that name.
#[utoipa::path(put, path = "/api/agents/{id}/vault/{item}", operation_id = "grant_vault_item", params(("id" = Uuid, Path), ("item" = Uuid, Path)), request_body = VaultGrant, responses((status = 204), (status = 409), (status = 422)))]
async fn grant(
    State(api): State<Api>,
    headers: HeaderMap,
    Path((agent, item)): Path<(AgentId, Uuid)>,
    Json(input): Json<VaultGrant>,
) -> Result<StatusCode, ConnectError> {
    let actor = super::identity::actor(&api.identity, &headers).await?;
    api.connections
        .give(actor.id, (Kind::VaultItem, item), agent, input.enabled)
        .await?;
    let detail = json!({"agent": agent.0, "enabled": input.enabled});
    let event = Event::by(actor.id, "vault.grant").on(item).detail(detail);
    api.identity.audit(event).await;
    Ok(StatusCode::NO_CONTENT)
}

/// Types the field at the desktop's focus for the caller, who must hold control; a refusal is
/// 409 with the arbiter's reason. Someone else's personal item is not found.
#[utoipa::path(post, path = "/api/agents/{id}/vault/{item}/fill", operation_id = "fill_vault_item", params(("id" = Uuid, Path), ("item" = Uuid, Path)), request_body = FillVaultItem, responses((status = 204), (status = 409)))]
#[tracing::instrument(skip_all, fields(agent = %agent.0, item = %item))]
async fn fill(
    State(api): State<Api>,
    headers: HeaderMap,
    Path((agent, item)): Path<(AgentId, Uuid)>,
    desktop: Option<Extension<Desktop>>,
    Json(input): Json<FillVaultItem>,
) -> Result<Response, IdentityError> {
    let actor = super::identity::actor(&api.identity, &headers).await?;
    allowed(&api, &actor, agent, Capability::BrowserControl).await?;
    let Some(Extension(desktop)) = desktop else {
        return Err(IdentityError::NotFound);
    };
    let text = api
        .connections
        .vault_fill_text(agent, Some(actor.id), item, (input.field, None, None))
        .await?;
    let text = text.ok_or(IdentityError::NotFound)?;
    match super::desktop::fill(&desktop, agent, item, text, Some(actor.id)).await {
        Ok(Ok(())) => Ok(StatusCode::NO_CONTENT.into_response()),
        Ok(Err(reason)) => Ok(super::refused(&reason)),
        Err(error) => {
            tracing::warn!(?error, "vault fill did not reach the desktop");
            Ok(super::refused("the desktop is unavailable"))
        }
    }
}

/// A personal card's owner settles its payments, administrators a shared card's, whoever's agent
/// asks, and whoever controls the agent's desktop those of its own card.
async fn card_settler(
    api: &Api,
    headers: &HeaderMap,
    agent: AgentId,
    request: Uuid,
) -> Result<Actor, IdentityError> {
    let actor = super::identity::actor(&api.identity, headers).await?;
    let item = api.work.card_fill_item(agent, request).await?;
    editor(api, &actor, item).await?;
    Ok(actor)
}

#[utoipa::path(post, path = "/api/agents/{id}/card-fills/{request}/approve", operation_id = "approve_card_fill", params(("id" = Uuid, Path), ("request" = Uuid, Path)), responses((status = 204), (status = 404)))]
async fn approve_card(
    State(api): State<Api>,
    headers: HeaderMap,
    Path((agent, request)): Path<(AgentId, Uuid)>,
) -> Result<StatusCode, IdentityError> {
    let actor = card_settler(&api, &headers, agent, request).await?;
    api.work
        .settle_card_fill(actor.id, agent, request, None)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(post, path = "/api/agents/{id}/card-fills/{request}/decline", operation_id = "decline_card_fill", params(("id" = Uuid, Path), ("request" = Uuid, Path)), request_body = DeclineCardFill, responses((status = 204), (status = 404)))]
async fn decline_card(
    State(api): State<Api>,
    headers: HeaderMap,
    Path((agent, request)): Path<(AgentId, Uuid)>,
    Json(input): Json<DeclineCardFill>,
) -> Result<StatusCode, IdentityError> {
    let actor = card_settler(&api, &headers, agent, request).await?;
    let reason = input.reason.trim();
    let reason = if reason.is_empty() {
        "no reason given"
    } else {
        reason
    };
    api.work
        .settle_card_fill(actor.id, agent, request, Some(reason))
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
