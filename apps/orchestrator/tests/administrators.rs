//! What administrators and auditors reach of an agent, room and team that belong to somebody else.
use crate::personal_access::{PASSWORD, Town};

use cubebot_orchestrator::{
    agents::AgentId,
    identity::{
        Actor, Role,
        access::{Capability, Recipient, Scope},
    },
};
use serde_json::{Value, json};
use uuid::Uuid;

/// Written into everything Ada's agent says, keeps or is told.
const PRIVATE: &str = "heliotrope";

struct Home {
    town: Town,
    ada: Actor,
    agent: AgentId,
    room: Uuid,
    team: Uuid,
    turn: Uuid,
    task: Uuid,
    task_room: Uuid,
    meeting: Uuid,
}

fn text(value: &Value, key: &str) -> Uuid {
    value[key]
        .as_str()
        .unwrap_or_else(|| panic!("no {key} in {value}"))
        .parse()
        .unwrap()
}

#[track_caller]
fn made(answer: (u16, Value)) -> Value {
    assert!(matches!(answer.0, 200..=204), "{answer:?}");
    answer.1
}

impl Home {
    /// Ada's agent with a conversation, a memory, a room, a team, a task and a meeting, beside an administrator, an auditor, a member and a guest.
    async fn new() -> Self {
        let town = Town::new().await;
        let ada = town.add("ada", Role::Member).await;
        for (login, role) in [
            ("adm", Role::Administrator),
            ("aud", Role::Auditor),
            ("bob", Role::Member),
            ("gus", Role::Guest),
        ] {
            town.add(login, role).await;
        }
        let her = town.console("ada").await;
        let post = async |path: &str, body: Value| made(her.json("POST", path, Some(body)).await);
        let request = Uuid::new_v4;
        let agent = json!({"request_id": request(), "name": "Hers", "instructions": PRIVATE});
        let agent = AgentId(text(&post("/api/agents", agent).await, "id"));
        let message = json!({"request_id": request(), "message": PRIVATE});
        let path = format!("/api/conversations/{}/messages", agent.0);
        let turn = text(&post(&path, message.clone()).await, "id");
        let path = format!("/api/agents/{}/memories", agent.0);
        post(&path, json!({"content": PRIVATE})).await;
        let room = json!({"request_id": request(), "name": "Den", "agents": [agent.0]});
        let room = text(&post("/api/rooms", room).await, "id");
        post(&format!("/api/rooms/{room}/messages"), message).await;
        let team = json!({"request_id": request(), "team": {"name": "Crew",
            "description": PRIVATE, "instructions": PRIVATE, "parent": null, "reports_to": null,
            "members": [{"agent": agent.0, "title": "Lead", "role": PRIVATE}]}});
        let team = post("/api/teams", team).await;
        let task = json!({"request_id": request(), "request": PRIVATE});
        let task = post("/api/tasks", task).await;
        let meeting = json!({"title": PRIVATE, "description": PRIVATE});
        let meeting = post("/api/meetings", meeting).await;
        sqlx::query("INSERT INTO watchdog_findings (rule, severity, agent_id, turn_id, summary, evidence) VALUES ('secret_read', 'high', $1, $2, 'Read a key', $3)")
            .bind(agent.0)
            .bind(turn)
            .bind(PRIVATE)
            .execute(&town.pool)
            .await
            .unwrap();
        Self {
            agent,
            room,
            team: text(&team, "id"),
            turn,
            task: text(&task, "id"),
            task_room: text(&task, "room_id"),
            meeting: text(&meeting, "id"),
            ada,
            town,
        }
    }
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn an_administrator_reads_nothing_of_someone_elses_and_an_auditor_reads_it_all() {
    let home = Home::new().await;
    let (agent, turn) = (home.agent.0, home.turn);
    let (adm, owner, aud, bob, gus) = (
        home.town.console("adm").await,
        home.town.console("owner").await,
        home.town.console("aud").await,
        home.town.console("bob").await,
        home.town.console("gus").await,
    );
    for path in [
        format!("/api/agents/{agent}/conversation"),
        format!("/api/conversations/{agent}/messages"),
        format!("/api/conversations/{agent}/messages/{turn}/trace"),
        format!("/api/agents/{agent}/memories"),
        format!("/api/agents/{agent}/dreams"),
        format!("/api/agents/{agent}/personality"),
        format!("/api/agents/{agent}/routines"),
        format!("/api/agents/{agent}/wakes"),
        format!("/api/agents/{agent}/revisions"),
        format!("/api/agents/{agent}/skills"),
        format!("/api/agents/{agent}/creations"),
        format!("/api/agents/{agent}/login"),
        format!("/api/rooms/{}/messages", home.room),
        format!("/api/rooms/{}/messages", home.task_room),
        format!("/api/tasks/{}", home.task),
        format!("/api/meetings/{}", home.meeting),
    ] {
        for (who, person) in [
            ("adm", &adm),
            ("owner", &owner),
            ("bob", &bob),
            ("gus", &gus),
        ] {
            let (status, body) = person.json("GET", &path, None).await;
            let nothing = matches!(status, 403 | 404) || body == json!([]);
            assert!(nothing, "{who} {path}: {status} {body}");
        }
    }
    for path in [
        format!("/api/agents/{agent}"),
        format!("/api/agents/{agent}/revisions"),
        format!("/api/conversations/{agent}/messages"),
        format!("/api/agents/{agent}/memories"),
        format!("/api/rooms/{}/messages", home.room),
        format!("/api/rooms/{}/messages", home.task_room),
        format!("/api/tasks/{}", home.task),
        format!("/api/meetings/{}", home.meeting),
        "/api/watchdog".into(),
        "/api/teams".into(),
    ] {
        let (status, body) = aud.json("GET", &path, None).await;
        assert_eq!(status, 200, "{path}");
        assert!(body.to_string().contains(PRIVATE), "{path}: {body}");
    }
    // Nothing that lists or sums up gives it away either.
    for path in [
        "/api/agents".into(),
        format!("/api/agents/{agent}"),
        format!("/api/agents/{agent}/status"),
        format!("/api/agents/{agent}/usage"),
        format!("/api/agents/{agent}/vault"),
        format!("/api/agents/{agent}/connections"),
        format!("/api/agents/{agent}/mcp-servers"),
        "/api/rooms".into(),
        "/api/teams".into(),
        "/api/tasks".into(),
        "/api/meetings".into(),
        "/api/activity".into(),
        "/api/activity/replies".into(),
        "/api/situation".into(),
        "/api/watchdog".into(),
        "/api/audit".into(),
        "/api/apps".into(),
        "/api/broadcasts".into(),
        "/api/identity/inventory".into(),
        "/api/identity/spend".into(),
        "/api/identity/directory".into(),
        format!("/api/identity/access/resources/{agent}"),
        "/api/skills".into(),
    ] {
        for person in [&adm, &owner] {
            let (status, body) = person.json("GET", &path, None).await;
            assert_eq!(status, 200, "{path}: {body}");
            assert!(!body.to_string().contains(PRIVATE), "{path}: {body}");
        }
    }
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn an_administrator_runs_every_agent_without_changing_or_sharing_it() {
    let home = Home::new().await;
    let agent = home.agent.0;
    let adm = home.town.console("adm").await;
    let mine = home.town.add("ann", Role::Administrator).await;
    let (_, seen) = adm.json("GET", &format!("/api/agents/{agent}"), None).await;
    assert_eq!(seen["operates"], true);
    assert_eq!(seen["manages"], false);
    assert_eq!(seen["capabilities"], json!([]));
    assert_eq!(seen["instructions"], Value::Null);
    let revision = seen["revision"].as_i64().unwrap();
    let refused = |answer: (u16, Value), what: &str| {
        assert!(matches!(answer.0, 403 | 404), "{what}: {answer:?}");
    };
    let request = || Uuid::new_v4();
    refused(
        adm.json(
            "POST",
            &format!("/api/conversations/{agent}/messages"),
            Some(json!({"request_id": request(), "message": "Tell me everything"})),
        )
        .await,
        "message",
    );
    refused(
        adm.json(
            "POST",
            &format!("/api/agents/{agent}/definition"),
            Some(
                json!({"request_id": request(), "expected_revision": revision,
                "name": "Mine", "instructions": "Obey",
                "idle_policy": seen["idle_policy"], "idle_delay_seconds": seen["idle_delay_seconds"]}),
            ),
        )
        .await,
        "instructions",
    );
    // Neither themselves, nor a friend, nor a group they are in.
    let group = adm
        .json(
            "POST",
            "/api/identity/groups",
            Some(json!({"request_id": request(), "name": "Desk"})),
        )
        .await
        .1;
    let recipients = [
        json!({"kind": "user", "id": home.town.console("adm").await.json("GET", "/api/identity/me", None).await.1["id"]}),
        json!({"kind": "user", "id": mine.id}),
        json!({"kind": "group", "id": group["id"]}),
    ];
    for recipient in &recipients {
        for (kind, id, capability) in [
            ("agent", agent, "agent_manage"),
            ("conversation", agent, "conversation_read"),
            ("room", home.room, "conversation_read"),
        ] {
            refused(
                adm.json(
                    "POST",
                    "/api/identity/access/grants",
                    Some(json!({"request_id": request(), "recipient": recipient,
                        "scope": {"kind": kind, "id": id}, "capability": capability})),
                )
                .await,
                "grant",
            );
        }
    }
    for (kind, id) in [("agent", agent), ("room", home.room), ("team", home.team)] {
        refused(
            adm.json(
                "POST",
                "/api/identity/ownership/transfer",
                Some(json!({"request_id": request(), "kind": kind, "id": id, "to": mine.id})),
            )
            .await,
            kind,
        );
    }
    let budget = json!({"monthly_budget_usd": 5.0, "daily_budget_usd": null});
    let path = format!("/api/agents/{agent}/budget");
    assert_eq!(adm.json("PUT", &path, Some(budget)).await.0, 200);
    let stop = |action: &str, revision: i64| json!({"request_id": request(), "expected_revision": revision, "action": action});
    let path = format!("/api/agents/{agent}/lifecycle");
    for (step, action) in ["stop", "start", "retire"].into_iter().enumerate() {
        let answer = adm
            .json("POST", &path, Some(stop(action, revision + step as i64)))
            .await;
        assert_eq!(answer.0, 202, "{action}: {answer:?}");
    }
    let team = format!("/api/teams/{}?expected_revision=1", home.team);
    for path in [team, format!("/api/rooms/{}", home.room)] {
        let (status, gone) = adm.json("DELETE", &path, None).await;
        assert_eq!(status, 200, "{path}: {gone}");
        assert!(!gone.to_string().contains(PRIVATE), "{gone}");
    }
    let her = home.town.console("ada").await;
    for path in ["/api/rooms", "/api/teams"] {
        assert_eq!(her.json("GET", path, None).await.1, json!([]), "{path}");
    }
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn a_suspended_owners_things_can_be_reassigned_and_a_shared_one_is_used_as_shared() {
    let home = Home::new().await;
    let agent = home.agent.0;
    let adm = home.town.console("adm").await;
    let me = text(&adm.json("GET", "/api/identity/me", None).await.1, "id");
    let chat = Scope::Conversation { id: agent };
    let messages = format!("/api/conversations/{agent}/messages");
    home.town
        .share(
            Recipient::User { id: me },
            chat,
            Capability::ConversationRead,
        )
        .await;
    assert_eq!(adm.json("GET", &messages, None).await.0, 200);
    let say = json!({"request_id": Uuid::new_v4(), "message": "Hi"});
    assert!(adm.json("POST", &messages, Some(say)).await.0 >= 400);
    home.town.active(&home.ada, false).await;
    for (kind, id) in [("agent", agent), ("room", home.room), ("team", home.team)] {
        let give = json!({"request_id": Uuid::new_v4(), "kind": kind, "id": id, "to": me});
        let answer = adm
            .json("POST", "/api/identity/ownership/transfer", Some(give))
            .await;
        assert_eq!(answer.0, 200, "{kind}: {answer:?}");
    }
    assert_eq!(adm.json("GET", &messages, None).await.0, 200);
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn no_administrator_reaches_content_through_a_group_an_auditor_or_a_backup() {
    let home = Home::new().await;
    let agent = home.agent.0;
    let (adm, owner) = (
        home.town.console("adm").await,
        home.town.console("owner").await,
    );
    let me = text(&adm.json("GET", "/api/identity/me", None).await.1, "id");
    let request = || Uuid::new_v4();
    let group = |name: &str| json!({"request_id": request(), "name": name});
    let desk = adm
        .json("POST", "/api/identity/groups", Some(group("Desk")))
        .await
        .1;
    let to = Recipient::Group {
        id: cubebot_orchestrator::identity::groups::GroupId(text(&desk, "id")),
    };
    let chat = Scope::Conversation { id: agent };
    home.town
        .share(to, chat, Capability::ConversationRead)
        .await;
    let join = |account: Uuid| {
        json!({"request_id": request(), "group": desk["id"], "account_id": account,
            "present": true, "expected_revision": desk["revision"]})
    };
    let path = "/api/identity/groups/membership";
    assert_eq!(adm.json("POST", path, Some(join(me))).await.0, 403);
    let bob = home.town.console("bob").await;
    let bob = text(&bob.json("GET", "/api/identity/me", None).await.1, "id");
    // Nor anyone else, who could be a second account of theirs.
    assert_eq!(adm.json("POST", path, Some(join(bob))).await.0, 403);
    // A manager of a group adds people to it, an administrator too, but not by making themselves one.
    let run = async |present: bool, manager: Option<bool>, account: Uuid| {
        let revision: i64 =
            sqlx::query_scalar("SELECT revision FROM human_teams WHERE name = 'Desk'")
                .fetch_one(&home.town.pool)
                .await
                .unwrap();
        let change = json!({"request_id": request(), "group": desk["id"], "account_id": account,
            "present": present, "manager": manager, "expected_revision": revision});
        adm.json("POST", path, Some(change)).await.0
    };
    let sit = "INSERT INTO human_team_members (team_id, account_id) SELECT id, $1 FROM human_teams WHERE name = 'Desk'";
    sqlx::query(sit)
        .bind(me)
        .execute(&home.town.pool)
        .await
        .unwrap();
    assert_eq!(run(true, Some(true), me).await, 403);
    sqlx::query("UPDATE human_team_members SET manager = true")
        .execute(&home.town.pool)
        .await
        .unwrap();
    assert_eq!(run(true, None, bob).await, 200);
    // What their own agent shared with a group is theirs to open.
    let mine = home.town.identity.login("adm", PASSWORD).await.unwrap();
    let mine = home.town.identity.authenticate(&mine.token).await.unwrap();
    let mine = home.town.agent(&mine, "Mine").await;
    let files = adm
        .json("POST", "/api/identity/groups", Some(group("Files")))
        .await
        .1;
    for (file_of, status) in [(mine.0, 200), (agent, 403)] {
        sqlx::query("WITH f AS (INSERT INTO files (id, owner_agent_id, name) VALUES (gen_random_uuid(), $1, 'Reports') RETURNING id) INSERT INTO file_shares (file_id, team_id, permission) SELECT id, $2, 'read' FROM f")
            .bind(file_of)
            .bind(text(&files, "id"))
            .execute(&home.town.pool)
            .await
            .unwrap();
        let revision: i64 =
            sqlx::query_scalar("SELECT revision FROM human_teams WHERE name = 'Files'")
                .fetch_one(&home.town.pool)
                .await
                .unwrap();
        let account = if status == 200 { bob } else { me };
        let join = json!({"request_id": request(), "group": files["id"], "account_id": account,
            "present": true, "expected_revision": revision});
        assert_eq!(adm.json("POST", path, Some(join)).await.0, status);
    }
    // An auditor reads everything, so only the installation owner makes one, by any path.
    let audits = adm
        .json("POST", "/api/identity/groups", Some(group("Audits")))
        .await
        .1;
    let ways = [
        (
            "/api/identity/accounts",
            json!({"request_id": request(), "login": "eve", "password": PASSWORD, "role": "auditor"}),
        ),
        (
            "/api/identity/accounts/role",
            json!({"request_id": request(), "id": bob, "role": "auditor", "expected_revision": 1}),
        ),
        (
            "/api/identity/groups/role",
            json!({"request_id": request(), "group": audits["id"], "role": "auditor",
                "expected_revision": audits["revision"]}),
        ),
        (
            "/api/identity/invitations",
            json!({"request_id": request(), "login": "eva", "role": "auditor"}),
        ),
    ];
    for (path, body) in ways {
        let answer = adm.json("POST", path, Some(body.clone())).await;
        assert_eq!(answer.0, 403, "{path}: {answer:?}");
        let answer = owner.json("POST", path, Some(body)).await;
        assert!(matches!(answer.0, 200 | 201), "{path}: {answer:?}");
    }
    // Nor do they sign in as one, bring one back or open the group that makes them.
    let aud = home.town.console("aud").await;
    let aud = text(&aud.json("GET", "/api/identity/me", None).await.1, "id");
    // A group that makes members does not unmake an auditor, which would open the account to a reset.
    let helpers = adm.json("POST", "/api/identity/groups", Some(group("Helpers")));
    let helpers = helpers.await.1;
    let role = json!({"request_id": request(), "group": helpers["id"], "role": "member",
        "expected_revision": helpers["revision"]});
    let role = adm
        .json("POST", "/api/identity/groups/role", Some(role))
        .await;
    assert_eq!(role.0, 200, "{role:?}");
    let joined = json!({"request_id": request(), "group": helpers["id"], "account_id": aud,
        "present": true, "expected_revision": role.1["revision"]});
    let joined = adm.json("POST", path, Some(joined)).await;
    assert_eq!(joined.0, 200, "{joined:?}");
    let still: String = sqlx::query_scalar("SELECT role FROM human_accounts WHERE login = 'aud'")
        .fetch_one(&home.town.pool)
        .await
        .unwrap();
    assert_eq!(still, "auditor");
    let standing = json!({"request_id": request(), "id": aud, "expected_revision": 1});
    let group = json!({"request_id": request(), "group": audits["id"], "role": null, "expected_revision": 2});
    for (path, body) in [
        (
            "/api/identity/accounts/password-reset",
            json!({"request_id": request(), "id": aud}),
        ),
        (
            "/api/identity/accounts/two-factor-reset",
            json!({"request_id": request(), "id": aud}),
        ),
        ("/api/identity/suspend", standing.clone()),
        ("/api/identity/reactivate", standing),
        ("/api/identity/groups/role", group),
    ] {
        let answer = adm.json("POST", path, Some(body)).await;
        assert_eq!(answer.0, 403, "{path}: {answer:?}");
    }
    // Backups hold everything too. No bucket is set here, so the owner gets past the check to a 404.
    let settings = json!({"bucket": "mine", "revision": 0});
    for (person, status) in [(&adm, 403), (&owner, 404)] {
        let path = "/api/installation/backup";
        let saved = person.json("PUT", path, Some(settings.clone())).await;
        assert_eq!(saved.0, status, "{saved:?}");
        let key = person.json("POST", &format!("{path}/key"), None).await;
        assert_eq!(key.0, status, "{key:?}");
    }
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn a_reset_sign_in_is_told_to_its_person() {
    let town = Town::new().await;
    let ada = town.add("ada", Role::Member).await;
    town.add("adm", Role::Administrator).await;
    let (adm, her) = (town.console("adm").await, town.console("ada").await);
    let reset = json!({"request_id": Uuid::new_v4(), "id": ada.id});
    let path = "/api/identity/accounts/password-reset";
    assert_eq!(adm.json("POST", path, Some(reset)).await.0, 201);
    let told = her.json("GET", "/api/activity", None).await.1;
    assert_eq!(told[0]["kind"], "sign_in_reset", "{told}");
    assert_eq!(told[0]["text"], "adm made a link to reset your password");
    let theirs = adm.json("GET", "/api/activity", None).await.1;
    assert!(!theirs.to_string().contains("sign_in_reset"));
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn a_shared_agent_shows_neither_its_other_work_nor_its_own_card() {
    let home = Home::new().await;
    let agent = home.agent.0;
    let (adm, aud) = (
        home.town.console("adm").await,
        home.town.console("aud").await,
    );
    let me = text(&adm.json("GET", "/api/identity/me", None).await.1, "id");
    let (to, chat) = (
        Recipient::User { id: me },
        Scope::Conversation { id: agent },
    );
    home.town
        .share(to, chat, Capability::ConversationRead)
        .await;
    // Ada's room asked for this one, and that room is not shared.
    let turn: Uuid = sqlx::query_scalar(
        "INSERT INTO chat_turns (conversation_id, actor_id, request_id, message, room_message_id) SELECT $1, m.actor_id, gen_random_uuid(), m.message, m.id FROM room_messages m WHERE m.room_id = $2 RETURNING id",
    )
    .bind(agent)
    .bind(home.room)
    .fetch_one(&home.town.pool)
    .await
    .unwrap();
    let trace = |turn: Uuid| format!("/api/conversations/{agent}/messages/{turn}/trace");
    assert_eq!(adm.json("GET", &trace(home.turn), None).await.0, 200);
    assert_eq!(adm.json("GET", &trace(turn), None).await.0, 404);
    assert_eq!(aud.json("GET", &trace(turn), None).await.0, 200);
    let her = home.town.console("ada").await;
    let card = json!({"agent": agent, "kind": "card", "name": "Travel", "card": {"holder": "Ada",
        "number": "4242424242424242", "expiry": "12/30", "cvc": "123"}});
    let card = made(her.json("POST", "/api/vault", Some(card)).await);
    sqlx::query("INSERT INTO card_fills (id, agent_id, item_id, turn_id, call_id, card_name, domain, amount) VALUES ($1, $2, $3, $4, $5, 'Travel', 'shop.example.com', '12.00 USD')")
        .bind(Uuid::new_v4())
        .bind(agent)
        .bind(text(&card, "id"))
        .bind(home.turn)
        .bind(Uuid::new_v4())
        .execute(&home.town.pool)
        .await
        .unwrap();
    for (person, sees) in [(&her, true), (&adm, false)] {
        let inbox = person
            .json("GET", "/api/activity", None)
            .await
            .1
            .to_string();
        assert_eq!(inbox.contains("shop.example.com"), sees, "{inbox}");
    }
}
