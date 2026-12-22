//! Whose accounts reach which agents, and what auditors may change, for each kind of person.
use crate::{
    connections::{Console, Vendor},
    support,
};

use axum::Router;
use cubebot_orchestrator::{
    agents::{AgentId, Agents, CreateAgent},
    connections::{Connections, Credentials, FinishSignIn, SignInStarted},
    identity::{
        Actor, Identity, IdentityError, Role,
        access::{Capability, GrantRequest, Recipient, Scope},
        groups::{CreateGroup, GroupId, MembershipChange},
    },
    work::Work,
};
use serde_json::{Value, json};
use uuid::Uuid;

pub(crate) const PASSWORD: &str = "long enough password";
const FEED: &str = "https://feeds.example.com/feed.xml";

/// Everyone an installation holds, and its console over HTTP.
pub(crate) struct Town {
    pub(crate) identity: Identity,
    pub(crate) pool: sqlx::PgPool,
    pub(crate) connections: Connections,
    pub(crate) origin: String,
    pub(crate) owner: Actor,
}

impl Town {
    pub(crate) async fn new() -> Self {
        let pool = support::database().await;
        let credentials = Credentials::new([7; 32]);
        let identity = Identity::new(pool.clone()).with_credentials(credentials.clone());
        identity.bootstrap("owner", PASSWORD).await.unwrap();
        let session = identity.login("owner", PASSWORD).await.unwrap();
        let owner = identity.authenticate(&session.token).await.unwrap();
        let feed = Router::new().route(
            "/feeds.example.com/feed.xml",
            axum::routing::get(|| async {
                (
                    [("content-type", "application/rss+xml")],
                    r#"<?xml version="1.0"?><rss version="2.0"><channel><title>News</title></channel></rss>"#,
                )
            }),
        );
        let (vendor, _) = crate::runtime_identity::http_server(feed).await;
        let connections = Connections::new(pool.clone(), credentials.clone())
            .with_vendor_for_loopback_tests(&format!("{vendor}/"));
        let console = cubebot_orchestrator::api::configured_router_with_credentials(
            pool.clone(),
            None,
            None,
            Some(credentials),
        )
        .await
        .unwrap();
        let (origin, _) = crate::runtime_identity::http_server(console).await;
        Self {
            identity,
            pool,
            connections,
            origin,
            owner,
        }
    }

    pub(crate) async fn add(&self, login: &str, role: Role) -> Actor {
        self.identity
            .create_account_as(&self.owner, login, PASSWORD, role, Uuid::new_v4())
            .await
            .unwrap();
        let session = self.identity.login(login, PASSWORD).await.unwrap();
        self.identity.authenticate(&session.token).await.unwrap()
    }

    /// Changes a role in the database, where every check reads it.
    pub(crate) async fn becomes(&self, person: &Actor, role: &str) {
        sqlx::query("UPDATE human_accounts SET role = $2 WHERE id = $1")
            .bind(person.id)
            .bind(role)
            .execute(&self.pool)
            .await
            .unwrap();
    }

    pub(crate) async fn active(&self, person: &Actor, active: bool) {
        sqlx::query("UPDATE human_accounts SET active = $2 WHERE id = $1")
            .bind(person.id)
            .bind(active)
            .execute(&self.pool)
            .await
            .unwrap();
    }

    pub(crate) async fn agent(&self, owner: &Actor, name: &str) -> AgentId {
        let input = CreateAgent {
            request_id: Uuid::new_v4(),
            name: name.into(),
            instructions: "Help".into(),
            avatar: None,
            voice: None,
        };
        let made = Agents::new(self.pool.clone()).create(owner, &input).await;
        AgentId(made.unwrap().id)
    }

    /// Shared by whoever owns it: nobody else may, administrators included.
    pub(crate) async fn share(&self, to: Recipient, scope: Scope, capability: Capability) {
        let (Scope::Agent { id } | Scope::Conversation { id } | Scope::Room { id }) = scope;
        let owner: Uuid = sqlx::query_scalar(
            "SELECT created_by FROM agents WHERE id = $1 UNION ALL SELECT created_by FROM rooms WHERE id = $1",
        )
        .bind(id)
        .fetch_one(&self.pool)
        .await
        .unwrap();
        let owner = Actor {
            id: owner,
            administrator: false,
            role: Role::Member,
        };
        let input = GrantRequest {
            request_id: Uuid::new_v4(),
            recipient: to,
            scope,
            capability,
        };
        self.identity.grant(&owner, &input).await.unwrap();
    }

    pub(crate) async fn allowed(&self, who: &Actor, scope: Scope, capability: Capability) -> bool {
        let explained = self.identity.explain_access(who, scope, capability).await;
        explained.unwrap().allowed
    }

    pub(crate) async fn console(&self, login: &str) -> Console {
        Console {
            http: openidconnect::reqwest::Client::new(),
            origin: self.origin.clone(),
            token: self.identity.login(login, PASSWORD).await.unwrap().token,
        }
    }

    pub(crate) async fn connect(&self, owner: &Actor, slug: &str, access: Value) -> Uuid {
        let input = json!({"connector": "rss", "slug": slug, "auth": "public",
            "config": {"feeds": [FEED]}, "secrets": {}, "personal": access["mode"] != "all_agents",
            "access": access});
        let input = serde_json::from_value(input).unwrap();
        let made = self.connections.create_connection(owner.id, input).await;
        made.unwrap().id
    }

    /// The agent gets a credential for the connection, asked for as its runtime does.
    pub(crate) async fn serves(&self, connection: Uuid, agent: AgentId) -> bool {
        self.connections
            .runtime_credential(agent, connection)
            .await
            .is_ok()
    }
}

pub(crate) fn only(agents: &[AgentId]) -> Value {
    let agents: Vec<Uuid> = agents.iter().map(|agent| agent.0).collect();
    json!({"mode": "explicit_grants", "agents": agents})
}

fn grant_path(agent: AgentId, connection: Uuid) -> String {
    format!("/api/agents/{}/connections/{connection}", agent.0)
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn an_auditors_earlier_shares_and_groups_only_let_them_read() {
    let town = Town::new().await;
    let aud = town.add("aud", Role::Member).await;
    let agent = town.agent(&town.owner, "Shared").await;
    let group = town
        .identity
        .create_group(
            &town.owner,
            &CreateGroup {
                request_id: Uuid::new_v4(),
                name: "Desk".into(),
                source: None,
                external_id: None,
            },
        )
        .await
        .unwrap();
    let joined = MembershipChange {
        request_id: Uuid::new_v4(),
        group: GroupId(group.id),
        account_id: aud.id,
        present: true,
        expected_revision: group.revision,
        manager: None,
    };
    let joined = town.identity.change_membership(&town.owner, &joined).await;
    joined.unwrap();
    let (whole, chat) = (
        Scope::Agent { id: agent.0 },
        Scope::Conversation { id: agent.0 },
    );
    let person = Recipient::User { id: aud.id };
    let desk = Recipient::Group {
        id: GroupId(group.id),
    };
    let writes = [
        (person, whole, Capability::AgentManage),
        (desk, whole, Capability::MemoryEdit),
        (person, whole, Capability::WorkspaceWrite),
        (desk, whole, Capability::BrowserControl),
        (desk, chat, Capability::ConversationSend),
    ];
    for (to, scope, capability) in writes {
        town.share(to, scope, capability).await;
    }
    for (_, scope, capability) in writes {
        assert!(town.allowed(&aud, scope, capability).await);
    }
    town.becomes(&aud, "auditor").await;
    for (_, scope, capability) in writes {
        assert!(
            !town.allowed(&aud, scope, capability).await,
            "{capability:?}"
        );
    }
    assert!(town.allowed(&aud, chat, Capability::ConversationRead).await);
    assert!(town.allowed(&aud, whole, Capability::MemoryRead).await);
}

/// Every documented write, asked for by an auditor: refused unless it is their own to change.
#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn an_auditor_changes_only_what_is_their_own() {
    const OWN: [&str; 23] = [
        "/api/activity/read",
        "/api/broadcasts/read",
        "/api/conversations/{conversation}/read",
        "/api/hooks/{routine}",
        "/api/identity/access/explain",
        "/api/identity/invitations/accept",
        "/api/identity/login",
        "/api/identity/me/avatar",
        "/api/identity/me/password",
        "/api/identity/me/preferences",
        "/api/identity/me/profile",
        "/api/identity/me/sessions/{id}",
        "/api/identity/me/tokens",
        "/api/identity/me/two-factor",
        "/api/identity/me/two-factor/confirm",
        "/api/identity/me/two-factor/disable",
        "/api/identity/oidc/link",
        "/api/identity/oidc/start",
        "/api/identity/password-reset",
        "/api/identity/setup",
        "/api/push/subscriptions",
        "/api/push/test",
        "/api/rooms/{room}/read",
    ];
    let town = Town::new().await;
    town.add("aud", Role::Auditor).await;
    let (aud, owner) = (town.console("aud").await, town.console("owner").await);
    let document: Value = serde_json::from_str(&cubebot_orchestrator::api::openapi()).unwrap();
    let mut refused = 0;
    for (route, methods) in document["paths"].as_object().unwrap() {
        // Signing out ends the session the rest of this test uses.
        if route == "/api/identity/logout" {
            continue;
        }
        let path: String = route
            .split('/')
            .map(|part| match part.starts_with('{') {
                true => Uuid::nil().to_string(),
                false => part.to_owned(),
            })
            .collect::<Vec<_>>()
            .join("/");
        for method in methods.as_object().unwrap().keys() {
            if ["get", "parameters"].contains(&method.as_str()) {
                continue;
            }
            let method = method.to_uppercase();
            // A body no route accepts, so nothing a route allows changes anything either.
            let (status, _) = aud.json(&method, &path, Some(json!([]))).await;
            let own = OWN.contains(&route.as_str());
            assert_eq!(status == 403, !own, "{method} {route} answered {status}");
            refused += usize::from(!own);
        }
    }
    assert!(refused > 100, "only {refused} writes were checked");
    // Joining a meeting speaks to its agents, so it is a write although it is a GET.
    let meeting = format!("/api/meetings/{}/live", Uuid::nil());
    assert_eq!(aud.json("GET", &meeting, None).await.0, 403);
    assert_ne!(owner.json("GET", &meeting, None).await.0, 403);
    let path = "/api/identity/me/preferences";
    let mine = aud.json("GET", path, None).await.1;
    let saved = aud.json("PUT", path, Some(mine)).await;
    assert_eq!(saved.0, 200, "{saved:?}");
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn a_personal_account_serves_only_agents_its_owner_manages() {
    let town = Town::new().await;
    let ada = town.add("ada", Role::Member).await;
    let bob = town.add("bob", Role::Member).await;
    let (hers, his) = (
        town.agent(&ada, "Hers").await,
        town.agent(&bob, "His").await,
    );
    let mine = town.connect(&ada, "mine", only(&[hers])).await;
    let (her, him) = (town.console("ada").await, town.console("bob").await);
    let on = Some(json!({"enabled": true}));
    let off = Some(json!({"enabled": false}));
    assert!(town.serves(mine, hers).await);

    // Neither a member nor an administrator hands their account to an agent they do not manage.
    let to_his = grant_path(his, mine);
    assert_eq!(her.json("PUT", &to_his, on.clone()).await.0, 403);
    town.becomes(&ada, "administrator").await;
    assert_eq!(her.json("PUT", &to_his, on.clone()).await.0, 403);
    let both = json!({"access": only(&[hers, his])});
    let path = format!("/api/connections/{mine}");
    assert_eq!(her.json("PUT", &path, Some(both)).await.0, 403);
    // A grant an older version let an administrator make does not serve either.
    let older = "UPDATE connections SET access = $2 WHERE id = $1";
    let saved = sqlx::query(older).bind(mine).bind(only(&[hers, his]));
    saved.execute(&town.pool).await.unwrap();
    assert!(!town.serves(mine, his).await);
    assert!(town.serves(mine, hers).await);
    // The owner is told, on the account and in Activity, and keeps the other agent.
    let listed = her.json("GET", "/api/connections", None).await.1;
    assert_eq!(listed[0]["paused"], json!([his.0]));
    town.connections.tend().await;
    let told = her.json("GET", "/api/activity", None).await.1;
    let told = told.as_array().unwrap();
    let paused: Vec<_> = told
        .iter()
        .filter(|item| item["kind"] == "connection_paused")
        .collect();
    assert_eq!(paused.len(), 1, "{told:?}");
    assert!(paused[0]["text"].as_str().unwrap().contains("His"));
    let renamed = json!({"slug": "mine-too", "access": only(&[hers, his])});
    assert_eq!(her.json("PUT", &path, Some(renamed)).await.0, 200);

    // A Manage share lets it serve; losing the share stops it, and the owner may still withdraw.
    let manage = GrantRequest {
        request_id: Uuid::new_v4(),
        recipient: Recipient::User { id: ada.id },
        scope: Scope::Agent { id: his.0 },
        capability: Capability::AgentManage,
    };
    town.identity.grant(&bob, &manage).await.unwrap();
    assert!(town.serves(mine, his).await);
    // Managing the agent too does not make it theirs, and shows them no more than its name.
    let seen = him
        .json("GET", &format!("/api/agents/{}/connections", his.0), None)
        .await
        .1;
    assert_eq!(seen[0]["slug"], "mine-too");
    assert_eq!(
        (&seen[0]["account"], &seen[0]["level"]),
        (&Value::Null, &Value::Null)
    );
    assert_eq!(him.json("PUT", &to_his, off.clone()).await.0, 404);
    sqlx::query("UPDATE access_grants SET revoked_at = clock_timestamp() WHERE account_id = $1")
        .bind(ada.id)
        .execute(&town.pool)
        .await
        .unwrap();
    assert!(!town.serves(mine, his).await);
    assert_eq!(her.json("PUT", &to_his, off).await.0, 204);

    // It stops while its owner is suspended or may not own things, and comes back after.
    town.active(&ada, false).await;
    assert!(!town.serves(mine, hers).await);
    town.active(&ada, true).await;
    for role in ["guest", "auditor"] {
        town.becomes(&ada, role).await;
        assert!(!town.serves(mine, hers).await, "{role}");
    }
    town.becomes(&ada, "member").await;
    assert!(town.serves(mine, hers).await);
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn an_administrator_only_takes_someones_account_away() {
    let town = Town::new().await;
    let ada = town.add("ada", Role::Member).await;
    town.add("aud", Role::Auditor).await;
    town.add("gus", Role::Guest).await;
    let hers = town.agent(&ada, "Hers").await;
    let mine = town.connect(&ada, "mine", only(&[hers])).await;
    let every = json!({"mode": "all_agents"});
    let shared = town.connect(&town.owner, "shared", every).await;
    let admin = town.console("owner").await;
    let slugs = |listed: Value| -> Vec<String> {
        let listed = listed.as_array().unwrap().clone();
        let slug = |c: Value| c["slug"].as_str().unwrap().to_owned();
        listed.into_iter().map(slug).collect()
    };
    let listed = admin.json("GET", "/api/connections", None).await.1;
    assert_eq!(slugs(listed), ["shared"]);
    for login in ["aud", "gus"] {
        let other = town.console(login).await;
        let listed = other.json("GET", "/api/connections", None).await.1;
        assert!(slugs(listed).is_empty(), "{login}");
        let path = format!("/api/connections/{mine}");
        assert_ne!(other.json("DELETE", &path, None).await.0, 204);
    }
    // Administrators and auditors see its name, type and owner.
    for login in ["owner", "aud"] {
        let all = town.console(login).await;
        let all = all.json("GET", "/api/identity/inventory", None).await.1;
        let item = all.as_array().unwrap().iter().find(|i| i["name"] == "mine");
        let item = item.unwrap();
        assert_eq!(item["sort"], "rss");
        assert_eq!(item["owner_login"], "ada");
        assert!(!item.to_string().contains(FEED));
    }
    let path = format!("/api/connections/{mine}");
    let sign_in = json!({"connector": "google", "slug": "mine", "auth": "oauth2",
        "config": {}, "connection": mine});
    for (verb, path, body) in [
        ("POST", format!("{path}/check"), None),
        ("GET", format!("{path}/activity"), None),
        ("PUT", path.clone(), Some(json!({"slug": "taken"}))),
        ("PUT", path.clone(), Some(json!({"access": only(&[])}))),
        ("POST", "/api/connections/sign-ins".into(), Some(sign_in)),
        (
            "PUT",
            grant_path(hers, mine),
            Some(json!({"enabled": true})),
        ),
    ] {
        let (status, answer) = admin.json(verb, &path, body).await;
        assert_eq!(status, 403, "{verb} {path}: {answer}");
    }
    let withdraw = Some(json!({"enabled": false}));
    let (status, _) = admin.json("PUT", &grant_path(hers, mine), withdraw).await;
    assert_eq!(status, 204);
    assert!(!town.serves(mine, hers).await);
    assert_eq!(admin.json("DELETE", &path, None).await.0, 204);
    // A shared one stays every administrator's, and nobody else's.
    let shared = format!("/api/connections/{shared}");
    let member = town.console("ada").await;
    let rename = |name: &str| Some(json!({"slug": name}));
    assert_eq!(member.json("PUT", &shared, rename("a")).await.0, 404);
    assert_eq!(admin.json("PUT", &shared, rename("b")).await.0, 200);
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn a_routine_waits_only_on_accounts_its_agent_may_use() {
    let town = Town::new().await;
    let ada = town.add("ada", Role::Member).await;
    let bob = town.add("bob", Role::Member).await;
    let (hers, his) = (
        town.agent(&ada, "Hers").await,
        town.agent(&bob, "His").await,
    );
    let mine = town.connect(&ada, "mine", only(&[hers])).await;
    let work = Work::new(town.pool.clone());
    let routine = |enabled: bool| {
        json!({"name": "news", "prompt": "Read it", "command": null, "schedule": null,
            "coalesce": false, "enabled": enabled,
            "trigger": {"connection": "mine", "event": "item.published"}})
    };
    let create = || {
        serde_json::from_value(json!({"request_id": Uuid::new_v4(), "routine": routine(true)}))
            .unwrap()
    };
    let refused = work.create_routine(&bob, his, &create()).await;
    assert!(matches!(refused, Err(IdentityError::InvalidInput)));
    let made = work.create_routine(&ada, hers, &create()).await.unwrap();
    let runs = || async {
        sqlx::query("UPDATE connections SET polled_at = NULL, cursor = NULL")
            .execute(&town.pool)
            .await
            .unwrap();
        town.connections.tend().await;
        let polled = "SELECT polled_at IS NOT NULL FROM connections WHERE id = $1";
        let polled = sqlx::query_scalar::<_, bool>(polled).bind(mine);
        polled.fetch_one(&town.pool).await.unwrap()
    };
    assert!(runs().await);
    // Withdrawn, it is not even read for the routine, which can still be paused.
    let path = grant_path(hers, mine);
    let owner = town.console("ada").await;
    let off = Some(json!({"enabled": false}));
    assert_eq!(owner.json("PUT", &path, off).await.0, 204);
    assert!(!runs().await);
    let path = format!("/api/agents/{}/routines/{}", hers.0, made.routine.id);
    let pause = json!({"routine": routine(false), "expected_revision": made.routine.revision});
    let (status, answer) = owner.json("PUT", &path, Some(pause)).await;
    assert_eq!(status, 200, "{answer}");
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn a_shared_connection_never_borrows_a_personal_account() {
    let town = Town::new().await;
    let ada = town.add("ada", Role::Member).await;
    let mine = town.connect(&ada, "mine", only(&[])).await;
    town.becomes(&ada, "administrator").await;
    let link = json!({"connector": "email", "slug": "everyone", "auth": "linked", "linked": mine, "personal": false,
        "config": {"provider": "gmail", "address": "ada@example.com"}, "secrets": {}});
    let link = serde_json::from_value(link).unwrap();
    let refused = town.connections.create_connection(ada.id, link).await;
    let refused = format!("{:?}", refused.err().unwrap());
    assert!(refused.contains("no longer exists"), "{refused}");
}

/// A person's role may change while the vendor has them; what they started stays theirs.
#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn an_account_stays_personal_when_its_owner_is_promoted_mid_sign_in() {
    let town = Town::new().await;
    let ada = town.add("ada", Role::Member).await;
    let vendor = Vendor::default();
    let origin = vendor.serve().await;
    let connections = Connections::new(town.pool.clone(), Credentials::new([7; 32]))
        .with_vendor_for_loopback_tests(&origin);
    let start = |slug: &str, connection: Option<Uuid>, personal: Option<bool>| {
        serde_json::from_value(
            json!({"connector": "google", "slug": slug, "auth": "oauth2", "personal": personal,
            "config": {"client_id": "app.apps.googleusercontent.com", "products": ["gmail"]},
            "secrets": {"client_secret": "GOCSPX-secret"}, "connection": connection}),
        )
        .unwrap()
    };
    let finish = async |actor: Uuid, started: SignInStarted| {
        let SignInStarted::Redirect { sign_in, url, .. } = started else {
            panic!("expected a redirect");
        };
        let url = openidconnect::url::Url::parse(&url).unwrap();
        let state = url.query_pairs().find(|(key, _)| key == "state").unwrap().1;
        let token = json!({"access_token": "a", "refresh_token": "r", "expires_in": 3599, "token_type": "Bearer"});
        vendor.answer("/oauth2.googleapis.com/token", 200, token);
        let account = json!({"sub": "1", "email": "ada@example.com"});
        vendor.answer("/openidconnect.googleapis.com/v1/userinfo", 200, account);
        let url = format!("http://127.0.0.1:1457/callback?state={state}&code=c");
        connections
            .finish_connection_sign_in(actor, sign_in, FinishSignIn { url: Some(url) })
            .await
    };
    let started = connections
        .start_connection_sign_in(ada.id, start("mail", None, None), None)
        .await
        .unwrap();
    town.becomes(&ada, "administrator").await;
    let saved = finish(ada.id, started).await.unwrap().unwrap();
    assert!(saved.personal && saved.owner == ada.id);

    // Someone no longer an administrator neither shares a new account nor replaces a shared one.
    let new = connections
        .start_connection_sign_in(ada.id, start("team", None, Some(false)), None)
        .await
        .unwrap();
    let shared = finish(ada.id, new).await.unwrap().unwrap();
    assert!(!shared.personal);
    for again in [None, Some(shared.id)] {
        town.becomes(&ada, "administrator").await;
        let started = connections
            .start_connection_sign_in(
                ada.id,
                start("other", again, again.is_none().then_some(false)),
                None,
            )
            .await
            .unwrap();
        town.becomes(&ada, "member").await;
        assert!(finish(ada.id, started).await.is_err(), "{again:?}");
    }

    // With the policy off she adds nothing new, and what she has can still be signed in to again.
    sqlx::query("UPDATE installation_settings SET members_create_connections = false")
        .execute(&town.pool)
        .await
        .unwrap();
    for again in [None, Some(saved.id)] {
        let started = connections
            .start_connection_sign_in(ada.id, start("late", again, None), None)
            .await
            .unwrap();
        let finished = finish(ada.id, started).await;
        assert_eq!(finished.is_ok(), again.is_some());
    }
}
