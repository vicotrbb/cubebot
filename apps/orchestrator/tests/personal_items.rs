//! Whose MCP servers and vault items reach which agents, for each kind of person. Accounts are in
//! `personal_access`.
use crate::personal_access::{Town, only};
use cubebot_orchestrator::{
    agents::{AgentId, kubernetes::AttemptId, runtime::RuntimeActor},
    connections::{CardDetails, SaveVaultItem},
    identity::{
        Actor, Role,
        access::{Capability, GrantRequest, Recipient, Scope},
    },
    work::{CardAsk, CardGate, Work},
};
use cubebot_protocol::runtime::{AppSecrets, VaultField, VaultKind};
use serde_json::{Value, json};
use uuid::Uuid;

const HIDDEN: &str = "never-returned S3cret";

fn server(name: &str) -> Value {
    json!({"name": name, "transport": "stdio", "command": "npx", "args": ["-y", "secret-package"],
        "secrets": {"TOKEN": HIDDEN}})
}

fn login(name: &str) -> Value {
    json!({"name": name, "kind": "login", "site": "bank.example.com", "username": "ada-at-bank",
        "secret": HIDDEN})
}

fn secret(name: &str) -> Value {
    json!({"name": name, "kind": "secret", "site": "api.example.com", "secret": HIDDEN})
}

/// One of the two kinds of thing, with its routes.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Mcp,
    Vault,
}

impl Kind {
    fn all(self) -> &'static str {
        match self {
            Self::Mcp => "/api/mcp-servers",
            Self::Vault => "/api/vault",
        }
    }

    fn on(self, agent: AgentId) -> String {
        let tab = match self {
            Self::Mcp => "mcp-servers",
            Self::Vault => "vault",
        };
        format!("/api/agents/{}/{tab}", agent.0)
    }

    fn item(self, name: &str) -> Value {
        match self {
            Self::Mcp => server(name),
            Self::Vault => login(name),
        }
    }
}

fn with(mut value: Value, key: &str, set: Value) -> Value {
    value[key] = set;
    value
}

fn id(saved: &Value) -> Uuid {
    saved["id"].as_str().unwrap().parse().unwrap()
}

fn names(listed: &Value) -> Vec<&str> {
    let listed = listed.as_array().unwrap().iter();
    listed.map(|item| item["name"].as_str().unwrap()).collect()
}

impl Town {
    /// The agent gets the item, asked for as its runtime does.
    async fn gives(&self, kind: Kind, item: Uuid, agent: AgentId) -> bool {
        match kind {
            Kind::Mcp => {
                let mut tx = self.pool.begin().await.unwrap();
                let servers = self.connections.runtime_mcp(&mut tx, agent).await.unwrap();
                let name = "SELECT name FROM mcp_servers WHERE id = $1";
                let name = sqlx::query_scalar::<_, String>(name).bind(item);
                let name = name.fetch_one(&self.pool).await.unwrap();
                servers.iter().any(|server| server.name() == name)
            }
            Kind::Vault => {
                let field = (VaultField::Username, None, None);
                let filled = self.connections.vault_fill_text(agent, None, item, field);
                filled.await.unwrap().is_some()
            }
        }
    }

    async fn manage(&self, by: &Actor, who: &Actor, agent: AgentId) {
        for capability in [
            Capability::AgentManage,
            Capability::BrowserView,
            Capability::BrowserControl,
        ] {
            let grant = GrantRequest {
                request_id: Uuid::new_v4(),
                recipient: Recipient::User { id: who.id },
                scope: Scope::Agent { id: agent.0 },
                capability,
            };
            self.identity.grant(by, &grant).await.unwrap();
        }
    }
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn a_personal_server_or_item_serves_only_agents_its_owner_manages() {
    for kind in [Kind::Mcp, Kind::Vault] {
        let town = Town::new().await;
        let ada = town.add("ada", Role::Member).await;
        let bob = town.add("bob", Role::Member).await;
        let hers = town.agent(&ada, "Hers").await;
        let his = town.agent(&bob, "His").await;
        let (her, him) = (town.console("ada").await, town.console("bob").await);
        let on = Some(json!({"enabled": true}));
        let off = Some(json!({"enabled": false}));

        // It starts on no agent, and the answer holds no secret.
        let (status, made) = her.json("POST", kind.all(), Some(kind.item("mine"))).await;
        assert_eq!(status, 200, "{made}");
        assert!(!made.to_string().contains(HIDDEN));
        assert_eq!(
            (&made["personal"], &made["owner"]),
            (&json!(true), &json!(ada.id))
        );
        assert_eq!(made["access"], only(&[]));
        let mine = id(&made);
        assert!(!town.gives(kind, mine, hers).await);
        let (to_hers, to_his) = (
            format!("{}/{mine}", kind.on(hers)),
            format!("{}/{mine}", kind.on(his)),
        );
        assert_eq!(her.json("PUT", &to_hers, on.clone()).await.0, 204);
        assert!(town.gives(kind, mine, hers).await);

        // Being an administrator is not managing the agent, on any of the ways to grant it.
        for role in ["member", "administrator"] {
            town.becomes(&ada, role).await;
            assert_eq!(her.json("PUT", &to_his, on.clone()).await.0, 403, "{role}");
            let both = with(kind.item("mine"), "access", only(&[hers, his]));
            let path = format!("{}/{mine}", kind.all());
            assert_eq!(her.json("PUT", &path, Some(both.clone())).await.0, 403);
            let second = with(both, "name", json!("second"));
            assert_eq!(her.json("POST", kind.all(), Some(second)).await.0, 403);
            let every = with(kind.item("every"), "access", json!({"mode": "all_agents"}));
            assert_eq!(her.json("POST", kind.all(), Some(every)).await.0, 400);
        }
        assert!(!town.gives(kind, mine, his).await);

        // Someone who co-manages the agent may give it theirs, and it stops with the share.
        town.manage(&bob, &ada, his).await;
        assert_eq!(her.json("PUT", &to_his, on.clone()).await.0, 204);
        assert!(town.gives(kind, mine, his).await);
        // The agent's owner sees whose it is by name and may not touch it.
        let seen = him.json("GET", &kind.on(his), None).await.1;
        assert_eq!(names(&seen), ["mine"]);
        assert_eq!(seen[0]["owner"], json!(ada.id));
        let seen = seen.to_string();
        assert!(
            !seen.contains("bank.example") && !seen.contains("ada-at-bank"),
            "{seen}"
        );
        assert!(!seen.contains("npx") && !seen.contains(HIDDEN), "{seen}");
        assert_eq!(him.json("PUT", &to_his, off.clone()).await.0, 404);
        assert_eq!(him.json("GET", kind.all(), None).await.1, json!([]));
        sqlx::query("UPDATE access_grants SET revoked_at = clock_timestamp()")
            .execute(&town.pool)
            .await
            .unwrap();
        assert!(!town.gives(kind, mine, his).await);
        assert!(town.gives(kind, mine, hers).await);

        // Its owner is told once, on the item and in Activity.
        town.connections.note_paused().await.unwrap();
        town.connections.note_paused().await.unwrap();
        let listed = her.json("GET", kind.all(), None).await.1;
        assert_eq!(listed[0]["paused"], json!([his.0]));
        let told = her.json("GET", "/api/activity", None).await.1;
        let told = told.as_array().unwrap().iter();
        let told: Vec<_> = told.filter(|i| i["kind"] == "connection_paused").collect();
        assert_eq!(told.len(), 1);
        let text = told[0]["text"].as_str().unwrap();
        assert!(text.contains("mine") && text.contains("His"), "{text}");
        assert_eq!(her.json("PUT", &to_his, off).await.0, 204);

        // It stops while its owner is suspended or may own nothing, and comes back after.
        town.active(&ada, false).await;
        assert!(!town.gives(kind, mine, hers).await);
        town.active(&ada, true).await;
        for role in ["guest", "auditor"] {
            town.becomes(&ada, role).await;
            assert!(!town.gives(kind, mine, hers).await, "{role}");
        }
        town.becomes(&ada, "member").await;
        assert!(town.gives(kind, mine, hers).await);
    }
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn an_administrator_only_takes_someones_server_or_item_away() {
    let town = Town::new().await;
    let ada = town.add("ada", Role::Member).await;
    town.add("max", Role::Administrator).await;
    town.add("aud", Role::Auditor).await;
    town.add("gus", Role::Guest).await;
    let hers = town.agent(&ada, "Hers").await;
    let (her, max) = (town.console("ada").await, town.console("max").await);
    for kind in [Kind::Mcp, Kind::Vault] {
        let name = format!("mine-{kind:?}");
        let new = with(kind.item(&name), "access", only(&[hers]));
        let mine = id(&her.json("POST", kind.all(), Some(new)).await.1);
        let shared = with(kind.item("shared"), "personal", json!(false));
        assert_eq!(
            her.json("POST", kind.all(), Some(shared.clone())).await.0,
            403
        );
        let shared = max.json("POST", kind.all(), Some(shared)).await.1;
        assert_eq!(shared["access"], json!({"mode": "all_agents"}));
        let (path, grant) = (
            format!("{}/{mine}", kind.all()),
            format!("{}/{mine}", kind.on(hers)),
        );

        // Guests and auditors keep nothing and see nothing of it.
        for login in ["aud", "gus"] {
            let other = town.console(login).await;
            assert_eq!(
                other.json("POST", kind.all(), Some(kind.item("x"))).await.0,
                403
            );
            assert_eq!(other.json("GET", kind.all(), None).await.1, json!([]));
            assert_ne!(other.json("DELETE", &path, None).await.0, 204);
        }
        // Administrators and auditors see its name, type, owner and agents, and no more.
        for login in ["max", "aud"] {
            let all = town.console(login).await;
            let all = all.json("GET", "/api/identity/inventory", None).await.1;
            let item = all.as_array().unwrap().iter().find(|i| i["name"] == *name);
            let item = item.unwrap();
            let sort = if kind == Kind::Mcp { "stdio" } else { "login" };
            assert_eq!(
                (&item["sort"], &item["owner_login"]),
                (&json!(sort), &json!("ada"))
            );
            assert_eq!(item["agents"], json!([{"id": hers.0, "name": "Hers"}]));
            let item = item.to_string();
            assert!(
                !item.contains("npx") && !item.contains("bank.example"),
                "{item}"
            );
        }
        let listed = max.json("GET", kind.all(), None).await.1;
        assert_eq!(names(&listed), ["shared"]);
        let changed = max.json("PUT", &path, Some(kind.item("taken"))).await;
        assert_eq!(changed.0, 403, "{changed:?}");
        let on = Some(json!({"enabled": true}));
        assert_eq!(max.json("PUT", &grant, on).await.0, 403);
        let off = Some(json!({"enabled": false}));
        assert_eq!(max.json("PUT", &grant, off).await.0, 204);
        assert!(!town.gives(kind, mine, hers).await);

        // A shared one is every administrator's and no member's, who sees only that it is there.
        let everyones = format!("{}/{}", kind.all(), id(&shared));
        assert_eq!(
            her.json("PUT", &everyones, Some(kind.item("a"))).await.0,
            404
        );
        assert_eq!(her.json("DELETE", &everyones, None).await.0, 404);
        let services = her.json("GET", "/api/shared-services", None).await.1;
        let mut services = services.as_array().unwrap().iter();
        let seen = services.find(|s| s["id"] == shared["id"]).unwrap();
        assert_eq!(seen["agents"], json!([hers.0]));
        assert_eq!(seen.as_object().unwrap().len(), 5);
        assert_eq!(max.json("DELETE", &path, None).await.0, 204);
    }
    // What the audit log keeps of a personal item names no site.
    let written: Vec<Value> = sqlx::query_scalar(
        "SELECT detail FROM audit_log WHERE actor_id = $1 AND kind LIKE 'vault.%'",
    )
    .bind(ada.id)
    .fetch_all(&town.pool)
    .await
    .unwrap();
    assert!(!written.is_empty());
    assert!(!json!(written).to_string().contains("bank.example"));
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn the_policy_covers_servers_and_never_vault_items() {
    let town = Town::new().await;
    town.add("ada", Role::Member).await;
    let her = town.console("ada").await;
    sqlx::query("UPDATE installation_settings SET members_create_connections = false")
        .execute(&town.pool)
        .await
        .unwrap();
    assert_eq!(
        her.json("POST", Kind::Mcp.all(), Some(server("a"))).await.0,
        403
    );
    assert_eq!(
        her.json("POST", Kind::Vault.all(), Some(login("a")))
            .await
            .0,
        200
    );
    let import = json!({"logins": [
        {"name": "a", "site": "https://a.example.com", "username": "ada", "secret": HIDDEN},
        {"name": "b", "site": "https://b.example.com", "username": "ada", "secret": HIDDEN}]});
    let (status, done) = her
        .json("POST", "/api/vault/import", Some(import.clone()))
        .await;
    assert_eq!((status, &done["imported"]), (200, &json!(2)), "{done}");
    let mine = her.json("GET", Kind::Vault.all(), None).await.1;
    assert!(
        mine.as_array()
            .unwrap()
            .iter()
            .all(|i| i["personal"] == true && i["access"] == only(&[]))
    );
    // The same file is new to everyone else, and to the shared items.
    let max = town.console("owner").await;
    for personal in [true, false] {
        let import = with(import.clone(), "personal", json!(personal));
        let done = max.json("POST", "/api/vault/import", Some(import)).await.1;
        assert_eq!(done["imported"], 2, "{done}");
    }
    let shared = with(import, "personal", json!(false));
    assert_eq!(
        her.json("POST", "/api/vault/import", Some(shared)).await.0,
        403
    );
}

/// Someone made a guest changes nothing they had, and may still remove it; and a refusal over a name
/// says nothing about an agent its reader no longer manages.
#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn a_guest_only_removes_and_a_former_manager_learns_no_names() {
    let town = Town::new().await;
    let ada = town.add("ada", Role::Member).await;
    let bob = town.add("bob", Role::Member).await;
    let hers = town.agent(&ada, "Hers").await;
    town.manage(&ada, &bob, hers).await;
    let (her, his) = (town.console("ada").await, town.console("bob").await);
    for kind in [Kind::Mcp, Kind::Vault] {
        let item = |name: &str| match kind {
            Kind::Mcp => server(name),
            Kind::Vault => secret(name),
        };
        let given = with(item("taken"), "access", only(&[hers]));
        assert_eq!(her.json("POST", kind.all(), Some(given)).await.0, 200);
        let given = with(item("mine"), "access", only(&[hers]));
        let (status, saved) = his.json("POST", kind.all(), Some(given.clone())).await;
        assert_eq!(status, 200, "{saved}");
        let path = format!("{}/{}", kind.all(), id(&saved));
        let renamed = with(given.clone(), "name", json!("taken"));
        let refused = his.json("PUT", &path, Some(renamed.clone())).await;
        assert_eq!(refused.0, 422, "{kind:?}: {refused:?}");
        sqlx::query(
            "UPDATE access_grants SET revoked_at = clock_timestamp() WHERE account_id = $1",
        )
        .bind(bob.id)
        .execute(&town.pool)
        .await
        .unwrap();
        let answer = his.json("PUT", &path, Some(renamed)).await;
        assert_eq!(answer.0, 200, "{kind:?}: {answer:?}");
        town.manage(&ada, &bob, hers).await;

        town.becomes(&bob, "guest").await;
        let edit = his.json("PUT", &path, Some(given)).await;
        assert_eq!(edit.0, 403, "{kind:?}: {edit:?}");
        assert_eq!(his.json("DELETE", &path, None).await.0, 204, "{kind:?}");
        town.becomes(&bob, "member").await;
    }
}

/// Tools and apps go by name, so two of one name on an agent never silently replace each other.
#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn a_name_taken_on_an_agent_is_refused_and_a_shared_one_wins_later() {
    let town = Town::new().await;
    let ada = town.add("ada", Role::Member).await;
    let hers = town.agent(&ada, "Hers").await;
    let (her, max) = (town.console("ada").await, town.console("owner").await);
    for (all, on, new) in [
        (
            Kind::Mcp.all(),
            Kind::Mcp.on(hers),
            server as fn(&str) -> Value,
        ),
        (Kind::Vault.all(), Kind::Vault.on(hers), secret),
    ] {
        let shared = |name: &str| Some(with(new(name), "personal", json!(false)));
        assert_eq!(max.json("POST", all, shared("one")).await.0, 200);
        // Another person's name may repeat; only an agent holding both is refused.
        let mine = id(&her.json("POST", all, Some(new("one"))).await.1);
        assert_eq!(her.json("POST", all, Some(new("one"))).await.0, 409);
        let grant = format!("{on}/{mine}");
        let (status, why) = her
            .json("PUT", &grant, Some(json!({"enabled": true})))
            .await;
        assert_eq!(status, 422, "{why}");
        let why = why.to_string();
        assert!(
            why.contains("Hers already uses the shared") && why.contains("Rename yours"),
            "{why}"
        );
        // Under a free name it is given, then not renamed into the clash.
        let path = format!("{all}/{mine}");
        assert_eq!(her.json("PUT", &path, Some(new("two"))).await.0, 200);
        assert_eq!(
            her.json("PUT", &grant, Some(json!({"enabled": true})))
                .await
                .0,
            204
        );
        assert_eq!(her.json("PUT", &path, Some(new("one"))).await.0, 422);

        // A shared one that takes the name later is the one used, and the owner is shown so.
        assert_eq!(max.json("POST", all, shared("two")).await.0, 200);
        let listed = her.json("GET", all, None).await.1;
        assert_eq!(listed[0]["hidden"], json!([hers.0]));
        let tab = her.json("GET", &on, None).await.1;
        let tab = tab
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["id"] == json!(mine));
        assert_eq!(tab.unwrap()["hidden"], true);
    }
    let mut tx = town.pool.begin().await.unwrap();
    let used = town.connections.runtime_mcp(&mut tx, hers).await.unwrap();
    let used: Vec<_> = used.iter().map(|server| server.name()).collect();
    assert_eq!(used, ["one", "two"]);
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn a_personal_secret_reaches_an_app_and_its_hosts_stay_out_of_the_audit_log() {
    let town = Town::new().await;
    let ada = town.add("ada", Role::Member).await;
    let bob = town.add("bob", Role::Member).await;
    let hers = town.agent(&ada, "Hers").await;
    town.manage(&ada, &bob, hers).await;
    let her = town.console("ada").await;
    let key = with(secret("key"), "access", only(&[hers]));
    assert_eq!(her.json("POST", Kind::Vault.all(), Some(key)).await.0, 200);
    let ask = AppSecrets {
        app: "budget".into(),
        host: "api.example.com".into(),
        names: vec!["key".into()],
        viewer: Some(bob.id),
    };
    let released = town.connections.app_secrets(hers, &ask).await.unwrap();
    assert_eq!(released, Ok(vec![HIDDEN.to_owned()]));
    let used: Value =
        sqlx::query_scalar("SELECT detail FROM audit_log WHERE kind = 'vault.app_use'")
            .fetch_one(&town.pool)
            .await
            .unwrap();
    assert!(!used.to_string().contains("example.com"), "{used}");
    // By hand, only its owner fills it, though others control the same desktop.
    let field = || (VaultField::Username, None, None);
    let item = id(&her
        .json(
            "POST",
            Kind::Vault.all(),
            Some(with(login("bank"), "access", only(&[hers]))),
        )
        .await
        .1);
    let fill = |person| {
        town.connections
            .vault_fill_text(hers, person, item, field())
    };
    assert!(fill(Some(ada.id)).await.unwrap().is_some());
    assert!(fill(None).await.unwrap().is_some());
    for other in [&bob, &town.owner] {
        assert!(fill(Some(other.id)).await.unwrap().is_none());
    }
    town.active(&ada, false).await;
    let released = town.connections.app_secrets(hers, &ask).await.unwrap();
    assert!(released.is_err());
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn only_its_owner_approves_a_payment_with_a_personal_card() {
    let town = Town::new().await;
    let ada = town.add("ada", Role::Member).await;
    let bob = town.add("bob", Role::Member).await;
    let hers = town.agent(&ada, "Hers").await;
    town.manage(&ada, &bob, hers).await;
    let card = SaveVaultItem {
        agent: None,
        personal: None,
        kind: VaultKind::Card,
        name: "Visa".into(),
        site: None,
        username: None,
        secret: None,
        access: Some(serde_json::from_value(only(&[hers])).unwrap()),
        card: Some(CardDetails {
            holder: "Ada Lovelace".into(),
            number: "4242424242424242".into(),
            expiry: "07/29".into(),
            cvc: "123".into(),
        }),
    };
    let card = town
        .connections
        .create_vault_item(ada.id, &card)
        .await
        .unwrap();
    let work = Work::new(town.pool.clone());
    let buy = serde_json::from_value(json!({"request_id": Uuid::new_v4(), "message": "Buy it"}));
    let sent = work.send(&ada, hers.0, &buy.unwrap()).await.unwrap().id;
    let request = Uuid::new_v4();
    sqlx::query("INSERT INTO card_fills (id, agent_id, item_id, turn_id, call_id, card_name, domain, amount) VALUES ($1, $2, $3, $4, $5, 'Visa', 'shop.example.com', '12.00 USD')")
        .bind(request).bind(hers.0).bind(card.id).bind(sent).bind(Uuid::new_v4())
        .execute(&town.pool)
        .await
        .unwrap();
    let asked = |told: Value| {
        let told = told.as_array().unwrap().clone();
        told.iter().any(|item| item.to_string().contains("Visa"))
    };
    let path = format!("/api/agents/{}/card-fills/{request}", hers.0);
    for (login, status) in [("bob", 404), ("owner", 403), ("ada", 204)] {
        let person = town.console(login).await;
        let told = person.json("GET", "/api/activity", None).await.1;
        assert_eq!(asked(told), login == "ada", "{login}");
        let answer = person.json("POST", &format!("{path}/approve"), None).await;
        assert_eq!(answer.0, status, "{login}: {answer:?}");
    }
    let written: Vec<Value> =
        sqlx::query_scalar("SELECT detail FROM audit_log WHERE kind LIKE 'vault.card%'")
            .fetch_all(&town.pool)
            .await
            .unwrap();
    assert_eq!(written.len(), 1);
    // What she approved is that payment: not another amount, nor one somebody else asks for.
    let chat = Scope::Conversation { id: hers.0 };
    let to = Recipient::User { id: bob.id };
    town.share(to, chat, Capability::ConversationSend).await;
    let buy = serde_json::from_value(json!({"request_id": Uuid::new_v4(), "message": "And mine"}));
    let his = work.send(&bob, hers.0, &buy.unwrap()).await.unwrap().id;
    let actor = RuntimeActor {
        agent: hers,
        attempt: AttemptId(Uuid::new_v4()),
        epoch: 0,
        version: 0,
    };
    for (turn, amount, covered) in [
        (sent, "12.00 USD", true),
        (sent, "500.00 USD", false),
        (his, "12.00 USD", false),
    ] {
        let ask = CardAsk {
            item: card.id,
            name: "Visa",
            turn,
            call: Uuid::new_v4(),
            page: "https://shop.example.com/pay",
            amount,
        };
        let gate = work.card_gate(&actor, &ask).await.unwrap();
        assert_eq!(gate == Ok(CardGate::Approved), covered, "{amount}");
    }
    let written = json!(written).to_string();
    assert!(
        !written.contains("shop.example") && !written.contains("12.00"),
        "{written}"
    );
}
