//! Whose a connection, MCP server or vault item is, and who may do what with it
//! (docs/adr/identity.md#personal-connections-mcp-servers-and-vault-items).
use super::{Access, Connections, ProviderAccess, native::ConnectError, validate_access};
use crate::{
    agents::AgentId,
    identity::{IdentityError, administrator},
};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

/// What a person may do to something agents are given: a shared one is every administrator's to
/// manage, a personal one its owner's alone. An administrator may still take a personal one away.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Authority {
    Manage,
    Withdraw,
}

/// A shared account, MCP server or vault item, as someone whose agents may use it sees it.
#[derive(serde::Serialize, utoipa::ToSchema)]
pub struct SharedService {
    pub id: Uuid,
    /// `connection`, `mcp_server` or `vault_item`.
    pub kind: String,
    pub name: String,
    /// The connector, such as `google`; an MCP server's transport; a vault item's kind.
    pub sort: String,
    /// The caller's agents that may use it.
    pub agents: Vec<Uuid>,
}

/// The kinds of thing people give agents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Connection,
    McpServer,
    VaultItem,
}

impl Kind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Connection => "connection",
            Self::McpServer => "mcp_server",
            Self::VaultItem => "vault_item",
        }
    }
}

impl Connections {
    /// What `actor` may do to an item; not found when it is not theirs to know of.
    pub async fn authority(&self, actor: Uuid, item: Uuid) -> Result<Authority, IdentityError> {
        let row = sqlx::query!(
            r#"
            SELECT i.personal AS "personal!", i.owner IS NOT DISTINCT FROM a.id AS "own!",
                a.role = 'administrator' AS "administrator!",
                a.role NOT IN ('administrator', 'member') AS "guest!"
            FROM (
                SELECT id, personal, created_by AS owner FROM connections
                UNION ALL SELECT id, personal, created_by FROM mcp_servers
                UNION ALL SELECT id, personal, created_by FROM vault_items WHERE agent_id IS NULL
            ) i JOIN human_accounts a ON a.id = $1 AND a.active
            WHERE i.id = $2
            "#,
            actor,
            item,
        )
        .fetch_optional(&self.pool)
        .await?
        .ok_or(IdentityError::NotFound)?;
        match (row.personal, row.own, row.administrator) {
            // Someone made a guest keeps nothing in use, and may still remove what they had.
            (true, true, _) if row.guest => Ok(Authority::Withdraw),
            (true, true, _) | (false, _, true) => Ok(Authority::Manage),
            (true, false, true) => Ok(Authority::Withdraw),
            _ => Err(IdentityError::NotFound),
        }
    }

    /// Refuses anyone who may not use, edit or sign in the item again.
    pub async fn manages(&self, actor: Uuid, item: Uuid) -> Result<(), IdentityError> {
        match self.authority(actor, item).await? {
            Authority::Manage => Ok(()),
            Authority::Withdraw => Err(IdentityError::Forbidden),
        }
    }

    /// Gives an item with explicit grants to one agent or takes it away. Whoever may take a
    /// personal one away, only its owner gives it, to an agent they manage. A conflict when every
    /// agent has it.
    #[tracing::instrument(skip_all, fields(actor = %actor, item = %item, agent = %agent.0))]
    pub async fn give(
        &self,
        actor: Uuid,
        (kind, item): (Kind, Uuid),
        agent: AgentId,
        granted: bool,
    ) -> Result<(), ConnectError> {
        if self.authority(actor, item).await? == Authority::Withdraw && granted {
            return Err(IdentityError::Forbidden.into());
        }
        let mut tx = self.pool.begin().await?;
        let row = sqlx::query!(
            r#"
            WITH c AS (
                SELECT access, personal, created_by AS owner, slug AS name, 'connection' AS clashes
                FROM connections WHERE $2 = 'connection' AND id = $1 FOR UPDATE
            ), m AS (
                SELECT access, personal, created_by AS owner, name, 'mcp_server' AS clashes
                FROM mcp_servers WHERE $2 = 'mcp_server' AND id = $1 FOR UPDATE
            ), v AS (
                SELECT access, personal, created_by AS owner, name, kind AS clashes
                FROM vault_items WHERE $2 = 'vault_item' AND id = $1 AND agent_id IS NULL FOR UPDATE
            )
            SELECT access AS "access!: Access", personal AS "personal!", owner, name AS "name!", clashes AS "clashes!"
            FROM (SELECT * FROM c UNION ALL SELECT * FROM m UNION ALL SELECT * FROM v) i
            "#,
            item,
            kind.as_str(),
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(IdentityError::NotFound)?;
        let owner = row.owner.filter(|_| row.personal);
        let access = regranted(&row.access, agent.0, granted)?;
        let clashes = (row.clashes.as_str(), item);
        may_change(
            &mut tx,
            owner,
            (&row.access, &access),
            clashes,
            (&row.name, false),
        )
        .await?;
        sqlx::query!(
            r#"
            WITH c AS (
                UPDATE connections SET access = $3, updated_at = clock_timestamp() WHERE $2 = 'connection' AND id = $1
            ), m AS (
                UPDATE mcp_servers SET access = $3, updated_at = clock_timestamp() WHERE $2 = 'mcp_server' AND id = $1
            )
            UPDATE vault_items SET access = $3, updated_at = clock_timestamp() WHERE $2 = 'vault_item' AND id = $1
            "#,
            item,
            kind.as_str(),
            sqlx::types::Json(&access) as _,
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// What administrators share that agents `viewer` manages may use, by name only.
    pub async fn shared_services(&self, viewer: Uuid) -> Result<Vec<SharedService>, IdentityError> {
        Ok(sqlx::query_as!(
            SharedService,
            r#"
            SELECT s.id AS "id!", s.kind AS "kind!", s.name AS "name!", s.sort AS "sort!",
                array_agg(g.id ORDER BY g.name, g.id) AS "agents!"
            FROM agents g CROSS JOIN LATERAL (
                SELECT id, 'connection' AS kind, slug AS name, connector AS sort FROM connections
                WHERE NOT personal AND agent_may_use(access, personal, created_by, g.id)
                UNION ALL
                SELECT m.id, 'mcp_server', m.name, m.transport FROM agent_mcp_servers(g.id) u JOIN mcp_servers m ON m.id = u.id
                WHERE NOT m.personal
                UNION ALL
                SELECT v.id, 'vault_item', v.name, v.kind FROM agent_vault_items(g.id) u JOIN vault_items v ON v.id = u.id
                WHERE NOT v.personal AND v.agent_id IS NULL
            ) s
            WHERE g.desired_state <> 'retired' AND EXISTS(SELECT 1 FROM effective_human_grants p WHERE p.actor_id = $1
                AND p.scope_kind = 'agent' AND p.scope_id = g.id AND p.capability = 'agent.manage')
            GROUP BY s.id, s.kind, s.name, s.sort
            ORDER BY s.kind, s.name
            "#,
            viewer,
        )
        .fetch_all(&self.pool)
        .await?)
    }

    /// Whether something `actor` adds is theirs alone, as it is unless they ask otherwise; only
    /// administrators share with everyone.
    pub(super) async fn personal(
        &self,
        actor: Uuid,
        wanted: Option<bool>,
    ) -> Result<bool, IdentityError> {
        let personal = wanted.unwrap_or(true);
        if !personal {
            administrator(&self.pool, actor).await?;
        }
        Ok(personal)
    }
}

/// The access a new item starts with. A personal one opens to none of its owner's agents until
/// they choose, and never to one they do not manage.
pub(super) async fn first_access(
    tx: &mut Transaction<'_, Postgres>,
    owner: Option<Uuid>,
    wanted: Option<ProviderAccess>,
) -> Result<ProviderAccess, IdentityError> {
    let nobody = ProviderAccess::ExplicitGrants { agents: Vec::new() };
    let access = match owner {
        Some(_) => wanted.unwrap_or(nobody),
        None => wanted.unwrap_or_default(),
    };
    may_open(tx, owner, None, &access).await?;
    Ok(access)
}

/// Whether an item's access may become `access`. A personal one (`owner`'s) opens only to agents
/// its owner manages; a grant that stopped working may stay while others change.
pub(super) async fn may_open(
    tx: &mut Transaction<'_, Postgres>,
    owner: Option<Uuid>,
    current: Option<&ProviderAccess>,
    access: &ProviderAccess,
) -> Result<(), IdentityError> {
    let kept = current.and_then(|access| chosen(access).ok());
    let kept = kept.unwrap_or_default();
    // Only what is new is checked, so a list that grew past the limit one by one still changes.
    let added: Vec<Uuid> = match (access, owner) {
        (ProviderAccess::ExplicitGrants { agents }, _) => agents
            .iter()
            .filter(|agent| !kept.contains(agent))
            .copied()
            .collect(),
        (ProviderAccess::AllAgents, None) => return Ok(()),
        (ProviderAccess::AllAgents, Some(_)) => return Err(IdentityError::InvalidInput),
    };
    let asked = ProviderAccess::ExplicitGrants {
        agents: added.clone(),
    };
    validate_access(tx, &asked).await?;
    let Some(owner) = owner else {
        return Ok(());
    };
    let usable = sqlx::query_scalar!(
        r#"SELECT COALESCE(bool_and(personal_usable($1, n.id)), true) AS "usable!" FROM unnest($2::uuid[]) n(id)"#,
        owner,
        &added,
    )
    .fetch_one(&mut **tx)
    .await?;
    usable.then_some(()).ok_or(IdentityError::Forbidden)
}

/// Refuses a personal MCP server or secret (`clashes` says which) under a name one of `agents`
/// already uses for another: tools and apps go by name, so one of the two would vanish.
pub(super) async fn unclaimed(
    tx: &mut Transaction<'_, Postgres>,
    (clashes, item): (&str, Uuid),
    name: &str,
    agents: &[Uuid],
) -> Result<(), ConnectError> {
    let taken = sqlx::query!(
        r#"
        SELECT g.name AS "agent!", o.whose AS "whose!"
        FROM agents g CROSS JOIN LATERAL (
            SELECT CASE WHEN s.personal THEN 'someone''s personal' ELSE 'the shared' END AS whose
            FROM agent_mcp_servers(g.id) u JOIN mcp_servers s ON s.id = u.id
            WHERE $1 = 'mcp_server' AND u.name = $3 AND u.id <> $2
            UNION ALL
            SELECT CASE WHEN v.agent_id IS NOT NULL THEN 'its own' WHEN v.personal THEN 'someone''s personal' ELSE 'the shared' END
            FROM agent_vault_items(g.id) u JOIN vault_items v ON v.id = u.id
            WHERE $1 = 'secret' AND u.kind = 'secret' AND u.name = $3 AND u.id <> $2
        ) o
        WHERE g.id = ANY($4) LIMIT 1
        "#,
        clashes,
        item,
        name,
        agents,
    )
    .fetch_optional(&mut **tx)
    .await?;
    let Some(taken) = taken else {
        return Ok(());
    };
    let what = if clashes == "secret" {
        "secret"
    } else {
        "MCP server"
    };
    Err(ConnectError::Refused(format!(
        "{} already uses {} {what} named {name}. Rename yours first.",
        taken.agent, taken.whose
    )))
}

/// Whether an item's access and name may change as asked. Agents a personal one keeps under the same
/// name are not asked about again: a shared one may have taken the name since.
pub(super) async fn may_change(
    tx: &mut Transaction<'_, Postgres>,
    owner: Option<Uuid>,
    (current, access): (&ProviderAccess, &ProviderAccess),
    clashes: (&str, Uuid),
    (name, renamed): (&str, bool),
) -> Result<(), ConnectError> {
    may_open(tx, owner, Some(current), access).await?;
    if owner.is_none() {
        return Ok(());
    }
    let kept = chosen(current)?;
    let new: Vec<Uuid> = chosen(access)?
        .iter()
        .filter(|agent| renamed || !kept.contains(agent))
        .copied()
        .collect();
    // The refusal says what an agent uses, so only agents the owner manages are looked at.
    let managed = sqlx::query_scalar!(
        r#"SELECT n.id AS "id!" FROM unnest($2::uuid[]) n(id) WHERE personal_usable($1, n.id)"#,
        owner,
        &new,
    )
    .fetch_all(&mut **tx)
    .await?;
    unclaimed(tx, clashes, name, &managed).await
}

/// The agents explicit grants name; a personal item never opens to every agent.
pub(super) fn chosen(access: &ProviderAccess) -> Result<&[Uuid], IdentityError> {
    match access {
        ProviderAccess::ExplicitGrants { agents } => Ok(agents),
        ProviderAccess::AllAgents => Err(IdentityError::InvalidInput),
    }
}

/// `access` after one agent is given the item or loses it; a conflict when every agent has it.
pub(super) fn regranted(
    access: &ProviderAccess,
    agent: Uuid,
    granted: bool,
) -> Result<ProviderAccess, IdentityError> {
    let mut agents = chosen(access)
        .map_err(|_| IdentityError::Conflict)?
        .to_vec();
    agents.retain(|other| *other != agent);
    if granted {
        agents.push(agent);
    }
    Ok(ProviderAccess::ExplicitGrants { agents })
}
