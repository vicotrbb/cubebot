//! Machine credential boundary. It never consults human cookies or human session authority.
use super::refused;
use crate::agents::{
    kubernetes::Error,
    runtime::{RuntimeAccess, RuntimeIdentity},
};
use crate::storage::Principal;
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Query, State, ws::WebSocketUpgrade},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use cubebot_protocol::runtime::{
    ActionAsk, AppSecrets, Bootstrap, Broadcast, Broadcasted, Collaborate, Collaborated, Dream,
    DreamEnd, FileShare, Memory, MemoryChange, ProviderKey, REPORT_BYTES, ReleasedSecrets,
    RequestLogin, RoutineAnswer, RoutineCall, RuntimeSession, SkillChange, SkillPackage, VaultFill,
    VaultItem, VaultPut,
};
use uuid::Uuid;

pub(super) fn router(identity: RuntimeIdentity) -> Router {
    Router::new()
        .route("/api/runtime/bootstrap", post(bootstrap))
        .route("/api/runtime/channel", get(channel))
        .route("/api/runtime/memories", get(memories))
        .route(
            "/api/runtime/dreams/{run}",
            post(start_dream).put(finish_dream),
        )
        .route("/api/runtime/dreams/{run}/changes", post(commit_dream))
        .route("/api/runtime/skills/{name}", get(skill))
        .route("/api/runtime/wallpaper", get(wallpaper))
        .route("/api/runtime/people", get(people))
        .route("/api/runtime/apps", get(apps))
        .route("/api/runtime/apps/channel", get(app_channel))
        .route("/api/runtime/provider", get(provider))
        .route("/api/runtime/connections", get(granted_connections))
        .route(
            "/api/runtime/connections/{id}/credential",
            get(connection_credential),
        )
        .route("/api/runtime/turns/{turn}/messages", post(collaborate))
        .route("/api/runtime/turns/{turn}/logins", post(request_login))
        .route("/api/runtime/turns/{turn}/broadcasts", post(broadcast))
        .route("/api/runtime/turns/{turn}/routines", post(routine))
        .route("/api/runtime/turns/{turn}/attachments", post(attach))
        .route(
            "/api/runtime/turns/{turn}/skills",
            post(skill_tool).layer(DefaultBodyLimit::max(160 * 1024)),
        )
        .route("/api/runtime/vault", get(vault).post(vault_put))
        .route("/api/runtime/vault/fills", post(vault_fill))
        .route("/api/runtime/vault/secrets", post(app_secrets))
        .route(
            "/api/runtime/actions",
            post(action_gate).layer(DefaultBodyLimit::max(8 * 1024 * 1024)),
        )
        .route("/api/runtime/actions/{request}/run", post(run_approved))
        .route("/api/runtime/files", get(files).post(upload_file))
        .route(
            "/api/runtime/backups/{backup}/workspace",
            axum::routing::put(backup_workspace),
        )
        .route(
            "/api/runtime/workspace/restore",
            get(workspace_restore).post(workspace_restored),
        )
        .route("/api/runtime/files/{file}/content", get(file_content))
        .route("/api/runtime/files/{file}/shares", post(share_file))
        .route(
            "/api/runtime/dreams/{run}/skills",
            post(commit_dream_skill).layer(DefaultBodyLimit::max(160 * 1024)),
        )
        .layer(DefaultBodyLimit::max(20 * 1024))
        .layer(axum::middleware::map_response(no_store))
        .with_state(identity)
}
async fn apps(
    State(identity): State<RuntimeIdentity>,
    headers: HeaderMap,
) -> Result<Json<Vec<cubebot_protocol::apps::AppSpec>>, Failure> {
    let actor = active(&identity, &headers).await?;
    identity
        .apps
        .specs(actor.agent)
        .await
        .map(Json)
        .map_err(|error| {
            tracing::warn!(?error, "runtime apps request failed");
            Failure(StatusCode::SERVICE_UNAVAILABLE)
        })
}
async fn app_channel(
    State(identity): State<RuntimeIdentity>,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> Result<Response, Failure> {
    let token = bearer(&headers)?.to_owned();
    let actor = identity
        .authenticate(&token, RuntimeAccess::Active)
        .await
        .map_err(Failure::from)?;
    Ok(upgrade
        .max_message_size(64 * 1024)
        .max_frame_size(64 * 1024)
        .on_upgrade(move |socket| async move {
            tokio::select! {
                () = identity.apps.link(actor.agent, socket) => {}
                () = still_active(&identity, &token) => {}
            }
        }))
}
async fn still_active(identity: &RuntimeIdentity, token: &str) {
    let mut every = tokio::time::interval(std::time::Duration::from_secs(30));
    every.tick().await;
    loop {
        every.tick().await;
        if identity
            .authenticate(token, RuntimeAccess::Active)
            .await
            .is_err()
        {
            return;
        }
    }
}
async fn bootstrap(
    State(identity): State<RuntimeIdentity>,
    input: Result<Json<Bootstrap>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<RuntimeSession>, Failure> {
    let Json(input) = input.map_err(|error| Failure(error.status()))?;
    let session = identity
        .bootstrap(&input.token, input.instance)
        .await
        .map_err(Failure::from)?;
    Ok(Json(session.into()))
}
/// Authenticates before upgrading; the channel rechecks the credential while it runs.
async fn channel(
    State(identity): State<RuntimeIdentity>,
    headers: HeaderMap,
    desktop: Option<axum::Extension<crate::agents::sandbox::Desktop>>,
    upgrade: WebSocketUpgrade,
) -> Result<Response, Failure> {
    let token = bearer(&headers)?.to_owned();
    let actor = identity
        .authenticate(&token, RuntimeAccess::Recovery)
        .await
        .map_err(Failure::from)?;
    let desktop = desktop.map(|axum::Extension(desktop)| desktop);
    Ok(upgrade
        .max_message_size(2 * cubebot_protocol::runtime::EVENT_BYTES)
        .on_upgrade(move |socket| identity.serve(token, socket, actor.agent, desktop)))
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct MemoryQuery {
    query: String,
}
async fn memories(
    State(identity): State<RuntimeIdentity>,
    headers: HeaderMap,
    Query(input): Query<MemoryQuery>,
) -> Result<Json<Vec<Memory>>, Failure> {
    let actor = identity
        .authenticate(bearer(&headers)?, RuntimeAccess::Active)
        .await
        .map_err(Failure::from)?;
    if input.query.trim().is_empty() || input.query.len() > 1024 || input.query.contains('\0') {
        return Err(Failure(StatusCode::BAD_REQUEST));
    }
    let found = crate::knowledge::Knowledge::new(identity.pool.clone())
        .search_for_agent(actor.agent, &input.query)
        .await
        .map_err(|error| {
            tracing::warn!(?error, "memory search failed");
            Failure(StatusCode::SERVICE_UNAVAILABLE)
        })?;
    Ok(Json(
        found
            .into_iter()
            .map(|memory| Memory {
                id: memory.id,
                revision: memory.revision,
                content: memory.content,
            })
            .collect(),
    ))
}
async fn start_dream(
    State(identity): State<RuntimeIdentity>,
    headers: HeaderMap,
    Path(run): Path<Uuid>,
) -> Result<Json<Dream>, Failure> {
    let actor = active(&identity, &headers).await?;
    crate::knowledge::start_dream(&identity.pool, identity.connections.as_ref(), &actor, run)
        .await
        .map_err(unavailable)?
        .map(Json)
        .ok_or(Failure(StatusCode::CONFLICT))
}
async fn commit_dream(
    State(identity): State<RuntimeIdentity>,
    headers: HeaderMap,
    Path(run): Path<Uuid>,
    Json(change): Json<MemoryChange>,
) -> Result<StatusCode, Failure> {
    let actor = active(&identity, &headers).await?;
    if !crate::knowledge::valid_change(&change) {
        return Err(Failure(StatusCode::BAD_REQUEST));
    }
    let open = crate::knowledge::commit_dream(&identity.pool, &actor, run, &change)
        .await
        .map_err(unavailable)?;
    Ok(if open {
        StatusCode::NO_CONTENT
    } else {
        StatusCode::CONFLICT
    })
}
async fn commit_dream_skill(
    State(identity): State<RuntimeIdentity>,
    headers: HeaderMap,
    Path(run): Path<Uuid>,
    Json(change): Json<SkillChange>,
) -> Result<StatusCode, Failure> {
    let actor = active(&identity, &headers).await?;
    let metadata =
        crate::knowledge::package(&change.files).ok_or(Failure(StatusCode::BAD_REQUEST))?;
    let open =
        crate::knowledge::commit_dream_skill(&identity.pool, &actor, run, &change, &metadata)
            .await
            .map_err(unavailable)?;
    Ok(if open {
        StatusCode::NO_CONTENT
    } else {
        StatusCode::CONFLICT
    })
}
async fn skill(
    State(identity): State<RuntimeIdentity>,
    headers: HeaderMap,
    Path(name): Path<String>,
) -> Result<Json<SkillPackage>, Failure> {
    let actor = active(&identity, &headers).await?;
    crate::knowledge::skill_packages(&identity.pool, actor.agent, Some(&name), 1)
        .await
        .map_err(unavailable)?
        .pop()
        .map(Json)
        .ok_or(Failure(StatusCode::NOT_FOUND))
}
async fn wallpaper(
    State(identity): State<RuntimeIdentity>,
    headers: HeaderMap,
) -> Result<Response, Failure> {
    let actor = active(&identity, &headers).await?;
    let image = crate::agents::wallpaper(&identity.pool, actor.agent)
        .await
        .map_err(unavailable)?
        .ok_or(Failure(StatusCode::NOT_FOUND))?;
    let content_type = crate::agents::content_type(&image).unwrap_or("application/octet-stream");
    Ok(([(header::CONTENT_TYPE, content_type)], image).into_response())
}
/// The people who can reach this agent, with what they tell agents about themselves.
async fn people(
    State(identity): State<RuntimeIdentity>,
    headers: HeaderMap,
) -> Result<Response, Failure> {
    let actor = active(&identity, &headers).await?;
    let people = crate::identity::profiles::people(&identity.pool, actor.agent.0)
        .await
        .map_err(unavailable)?;
    Ok(Json(people).into_response())
}
async fn collaborate(
    State(identity): State<RuntimeIdentity>,
    headers: HeaderMap,
    Path(turn): Path<Uuid>,
    Json(input): Json<Collaborate>,
) -> Result<Response, Failure> {
    let actor = active(&identity, &headers).await?;
    let created = crate::work::Work::new(identity.pool.clone())
        .collaborate(&actor, turn, &input)
        .await
        .map_err(Failure::from)?;
    Ok(match created {
        Ok(turn) => Json(Collaborated { turn }).into_response(),
        Err(reason) => refused(&reason),
    })
}
async fn request_login(
    State(identity): State<RuntimeIdentity>,
    headers: HeaderMap,
    Path(turn): Path<Uuid>,
    Json(input): Json<RequestLogin>,
) -> Result<Response, Failure> {
    let actor = active(&identity, &headers).await?;
    let recorded = crate::work::Work::new(identity.pool.clone())
        .request_login(&actor, turn, &input)
        .await
        .map_err(Failure::from)?;
    Ok(match recorded {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(reason) => refused(&reason),
    })
}
async fn broadcast(
    State(identity): State<RuntimeIdentity>,
    headers: HeaderMap,
    Path(turn): Path<Uuid>,
    Json(input): Json<Broadcast>,
) -> Result<Response, Failure> {
    let actor = active(&identity, &headers).await?;
    let sent = crate::work::Work::new(identity.pool.clone())
        .agent_broadcast(&actor, turn, &input)
        .await
        .map_err(Failure::from)?;
    Ok(match sent {
        Ok(agents) => Json(Broadcasted { agents }).into_response(),
        Err(reason) => refused(&reason),
    })
}
async fn routine(
    State(identity): State<RuntimeIdentity>,
    headers: HeaderMap,
    Path(turn): Path<Uuid>,
    Json(input): Json<RoutineCall>,
) -> Result<Response, Failure> {
    let actor = active(&identity, &headers).await?;
    let answer = if input.tool.starts_with("app_") {
        identity.apps().tool(&actor, &input).await
    } else {
        crate::work::Work::new(identity.pool.clone())
            .routine_tool(&actor, turn, &input)
            .await
    }
    .map_err(|error| {
        tracing::warn!(?error, "runtime routine request failed");
        Failure(StatusCode::SERVICE_UNAVAILABLE)
    })?;
    Ok(match answer {
        Ok(output) => Json(RoutineAnswer { output }).into_response(),
        Err(reason) => refused(&reason),
    })
}
async fn skill_tool(
    State(identity): State<RuntimeIdentity>,
    headers: HeaderMap,
    Path(turn): Path<Uuid>,
    Json(input): Json<RoutineCall>,
) -> Result<Response, Failure> {
    let actor = active(&identity, &headers).await?;
    let answer = crate::knowledge::Knowledge::new(identity.pool.clone())
        .skill_tool(&actor, turn, &input)
        .await
        .map_err(|error| {
            tracing::warn!(?error, "runtime skill request failed");
            Failure(StatusCode::SERVICE_UNAVAILABLE)
        })?;
    Ok(match answer {
        Ok(output) => Json(RoutineAnswer { output }).into_response(),
        Err(reason) => refused(&reason),
    })
}

async fn attach(
    State(identity): State<RuntimeIdentity>,
    headers: HeaderMap,
    Path(turn): Path<Uuid>,
    Json(input): Json<cubebot_protocol::runtime::AttachFile>,
) -> Result<Response, Failure> {
    let actor = active(&identity, &headers).await?;
    let answer = crate::work::Work::new(identity.pool.clone())
        .attach_file(&actor, turn, input.file)
        .await
        .map_err(|error| {
            tracing::warn!(?error, "runtime attachment request failed");
            Failure(StatusCode::SERVICE_UNAVAILABLE)
        })?;
    Ok(match answer {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(reason) => refused(&reason),
    })
}

fn vault_of(identity: &RuntimeIdentity) -> Result<&crate::connections::Connections, Failure> {
    identity
        .connections
        .as_ref()
        .ok_or(Failure(StatusCode::SERVICE_UNAVAILABLE))
}
fn vault_unavailable(error: crate::identity::IdentityError) -> Failure {
    tracing::warn!(?error, "runtime vault request failed");
    Failure(StatusCode::SERVICE_UNAVAILABLE)
}
/// The agent's current provider material: a subscription's access token, renewed when due.
async fn provider(
    State(identity): State<RuntimeIdentity>,
    headers: HeaderMap,
) -> Result<Json<ProviderKey>, Failure> {
    let actor = active(&identity, &headers).await?;
    let connections = identity
        .connections
        .as_ref()
        .ok_or(Failure(StatusCode::SERVICE_UNAVAILABLE))?;
    let inference = connections.current(actor.agent).await.map_err(|error| {
        tracing::warn!(?error, "runtime provider material unavailable");
        Failure(StatusCode::SERVICE_UNAVAILABLE)
    })?;
    Ok(Json(ProviderKey {
        provider: inference.provider,
        api_key: inference.api_key,
        api_key_expires_at: inference.api_key_expires_at,
    }))
}
async fn granted_connections(
    State(identity): State<RuntimeIdentity>,
    headers: HeaderMap,
) -> Result<Json<Vec<cubebot_protocol::runtime::Connection>>, Failure> {
    let actor = active(&identity, &headers).await?;
    if identity.connections.is_none() {
        return Err(Failure(StatusCode::SERVICE_UNAVAILABLE));
    }
    crate::connections::granted(&identity.pool, actor.agent)
        .await
        .map(Json)
        .map_err(|error| {
            tracing::warn!(?error, "runtime connections unavailable");
            Failure(StatusCode::SERVICE_UNAVAILABLE)
        })
}
/// 404 when the agent may no longer use the connection, 409 when it needs signing in again.
async fn connection_credential(
    State(identity): State<RuntimeIdentity>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<cubebot_protocol::runtime::ConnectionCredential>, Failure> {
    let actor = active(&identity, &headers).await?;
    let connections = identity
        .connections
        .as_ref()
        .ok_or(Failure(StatusCode::SERVICE_UNAVAILABLE))?;
    match connections.runtime_credential(actor.agent, id).await {
        Ok(credential) => Ok(Json(credential)),
        Err(crate::connections::ConnectError::Identity(
            crate::identity::IdentityError::NotFound,
        )) => Err(Failure(StatusCode::NOT_FOUND)),
        Err(crate::connections::ConnectError::Identity(error)) => {
            tracing::warn!(?error, "connection credential unavailable");
            Err(Failure(StatusCode::SERVICE_UNAVAILABLE))
        }
        Err(_) => Err(Failure(StatusCode::CONFLICT)),
    }
}
/// 200 when an approval of this exact call was unused, 202 when a person was asked.
async fn action_gate(
    State(identity): State<RuntimeIdentity>,
    headers: HeaderMap,
    Json(input): Json<ActionAsk>,
) -> Result<Response, Failure> {
    let actor = active(&identity, &headers).await?;
    let gated = crate::work::Work::new(identity.pool.clone())
        .action_gate(&actor, &input)
        .await
        .map_err(action_unavailable)?;
    Ok(match gated {
        Ok(crate::work::ActionGate::Approved) => StatusCode::OK.into_response(),
        Ok(crate::work::ActionGate::Asked) => StatusCode::ACCEPTED.into_response(),
        Err(reason) => refused(&reason),
    })
}
async fn run_approved(
    State(identity): State<RuntimeIdentity>,
    headers: HeaderMap,
    Path(request): Path<Uuid>,
) -> Result<Response, Failure> {
    let actor = active(&identity, &headers).await?;
    let approved = crate::work::Work::new(identity.pool.clone())
        .run_approved(&actor, request)
        .await
        .map_err(action_unavailable)?;
    Ok(match approved {
        Ok(action) => Json(action).into_response(),
        Err(reason) => refused(&reason),
    })
}
fn action_unavailable(error: crate::identity::IdentityError) -> Failure {
    tracing::warn!(?error, "runtime action approval failed");
    Failure(StatusCode::SERVICE_UNAVAILABLE)
}
async fn vault(
    State(identity): State<RuntimeIdentity>,
    headers: HeaderMap,
) -> Result<Json<Vec<VaultItem>>, Failure> {
    let actor = active(&identity, &headers).await?;
    let items = vault_of(&identity)?.runtime_vault(actor.agent).await;
    Ok(Json(items.map_err(vault_unavailable)?))
}
async fn vault_put(
    State(identity): State<RuntimeIdentity>,
    headers: HeaderMap,
    Json(input): Json<VaultPut>,
) -> Result<Response, Failure> {
    let actor = active(&identity, &headers).await?;
    let saved = vault_of(&identity)?.vault_put(actor.agent, &input).await;
    Ok(match saved.map_err(vault_unavailable)? {
        Ok(_) => StatusCode::NO_CONTENT.into_response(),
        Err(reason) => refused(reason),
    })
}
async fn app_secrets(
    State(identity): State<RuntimeIdentity>,
    headers: HeaderMap,
    Json(input): Json<AppSecrets>,
) -> Result<Response, Failure> {
    let actor = active(&identity, &headers).await?;
    let released = vault_of(&identity)?.app_secrets(actor.agent, &input).await;
    Ok(match released.map_err(vault_unavailable)? {
        Ok(secrets) => Json(ReleasedSecrets { secrets }).into_response(),
        Err(reason) => refused(&reason),
    })
}
/// The text never comes back.
#[tracing::instrument(skip_all, fields(item = %input.item))]
async fn vault_fill(
    State(identity): State<RuntimeIdentity>,
    headers: HeaderMap,
    desktop: Option<axum::Extension<crate::agents::sandbox::Desktop>>,
    Json(input): Json<VaultFill>,
) -> Result<Response, Failure> {
    let actor = active(&identity, &headers).await?;
    let vault = vault_of(&identity)?;
    if let Some(answer) = card_answer(&identity, &actor, &input).await? {
        return Ok(answer);
    }
    let site = vault.tried_login_site(actor.agent, input.item).await;
    if let Some(site) = site.map_err(vault_unavailable)?
        && !input
            .page
            .as_deref()
            .is_some_and(|page| crate::connections::same_site(&site, page))
    {
        return Ok(refused(
            "a login is typed only into its own site: open it in the browser and focus the field first",
        ));
    }
    let stated = (input.field, input.page.as_deref(), input.amount.as_deref());
    let text = vault
        .vault_fill_text(actor.agent, None, input.item, stated)
        .await
        .map_err(vault_unavailable)?;
    let Some(text) = text else {
        return Ok(refused(
            "no vault item with this id and field is available to you; a login fills username or secret, a card holder, number, expiry, expiry_month, expiry_year or cvc",
        ));
    };
    let Some(axum::Extension(desktop)) = desktop else {
        return Ok(refused("the desktop is unavailable"));
    };
    match super::desktop::fill(&desktop, actor.agent, input.item, text, None).await {
        Ok(Ok(())) => Ok(StatusCode::NO_CONTENT.into_response()),
        Ok(Err(reason)) => Ok(refused(&reason)),
        Err(error) => {
            tracing::warn!(?error, "vault fill did not reach the desktop");
            Ok(refused("the desktop is unavailable"))
        }
    }
}
async fn card_answer(
    identity: &RuntimeIdentity,
    actor: &crate::agents::runtime::RuntimeActor,
    input: &VaultFill,
) -> Result<Option<Response>, Failure> {
    let card = vault_of(identity)?.card_name(actor.agent, input.item).await;
    let Some(name) = card.map_err(vault_unavailable)? else {
        return Ok(None);
    };
    Ok(match card_gate(identity, actor, input, &name).await? {
        Ok(crate::work::CardGate::Approved) => None,
        Ok(crate::work::CardGate::Asked) => Some(StatusCode::ACCEPTED.into_response()),
        Err(reason) => Some(refused(&reason)),
    })
}
async fn card_gate(
    identity: &RuntimeIdentity,
    actor: &crate::agents::runtime::RuntimeActor,
    input: &VaultFill,
    name: &str,
) -> Result<Result<crate::work::CardGate, String>, Failure> {
    let page = input
        .page
        .as_deref()
        .filter(|page| !crate::connections::host(page).is_empty());
    let Some(page) = page else {
        return Ok(Err(
            "open the checkout page in the browser and click the card field first".into(),
        ));
    };
    let amount = input
        .amount
        .as_deref()
        .map(str::trim)
        .filter(|amount| (1..=100).contains(&amount.len()));
    let Some(amount) = amount else {
        return Ok(Err(
            "state the amount you are about to pay with its currency, such as 49.90 BRL, in amount"
                .into(),
        ));
    };
    let (Some(turn), Some(call)) = (input.turn, input.call) else {
        return Ok(Err("this agent version cannot ask to use a card".into()));
    };
    let ask = crate::work::CardAsk {
        item: input.item,
        name,
        turn,
        call,
        page,
        amount,
    };
    crate::work::Work::new(identity.pool.clone())
        .card_gate(actor, &ask)
        .await
        .map_err(vault_unavailable)
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct FilesQuery {
    parent: Option<Uuid>,
    #[serde(default)]
    shared: bool,
}
type Storage = Option<axum::Extension<crate::storage::Storage>>;
async fn files(
    State(identity): State<RuntimeIdentity>,
    headers: HeaderMap,
    storage: Storage,
    Query(query): Query<FilesQuery>,
) -> Result<Response, Failure> {
    let who = Principal::Agent(active(&identity, &headers).await?.agent);
    let listed = match super::files::configured(storage) {
        Ok(storage) if query.shared => storage.shared(who).await,
        Ok(storage) => storage.list(who, query.parent).await,
        Err(error) => Err(error),
    };
    Ok(listed.map_or_else(super::files::refused, |entries| {
        Json(entries).into_response()
    }))
}
async fn upload_file(
    State(identity): State<RuntimeIdentity>,
    headers: HeaderMap,
    storage: Storage,
    Query(query): Query<super::files::UploadQuery>,
    body: axum::body::Body,
) -> Result<Response, Failure> {
    let who = Principal::Agent(active(&identity, &headers).await?.agent);
    let stored = match super::files::configured(storage) {
        Ok(storage) => super::files::store(&storage, who, query, &headers, body).await,
        Err(error) => Err(error),
    };
    Ok(stored.unwrap_or_else(super::files::refused))
}
async fn file_content(
    State(identity): State<RuntimeIdentity>,
    headers: HeaderMap,
    storage: Storage,
    Path(file): Path<Uuid>,
) -> Result<Response, Failure> {
    let who = Principal::Agent(active(&identity, &headers).await?.agent);
    let opened = match super::files::configured(storage) {
        Ok(storage) => storage.open(who, file).await,
        Err(error) => Err(error),
    };
    Ok(match opened {
        Ok((entry, bytes)) => super::files::download(entry, bytes, &headers).await,
        Err(error) => super::files::refused(error),
    })
}
async fn share_file(
    State(identity): State<RuntimeIdentity>,
    headers: HeaderMap,
    storage: Storage,
    Path(file): Path<Uuid>,
    Json(share): Json<FileShare>,
) -> Result<Response, Failure> {
    let who = Principal::Agent(active(&identity, &headers).await?.agent);
    let shared = match super::files::configured(storage) {
        Ok(storage) => storage.share(who, file, &[share], false).await,
        Err(error) => Err(error),
    };
    Ok(shared.map_or_else(super::files::refused, |shares| Json(shares).into_response()))
}
async fn finish_dream(
    State(identity): State<RuntimeIdentity>,
    headers: HeaderMap,
    Path(run): Path<Uuid>,
    Json(end): Json<DreamEnd>,
) -> Result<StatusCode, Failure> {
    let actor = active(&identity, &headers).await?;
    if end.report.len() > REPORT_BYTES || end.report.contains('\0') {
        return Err(Failure(StatusCode::BAD_REQUEST));
    }
    let ended = crate::knowledge::finish_dream(&identity.pool, &actor, run, &end)
        .await
        .map_err(unavailable)?;
    Ok(if ended {
        StatusCode::NO_CONTENT
    } else {
        StatusCode::CONFLICT
    })
}
type Backups = Option<axum::Extension<crate::backup::Backups>>;
/// This agent's workspace, as a tar stream, for the backup in progress that asked for it.
async fn backup_workspace(
    State(identity): State<RuntimeIdentity>,
    headers: HeaderMap,
    backups: Backups,
    Path(backup): Path<String>,
    body: axum::body::Body,
) -> Result<Response, Failure> {
    use crate::backup::WorkspaceRefusal;
    let actor = active(&identity, &headers).await?;
    let axum::Extension(backups) = backups.ok_or(Failure(StatusCode::CONFLICT))?;
    let received = backups
        .receive_workspace(&backup, actor.agent.0, body.into_data_stream())
        .await;
    match received {
        Ok(()) => Ok(StatusCode::NO_CONTENT.into_response()),
        Err(WorkspaceRefusal::NotAsked) => Err(Failure(StatusCode::CONFLICT)),
        Err(WorkspaceRefusal::Database(error)) => Err(unavailable(error)),
        Err(WorkspaceRefusal::Upload(error)) => {
            tracing::warn!(?error, "workspace backup failed");
            Err(Failure(StatusCode::BAD_GATEWAY))
        }
    }
}
/// The backed-up workspace a restore left for this agent; 204 when there is none. No length is
/// sent, so a stream that ends in a checksum error never looks complete.
async fn workspace_restore(
    State(identity): State<RuntimeIdentity>,
    headers: HeaderMap,
    backups: Backups,
) -> Result<Response, Failure> {
    let actor = recovering(&identity, &headers).await?;
    let Some(axum::Extension(backups)) = backups else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    match backups.workspace_restore(actor.agent.0).await {
        Ok(None) => Ok(StatusCode::NO_CONTENT.into_response()),
        Ok(Some((_, body))) => Ok((
            [(header::CONTENT_TYPE, "application/x-tar")],
            axum::body::Body::from_stream(body),
        )
            .into_response()),
        Err(error) => {
            tracing::warn!(?error, "restored workspace unavailable");
            Err(Failure(StatusCode::BAD_GATEWAY))
        }
    }
}
async fn workspace_restored(
    State(identity): State<RuntimeIdentity>,
    headers: HeaderMap,
    backups: Backups,
    Json(report): Json<cubebot_protocol::runtime::WorkspaceRestored>,
) -> Result<Response, Failure> {
    let actor = recovering(&identity, &headers).await?;
    let axum::Extension(backups) = backups.ok_or(Failure(StatusCode::CONFLICT))?;
    let error = report.error.map(|error| error.chars().take(500).collect());
    if let Err(error) = backups.restored(actor.agent.0, error).await {
        tracing::warn!(?error, "workspace restore not recorded");
        return Err(Failure(StatusCode::SERVICE_UNAVAILABLE));
    }
    Ok(StatusCode::NO_CONTENT.into_response())
}
/// A draining agent still restores its workspace before it can acknowledge the drain.
async fn recovering(
    identity: &RuntimeIdentity,
    headers: &HeaderMap,
) -> Result<crate::agents::runtime::RuntimeActor, Failure> {
    identity
        .authenticate(bearer(headers)?, RuntimeAccess::Recovery)
        .await
        .map_err(Failure::from)
}
async fn active(
    identity: &RuntimeIdentity,
    headers: &HeaderMap,
) -> Result<crate::agents::runtime::RuntimeActor, Failure> {
    identity
        .authenticate(bearer(headers)?, RuntimeAccess::Active)
        .await
        .map_err(Failure::from)
}
fn unavailable(error: sqlx::Error) -> Failure {
    tracing::warn!(?error, "runtime knowledge request failed");
    Failure(StatusCode::SERVICE_UNAVAILABLE)
}
fn bearer(headers: &HeaderMap) -> Result<&str, Failure> {
    super::bearer(headers).ok_or(Failure(StatusCode::UNAUTHORIZED))
}
pub(super) struct Failure(pub(super) StatusCode);
impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        Self(match error {
            Error::Unauthorized => StatusCode::UNAUTHORIZED,
            Error::Conflict => StatusCode::CONFLICT,
            Error::Busy => StatusCode::TOO_MANY_REQUESTS,
            Error::InvalidConfiguration | Error::Configuration(_) => StatusCode::BAD_REQUEST,
            _ => StatusCode::SERVICE_UNAVAILABLE,
        })
    }
}
impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        (
            self.0,
            Json(serde_json::json!({"error":"runtime_identity_unavailable"})),
        )
            .into_response()
    }
}

async fn no_store(mut response: Response) -> Response {
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("no-store"),
    );
    if response.status() == StatusCode::TOO_MANY_REQUESTS {
        response.headers_mut().insert(
            header::RETRY_AFTER,
            axum::http::HeaderValue::from_static("1"),
        );
    }
    response
}
