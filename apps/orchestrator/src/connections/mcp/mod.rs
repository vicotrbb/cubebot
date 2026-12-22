//! Secrets are sealed per server: people see names only, and values leave this module only in the
//! turn delivered to an agent with access. Callers authorize people.
mod discovery;
mod sign_in;

use super::{
    Access, ConnectError, Connections, ProviderAccess,
    given::{chosen, first_access, may_change, unclaimed},
    vault::sealing_context,
};
use crate::{agents::AgentId, identity::IdentityError};
use cubebot_protocol::runtime::McpServer;
use serde::{Deserialize, Serialize};
use sqlx::{Postgres, Transaction};
use std::collections::BTreeMap;
use uuid::Uuid;

pub(super) use sign_in::SignIn;
pub use sign_in::callback;

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum McpTransport {
    /// A program the agent runs as its tool user, speaking JSON-RPC on standard I/O.
    Stdio,
    /// A remote Streamable HTTP endpoint.
    Http,
}

#[derive(Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SaveMcpServer {
    /// Letters, digits or hyphens, at most 32; the server's tools are offered as `<name>__<tool>`.
    pub name: String,
    pub transport: McpTransport,
    /// Stdio only: the program, found on the tool user's PATH.
    #[serde(default)]
    pub command: Option<String>,
    /// Stdio only.
    #[serde(default)]
    pub args: Vec<String>,
    /// HTTP only: an `https://` or `http://` endpoint.
    #[serde(default)]
    pub url: Option<String>,
    /// Environment variables (stdio) or request headers (HTTP), stored encrypted. Required on
    /// create, where it may be empty; an update without it keeps the current ones, unless the
    /// transport changes.
    #[serde(default)]
    pub secrets: Option<BTreeMap<String, String>>,
    /// The person's own server, for agents they manage and choose, unless false: then it is shared
    /// with everyone, which only administrators do. An update keeps it as it is.
    #[serde(default)]
    pub personal: Option<bool>,
    /// When absent on create, no agent for a personal server and every agent for a shared one;
    /// unchanged on update.
    #[serde(default)]
    pub access: Option<ProviderAccess>,
}

#[derive(Serialize, utoipa::ToSchema)]
pub struct McpServerSummary {
    pub id: Uuid,
    pub name: String,
    pub transport: McpTransport,
    pub command: Option<String>,
    pub args: Vec<String>,
    pub url: Option<String>,
    /// The environment variable or header names; their values are never returned.
    pub secret_names: Vec<String>,
    #[schema(value_type = ProviderAccess)]
    pub access: Access,
    /// One person's own server, usable only by agents they manage.
    pub personal: bool,
    /// Who added it.
    pub owner: Uuid,
    /// The agents a personal server was granted to and no longer serves, because its owner
    /// stopped managing them or may not own things now.
    pub paused: Vec<Uuid>,
    /// The agents that use another server of the same name instead of this one.
    pub hidden: Vec<Uuid>,
    /// It signs in with OAuth; the orchestrator renews its token.
    pub signed_in: bool,
    /// When the current access token expires.
    pub expires_at: Option<String>,
    /// Why the sign-in stopped working or is being retried.
    pub problem: Option<String>,
}

/// A server as one agent's Connections tab shows it.
#[derive(Serialize, utoipa::ToSchema)]
pub struct AgentMcpServer {
    pub id: Uuid,
    pub name: String,
    pub transport: McpTransport,
    /// Every agent may use it; access is changed on the server, not per agent.
    pub all_agents: bool,
    /// This agent may use it.
    pub enabled: bool,
    pub personal: bool,
    pub owner: Uuid,
    /// It was granted, but its owner does not manage this agent now, so it stopped working.
    pub paused: bool,
    /// This agent uses another server of the same name instead.
    pub hidden: bool,
}

struct Row {
    id: Uuid,
    name: String,
    transport: String,
    command: Option<String>,
    args: sqlx::types::Json<Vec<String>>,
    url: Option<String>,
    secret_names: sqlx::types::Json<Vec<String>>,
    access: Access,
    personal: bool,
    owner: Uuid,
    paused: Vec<Uuid>,
    hidden: Vec<Uuid>,
    signed_in: bool,
    expires_at: Option<String>,
    problem: Option<String>,
}

impl From<Row> for McpServerSummary {
    fn from(row: Row) -> Self {
        Self {
            id: row.id,
            name: row.name,
            transport: transport(&row.transport),
            command: row.command,
            args: row.args.0,
            url: row.url,
            secret_names: row.secret_names.0,
            access: row.access,
            personal: row.personal,
            owner: row.owner,
            paused: row.paused,
            hidden: row.hidden,
            signed_in: row.signed_in,
            expires_at: row.expires_at,
            problem: row.problem,
        }
    }
}

fn transport(stored: &str) -> McpTransport {
    match stored {
        "stdio" => McpTransport::Stdio,
        _ => McpTransport::Http,
    }
}

fn stored(transport: McpTransport) -> &'static str {
    match transport {
        McpTransport::Stdio => "stdio",
        McpTransport::Http => "http",
    }
}

pub fn problem(input: &SaveMcpServer) -> Option<&'static str> {
    let name = &input.name;
    if name.is_empty()
        || name.len() > 32
        || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return Some("a name is 1 to 32 letters, digits or hyphens");
    }
    match input.transport {
        McpTransport::Stdio => stdio_problem(input),
        McpTransport::Http => http_problem(input),
    }
    .or_else(|| secrets_problem(input))
}

fn plain(text: &str, limit: usize) -> bool {
    !text.trim().is_empty() && text.len() <= limit && !text.contains('\0')
}

fn stdio_problem(input: &SaveMcpServer) -> Option<&'static str> {
    if input.url.is_some() || !input.command.as_deref().is_some_and(|c| plain(c, 4096)) {
        return Some("a stdio server has a command and no URL");
    }
    let args = input.args.len() <= 64
        && input
            .args
            .iter()
            .all(|arg| arg.len() <= 4096 && !arg.contains('\0'));
    (!args).then_some("a stdio server has at most 64 arguments of up to 4096 bytes")
}

fn http_problem(input: &SaveMcpServer) -> Option<&'static str> {
    let url = input.url.as_deref().unwrap_or_default();
    let web = url.starts_with("https://") || url.starts_with("http://");
    if input.command.is_some()
        || !input.args.is_empty()
        || !web
        || !plain(url, 2048)
        || url.contains(char::is_whitespace)
    {
        return Some("an HTTP server has an http:// or https:// URL and no command");
    }
    None
}

fn secrets_problem(input: &SaveMcpServer) -> Option<&'static str> {
    let secrets = input.secrets.as_ref()?;
    let stdio = input.transport == McpTransport::Stdio;
    let named = |name: &str| {
        let starts = name
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_');
        let rest = name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || (!stdio && b == b'-'));
        name.len() <= 128 && (starts || !stdio) && !name.is_empty() && rest
    };
    let valued = |value: &String| value.len() <= 8192 && !value.contains(['\0', '\r', '\n']);
    if secrets.len() > 32
        || !secrets
            .iter()
            .all(|(name, value)| named(name) && valued(value))
    {
        return Some(if stdio {
            "environment variables are named like SHELL_NAMES, at most 32, with single-line values"
        } else {
            "headers are named with letters, digits and hyphens, at most 32, with single-line values"
        });
    }
    None
}

impl Connections {
    async fn seal_secrets<'e>(
        &self,
        db: impl sqlx::PgExecutor<'e>,
        server: Uuid,
        secrets: &BTreeMap<String, String>,
    ) -> Result<Vec<u8>, IdentityError> {
        let context = sealing_context(db, "mcp", server).await?;
        let plain = serde_json::to_vec(secrets).map_err(|_| IdentityError::InvalidInput)?;
        self.credentials
            .encrypt(&plain, &context)
            .map_err(|error| IdentityError::CredentialUnavailable(Some(error.into())))
    }

    async fn open_secrets<'e>(
        &self,
        db: impl sqlx::PgExecutor<'e>,
        server: Uuid,
        sealed: &[u8],
    ) -> Result<BTreeMap<String, String>, IdentityError> {
        let context = sealing_context(db, "mcp", server).await?;
        let plain = self
            .credentials
            .decrypt(sealed, &context)
            .map_err(|error| IdentityError::CredentialUnavailable(Some(error.into())))?;
        serde_json::from_slice(&plain).map_err(|_| IdentityError::CredentialUnavailable(None))
    }

    /// `viewer`'s own servers, and the shared ones for administrators.
    #[tracing::instrument(skip_all)]
    pub async fn mcp_servers(&self, viewer: Uuid) -> Result<Vec<McpServerSummary>, IdentityError> {
        self.mcp_summaries(None, Some(viewer)).await
    }

    async fn mcp_summaries(
        &self,
        one: Option<Uuid>,
        viewer: Option<Uuid>,
    ) -> Result<Vec<McpServerSummary>, IdentityError> {
        Ok(sqlx::query_as!(
            Row,
            r#"
            SELECT id, name, transport, command, args AS "args!: _", url,
                secret_names AS "secret_names!: _", access AS "access!: Access", personal, created_by AS owner,
                paused_agents(access, personal, created_by) AS "paused!",
                ARRAY(SELECT g.id FROM agents g CROSS JOIN LATERAL agent_mcp_servers(g.id) u
                    WHERE s.personal AND s.access->'agents' @> jsonb_build_array(g.id) AND u.id = s.id AND NOT u.used
                    ORDER BY g.name, g.id) AS "hidden!",
                oauth IS NOT NULL AS "signed_in!", (to_jsonb(expires_at) #>> '{}') AS expires_at, problem
            FROM mcp_servers s
            WHERE ($1::uuid IS NULL OR id = $1) AND ($2::uuid IS NULL OR CASE WHEN personal THEN created_by = $2
                ELSE EXISTS(SELECT 1 FROM human_accounts a WHERE a.id = $2 AND a.active AND a.role = 'administrator') END)
            ORDER BY name
            "#,
            one,
            viewer,
        )
        .fetch_all(&self.pool)
        .await?
        .into_iter()
        .map(McpServerSummary::from)
        .collect())
    }

    async fn mcp_summary(&self, server: Uuid) -> Result<McpServerSummary, IdentityError> {
        self.mcp_summaries(Some(server), None)
            .await?
            .pop()
            .ok_or(IdentityError::NotFound)
    }

    #[tracing::instrument(skip_all, fields(actor = %actor))]
    pub async fn create_mcp_server(
        &self,
        actor: Uuid,
        input: &SaveMcpServer,
    ) -> Result<McpServerSummary, ConnectError> {
        checked(input)?;
        let secrets = input.secrets.as_ref().ok_or(IdentityError::InvalidInput)?;
        let personal = self.personal(actor, input.personal).await?;
        let id = Uuid::new_v4();
        let mut tx = self.pool.begin().await?;
        let owner = personal.then_some(actor);
        let access = first_access(&mut tx, owner, input.access.clone()).await?;
        if personal {
            unclaimed(&mut tx, ("mcp_server", id), &input.name, chosen(&access)?).await?;
        }
        let ciphertext = self.seal_secrets(&mut *tx, id, secrets).await?;
        let names: Vec<&String> = secrets.keys().collect();
        sqlx::query!(
            r#"
            INSERT INTO mcp_servers (id, name, transport, command, args, url, secret_names, ciphertext, access, created_by, personal)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
            "#,
            id,
            input.name,
            stored(input.transport),
            input.command,
            sqlx::types::Json(&input.args) as _,
            input.url,
            sqlx::types::Json(&names) as _,
            ciphertext,
            sqlx::types::Json(&access) as _,
            actor,
            personal,
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(self.mcp_summary(id).await?)
    }

    /// Changing the transport needs new secrets: environment names are not header names. A new
    /// address or a pasted `Authorization` header ends the OAuth sign-in, which was the old one's.
    #[tracing::instrument(skip_all, fields(server = %server))]
    pub async fn update_mcp_server(
        &self,
        server: Uuid,
        input: &SaveMcpServer,
    ) -> Result<McpServerSummary, ConnectError> {
        checked(input)?;
        let mut tx = self.pool.begin().await?;
        let current = sqlx::query!(
            r#"SELECT name, transport, personal, created_by, access AS "access!: Access" FROM mcp_servers WHERE id=$1 FOR UPDATE"#,
            server
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(IdentityError::NotFound)?;
        let moved = current.transport != stored(input.transport) && input.secrets.is_none();
        if moved
            || input
                .personal
                .is_some_and(|personal| personal != current.personal)
        {
            return Err(IdentityError::InvalidInput.into());
        }
        let access = input.access.as_ref().unwrap_or(&current.access);
        let owner = current.personal.then_some(current.created_by);
        let named = (input.name.as_str(), current.name != input.name);
        let change = (&*current.access, access);
        may_change(&mut tx, owner, change, ("mcp_server", server), named).await?;
        let (ciphertext, names) = match &input.secrets {
            Some(secrets) => (
                Some(self.seal_secrets(&mut *tx, server, secrets).await?),
                Some(secrets.keys().collect::<Vec<_>>()),
            ),
            None => (None, None),
        };
        let pasted = input.secrets.as_ref().is_some_and(authorizes);
        sqlx::query!(
            r#"
            WITH kept AS (SELECT NOT $10 AND url IS NOT DISTINCT FROM $6 AS sign_in FROM mcp_servers WHERE id=$1)
            UPDATE mcp_servers
            SET name=$2, transport=$3, command=$4, args=$5, url=$6,
                ciphertext=COALESCE($7, ciphertext), secret_names=COALESCE($8, secret_names),
                access=$9, updated_at=clock_timestamp(),
                oauth=CASE WHEN kept.sign_in THEN oauth END,
                oauth_credential=CASE WHEN kept.sign_in THEN oauth_credential END,
                expires_at=CASE WHEN kept.sign_in THEN expires_at END,
                refresh_after=CASE WHEN kept.sign_in THEN refresh_after END,
                problem=CASE WHEN kept.sign_in THEN problem END
            FROM kept
            WHERE id=$1
            "#,
            server,
            input.name,
            stored(input.transport),
            input.command,
            sqlx::types::Json(&input.args) as _,
            input.url,
            ciphertext,
            names.map(sqlx::types::Json) as _,
            sqlx::types::Json(access) as _,
            pasted,
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(self.mcp_summary(server).await?)
    }

    #[tracing::instrument(skip_all, fields(server = %server))]
    pub async fn delete_mcp_server(&self, server: Uuid) -> Result<String, IdentityError> {
        let deleted =
            sqlx::query_scalar!("DELETE FROM mcp_servers WHERE id=$1 RETURNING name", server)
                .fetch_optional(&self.pool)
                .await?;
        deleted.ok_or(IdentityError::NotFound)
    }

    /// The shared servers, `viewer`'s own, and the names of other people's this agent was given.
    #[tracing::instrument(skip_all, fields(agent = %agent.0))]
    pub async fn agent_mcp_servers(
        &self,
        viewer: Uuid,
        agent: AgentId,
    ) -> Result<Vec<AgentMcpServer>, IdentityError> {
        let rows = sqlx::query!(
            r#"
            SELECT s.id, s.name, transport, access->>'mode' = 'all_agents' AS "all_agents!", personal, created_by AS owner,
                u.id IS NOT NULL AS "enabled!", g.granted AND u.id IS NULL AS "paused!", NOT COALESCE(u.used, true) AS "hidden!"
            FROM mcp_servers s
            CROSS JOIN LATERAL (SELECT COALESCE(access->'agents' @> jsonb_build_array($2::uuid), false) AS granted) g
            LEFT JOIN agent_mcp_servers($2) u ON u.id = s.id
            WHERE NOT personal OR created_by = $1 OR g.granted
            ORDER BY s.name, personal
            "#,
            viewer,
            agent.0,
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|row| AgentMcpServer {
                id: row.id,
                name: row.name,
                transport: transport(&row.transport),
                all_agents: row.all_agents,
                enabled: row.enabled,
                personal: row.personal,
                owner: row.owner,
                paused: row.paused,
                hidden: row.hidden,
            })
            .collect())
    }

    /// A server's environment or headers, with a signed-in one's current access token.
    async fn runtime_secrets(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        server: Uuid,
        ciphertext: &[u8],
        oauth: Option<Vec<u8>>,
    ) -> Result<BTreeMap<String, String>, IdentityError> {
        let mut secrets = self.open_secrets(&mut **tx, server, ciphertext).await?;
        if let Some(sealed) = oauth {
            let token = self.mcp_token(&mut **tx, server, &sealed).await?;
            secrets.retain(|name, _| !name.eq_ignore_ascii_case("authorization"));
            secrets.insert("Authorization".into(), format!("Bearer {token}"));
        }
        Ok(secrets)
    }

    /// The servers `agent` may use, with their secrets, for one turn. Never log them. One whose
    /// sign-in lapsed or whose secrets do not open is left out; the others still work.
    pub async fn runtime_mcp(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        agent: AgentId,
    ) -> Result<Vec<McpServer>, IdentityError> {
        let rows = sqlx::query!(
            r#"
            SELECT s.id, s.name, command, args AS "args!: sqlx::types::Json<Vec<String>>", url, ciphertext, oauth_credential
            FROM agent_mcp_servers($1) u JOIN mcp_servers s ON s.id = u.id
            WHERE u.used AND (expires_at IS NULL OR expires_at > clock_timestamp())
            ORDER BY s.name
            "#,
            agent.0,
        )
        .fetch_all(&mut **tx)
        .await?;
        let mut servers = Vec::with_capacity(rows.len());
        for row in rows {
            let secrets = self
                .runtime_secrets(tx, row.id, &row.ciphertext, row.oauth_credential)
                .await;
            let secrets = match secrets {
                Ok(secrets) => secrets,
                Err(IdentityError::CredentialUnavailable(error)) => {
                    tracing::warn!(?error, server = %row.id, "an MCP server's secrets do not open");
                    continue;
                }
                Err(error) => return Err(error),
            };
            servers.push(match (row.command, row.url) {
                (Some(command), _) => McpServer::Stdio {
                    name: row.name,
                    command,
                    args: row.args.0,
                    env: secrets,
                },
                (None, url) => McpServer::Http {
                    name: row.name,
                    url: url.unwrap_or_default(),
                    headers: secrets,
                },
            });
        }
        Ok(servers)
    }
}

fn checked(input: &SaveMcpServer) -> Result<(), ConnectError> {
    problem(input).map_or(Ok(()), |problem| Err(ConnectError::Invalid(problem.into())))
}

fn authorizes(secrets: &BTreeMap<String, String>) -> bool {
    secrets
        .keys()
        .any(|name| name.eq_ignore_ascii_case("authorization"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server(transport: McpTransport) -> SaveMcpServer {
        SaveMcpServer {
            name: "github".into(),
            transport,
            command: None,
            args: Vec::new(),
            url: None,
            secrets: Some(BTreeMap::new()),
            personal: None,
            access: None,
        }
    }

    #[test]
    fn servers_need_a_name_and_their_transport_fields() {
        let mut stdio = server(McpTransport::Stdio);
        assert!(problem(&stdio).is_some(), "no command");
        stdio.command = Some("npx".into());
        stdio.args = vec!["-y".into(), "@modelcontextprotocol/server-github".into()];
        stdio.secrets = Some([("GITHUB_TOKEN".into(), "t".into())].into());
        assert_eq!(problem(&stdio), None);
        stdio.name = "a__b".into();
        assert!(
            problem(&stdio).is_some(),
            "underscores would split tool names"
        );
        stdio.name = "github".into();
        stdio.secrets = Some([("1BAD".into(), "t".into())].into());
        assert!(problem(&stdio).is_some(), "not a shell name");

        let mut http = server(McpTransport::Http);
        http.url = Some("ftp://mcp.example".into());
        assert!(problem(&http).is_some());
        http.url = Some("https://mcp.example/mcp".into());
        http.secrets = Some([("Authorization".into(), "Bearer t".into())].into());
        assert_eq!(problem(&http), None);
        http.secrets = Some([("Authorization".into(), "Bearer t\r\nX: y".into())].into());
        assert!(problem(&http).is_some(), "header injection");
        http.secrets = None;
        http.command = Some("npx".into());
        assert!(problem(&http).is_some(), "HTTP takes no command");
    }
}
