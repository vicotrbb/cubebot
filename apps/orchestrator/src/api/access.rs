use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::{get, post},
};
use serde::Deserialize;
use uuid::Uuid;

use crate::identity::{
    Identity, IdentityError, Receipt,
    access::{AccessExplanation, Capability, GrantRequest, GrantSummary, RevokeGrant, Scope},
    groups::{CreateGroup, DeleteGroup, GroupId, GroupRole, MembershipChange},
};

#[derive(utoipa::OpenApi)]
#[openapi(paths(
    groups,
    create_group,
    membership,
    delete_group,
    group_role,
    grants,
    grant,
    revoke,
    explain,
    receipt,
    events,
    audit_log
))]
pub(super) struct Doc;

pub fn router(identity: Identity) -> Router {
    Router::new()
        .route("/api/identity/groups", get(groups).post(create_group))
        .route("/api/identity/groups/membership", post(membership))
        .route("/api/identity/groups/delete", post(delete_group))
        .route("/api/identity/groups/role", post(group_role))
        .route("/api/identity/access/grants", get(grants).post(grant))
        .route("/api/identity/access/revoke", post(revoke))
        .route("/api/identity/access/explain", post(explain))
        .route("/api/identity/access/events", get(events))
        .route("/api/audit", get(audit_log))
        .route("/api/identity/commands/{kind}/{request_id}", get(receipt))
        .with_state(identity)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GroupCursor {
    after: Option<GroupId>,
}

#[utoipa::path(get, path = "/api/identity/groups", params(("after" = Option<Uuid>, Query)), responses((status = 200, body = Vec<crate::identity::groups::Group>)))]
async fn groups(
    State(identity): State<Identity>,
    headers: HeaderMap,
    Query(cursor): Query<GroupCursor>,
) -> Result<impl IntoResponse, IdentityError> {
    let actor = super::identity::actor(&identity, &headers).await?;
    Ok(no_store(identity.groups(&actor, cursor.after).await?))
}

#[utoipa::path(post, path = "/api/identity/groups", request_body = CreateGroup, responses((status = 201, body = Receipt)))]
async fn create_group(
    State(identity): State<Identity>,
    headers: HeaderMap,
    Json(input): Json<CreateGroup>,
) -> Result<impl IntoResponse, IdentityError> {
    let actor = super::identity::actor(&identity, &headers).await?;
    Ok((
        StatusCode::CREATED,
        no_store(identity.create_group(&actor, &input).await?),
    ))
}

#[utoipa::path(post, path = "/api/identity/groups/membership", request_body = MembershipChange, responses((status = 200, body = Receipt)))]
async fn membership(
    State(identity): State<Identity>,
    headers: HeaderMap,
    Json(input): Json<MembershipChange>,
) -> Result<impl IntoResponse, IdentityError> {
    let actor = super::identity::actor(&identity, &headers).await?;
    Ok(no_store(identity.change_membership(&actor, &input).await?))
}

#[utoipa::path(post, path = "/api/identity/groups/delete", request_body = DeleteGroup, responses((status = 200, body = Receipt)))]
async fn delete_group(
    State(identity): State<Identity>,
    headers: HeaderMap,
    Json(input): Json<DeleteGroup>,
) -> Result<impl IntoResponse, IdentityError> {
    let actor = super::identity::actor(&identity, &headers).await?;
    Ok(no_store(identity.delete_group(&actor, &input).await?))
}

/// Gives a group's members a role; only the installation owner maps a group to administrators or auditors.
#[utoipa::path(post, path = "/api/identity/groups/role", request_body = GroupRole, responses((status = 200, body = Receipt)))]
async fn group_role(
    State(identity): State<Identity>,
    headers: HeaderMap,
    Json(input): Json<GroupRole>,
) -> Result<impl IntoResponse, IdentityError> {
    let actor = super::identity::actor(&identity, &headers).await?;
    Ok(no_store(identity.set_group_role(&actor, &input).await?))
}

/// Every grant in force; administrators and auditors.
#[utoipa::path(get, path = "/api/identity/access/grants", operation_id = "list_grants", responses((status = 200, body = Vec<GrantSummary>)))]
async fn grants(
    State(identity): State<Identity>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, IdentityError> {
    let actor = super::identity::actor(&identity, &headers).await?;
    Ok(no_store(identity.grants(&actor).await?))
}

#[utoipa::path(post, path = "/api/identity/access/grants", request_body = GrantRequest, responses((status = 201, body = Receipt)))]
async fn grant(
    State(identity): State<Identity>,
    headers: HeaderMap,
    Json(input): Json<GrantRequest>,
) -> Result<impl IntoResponse, IdentityError> {
    let actor = super::identity::actor(&identity, &headers).await?;
    Ok((
        StatusCode::CREATED,
        no_store(identity.grant(&actor, &input).await?),
    ))
}

#[utoipa::path(post, path = "/api/identity/access/revoke", request_body = RevokeGrant, responses((status = 200, body = Receipt)))]
async fn revoke(
    State(identity): State<Identity>,
    headers: HeaderMap,
    Json(input): Json<RevokeGrant>,
) -> Result<impl IntoResponse, IdentityError> {
    let actor = super::identity::actor(&identity, &headers).await?;
    Ok(no_store(identity.revoke_grant(&actor, &input).await?))
}

#[derive(Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
struct Explain {
    scope: Scope,
    capability: Capability,
}

/// The caller's own access on a scope, with the grants that give it.
#[utoipa::path(post, path = "/api/identity/access/explain", request_body = Explain, responses((status = 200, body = AccessExplanation)))]
async fn explain(
    State(identity): State<Identity>,
    headers: HeaderMap,
    Json(input): Json<Explain>,
) -> Result<impl IntoResponse, IdentityError> {
    let actor = super::identity::actor(&identity, &headers).await?;
    let explanation: AccessExplanation = identity
        .explain_access(&actor, input.scope, input.capability)
        .await?;
    Ok(no_store(explanation))
}

#[utoipa::path(get, path = "/api/identity/commands/{kind}/{request_id}", params(("kind" = String, Path), ("request_id" = Uuid, Path)), responses((status = 200, body = Receipt)))]
async fn receipt(
    State(identity): State<Identity>,
    headers: HeaderMap,
    Path((kind, request_id)): Path<(String, Uuid)>,
) -> Result<impl IntoResponse, IdentityError> {
    let actor = super::identity::actor(&identity, &headers).await?;
    let receipt: Receipt = identity.command_receipt(&actor, &kind, request_id).await?;
    Ok(no_store(receipt))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EventCursor {
    #[serde(default)]
    after: i64,
}

#[utoipa::path(get, path = "/api/identity/access/events", operation_id = "access_events", params(("after" = Option<i64>, Query)), responses((status = 200, body = Vec<crate::identity::IdentityEvent>)))]
async fn events(
    State(identity): State<Identity>,
    headers: HeaderMap,
    Query(cursor): Query<EventCursor>,
) -> Result<impl IntoResponse, IdentityError> {
    let actor = super::identity::actor(&identity, &headers).await?;
    Ok(no_store(
        identity.access_events(&actor, cursor.after).await?,
    ))
}

/// The installation audit log, newest first; administrators and auditors. Administrators get no private text.
#[utoipa::path(get, path = "/api/audit", operation_id = "audit_log", params(crate::identity::audit::AuditQuery), responses((status = 200, body = Vec<crate::identity::audit::AuditEntry>)))]
async fn audit_log(
    State(identity): State<Identity>,
    headers: HeaderMap,
    Query(query): Query<crate::identity::audit::AuditQuery>,
) -> Result<impl IntoResponse, IdentityError> {
    let actor = super::identity::actor(&identity, &headers).await?;
    Ok(no_store(identity.audit_log(&actor, &query).await?))
}

fn no_store(value: impl serde::Serialize) -> impl IntoResponse {
    ([("cache-control", "no-store")], Json(value))
}
