use crate::{
    memory_agent::{Model, Step, call, respond, text},
    runtime_identity::{http_server, native_chat_setup, spawn_native_text},
    runtime_support::fixture,
};
use axum::Router;
use cubebot_orchestrator::{
    agents::{
        AgentId,
        kubernetes::Error,
        sandbox::{Desktop, ExecChannel, Runtime, Sandbox},
    },
    connections::Credentials,
    identity::Identity,
    work::Work,
};
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use uuid::Uuid;

const PASSWORD: &str = "correct horse 9!";
const MADE: &str = "agent-made S3cret";

#[derive(Clone, Default)]
struct Recording(Arc<Mutex<Vec<Value>>>);

impl Sandbox for Recording {
    async fn create(&self, _: AgentId) -> Result<(), Error> {
        Ok(())
    }
    async fn start(&self, _: AgentId) -> Result<(), Error> {
        Ok(())
    }
    async fn stop(&self, _: AgentId) -> Result<(), Error> {
        Ok(())
    }
    async fn exec_channel(&self, _: AgentId, _: &[&str]) -> Result<ExecChannel, Error> {
        let (orchestrator, sandbox) = tokio::io::duplex(1 << 16);
        let (input, output) = tokio::io::split(orchestrator);
        let lines = self.0.clone();
        tokio::spawn(async move {
            let (read, mut write) = tokio::io::split(sandbox);
            let mut reader = BufReader::new(read).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                lines
                    .lock()
                    .unwrap()
                    .push(serde_json::from_str(&line).unwrap());
                if write.write_all(b"{\"mode\":\"agent\"}\n").await.is_err() {
                    return;
                }
            }
        });
        Ok(ExecChannel {
            stdin: Box::new(output),
            stdout: Box::new(input),
            _session: Box::new(()),
        })
    }
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn a_fill_types_the_secret_without_it_reaching_the_ledger_or_records() {
    let f = fixture().await;
    let (auth, work, admin, agent) = native_chat_setup(&f, "Log in to GitHub").await;
    let arbiter = Recording::default();
    let desktop = Desktop::new(Arc::new(arbiter.clone()), &Runtime::Kvm {});
    let console = cubebot_orchestrator::api::configured_router_with_credentials(
        f.pool.clone(),
        None,
        None,
        Some(Credentials::new([7; 32])),
    )
    .await
    .unwrap()
    .layer(axum::Extension(desktop.clone()));
    let (console, console_task) = http_server(console).await;
    let token = Identity::new(f.pool.clone())
        .login("admin", "administrator password")
        .await
        .unwrap()
        .token;
    let http = openidconnect::reqwest::Client::new();
    let save = |body: Value| {
        http.post(format!("{console}/api/vault"))
            .bearer_auth(&token)
            .json(&body)
            .send()
    };
    let untypable = json!({"kind":"login","name":"GitHub","site":"github.com","username":"octocat","secret":"pässword"});
    assert_eq!(save(untypable).await.unwrap().status(), 400);
    let saved = save(json!({"kind":"login","name":"GitHub","personal":false,"site":"github.com","username":"octocat","secret":PASSWORD}))
        .await
        .unwrap();
    assert_eq!(saved.status(), 200);
    let saved = saved.text().await.unwrap();
    assert!(!saved.contains(PASSWORD), "{saved}");
    let item: Uuid = serde_json::from_str::<Value>(&saved).unwrap()["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let deploy =
        save(json!({"kind":"secret","name":"Deploy token","personal":false,"secret":PASSWORD}))
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
    let deploy: Uuid = serde_json::from_str::<Value>(&deploy).unwrap()["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();

    let model = Arc::new(Model::default());
    let put = json!({"kind":"secret","name":"API key","site":null,"username":null,"secret":MADE});
    model.turn(
        vec![
            Step::Reply(json!([call("vault_list", json!({}))])),
            Step::Reply(json!([call(
                "vault_fill",
                json!({"item":deploy,"field":"secret"})
            )])),
            Step::Reply(json!([call("vault_put", put)])),
            Step::Reply(json!([text("Filled and saved.")])),
        ],
        json!([]),
    );
    let (provider, provider_task) = http_server(
        Router::new()
            .route("/responses", axum::routing::post(respond))
            .with_state(model.clone()),
    )
    .await;
    let runtime = cubebot_orchestrator::api::runtime_router(auth).layer(axum::Extension(desktop));
    let (origin, server) = http_server(runtime).await;
    let child = spawn_native_text(&origin, &provider);
    settled(&work, &admin, agent, "Filled and saved.").await;

    let requests = model.requests();
    let listed = requests[1].to_string();
    assert!(listed.contains("octocat") && listed.contains(&item.to_string()));
    assert!(
        requests[2]
            .to_string()
            .contains("Typed at the keyboard focus")
    );
    assert!(
        requests[3]
            .to_string()
            .contains("Saved API key in your vault.")
    );
    for request in &requests {
        assert!(!request.to_string().contains(PASSWORD), "{request}");
    }
    let fills: Vec<Value> = arbiter.0.lock().unwrap().clone();
    assert_eq!(
        fills,
        [json!({"fill":{"item":deploy,"text":PASSWORD,"account":null}})]
    );

    let ledger: Vec<String> = sqlx::query_scalar!(
        r#"
        SELECT e.payload::text AS "payload!"
        FROM turn_events e
        JOIN chat_turns t ON t.id = e.turn_id
        WHERE t.conversation_id = $1
        "#,
        agent,
    )
    .fetch_all(&f.pool)
    .await
    .unwrap();
    let ledger = ledger.join("\n");
    assert!(ledger.contains("[redacted]"), "{ledger}");
    for secret in [PASSWORD, MADE] {
        assert!(!ledger.contains(secret), "{ledger}");
    }
    let exported = exported_run(&f.pool, agent).await;
    for span in ["execute_tool vault_list", "execute_tool vault_put", "chat "] {
        assert!(exported.contains(span), "{span} in {exported}");
    }
    assert!(exported.contains("invoke_agent ") && exported.contains("Filled and saved."));
    for secret in [PASSWORD, MADE] {
        assert!(!exported.contains(secret), "{exported}");
    }
    let records: Vec<String> = sqlx::query_scalar!(
        r#"
        SELECT to_jsonb(s)::text AS "record!"
        FROM desktop_sessions s
        "#
    )
    .fetch_all(&f.pool)
    .await
    .unwrap();
    assert!(!records.join("\n").contains(PASSWORD));

    let listed = http
        .get(format!("{console}/api/agents/{agent}/vault"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(
        listed.contains("API key") && listed.contains("GitHub"),
        "{listed}"
    );
    assert!(
        !listed.contains(MADE) && !listed.contains(PASSWORD),
        "{listed}"
    );
    let filled = http
        .post(format!("{console}/api/agents/{agent}/vault/{item}/fill"))
        .bearer_auth(&token)
        .json(&json!({"field":"username"}))
        .send()
        .await
        .unwrap();
    assert_eq!(filled.status(), 204);
    let last = arbiter.0.lock().unwrap().last().cloned().unwrap();
    assert_eq!(last["fill"]["text"], "octocat");
    assert!(last["fill"]["account"].is_string());

    drop(child);
    console_task.abort();
    server.abort();
    provider_task.abort();
    f.task.abort();
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn concurrent_saves_of_one_new_name_keep_one_item() {
    use axum::{body::Body, http::Request};
    use tower::ServiceExt;
    let f = fixture().await;
    let auth = f.auth.clone().with_credentials(Credentials::new([7; 32]));
    let token = auth
        .bootstrap("projected-token", Uuid::new_v4())
        .await
        .unwrap()
        .token;
    let runtime = cubebot_orchestrator::api::runtime_router(auth);
    let saves = (0..8).map(|n| {
        let body = json!({"kind":"secret","name":"API key","secret":format!("secret {n}")});
        let request = Request::builder()
            .method("POST")
            .uri("/api/runtime/vault")
            .header("authorization", format!("Bearer {token}"))
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        runtime.clone().oneshot(request)
    });
    for response in futures_util::future::join_all(saves).await {
        assert_eq!(response.unwrap().status(), 204);
    }
    let items = sqlx::query_scalar!(
        r#"SELECT count(*) AS "count!" FROM vault_items WHERE agent_id=$1"#,
        f.agent.0
    )
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert_eq!(items, 1);
    f.task.abort();
}

/// The run's telemetry as the collector would get it, read from the ledger like the export.
async fn exported_run(pool: &sqlx::PgPool, agent: Uuid) -> String {
    use cubebot_orchestrator::operations::telemetry::runs;
    use opentelemetry::trace::TracerProvider;
    use opentelemetry_sdk::trace::{InMemorySpanExporter, SdkTracerProvider};
    let (turn, last): (Uuid, i64) = sqlx::query_as(
        "SELECT e.turn_id, max(e.sequence) FROM turn_events e JOIN chat_turns t ON t.id=e.turn_id WHERE t.conversation_id=$1 GROUP BY e.turn_id",
    )
    .bind(agent)
    .fetch_one(pool)
    .await
    .unwrap();
    let run = runs::read(pool, turn, last).await.unwrap().unwrap();
    let exporter = InMemorySpanExporter::default();
    let provider = SdkTracerProvider::builder()
        .with_simple_exporter(exporter.clone())
        .build();
    runs::emit(&provider.tracer("test"), &run);
    format!("{:?}", exporter.get_finished_spans().unwrap())
}

async fn settled(
    work: &Work,
    admin: &cubebot_orchestrator::identity::Actor,
    agent: Uuid,
    response: &str,
) {
    for _ in 0..200 {
        let turns = work.history(admin, agent, 0).await.unwrap();
        if turns.first().is_some_and(|turn| turn.status == "complete") {
            assert_eq!(turns[0].response.as_deref(), Some(response));
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("the turn did not complete");
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn a_login_the_vault_holds_is_filled_before_a_person_is_asked() {
    let f = fixture().await;
    let (auth, work, admin, agent) = native_chat_setup(&f, "Open my GitHub orders").await;
    let item = cubebot_orchestrator::connections::Connections::new(
        f.pool.clone(),
        Credentials::new([7; 32]),
    )
    .create_vault_item(
        admin.id,
        &cubebot_orchestrator::connections::SaveVaultItem {
            agent: None,
            personal: Some(false),
            kind: cubebot_protocol::runtime::VaultKind::Login,
            name: "GitHub".into(),
            site: Some("github.com".into()),
            username: Some("octocat".into()),
            secret: Some(PASSWORD.into()),
            access: None,
            card: None,
        },
    )
    .await
    .unwrap()
    .id;
    let login = json!({"site":"www.github.com","reason":"Sign in to read your orders"});
    let model = Arc::new(Model::default());
    model.turn(
        vec![
            Step::Reply(json!([call("request_login", login.clone())])),
            Step::Reply(json!([call(
                "vault_fill",
                json!({"item":item,"field":"secret"})
            )])),
            Step::Reply(json!([call("request_login", login)])),
            Step::Reply(json!([text("Waiting for the code.")])),
        ],
        json!([]),
    );
    let (provider, provider_task) = http_server(
        Router::new()
            .route("/responses", axum::routing::post(respond))
            .with_state(model.clone()),
    )
    .await;
    let desktop = Desktop::new(Arc::new(Recording::default()), &Runtime::Kvm {});
    let runtime = cubebot_orchestrator::api::runtime_router(auth).layer(axum::Extension(desktop));
    let (origin, server) = http_server(runtime).await;
    let child = spawn_native_text(&origin, &provider);
    settled(&work, &admin, agent, "Waiting for the code.").await;

    let requests = model.requests();
    let refused = requests[1].to_string();
    assert!(
        refused.contains("your vault has a login for github.com")
            && refused.contains(&item.to_string()),
        "{refused}"
    );
    let unfocused = requests[2].to_string();
    assert!(
        unfocused.contains("a login is typed only into its own site"),
        "{unfocused}"
    );
    assert!(
        requests[3]
            .to_string()
            .contains("A person was asked to log in on www.github.com")
    );
    let pending = work.pending_login(AgentId(agent)).await.unwrap().unwrap();
    assert_eq!(pending.site, "www.github.com");
    let kinds: Vec<(String, Option<Uuid>)> = sqlx::query_as(
        "SELECT kind, agent_id FROM audit_log WHERE kind IN ('vault.fill', 'login.request') ORDER BY sequence",
    )
    .fetch_all(&f.pool)
    .await
    .unwrap();
    assert_eq!(kinds, [("login.request".into(), Some(agent))]);

    drop(child);
    server.abort();
    provider_task.abort();
    f.task.abort();
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn an_import_seals_new_logins_once_and_refuses_a_file_with_an_invalid_one() {
    use cubebot_orchestrator::connections::{Connections, ImportVault, ImportedLogin};
    let f = fixture().await;
    let (_, _, admin, _) = native_chat_setup(&f, "unused").await;
    let vault = Connections::new(f.pool.clone(), Credentials::new([7; 32]));
    let login = |site: &str, username: &str| ImportedLogin {
        name: site.into(),
        site: site.into(),
        username: username.into(),
        secret: PASSWORD.into(),
    };
    let file = ImportVault {
        personal: Some(false),
        access: None,
        logins: vec![
            login("https://github.com/login", "octocat"),
            login("https://www.github.com", "octocat"),
            login("https://news.ycombinator.com", "pg"),
        ],
    };
    let first = vault.import_vault_items(admin.id, &file).await.unwrap();
    assert_eq!((first.imported, first.skipped), (2, 1));
    let again = vault.import_vault_items(admin.id, &file).await.unwrap();
    assert_eq!((again.imported, again.skipped), (0, 3));
    let invalid = ImportVault {
        personal: Some(false),
        access: None,
        logins: vec![
            login("https://example.com", "me"),
            login("https://example.org", ""),
        ],
    };
    assert!(vault.import_vault_items(admin.id, &invalid).await.is_err());
    let items = vault.vault(admin.id).await.unwrap();
    let sites: Vec<_> = items
        .iter()
        .filter_map(|item| item.site.as_deref())
        .collect();
    assert_eq!(
        sites,
        ["https://github.com/login", "https://news.ycombinator.com"]
    );
    f.task.abort();
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn an_import_names_two_accounts_on_one_site_apart() {
    use cubebot_orchestrator::connections::{Connections, ImportVault, ImportedLogin};
    let f = fixture().await;
    let (_, _, admin, _) = native_chat_setup(&f, "unused").await;
    let vault = Connections::new(f.pool.clone(), Credentials::new([7; 32]));
    let login = |username: &str| ImportedLogin {
        name: "google.com".into(),
        site: "https://accounts.google.com".into(),
        username: username.into(),
        secret: PASSWORD.into(),
    };
    let file = ImportVault {
        personal: Some(false),
        access: None,
        logins: vec![login("work"), login("home")],
    };
    let done = vault.import_vault_items(admin.id, &file).await.unwrap();
    assert_eq!((done.imported, done.skipped), (2, 0));
    let names: Vec<_> = vault
        .vault(admin.id)
        .await
        .unwrap()
        .into_iter()
        .map(|item| item.name)
        .collect();
    assert_eq!(names, ["google.com", "google.com (home)"]);
    f.task.abort();
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn a_card_is_typed_only_after_a_person_approves_that_payment() {
    use cubebot_orchestrator::{
        agents::runtime::RuntimeActor,
        connections::{CardDetails, Connections, SaveVaultItem},
        work::{CardAsk, CardGate},
    };
    use cubebot_protocol::runtime::{VaultField, VaultKind};
    let f = fixture().await;
    let (_, work, admin, agent) = native_chat_setup(&f, "Buy the domain").await;
    let turn = sqlx::query_scalar!(
        "UPDATE chat_turns SET status='running', attempt_id=$2 WHERE conversation_id=$1 RETURNING id",
        agent,
        f.attempt.0,
    )
    .fetch_one(&f.pool)
    .await
    .unwrap();
    let vault = Connections::new(f.pool.clone(), Credentials::new([7; 32]));
    let save = |number: &str| SaveVaultItem {
        agent: None,
        personal: Some(false),
        kind: VaultKind::Card,
        name: "Team card".into(),
        site: None,
        username: None,
        secret: None,
        access: None,
        card: Some(CardDetails {
            holder: "Ada Lovelace".into(),
            number: number.into(),
            expiry: "07/29".into(),
            cvc: "123".into(),
        }),
    };
    assert!(
        vault
            .create_vault_item(admin.id, &save("4242424242424241"))
            .await
            .is_err()
    );
    let card = vault
        .create_vault_item(admin.id, &save("4242 4242 4242 4242"))
        .await
        .unwrap();
    assert_eq!(
        (
            card.brand.as_deref(),
            card.last4.as_deref(),
            card.expires.as_deref()
        ),
        (Some("Visa"), Some("4242"), Some("07/29"))
    );
    let listed = vault.runtime_vault(AgentId(agent)).await.unwrap();
    assert_eq!(listed[0].last4.as_deref(), Some("4242"));
    assert!(
        !serde_json::to_string(&listed)
            .unwrap()
            .contains("4242424242424242")
    );

    let actor = RuntimeActor {
        agent: AgentId(agent),
        attempt: f.attempt,
        epoch: 0,
        version: 0,
    };
    let ask = |call: Uuid, page: &'static str| CardAsk {
        item: card.id,
        name: "Team card",
        turn,
        call,
        page,
        amount: "12.00 USD",
    };
    let first = Uuid::new_v4();
    let gate = |call, page| {
        let (work, actor) = (work.clone(), &actor);
        async move { work.card_gate(actor, &ask(call, page)).await.unwrap() }
    };
    assert_eq!(
        gate(first, "https://shop.example.com/pay").await,
        Ok(CardGate::Asked)
    );
    assert_eq!(
        gate(first, "https://shop.example.com/pay").await,
        Ok(CardGate::Asked)
    );
    assert!(
        gate(Uuid::new_v4(), "https://shop.example.com/pay")
            .await
            .unwrap_err()
            .contains("already waits")
    );

    let request = sqlx::query_scalar!("SELECT id FROM card_fills WHERE call_id=$1", first)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    work.settle_card_fill(admin.id, AgentId(agent), request, None)
        .await
        .unwrap();
    assert!(
        work.settle_card_fill(admin.id, AgentId(agent), request, None)
            .await
            .is_err()
    );
    let woke: String = sqlx::query_scalar!(
        "SELECT message FROM chat_turns WHERE conversation_id=$1 ORDER BY sequence DESC LIMIT 1",
        agent,
    )
    .fetch_one(&f.pool)
    .await
    .unwrap();
    assert!(
        woke.contains(
            "approved paying 12.00 USD with the card Team card ending 4242 on shop.example.com"
        ),
        "{woke}"
    );

    assert_eq!(
        gate(Uuid::new_v4(), "https://pay.shop.example.com/").await,
        Ok(CardGate::Approved)
    );
    assert_eq!(
        gate(Uuid::new_v4(), "https://elsewhere.example.net/").await,
        Ok(CardGate::Asked)
    );
    let number = vault
        .vault_fill_text(
            AgentId(agent),
            None,
            card.id,
            (
                VaultField::Number,
                Some("https://shop.example.com/pay"),
                Some("12.00 USD"),
            ),
        )
        .await
        .unwrap();
    assert_eq!(number.as_deref(), Some("4242424242424242"));
    let wrong = vault
        .vault_fill_text(
            AgentId(agent),
            None,
            card.id,
            (VaultField::Secret, None, None),
        )
        .await
        .unwrap();
    assert_eq!(wrong, None);
    let audited: Vec<String> = sqlx::query_scalar!(
        r#"SELECT kind AS "kind!" FROM audit_log WHERE resource_id=$1 ORDER BY sequence"#,
        card.id,
    )
    .fetch_all(&f.pool)
    .await
    .unwrap();
    assert_eq!(
        audited,
        [
            "vault.card_request",
            "vault.card_approve",
            "vault.card_request",
            "vault.fill"
        ]
    );
    f.task.abort();
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn an_app_gets_a_secret_only_for_its_site() {
    use cubebot_orchestrator::connections::{Connections, SaveVaultItem};
    use cubebot_protocol::runtime::{AppSecrets, VaultKind};
    let f = fixture().await;
    let (_, _, admin, agent) = native_chat_setup(&f, "Build the dashboard").await;
    let vault = Connections::new(f.pool.clone(), Credentials::new([7; 32]));
    let save = |kind, name: &str, site: Option<&str>| SaveVaultItem {
        agent: None,
        personal: Some(false),
        kind,
        name: name.into(),
        site: site.map(str::to_owned),
        username: matches!(kind, VaultKind::Login).then(|| "octocat".into()),
        secret: Some(PASSWORD.into()),
        access: None,
        card: None,
    };
    let mut saved = Vec::new();
    for item in [
        save(VaultKind::Secret, "stripe", Some("stripe.com")),
        save(VaultKind::Secret, "unsited", None),
        save(VaultKind::Login, "github", Some("github.com")),
    ] {
        saved.push(vault.create_vault_item(admin.id, &item).await.unwrap().id);
    }
    // Typed at the desktop the agent could read it, so a secret with a site is never typed.
    let typed = |item| {
        let field = (cubebot_protocol::runtime::VaultField::Secret, None, None);
        vault.vault_fill_text(AgentId(agent), None, item, field)
    };
    assert_eq!(typed(saved[0]).await.unwrap(), None);
    assert_eq!(typed(saved[1]).await.unwrap().as_deref(), Some(PASSWORD));
    let bare = save(VaultKind::Secret, "bare", Some("localhost"));
    assert!(vault.create_vault_item(admin.id, &bare).await.is_err());

    let ask = |name: &str, host: &str| AppSecrets {
        app: "budget".into(),
        host: host.into(),
        names: vec![name.into()],
        viewer: Some(admin.id),
    };
    let released = vault
        .app_secrets(AgentId(agent), &ask("stripe", "api.stripe.com"))
        .await
        .unwrap();
    assert_eq!(released, Ok(vec![PASSWORD.to_owned()]));
    for (name, host) in [
        ("stripe", "evil.test"),
        ("stripe", "stripe.com.evil.test"),
        ("unsited", "api.stripe.com"),
        ("github", "github.com"),
        ("missing", "api.stripe.com"),
    ] {
        let refused = vault.app_secrets(AgentId(agent), &ask(name, host)).await;
        let reason = refused.unwrap().unwrap_err();
        assert!(!reason.contains(PASSWORD), "{reason}");
    }
    let used: Vec<Value> =
        sqlx::query_scalar("SELECT detail FROM audit_log WHERE kind='vault.app_use'")
            .fetch_all(&f.pool)
            .await
            .unwrap();
    assert_eq!(used.len(), 1, "only the release is recorded");
    assert_eq!(used[0]["host"], "api.stripe.com");
    assert_eq!(used[0]["app"], "budget");
    assert!(!used[0].to_string().contains(PASSWORD));
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn the_runtime_releases_an_agents_own_sited_secret_to_its_host_only() {
    use axum::{body::Body, http::Request};
    use http_body_util::BodyExt;
    use tower::ServiceExt;
    let f = fixture().await;
    let auth = f.auth.clone().with_credentials(Credentials::new([7; 32]));
    let token = auth
        .bootstrap("projected-token", Uuid::new_v4())
        .await
        .unwrap()
        .token;
    let runtime = cubebot_orchestrator::api::runtime_router(auth);
    let post = |path: &str, body: Value| {
        let request = Request::builder()
            .method("POST")
            .uri(path)
            .header("authorization", format!("Bearer {token}"))
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        let runtime = runtime.clone();
        async move {
            let response = runtime.oneshot(request).await.unwrap();
            let status = response.status().as_u16();
            let body = response.into_body().collect().await.unwrap().to_bytes();
            (status, String::from_utf8_lossy(&body).into_owned())
        }
    };
    let put = json!({"kind":"secret","name":"weather","site":"api.weather.test","username":null,"secret":MADE});
    assert_eq!(post("/api/runtime/vault", put).await.0, 204);
    let ask = |host: &str| json!({"app":"sky","host":host,"names":["weather"]});
    let (status, released) = post("/api/runtime/vault/secrets", ask("api.weather.test")).await;
    assert_eq!(status, 200, "{released}");
    assert_eq!(
        serde_json::from_str::<Value>(&released).unwrap(),
        json!({"secrets":[MADE]})
    );
    let (status, refused) = post("/api/runtime/vault/secrets", ask("weather.test")).await;
    assert_eq!(status, 409);
    assert!(
        refused.contains("not allowed") && !refused.contains(MADE),
        "{refused}"
    );
    f.task.abort();
}
