//! Secrets are Credentials bound to their item's id and leave this module only as one fill's text.
//! Callers authorize people; runtime calls name the authenticated agent.
use super::{
    Access, ConnectError, Connections, ProviderAccess,
    given::{chosen, first_access, may_change, unclaimed},
};
use crate::{
    agents::AgentId,
    identity::{
        IdentityError,
        audit::{Event, record},
    },
};
use cubebot_protocol::{
    desktop::typable,
    runtime::{AppSecrets, VaultField, VaultItem, VaultKind, VaultPut},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashSet;
use uuid::Uuid;

#[derive(Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SaveVaultItem {
    /// On create, the agent whose own item this is. An update keeps whose it is.
    #[serde(default)]
    pub agent: Option<Uuid>,
    /// Without an agent, the person's own item, for agents they manage and choose, unless false:
    /// then it is shared with everyone, which only administrators do.
    #[serde(default)]
    pub personal: Option<bool>,
    pub kind: VaultKind,
    pub name: String,
    #[serde(default)]
    pub site: Option<String>,
    #[serde(default)]
    pub username: Option<String>,
    /// Required on create; an update without it keeps the current secret.
    #[serde(default)]
    pub secret: Option<String>,
    /// Not for an agent's own item. When absent on create, no agent for a personal item and every
    /// agent for a shared one; unchanged on update.
    #[serde(default)]
    pub access: Option<ProviderAccess>,
    #[serde(default)]
    pub card: Option<CardDetails>,
}

#[derive(Clone, Deserialize, Serialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CardDetails {
    pub holder: String,
    pub number: String,
    pub expiry: String,
    pub cvc: String,
}

impl CardDetails {
    fn normalized(&self) -> Option<Self> {
        let number: String = self
            .number
            .chars()
            .filter(|c| !matches!(c, ' ' | '-'))
            .collect();
        let expiry: String = self.expiry.chars().filter(|c| !c.is_whitespace()).collect();
        let card = Self {
            holder: self.holder.trim().to_owned(),
            number,
            expiry,
            cvc: self.cvc.trim().to_owned(),
        };
        card.valid().then_some(card)
    }

    fn valid(&self) -> bool {
        let digits = |text: &str, sizes: std::ops::RangeInclusive<usize>| {
            sizes.contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit())
        };
        let month = self.expiry.get(..2).and_then(|m| m.parse::<u8>().ok());
        (1..=255).contains(&self.holder.len())
            && typable(&self.holder)
            && digits(&self.number, 12..=19)
            && luhn(&self.number)
            && self.expiry.len() == 5
            && self.expiry.as_bytes()[2] == b'/'
            && month.is_some_and(|m| (1..=12).contains(&m))
            && digits(&self.expiry[3..], 2..=2)
            && digits(&self.cvc, 3..=4)
    }

    fn field(&self, field: VaultField) -> Option<String> {
        let (month, year) = self.expiry.split_once('/')?;
        Some(match field {
            VaultField::Holder => self.holder.clone(),
            VaultField::Number => self.number.clone(),
            VaultField::Expiry => self.expiry.clone(),
            VaultField::ExpiryMonth => month.to_owned(),
            VaultField::ExpiryYear => format!("20{year}"),
            VaultField::Cvc => self.cvc.clone(),
            VaultField::Username | VaultField::Secret => return None,
        })
    }
}

fn luhn(number: &str) -> bool {
    let sum: u32 = number
        .bytes()
        .rev()
        .enumerate()
        .map(|(at, b)| {
            let digit = u32::from(b - b'0');
            match (at % 2, digit * 2) {
                (0, _) => digit,
                (_, doubled) if doubled > 9 => doubled - 9,
                (_, doubled) => doubled,
            }
        })
        .sum();
    sum.is_multiple_of(10)
}

fn brand(number: &str) -> &'static str {
    let prefix = |len: usize| number.get(..len).and_then(|p| p.parse::<u32>().ok());
    match (prefix(1), prefix(2), prefix(4)) {
        (Some(4), ..) => "Visa",
        (_, Some(34 | 37), _) => "American Express",
        (_, Some(51..=55), _) | (.., Some(2221..=2720)) => "Mastercard",
        (.., Some(6011)) | (_, Some(65), _) => "Discover",
        (_, Some(36 | 38 | 39), _) | (.., Some(3000..=3059)) => "Diners Club",
        (.., Some(3528..=3589)) => "JCB",
        _ => "Card",
    }
}

#[derive(Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ImportVault {
    /// As for `SaveVaultItem`.
    #[serde(default)]
    pub personal: Option<bool>,
    #[serde(default)]
    pub access: Option<ProviderAccess>,
    pub logins: Vec<ImportedLogin>,
}

#[derive(Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ImportedLogin {
    pub name: String,
    pub site: String,
    pub username: String,
    pub secret: String,
}

#[derive(Serialize, utoipa::ToSchema)]
pub struct VaultImported {
    pub imported: usize,
    pub skipped: usize,
}

pub const MOST_IMPORTED: usize = 5000;
/// The most secrets one app request names; each is a read, an audit record and a decryption.
const APP_SECRETS: usize = 16;

#[derive(Serialize, utoipa::ToSchema)]
pub struct VaultSummary {
    pub id: Uuid,
    /// The agent whose own item this is.
    pub agent: Option<Uuid>,
    /// One person's own item, usable only by agents they manage. Neither an agent's nor personal is
    /// shared.
    pub personal: bool,
    /// Who saved it; `None` when an agent did.
    pub owner: Option<Uuid>,
    pub kind: VaultKind,
    pub name: String,
    pub site: Option<String>,
    pub username: Option<String>,
    pub brand: Option<String>,
    pub last4: Option<String>,
    pub expires: Option<String>,
    #[schema(value_type = ProviderAccess)]
    pub access: Access,
    pub last_used_at: Option<String>,
    /// The agents a personal item was granted to and no longer serves, because its owner stopped
    /// managing them or may not own things now.
    pub paused: Vec<Uuid>,
    /// The agents whose apps use another secret of the same name instead of this one.
    pub hidden: Vec<Uuid>,
}

/// An item as one agent's Vault and Connections tabs show it.
#[derive(Serialize, utoipa::ToSchema)]
pub struct AgentVaultItem {
    pub id: Uuid,
    pub kind: VaultKind,
    pub name: String,
    /// `None` too for someone else's personal item, as are the username and card details.
    pub site: Option<String>,
    pub username: Option<String>,
    pub brand: Option<String>,
    pub last4: Option<String>,
    pub expires: Option<String>,
    pub last_used_at: Option<String>,
    /// The agent's own item.
    pub own: bool,
    pub personal: bool,
    pub owner: Option<Uuid>,
    /// Every agent may use it; access is changed on the item, not per agent.
    pub all_agents: bool,
    /// This agent may use it.
    pub enabled: bool,
    /// It was granted, but its owner does not manage this agent now, so it stopped working.
    pub paused: bool,
    /// This agent's apps use another secret of the same name instead.
    pub hidden: bool,
}

/// Whose an item is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemScope {
    Agent(AgentId),
    Shared,
    Personal(Uuid),
}

struct Row {
    id: Uuid,
    agent_id: Option<Uuid>,
    personal: bool,
    owner: Option<Uuid>,
    kind: String,
    name: String,
    site: Option<String>,
    username: Option<String>,
    card_brand: Option<String>,
    card_last4: Option<String>,
    card_expires: Option<String>,
    access: Access,
    last_used_at: Option<String>,
    paused: Vec<Uuid>,
    hidden: Vec<Uuid>,
}

impl From<Row> for VaultSummary {
    fn from(row: Row) -> Self {
        Self {
            id: row.id,
            agent: row.agent_id,
            personal: row.personal,
            owner: row.owner,
            kind: kind(&row.kind),
            name: row.name,
            site: row.site,
            username: row.username,
            brand: row.card_brand,
            last4: row.card_last4,
            expires: row.card_expires,
            access: row.access,
            last_used_at: row.last_used_at,
            paused: row.paused,
            hidden: row.hidden,
        }
    }
}

fn kind(stored: &str) -> VaultKind {
    match stored {
        "login" => VaultKind::Login,
        "card" => VaultKind::Card,
        _ => VaultKind::Secret,
    }
}

fn stored(kind: VaultKind) -> &'static str {
    match kind {
        VaultKind::Login => "login",
        VaultKind::Secret => "secret",
        VaultKind::Card => "card",
    }
}

fn unique_name(taken: &mut HashSet<String>, name: &str, username: &str) -> String {
    let named = (username.len() <= 128).then(|| format!(" ({username})"));
    [Some(String::new()), named]
        .into_iter()
        .flatten()
        .chain((2..).map(|n| format!(" {n}")))
        .map(|suffix| format!("{}{suffix}", clip(name, 255 - suffix.len())))
        .find(|candidate| taken.insert(candidate.clone()))
        .unwrap_or_default()
}

fn clip(text: &str, most: usize) -> &str {
    let mut end = most.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

pub(crate) fn host(site: &str) -> String {
    let host = named_host(site);
    host.strip_prefix("www.")
        .map_or(host.clone(), str::to_owned)
}

/// The host as written, `www.` kept.
fn named_host(site: &str) -> String {
    let site = site.trim().to_ascii_lowercase();
    let site = site
        .split_once("://")
        .map_or(site.as_str(), |(_, rest)| rest);
    let site = site.split(['/', '?', '#']).next().unwrap_or_default();
    let site = site.rsplit_once('@').map_or(site, |(_, host)| host);
    let site = site
        .split(':')
        .next()
        .unwrap_or_default()
        .trim_end_matches('.');
    site.to_owned()
}

/// Same host or one's subdomain: `amazon.com.br` serves `www.amazon.com.br`, never `amazon.com`.
pub(crate) fn same_site(saved: &str, wanted: &str) -> bool {
    let (saved, wanted) = (host(saved), host(wanted));
    let under =
        |child: &str, parent: &str| parent.contains('.') && child.ends_with(&format!(".{parent}"));
    !saved.is_empty() && (saved == wanted || under(&wanted, &saved) || under(&saved, &wanted))
}

/// A secret leaves for its own host or a subdomain of it, never for a parent or a sibling.
fn serves(saved: &str, wanted: &str) -> bool {
    let (saved, wanted) = (named_host(saved), named_host(wanted));
    saved.contains('.') && (saved == wanted || wanted.ends_with(&format!(".{saved}")))
}

pub fn problem(
    kind: VaultKind,
    name: &str,
    site: Option<&str>,
    username: Option<&str>,
    secret: Option<&str>,
) -> Option<&'static str> {
    let text = |value: &str| (1..=255).contains(&value.len()) && !value.trim().is_empty();
    let login = matches!(kind, VaultKind::Login);
    if !text(name) || name.contains('\0') {
        return Some("a name is 1 to 255 bytes");
    }
    let secret_site = matches!(kind, VaultKind::Secret)
        && site.is_some_and(|site| text(site) && named_host(site).contains('.'));
    if login != (site.is_some_and(text) && username.is_some_and(text))
        || (!login && (username.is_some() || (site.is_some() && !secret_site)))
    {
        return Some(
            "a login has a site and a username of 1 to 255 bytes; a secret has no username, and its site, when it has one, is the host apps may send it to, such as api.example.com",
        );
    }
    if secret.is_some_and(|secret| secret.is_empty() || secret.len() > 4096) {
        return Some("a secret is 1 to 4096 bytes");
    }
    if !username.into_iter().chain(secret).all(typable) || site.is_some_and(|s| s.contains('\0')) {
        return Some("the desktop types only printable ASCII and spaces into a username or secret");
    }
    None
}

/// An update never changes whose an item is, and an agent's `own` has no access to change.
fn moved(input: &SaveVaultItem, own: bool, personal: bool) -> bool {
    (own && input.access.is_some()) || input.personal.is_some_and(|wanted| wanted != personal)
}

fn invalid(input: &SaveVaultItem) -> bool {
    let (site, username) = (input.site.as_deref(), input.username.as_deref());
    let card = matches!(input.kind, VaultKind::Card);
    let secret = input.secret.as_deref();
    let details = input.card.as_ref().map(CardDetails::normalized);
    problem(input.kind, &input.name, site, username, secret).is_some()
        || (input.agent.is_some() && (input.access.is_some() || input.personal == Some(true)))
        || (card && secret.is_some())
        || (!card && details.is_some())
        || details.is_some_and(|card| card.is_none())
}

struct Sealing {
    secret: Option<String>,
    brand: Option<&'static str>,
    last4: Option<String>,
    expires: Option<String>,
}

fn sealing(input: &SaveVaultItem) -> Sealing {
    match input.card.as_ref().and_then(CardDetails::normalized) {
        Some(card) => Sealing {
            secret: serde_json::to_string(&card).ok(),
            brand: Some(brand(&card.number)),
            last4: Some(card.number[card.number.len() - 4..].to_owned()),
            expires: Some(card.expiry),
        },
        None => Sealing {
            secret: input.secret.clone(),
            brand: None,
            last4: None,
            expires: None,
        },
    }
}

/// Binds a sealed record to this installation, kind and row, so a copy on another row does not open.
/// Reads through the caller's transaction: a second connection can fail on an exhausted pool.
pub(super) async fn sealing_context<'e>(
    db: impl sqlx::PgExecutor<'e>,
    kind: &str,
    id: Uuid,
) -> Result<Vec<u8>, IdentityError> {
    let installation = sqlx::query_scalar!(
        r#"
        SELECT id AS "id!"
        FROM installation
        "#,
    )
    .fetch_one(db)
    .await?;
    Ok(format!("cubebot:{installation}:{kind}:{id}:key:1").into_bytes())
}

impl Connections {
    async fn seal<'e>(
        &self,
        db: impl sqlx::PgExecutor<'e>,
        item: Uuid,
        secret: &str,
    ) -> Result<Vec<u8>, IdentityError> {
        let context = sealing_context(db, "vault", item).await?;
        self.credentials
            .encrypt(secret.as_bytes(), &context)
            .map_err(|error| IdentityError::CredentialUnavailable(Some(error.into())))
    }

    #[tracing::instrument(skip_all, fields(item = %item))]
    pub async fn vault_scope(&self, item: Uuid) -> Result<ItemScope, IdentityError> {
        let row = sqlx::query!(
            "SELECT agent_id, personal, created_by FROM vault_items WHERE id=$1",
            item,
        )
        .fetch_optional(&self.pool)
        .await?
        .ok_or(IdentityError::NotFound)?;
        Ok(match (row.agent_id, row.created_by) {
            (Some(agent), _) => ItemScope::Agent(AgentId(agent)),
            (None, Some(owner)) if row.personal => ItemScope::Personal(owner),
            _ => ItemScope::Shared,
        })
    }

    /// `viewer`'s own items, and the shared ones for administrators. Agents' own are in
    /// [`Self::agent_vault`].
    #[tracing::instrument(skip_all)]
    pub async fn vault(&self, viewer: Uuid) -> Result<Vec<VaultSummary>, IdentityError> {
        self.vault_summaries(None, Some(viewer)).await
    }

    async fn vault_summaries(
        &self,
        one: Option<Uuid>,
        viewer: Option<Uuid>,
    ) -> Result<Vec<VaultSummary>, IdentityError> {
        Ok(sqlx::query_as!(
            Row,
            r#"
            SELECT id, agent_id, personal, created_by AS owner, kind, name, site, username, card_brand, card_last4,
                card_expires, access AS "access!: Access", (to_jsonb(last_used_at) #>> '{}') AS last_used_at,
                COALESCE(paused_agents(access, personal, created_by), '{}') AS "paused!",
                ARRAY(SELECT g.id FROM agents g CROSS JOIN LATERAL agent_vault_items(g.id) u
                    WHERE v.personal AND v.access->'agents' @> jsonb_build_array(g.id) AND u.id = v.id AND NOT u.used
                    ORDER BY g.name, g.id) AS "hidden!"
            FROM vault_items v
            WHERE ($1::uuid IS NULL OR id = $1) AND ($2::uuid IS NULL OR agent_id IS NULL AND CASE WHEN personal THEN created_by = $2
                ELSE EXISTS(SELECT 1 FROM human_accounts a WHERE a.id = $2 AND a.active AND a.role = 'administrator') END)
            ORDER BY name
            "#,
            one,
            viewer,
        )
        .fetch_all(&self.pool)
        .await?
        .into_iter()
        .map(VaultSummary::from)
        .collect())
    }

    async fn vault_summary(&self, item: Uuid) -> Result<VaultSummary, IdentityError> {
        self.vault_summaries(Some(item), None)
            .await?
            .pop()
            .ok_or(IdentityError::NotFound)
    }

    /// The agent's own items and those it was given. With a `viewer`, also what is theirs to give
    /// it, and other people's personal items by name only.
    #[tracing::instrument(skip_all, fields(agent = %agent.0))]
    pub async fn agent_vault(
        &self,
        agent: AgentId,
        viewer: Option<Uuid>,
    ) -> Result<Vec<AgentVaultItem>, IdentityError> {
        let rows = sqlx::query!(
            r#"
            SELECT v.id, v.kind, v.name, agent_id IS NOT NULL AS "own!", personal, created_by AS owner,
                CASE WHEN t.shown THEN site END AS site, CASE WHEN t.shown THEN username END AS username,
                CASE WHEN t.shown THEN card_brand END AS card_brand, CASE WHEN t.shown THEN card_last4 END AS card_last4,
                CASE WHEN t.shown THEN card_expires END AS card_expires,
                CASE WHEN t.shown THEN to_jsonb(last_used_at) #>> '{}' END AS last_used_at,
                agent_id IS NULL AND access->>'mode' = 'all_agents' AS "all_agents!",
                u.id IS NOT NULL AS "enabled!", g.granted AND u.id IS NULL AS "paused!", NOT COALESCE(u.used, true) AS "hidden!"
            FROM vault_items v
            CROSS JOIN LATERAL (SELECT NOT personal OR $2::uuid IS NULL OR created_by = $2 AS shown) t
            CROSS JOIN LATERAL (SELECT COALESCE(access->'agents' @> jsonb_build_array($1::uuid), false) AS granted) g
            LEFT JOIN agent_vault_items($1) u ON u.id = v.id
            WHERE agent_id = $1 OR (agent_id IS NULL AND (u.id IS NOT NULL
                OR ($2 IS NOT NULL AND CASE WHEN personal THEN created_by = $2 OR g.granted
                    ELSE EXISTS(SELECT 1 FROM human_accounts a WHERE a.id = $2 AND a.active AND a.role = 'administrator') END)))
            ORDER BY agent_id IS NULL, personal, v.name
            "#,
            agent.0,
            viewer,
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|row| AgentVaultItem {
                id: row.id,
                kind: kind(&row.kind),
                name: row.name,
                site: row.site,
                username: row.username,
                brand: row.card_brand,
                last4: row.card_last4,
                expires: row.card_expires,
                last_used_at: row.last_used_at,
                own: row.own,
                personal: row.personal,
                owner: row.owner,
                all_agents: row.all_agents,
                enabled: row.enabled,
                paused: row.paused,
                hidden: row.hidden,
            })
            .collect())
    }

    /// What `vault_list` shows the agent. A secret that apps would not get, because another has its
    /// name, is left out.
    pub async fn runtime_vault(&self, agent: AgentId) -> Result<Vec<VaultItem>, IdentityError> {
        let items = self.agent_vault(agent, None).await?;
        Ok(items
            .into_iter()
            .filter(|item| !item.hidden)
            .map(|item| VaultItem {
                id: item.id,
                kind: item.kind,
                name: item.name,
                site: item.site,
                username: item.username,
                last4: item.last4,
                own: item.own,
            })
            .collect())
    }

    #[tracing::instrument(skip_all, fields(actor = %actor))]
    pub async fn create_vault_item(
        &self,
        actor: Uuid,
        input: &SaveVaultItem,
    ) -> Result<VaultSummary, ConnectError> {
        let sealed = sealing(input);
        let Some(secret) = sealed.secret.as_deref().filter(|_| !invalid(input)) else {
            return Err(IdentityError::InvalidInput.into());
        };
        let personal = input.agent.is_none() && self.personal(actor, input.personal).await?;
        let id = Uuid::new_v4();
        let mut tx = self.pool.begin().await?;
        let owner = personal.then_some(actor);
        let access = first_access(&mut tx, owner, input.access.clone()).await?;
        if personal {
            let clashes = (stored(input.kind), id);
            unclaimed(&mut tx, clashes, &input.name, chosen(&access)?).await?;
        }
        let ciphertext = self.seal(&mut *tx, id, secret).await?;
        sqlx::query!(
            r#"
            INSERT INTO vault_items (id, agent_id, kind, name, site, username, ciphertext, access, created_by, card_brand, card_last4, card_expires, personal)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
            "#,
            id,
            input.agent,
            stored(input.kind),
            input.name,
            input.site,
            input.username,
            ciphertext,
            sqlx::types::Json(&access) as _,
            actor,
            sealed.brand,
            sealed.last4,
            sealed.expires,
            personal,
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(self.vault_summary(id).await?)
    }

    #[tracing::instrument(skip_all, fields(actor = %actor, logins = input.logins.len()))]
    pub async fn import_vault_items(
        &self,
        actor: Uuid,
        input: &ImportVault,
    ) -> Result<VaultImported, IdentityError> {
        let refused = |login: &ImportedLogin| {
            let (site, username) = (Some(login.site.as_str()), Some(login.username.as_str()));
            problem(
                VaultKind::Login,
                &login.name,
                site,
                username,
                Some(&login.secret),
            )
            .is_some()
        };
        if input.logins.len() > MOST_IMPORTED || input.logins.iter().any(refused) {
            return Err(IdentityError::InvalidInput);
        }
        let personal = self.personal(actor, input.personal).await?;
        let owner = personal.then_some(actor);
        let mut tx = self.pool.begin().await?;
        let access = first_access(&mut tx, owner, input.access.clone()).await?;
        let mut saved: HashSet<(String, String)> = sqlx::query!(
            r#"
            SELECT site AS "site!", username AS "username!"
            FROM vault_items
            WHERE agent_id IS NULL AND kind = 'login' AND personal = ($1::uuid IS NOT NULL) AND ($1 IS NULL OR created_by = $1)
            "#,
            owner,
        )
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .map(|row| (host(&row.site), row.username))
        .collect();
        let mut names: HashSet<String> =
            sqlx::query_scalar!(
                "SELECT name FROM vault_items WHERE agent_id IS NULL AND personal = ($1::uuid IS NOT NULL) AND ($1 IS NULL OR created_by = $1)",
                owner,
            )
                .fetch_all(&mut *tx)
                .await?
                .into_iter()
                .collect();
        let mut imported = 0;
        for login in &input.logins {
            if !saved.insert((host(&login.site), login.username.clone())) {
                continue;
            }
            let name = unique_name(&mut names, &login.name, &login.username);
            let id = Uuid::new_v4();
            let ciphertext = self.seal(&mut *tx, id, &login.secret).await?;
            sqlx::query!(
                r#"
                INSERT INTO vault_items (id, kind, name, site, username, ciphertext, access, created_by, personal)
                VALUES ($1, 'login', $2, $3, $4, $5, $6, $7, $8)
                "#,
                id,
                name,
                login.site,
                login.username,
                ciphertext,
                sqlx::types::Json(&access) as _,
                actor,
                personal,
            )
            .execute(&mut *tx)
            .await?;
            imported += 1;
        }
        tx.commit().await?;
        let skipped = input.logins.len() - imported;
        Ok(VaultImported { imported, skipped })
    }

    #[tracing::instrument(skip_all, fields(item = %item))]
    pub async fn update_vault_item(
        &self,
        item: Uuid,
        input: &SaveVaultItem,
    ) -> Result<VaultSummary, ConnectError> {
        if invalid(input) {
            return Err(IdentityError::InvalidInput.into());
        }
        let mut tx = self.pool.begin().await?;
        let current = sqlx::query!(
            r#"SELECT agent_id, kind, name, personal, created_by, access AS "access!: Access" FROM vault_items WHERE id=$1 FOR UPDATE"#,
            item,
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(IdentityError::NotFound)?;
        let sealed = sealing(input);
        let kind = stored(input.kind);
        // A new kind needs its own secret.
        let bare = current.kind != kind && sealed.secret.is_none();
        if moved(input, current.agent_id.is_some(), current.personal) | bare {
            return Err(IdentityError::InvalidInput.into());
        }
        let access = input.access.as_ref().unwrap_or(&current.access);
        let owner = current.created_by.filter(|_| current.personal);
        let renamed = current.name != input.name || current.kind != kind;
        let change = (&*current.access, access);
        may_change(&mut tx, owner, change, (kind, item), (&input.name, renamed)).await?;
        let ciphertext = match &sealed.secret {
            Some(secret) => Some(self.seal(&mut *tx, item, secret).await?),
            None => None,
        };
        sqlx::query!(
            r#"
            UPDATE vault_items
            SET kind=$2, name=$3, site=$4, username=$5,
                ciphertext=COALESCE($6, ciphertext), access=$7,
                card_brand=CASE WHEN $2='card' THEN COALESCE($8, card_brand) END,
                card_last4=CASE WHEN $2='card' THEN COALESCE($9, card_last4) END,
                card_expires=CASE WHEN $2='card' THEN COALESCE($10, card_expires) END,
                updated_at=clock_timestamp()
            WHERE id=$1
            "#,
            item,
            kind,
            input.name,
            input.site,
            input.username,
            ciphertext,
            sqlx::types::Json(access) as _,
            sealed.brand,
            sealed.last4,
            sealed.expires,
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(self.vault_summary(item).await?)
    }

    #[tracing::instrument(skip_all, fields(item = %item))]
    pub async fn delete_vault_item(&self, item: Uuid) -> Result<String, IdentityError> {
        let deleted = sqlx::query_scalar!(
            "
            DELETE FROM vault_items
            WHERE id=$1
            RETURNING name
            ",
            item,
        )
        .fetch_optional(&self.pool)
        .await?;
        deleted.ok_or(IdentityError::NotFound)
    }

    pub(crate) async fn card_name(
        &self,
        agent: AgentId,
        item: Uuid,
    ) -> Result<Option<String>, IdentityError> {
        Ok(sqlx::query_scalar!(
            "
            SELECT name
            FROM vault_items
            WHERE id=$2 AND kind='card' AND id IN (SELECT u.id FROM agent_vault_items($1) u)
            ",
            agent.0,
            item,
        )
        .fetch_optional(&self.pool)
        .await?)
    }

    pub(crate) async fn tried_login_site(
        &self,
        agent: AgentId,
        item: Uuid,
    ) -> Result<Option<String>, IdentityError> {
        let site = sqlx::query_scalar!(
            "
            UPDATE vault_items
            SET last_tried_at=clock_timestamp()
            WHERE id=$2 AND kind='login' AND id IN (SELECT u.id FROM agent_vault_items($1) u)
            RETURNING site
            ",
            agent.0,
            item,
        )
        .fetch_optional(&self.pool)
        .await?;
        Ok(site.flatten())
    }

    /// Never log the returned text. An agent fills whatever it may use; a person (`person`) no one
    /// else's personal item. A secret with a site goes only to that site, through apps
    /// (`app_secrets`): typed at the desktop, the agent could read it.
    #[tracing::instrument(skip_all, fields(agent = %agent.0, item = %item))]
    pub async fn vault_fill_text(
        &self,
        agent: AgentId,
        person: Option<Uuid>,
        item: Uuid,
        (field, page, amount): (VaultField, Option<&str>, Option<&str>),
    ) -> Result<Option<String>, IdentityError> {
        let row = sqlx::query!(
            "
            UPDATE vault_items
            SET last_used_at=clock_timestamp()
            WHERE id=$2 AND (kind='card')=$3 AND NOT (kind='secret' AND site IS NOT NULL)
                AND id IN (SELECT u.id FROM agent_vault_items($1) u)
                AND ($4::uuid IS NULL OR NOT personal OR created_by=$4)
            RETURNING username, ciphertext, name, site, kind, personal
            ",
            agent.0,
            item,
            field.card(),
            person,
        )
        .fetch_optional(&self.pool)
        .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        let event = match person {
            Some(person) => Event::by(person, "vault.fill"),
            None => Event::by_agent(agent.0, "vault.fill"),
        };
        let mut detail = json!({"agent": agent.0, "field": field, "name": row.name});
        if !row.personal {
            detail["site"] = json!(row.site);
            detail["page"] = json!(page.map(host));
            detail["amount"] = json!(amount);
        }
        if let Err(error) = record(&self.pool, &event.on(item).detail(detail)).await {
            tracing::error!(%error, "vault fill not recorded in the audit log");
        }
        if field == VaultField::Username {
            return Ok(row.username);
        }
        let context = sealing_context(&self.pool, "vault", item).await?;
        let secret = self
            .credentials
            .decrypt(&row.ciphertext, &context)
            .map_err(|error| IdentityError::CredentialUnavailable(Some(error.into())))?;
        // Only the UTF-8 position survives; FromUtf8Error would keep the decrypted bytes.
        let secret = String::from_utf8(secret).map_err(|error| {
            IdentityError::CredentialUnavailable(Some(error.utf8_error().into()))
        })?;
        if row.kind != "card" {
            return Ok(Some(secret));
        }
        let card: CardDetails = serde_json::from_str(&secret)
            .map_err(|_| IdentityError::CredentialUnavailable(None))?;
        Ok(card.field(field))
    }

    /// The secrets an app's request to `input.host` may carry, or why not. Never log them.
    #[tracing::instrument(skip_all, fields(agent = %agent.0, app = %input.app, host = %input.host))]
    pub async fn app_secrets(
        &self,
        agent: AgentId,
        input: &AppSecrets,
    ) -> Result<Result<Vec<String>, String>, IdentityError> {
        if input.names.len() > APP_SECRETS {
            return Ok(Err(format!(
                "a request carries at most {APP_SECRETS} vault secrets"
            )));
        }
        let mut secrets = Vec::with_capacity(input.names.len());
        for name in &input.names {
            let row = sqlx::query!(
                "
                SELECT v.id, v.ciphertext, v.site, v.personal
                FROM agent_vault_items($1) u JOIN vault_items v ON v.id=u.id
                WHERE u.kind='secret' AND u.name=$2 AND u.used
                ",
                agent.0,
                name,
            )
            .fetch_optional(&self.pool)
            .await?;
            let Some(row) = row else {
                return Ok(Err(format!(
                    "no secret named {name} is in a vault you may use; vault_list shows them"
                )));
            };
            let Some(site) = row.site.filter(|site| serves(site, &input.host)) else {
                return Ok(Err(format!(
                    "the secret {name} is not allowed to go to this host; a person sets the secret's site in the vault"
                )));
            };
            // The viewer is the runtime's word, as for app.call, so it is detail and not the actor.
            let mut detail = json!({"app": input.app, "name": name, "viewer": input.viewer});
            if !row.personal {
                detail["site"] = json!(site);
                detail["host"] = json!(input.host);
            }
            let event = Event::by_agent(agent.0, "vault.app_use");
            let mut tx = self.pool.begin().await?;
            sqlx::query!(
                "UPDATE vault_items SET last_used_at=clock_timestamp() WHERE id=$1",
                row.id
            )
            .execute(&mut *tx)
            .await?;
            record(&mut *tx, &event.on(row.id).detail(detail)).await?;
            let context = sealing_context(&mut *tx, "vault", row.id).await?;
            tx.commit().await?;
            let secret = self
                .credentials
                .decrypt(&row.ciphertext, &context)
                .map_err(|error| IdentityError::CredentialUnavailable(Some(error.into())))?;
            // Only the UTF-8 position survives; FromUtf8Error would keep the decrypted bytes.
            secrets.push(String::from_utf8(secret).map_err(|error| {
                IdentityError::CredentialUnavailable(Some(error.utf8_error().into()))
            })?);
        }
        Ok(Ok(secrets))
    }

    #[tracing::instrument(skip_all, fields(agent = %agent.0))]
    pub(crate) async fn vault_put(
        &self,
        agent: AgentId,
        input: &VaultPut,
    ) -> Result<Result<Uuid, &'static str>, IdentityError> {
        let (site, username) = (input.site.as_deref(), input.username.as_deref());
        if matches!(input.kind, VaultKind::Card) {
            return Ok(Err("only a person saves a card, in the console"));
        }
        if let Some(problem) = problem(input.kind, &input.name, site, username, Some(&input.secret))
        {
            return Ok(Err(problem));
        }
        let mut tx = self.pool.begin().await?;
        // A name not saved yet has no row to lock; the agent's row orders concurrent saves.
        sqlx::query!(
            "SELECT id FROM agents WHERE id=$1 FOR NO KEY UPDATE",
            agent.0
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(IdentityError::NotFound)?;
        let existing = sqlx::query_scalar!(
            "
            SELECT id
            FROM vault_items
            WHERE agent_id=$1 AND name=$2
            FOR UPDATE
            ",
            agent.0,
            input.name,
        )
        .fetch_optional(&mut *tx)
        .await?;
        let id = existing.unwrap_or_else(Uuid::new_v4);
        let ciphertext = self.seal(&mut *tx, id, &input.secret).await?;
        sqlx::query!(
            "
            INSERT INTO vault_items (id, agent_id, kind, name, site, username, ciphertext)
            VALUES ($1, $2, $3, $4, $5, $6, $7)
            ON CONFLICT (id) DO UPDATE SET
                kind=EXCLUDED.kind, site=EXCLUDED.site, username=EXCLUDED.username,
                ciphertext=EXCLUDED.ciphertext, updated_at=clock_timestamp()
            ",
            id,
            agent.0,
            stored(input.kind),
            input.name,
            input.site,
            input.username,
            ciphertext,
        )
        .execute(&mut *tx)
        .await?;
        let kind = if existing.is_some() {
            "vault.update"
        } else {
            "vault.create"
        };
        let detail = json!({"name": input.name, "site": input.site, "kind": input.kind});
        record(
            &mut *tx,
            &Event::by_agent(agent.0, kind).on(id).detail(detail),
        )
        .await?;
        tx.commit().await?;
        Ok(Ok(id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(number: &str, expiry: &str, cvc: &str) -> CardDetails {
        CardDetails {
            holder: "Ada Lovelace".into(),
            number: number.into(),
            expiry: expiry.into(),
            cvc: cvc.into(),
        }
    }

    #[test]
    fn a_card_is_checked_normalized_and_filled_one_field_at_a_time() {
        let saved = card("4242 4242-4242 4242", " 07/29", "123")
            .normalized()
            .unwrap();
        assert_eq!(saved.number, "4242424242424242");
        assert_eq!(saved.field(VaultField::Expiry).unwrap(), "07/29");
        assert_eq!(saved.field(VaultField::ExpiryMonth).unwrap(), "07");
        assert_eq!(saved.field(VaultField::ExpiryYear).unwrap(), "2029");
        assert_eq!(saved.field(VaultField::Cvc).unwrap(), "123");
        assert_eq!(saved.field(VaultField::Secret), None);
        assert_eq!(brand(&saved.number), "Visa");
        assert_eq!(brand("5555555555554444"), "Mastercard");
        assert_eq!(brand("2223003122003222"), "Mastercard");
        assert_eq!(brand("378282246310005"), "American Express");
        assert_eq!(brand("6011111111111117"), "Discover");
        for refused in [
            card("4242424242424241", "07/29", "123"),
            card("4242424242424242", "13/29", "123"),
            card("4242424242424242", "7/29", "123"),
            card("4242424242424242", "07/29", "12"),
            card("42424242", "07/29", "123"),
        ] {
            assert!(refused.normalized().is_none(), "{}", refused.number);
        }
    }

    #[test]
    fn an_imported_name_already_taken_gains_its_username_then_a_counter() {
        let mut taken = HashSet::from(["github.com".to_owned()]);
        let mut name = |name: &str, username: &str| unique_name(&mut taken, name, username);
        assert_eq!(name("github.com", "octocat"), "github.com (octocat)");
        assert_eq!(name("github.com", "octocat"), "github.com 2");
        assert_eq!(name("example.com", "me"), "example.com");
        let (long, user) = ("é".repeat(200), "u".repeat(200));
        assert_eq!(name(&long, &user), "é".repeat(127));
        assert_eq!(name(&long, &user), format!("{} 2", "é".repeat(126)));
    }

    #[test]
    fn a_login_serves_its_site_and_subdomains_only() {
        for page in [
            "amazon.com.br",
            "www.amazon.com.br",
            "https://www.amazon.com.br/gp/your-account/order-history",
            "https://www.amazon.com.br/ap/signin?openid.return_to=x",
            "HTTPS://Signin.Amazon.com.br:443/",
            "user@amazon.com.br.",
        ] {
            assert!(same_site("amazon.com.br", page), "{page}");
            assert!(same_site("https://www.amazon.com.br/", page), "{page}");
        }
        assert!(same_site("accounts.google.com", "google.com"));
        for page in [
            "amazon.com",
            "notamazon.com.br",
            "amazon.com.br.evil.io",
            "",
            "br",
        ] {
            assert!(!same_site("amazon.com.br", page), "{page}");
        }
        assert!(!same_site("", "amazon.com.br"));
        assert!(!same_site("br", "amazon.com.br"));
    }

    #[test]
    fn a_secret_goes_to_its_host_and_subdomains_only() {
        for host in [
            "stripe.com",
            "api.stripe.com",
            "API.Stripe.com",
            "www.stripe.com",
        ] {
            assert!(serves("https://stripe.com/", host), "{host}");
        }
        for host in ["evilstripe.com", "stripe.com.evil.io", "com", ""] {
            assert!(!serves("stripe.com", host), "{host}");
        }
        assert!(!serves("api.stripe.com", "stripe.com"));
        assert!(!serves("www.stripe.com", "stripe.com"));
        assert!(!serves("www.stripe.com", "api.stripe.com"));
        assert!(!serves("api.stripe.com", "files.stripe.com"));
        assert!(!serves("com", "stripe.com"));
    }

    #[test]
    fn items_the_desktop_cannot_fill_are_refused() {
        let login = |username: &str, secret: &str| {
            problem(
                VaultKind::Login,
                "GitHub",
                Some("github.com"),
                Some(username),
                Some(secret),
            )
        };
        assert_eq!(login("octocat", "correct horse ~!"), None);
        assert!(
            login("octocat", "pässword")
                .unwrap()
                .contains("printable ASCII")
        );
        assert!(login("octocat", "tab\there").is_some());
        assert!(login("octo\ncat", "secret").is_some());
        assert!(problem(VaultKind::Secret, "key", Some("x"), None, Some("s")).is_some());
        let sited = |site| problem(VaultKind::Secret, "key", Some(site), None, Some("s"));
        assert_eq!(sited("api.stripe.com"), None);
        assert!(
            problem(
                VaultKind::Secret,
                "key",
                Some("a.co"),
                Some("me"),
                Some("s")
            )
            .is_some()
        );
        assert!(problem(VaultKind::Login, "key", Some("x"), None, Some("s")).is_some());
        assert_eq!(
            problem(VaultKind::Secret, "API key", None, None, Some("abc")),
            None
        );
        assert!(problem(VaultKind::Secret, " ", None, None, Some("abc")).is_some());
    }
}
