use crate::{runtime_identity::native_chat_setup, runtime_support::fixture};
use cubebot_orchestrator::{
    agents::{AgentId, runtime::RuntimeActor},
    work::ActionGate,
};
use cubebot_protocol::runtime::ActionAsk;
use serde_json::{Value, json};
use uuid::Uuid;

async fn woke(pool: &sqlx::PgPool, agent: Uuid) -> String {
    sqlx::query_scalar!(
        "SELECT message FROM chat_turns WHERE conversation_id=$1 ORDER BY sequence DESC LIMIT 1",
        agent,
    )
    .fetch_one(pool)
    .await
    .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn a_send_runs_once_and_only_after_a_person_approves_that_exact_call() {
    let f = fixture().await;
    let (_, work, admin, agent) = native_chat_setup(&f, "Email Ada the report").await;
    let turn = sqlx::query_scalar!(
        "UPDATE chat_turns SET status='running', attempt_id=$2 WHERE conversation_id=$1 RETURNING id",
        agent,
        f.attempt.0,
    )
    .fetch_one(&f.pool)
    .await
    .unwrap();
    let connection = sqlx::query_scalar!(
        "
        INSERT INTO connections (id, connector, slug, auth, credential, level, created_by)
        VALUES (gen_random_uuid(), 'google', 'gmail-work', 'oauth2', '\\x00', 'full', $1)
        RETURNING id
        ",
        admin.id,
    )
    .fetch_one(&f.pool)
    .await
    .unwrap();
    let actor = RuntimeActor {
        agent: AgentId(agent),
        attempt: f.attempt,
        epoch: 0,
        version: 0,
    };
    let email = json!({"to": "ada@example.com", "subject": "Report", "body": "Attached."});
    let ask = |call: Uuid, input: &Value| ActionAsk {
        turn: Some(turn),
        call,
        connection,
        tool: "gmail_send".into(),
        input: input.clone(),
    };
    let gate = |ask: ActionAsk| {
        let (work, actor) = (work.clone(), &actor);
        async move { work.action_gate(actor, &ask).await.unwrap() }
    };
    let first = Uuid::new_v4();
    assert_eq!(gate(ask(first, &email)).await, Ok(ActionGate::Asked));
    assert_eq!(
        gate(ask(first, &email)).await,
        Ok(ActionGate::Asked),
        "a resent call asks once"
    );
    let again = gate(ask(Uuid::new_v4(), &email)).await.unwrap_err();
    assert!(again.contains("already waits"), "{again}");
    let elsewhere = ActionAsk {
        connection: Uuid::new_v4(),
        ..ask(Uuid::new_v4(), &email)
    };
    assert!(gate(elsewhere).await.unwrap_err().contains("not available"));

    let request = sqlx::query_scalar!("SELECT id FROM connection_actions WHERE call_id=$1", first)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    let activity = work.activity(&admin).await.unwrap();
    assert!(
        activity.iter().any(|item| item.kind == "approval_pending"
            && item.text == "Asks to run gmail_send on gmail-work"),
        "the request waits in Activity"
    );
    assert!(
        work.run_approved(&actor, request).await.unwrap().is_err(),
        "nothing runs before a person approves"
    );
    work.settle_action(admin.id, AgentId(agent), request, None)
        .await
        .unwrap();
    assert!(
        work.settle_action(admin.id, AgentId(agent), request, None)
            .await
            .is_err(),
        "an approval is given once"
    );
    let message = woke(&f.pool, agent).await;
    assert!(
        message.contains(&format!(
            "approved your gmail-work__gmail_send call (request {request}). Run it now with run_approved"
        )),
        "{message}"
    );
    let approved = work.run_approved(&actor, request).await.unwrap().unwrap();
    assert_eq!(
        (approved.connection, approved.tool.as_str(), approved.input),
        (connection, "gmail_send", email.clone())
    );
    assert!(
        work.run_approved(&actor, request).await.unwrap().is_err(),
        "an approved call runs once"
    );

    // The identical arguments in any key order use an unused approval; changed ones ask again.
    let second = Uuid::new_v4();
    assert_eq!(gate(ask(second, &email)).await, Ok(ActionGate::Asked));
    let request = sqlx::query_scalar!("SELECT id FROM connection_actions WHERE call_id=$1", second)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    work.settle_action(admin.id, AgentId(agent), request, None)
        .await
        .unwrap();
    let reordered: Value = serde_json::from_str(
        r#"{"body": "Attached.", "subject": "Report", "to": "ada@example.com"}"#,
    )
    .unwrap();
    let changed = json!({"to": "eve@example.com", "subject": "Report", "body": "Attached."});
    assert_eq!(
        gate(ask(Uuid::new_v4(), &changed)).await,
        Ok(ActionGate::Asked)
    );
    assert_eq!(
        gate(ask(Uuid::new_v4(), &reordered)).await,
        Ok(ActionGate::Approved)
    );
    assert!(work.run_approved(&actor, request).await.unwrap().is_err());

    let declined = sqlx::query_scalar!(
        "SELECT id FROM connection_actions WHERE status='pending' AND input->>'to'='eve@example.com'"
    )
    .fetch_one(&f.pool)
    .await
    .unwrap();
    // Why someone declined their own account's action is between them and the agent.
    sqlx::query("UPDATE connections SET personal = true, access = '{\"mode\":\"explicit_grants\",\"agents\":[]}'")
        .execute(&f.pool)
        .await
        .unwrap();
    work.settle_action(
        admin.id,
        AgentId(agent),
        declined,
        Some("Eve is not a customer"),
    )
    .await
    .unwrap();
    let message = woke(&f.pool, agent).await;
    assert!(
        message.contains("declined your gmail-work__gmail_send call: Eve is not a customer"),
        "{message}"
    );
    let told = "SELECT count(*) FROM audit_log WHERE detail::text LIKE '%not a customer%'";
    let told: i64 = sqlx::query_scalar(told).fetch_one(&f.pool).await.unwrap();
    assert_eq!(told, 0);
    let audited: Vec<String> = sqlx::query_scalar!(
        r#"SELECT kind AS "kind!" FROM audit_log WHERE resource_id=$1 ORDER BY sequence"#,
        connection,
    )
    .fetch_all(&f.pool)
    .await
    .unwrap();
    assert_eq!(
        audited,
        [
            "connection.action_request",
            "connection.action_approve",
            "connection.action_run",
            "connection.action_request",
            "connection.action_approve",
            "connection.action_request",
            "connection.action_run",
            "connection.action_decline",
        ]
    );
    f.task.abort();
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn a_push_names_its_bash_call_and_pushes_to_that_repo_go_ahead_once_approved() {
    let f = fixture().await;
    let (_, work, admin, agent) = native_chat_setup(&f, "Push the fix").await;
    let turn = sqlx::query_scalar!(
        "UPDATE chat_turns SET status='running', attempt_id=$2 WHERE conversation_id=$1 RETURNING id",
        agent,
        f.attempt.0,
    )
    .fetch_one(&f.pool)
    .await
    .unwrap();
    let connection = sqlx::query_scalar!(
        "
        INSERT INTO connections (id, connector, slug, auth, credential, level, created_by)
        VALUES (gen_random_uuid(), 'github', 'github', 'github_app', '\\x00', 'full', $1)
        RETURNING id
        ",
        admin.id,
    )
    .fetch_one(&f.pool)
    .await
    .unwrap();
    let bash = Uuid::new_v4();
    sqlx::query!(
        "INSERT INTO turn_events (turn_id, sequence, payload) VALUES ($1, 1, $2)",
        turn,
        json!({"kind": "tool_call", "id": bash, "name": "bash", "input": {"command": "git push"}}),
    )
    .execute(&f.pool)
    .await
    .unwrap();
    let actor = RuntimeActor {
        agent: AgentId(agent),
        attempt: f.attempt,
        epoch: 0,
        version: 0,
    };
    let push = |call: Uuid| ActionAsk {
        turn: None,
        call,
        connection,
        tool: "git_push".into(),
        input: json!({"repo": "acme/api"}),
    };
    assert!(
        work.action_gate(&actor, &push(Uuid::new_v4()))
            .await
            .unwrap()
            .unwrap_err()
            .contains("not from a bash call"),
        "a push outside this agent's running bash calls is refused"
    );
    assert_eq!(
        work.action_gate(&actor, &push(bash)).await.unwrap(),
        Ok(ActionGate::Asked)
    );
    let request = sqlx::query_scalar!(
        "SELECT id FROM connection_actions WHERE call_id=$1 AND turn_id=$2",
        bash,
        turn
    )
    .fetch_one(&f.pool)
    .await
    .unwrap();
    work.settle_action(admin.id, AgentId(agent), request, None)
        .await
        .unwrap();
    let message = woke(&f.pool, agent).await;
    assert!(
        message.contains("approved pushing to acme/api. Run git push again"),
        "{message}"
    );
    assert!(
        work.run_approved(&actor, request).await.unwrap().is_err(),
        "a push runs by pushing again, not through run_approved"
    );
    for retry in [Uuid::new_v4(), Uuid::new_v4()] {
        assert_eq!(
            work.action_gate(&actor, &push(retry)).await.unwrap(),
            Ok(ActionGate::Approved),
            "every push to that repo goes ahead while the approval lasts"
        );
    }
    let second = Uuid::new_v4();
    sqlx::query!(
        "INSERT INTO turn_events (turn_id, sequence, payload) VALUES ($1, 2, $2)",
        turn,
        json!({"kind": "tool_call", "id": second, "name": "bash", "input": {"command": "git push web"}}),
    )
    .execute(&f.pool)
    .await
    .unwrap();
    let other = ActionAsk {
        input: json!({"repo": "acme/web"}),
        ..push(second)
    };
    assert_eq!(
        work.action_gate(&actor, &other).await.unwrap(),
        Ok(ActionGate::Asked),
        "another repository asks again"
    );
    f.task.abort();
}
