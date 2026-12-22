//! What administrators and auditors see across everyone: who owns what, and who spends what.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{Actor, Identity, IdentityError};

/// An agent that was given something personal.
#[derive(Debug, Serialize, Deserialize, utoipa::ToSchema)]
pub struct GivenTo {
    pub id: Uuid,
    pub name: String,
}

/// One agent, room, team, connection, MCP server or vault item and its owner.
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct OwnedResource {
    /// `agent`, `room`, `team`, `connection`, `mcp_server` or `vault_item`.
    pub kind: String,
    pub id: Uuid,
    pub name: String,
    pub owner: Uuid,
    pub owner_login: String,
    /// False when the owner is suspended: the resource needs a new owner.
    pub owner_active: bool,
    /// Grants that share it with people or groups.
    pub shares: i64,
    /// One person's own connection, MCP server or vault item, not one shared with everyone.
    pub personal: bool,
    /// A connection's connector, such as `google`; an MCP server's transport; a vault item's kind.
    pub sort: Option<String>,
    /// An agent's `running` or `stopped`; whether a room's or team's agents are `working` or `idle`.
    pub status: Option<String>,
    /// What stopping an agent or closing a team must name.
    pub revision: Option<i64>,
    /// An agent's use this calendar month, or what answering in a room or a team's room took.
    pub month_tokens: Option<i64>,
    pub month_cost_usd: Option<f64>,
    /// The agents something personal was given to.
    #[schema(value_type = Vec<GivenTo>)]
    pub agents: sqlx::types::Json<Vec<GivenTo>>,
}

/// One person's agents' model spend over the period asked for.
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct OwnerSpend {
    pub account: Uuid,
    pub login: String,
    pub agents: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    /// `None` when no price is known for any of the models used.
    pub cost_usd: Option<f64>,
}

impl Identity {
    #[tracing::instrument(skip_all, fields(actor = %actor.id))]
    pub async fn inventory(&self, actor: &Actor) -> Result<Vec<OwnedResource>, IdentityError> {
        self.require_overseer(actor).await?;
        Ok(sqlx::query_as!(
            OwnedResource,
            r#"
            WITH owned AS (
                SELECT 'agent' AS kind, id, name, created_by AS owner, false AS personal, NULL AS sort, NULL::jsonb AS access, desired_state AS status, revision, NULL::uuid AS room
                FROM agents WHERE desired_state <> 'retired'
                UNION ALL
                SELECT 'room', r.id, r.name, r.created_by, false, NULL, NULL, NULL, NULL, r.id
                FROM rooms r
                WHERE NOT r.task AND NOT r.archived AND NOT EXISTS(SELECT 1 FROM teams t WHERE t.room_id = r.id)
                UNION ALL
                SELECT 'team', id, name, created_by, false, NULL, NULL, NULL, revision, room_id FROM teams WHERE deleted_at IS NULL
                UNION ALL
                SELECT 'connection', id, slug, created_by, personal, connector, access, NULL, NULL, NULL FROM connections
                UNION ALL
                SELECT 'mcp_server', id, name, created_by, personal, transport, access, NULL, NULL, NULL FROM mcp_servers
                UNION ALL
                SELECT 'vault_item', id, name, created_by, personal, kind, access, NULL, NULL, NULL FROM vault_items WHERE agent_id IS NULL
            )
            SELECT o.kind AS "kind!", o.id AS "id!", o.name AS "name!", o.owner AS "owner!",
                   h.login AS "owner_login!", h.active AS "owner_active!", o.personal AS "personal!", o.sort,
                   COALESCE(o.status, CASE WHEN o.room IS NOT NULL THEN CASE WHEN EXISTS(
                       SELECT 1 FROM room_messages m JOIN chat_turns t ON t.room_message_id = m.id
                       WHERE m.room_id = o.room AND t.status IN ('queued', 'running', 'delegated', 'waiting')
                   ) THEN 'working' ELSE 'idle' END END) AS status,
                   o.revision, spent.tokens AS month_tokens, spent.cost AS month_cost_usd,
                   (SELECT count(*) FROM access_grants g WHERE g.scope_id = o.id AND g.revoked_at IS NULL) AS "shares!",
                   (SELECT COALESCE(jsonb_agg(jsonb_build_object('id', g.id, 'name', g.name) ORDER BY g.name, g.id), '[]')
                       FROM agents g WHERE o.personal AND o.access->'agents' @> jsonb_build_array(g.id)) AS "agents!: _"
            FROM owned o JOIN human_accounts h ON h.id = o.owner
            LEFT JOIN LATERAL (
                SELECT COALESCE(sum(u.input_tokens + u.output_tokens), 0)::int8 AS tokens, sum(u.cost_usd) AS cost
                FROM usage_events u
                WHERE u.created_at >= date_trunc('month', clock_timestamp(), 'UTC')
                  AND CASE WHEN o.kind = 'agent' THEN u.agent_id = o.id
                      ELSE u.turn_id IN (SELECT t.id FROM room_messages m JOIN chat_turns t ON t.room_message_id = m.id WHERE m.room_id = o.room) END
            ) spent ON o.kind IN ('agent', 'room', 'team')
            ORDER BY h.active, o.kind, lower(o.name)
            "#,
        )
        .fetch_all(&self.pool)
        .await?)
    }

    #[tracing::instrument(skip_all, fields(actor = %actor.id, days))]
    pub async fn spend_by_owner(
        &self,
        actor: &Actor,
        days: i32,
    ) -> Result<Vec<OwnerSpend>, IdentityError> {
        self.require_overseer(actor).await?;
        if !(1..=366).contains(&days) {
            return Err(IdentityError::InvalidInput);
        }
        Ok(sqlx::query_as!(
            OwnerSpend,
            r#"
            SELECT h.id AS "account!", h.login AS "login!",
                   count(DISTINCT g.id) AS "agents!",
                   COALESCE(sum(u.input_tokens), 0)::bigint AS "input_tokens!",
                   COALESCE(sum(u.output_tokens), 0)::bigint AS "output_tokens!",
                   sum(u.cost_usd) AS cost_usd
            FROM human_accounts h
            JOIN agents g ON g.created_by = h.id
            LEFT JOIN usage_events u ON u.agent_id = g.id AND u.created_at > clock_timestamp() - make_interval(days => $1)
            GROUP BY h.id, h.login
            ORDER BY sum(u.cost_usd) DESC NULLS LAST, h.login
            "#,
            days,
        )
        .fetch_all(&self.pool)
        .await?)
    }
}
