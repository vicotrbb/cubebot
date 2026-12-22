use crate::{
    memory_agent::{Model, Step, call, respond, text},
    runtime_identity::{http_server, native_chat_setup, runtime_server, spawn_native_text},
    runtime_support::fixture,
};
use axum::Router;
use cubebot_orchestrator::{
    agents::AgentId,
    connections::{Connections, Credentials},
    identity::{
        Actor, Identity, IdentityError,
        access::{Capability, GrantRequest, Recipient, Scope},
    },
    work::{
        SendMessage, Work,
        tasks::{CreateTask, Task, TaskSettings, advance, advance_replying},
    },
};
use serde_json::json;
use std::{sync::Arc, time::Duration};
use uuid::Uuid;

fn message(text: &str) -> SendMessage {
    SendMessage {
        request_id: Uuid::new_v4(),
        message: text.into(),
        attachments: Vec::new(),
        app: None,
    }
}

async fn settled_turn(work: &Work, admin: &Actor, room: Uuid) {
    for _ in 0..200 {
        let messages = work.room_messages(admin, room, 0).await.unwrap();
        let open = messages
            .iter()
            .flat_map(|message| &message.deliveries)
            .any(|delivery| delivery.status != "complete");
        if !open
            && messages
                .iter()
                .any(|message| !message.deliveries.is_empty())
        {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("the task's turn did not complete");
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn a_task_runs_apart_from_the_agents_conversation_and_leaves_it_alone() {
    let f = fixture().await;
    let (auth, work, admin, agent) = native_chat_setup(&f, "Main hello").await;
    let connections = Connections::new(f.pool.clone(), Credentials::new([7; 32]));
    let model = Arc::new(Model::default());
    model.turn(vec![Step::Reply(json!([text("Main answer")]))], json!([]));
    model.turn(
        vec![
            Step::Reply(json!([
                call(
                    "task_item",
                    json!({"item":1,"status":"done","note":"two found"})
                ),
                call("task_item", json!({"item":99,"status":"done","note":null})),
            ])),
            Step::Reply(json!([text("Task answer")])),
        ],
        json!([]),
    );
    model.turn(vec![Step::Reply(json!([text("Later answer")]))], json!([]));
    let (provider, _provider) = http_server(
        Router::new()
            .route("/responses", axum::routing::post(respond))
            .with_state(model.clone()),
    )
    .await;
    let (origin, _server) = runtime_server(auth).await;
    let _child = spawn_native_text(&origin, &provider);
    let main = async {
        for _ in 0..200 {
            let turns = work.history(&admin, agent, 0).await.unwrap();
            if turns.last().is_some_and(|turn| turn.status == "complete") {
                return;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("the main turn did not complete");
    };
    main.await;

    let create = CreateTask {
        request_id: Uuid::new_v4(),
        request: "Compare two venues".into(),
    };
    let task = work.create_task(&admin, &create).await.unwrap();
    assert_eq!(work.create_task(&admin, &create).await.unwrap().id, task.id);
    assert_eq!((task.status.as_str(), task.reading), ("working", true));
    assert!(task.title.is_none());
    assert!(
        work.rooms(&admin)
            .await
            .unwrap()
            .iter()
            .all(|room| room.id != task.room_id),
        "a task's room stays off the room list"
    );

    let plan = json!({"title":"Venue comparison","say":"The venues are in Lisbon and Porto.","action":"assign","assignments":[
        {"agent":agent,"brief":"Compare the venues.","items":["Find them","Write it up"]},
    ]});
    assert!(
        advance_replying(&f.pool, &connections, &[&plan.to_string()])
            .await
            .unwrap()
    );
    let planned = work.task(&admin, task.id).await.unwrap();
    assert_eq!(planned.title.as_deref(), Some("Venue comparison"));
    assert!(!planned.reading);
    assert_eq!(planned.items.len(), 2);
    assert_eq!(planned.agents.len(), 1);

    settled_turn(&work, &admin, task.room_id).await;
    let messages = work.room_messages(&admin, task.room_id, 0).await.unwrap();
    assert!(messages[1].orchestrator && messages[1].author == "Orchestrator");
    assert!(
        messages[1].message.ends_with(" on it."),
        "the orchestrator hands over, it does not answer: {}",
        messages[1].message
    );
    let delivery = &messages[1].deliveries[0];
    assert_eq!(delivery.response.as_deref(), Some("Task answer"));
    assert_eq!(delivery.terminal.len(), 2, "its work shows in the room");
    let refused = delivery.terminal[1].outcome.as_ref().unwrap()["output"].to_string();
    assert!(refused.contains("not one of yours"), "{refused}");
    let progressed = work.task(&admin, task.id).await.unwrap();
    assert_eq!(progressed.items[0].status, "done");
    assert_eq!(progressed.items[0].note.as_deref(), Some("two found"));
    assert_eq!(progressed.items[1].status, "todo");

    let requests = model.requests();
    let review = requests
        .iter()
        .filter_map(|request| request["input"].as_array()?.last()?["content"].as_str())
        .find(|asked| asked.starts_with("Before you finish"))
        .unwrap();
    assert!(
        review.ends_with("doing if it truly is not finished: #2 Write it up."),
        "the review names the item still open, not the one this turn closed: {review}"
    );
    let task_request = requests
        .iter()
        .find(|request| request.to_string().contains("Compare the venues."))
        .unwrap();
    assert!(
        !task_request["input"].to_string().contains("Main answer"),
        "the main conversation stays out of a task turn"
    );
    let tools = task_request["tools"].to_string();
    assert!(tools.contains("\"send_message\"") && tools.contains("\"delegate\""));
    assert!(tools.contains("task_item") && !tools.contains("task_message"));

    let main_turns = work.history(&admin, agent, 0).await.unwrap();
    assert_eq!(main_turns.len(), 1);
    let conversation = work.conversation(&admin, AgentId(agent)).await.unwrap();
    work.send(&admin, conversation.id, &message("Main again"))
        .await
        .unwrap();
    for _ in 0..200 {
        let turns = work.history(&admin, agent, 0).await.unwrap();
        if turns.len() == 2 && turns[1].status == "complete" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let later = model
        .requests()
        .into_iter()
        .find(|request| request["input"].to_string().contains("Main again"))
        .unwrap();
    assert!(!later["input"].to_string().contains("Task answer"));

    let finish = json!({"say":"Done: two venues compared.","action":"finish"}).to_string();
    let before = work.room_messages(&admin, task.room_id, 0).await.unwrap();
    assert!(
        advance_replying(&f.pool, &connections, &[&finish])
            .await
            .unwrap()
    );
    let done: Task = work.task(&admin, task.id).await.unwrap();
    assert_eq!(done.status, "done");
    assert_eq!(done.items[1].status, "done");
    assert_eq!(
        work.room_messages(&admin, task.room_id, 0)
            .await
            .unwrap()
            .len(),
        before.len(),
        "finishing says nothing: the agent's reply is the result"
    );
    assert!(
        !advance_replying(&f.pool, &connections, &[&finish])
            .await
            .unwrap()
    );

    let again = work
        .post_room_message(&admin, task.room_id, &message("Add a third?"))
        .await
        .unwrap();
    assert_eq!(again.routing, "routing");
    assert_eq!(work.task(&admin, task.id).await.unwrap().status, "working");
    let ask = json!({"say":"Which city?","action":"ask"}).to_string();
    assert!(
        advance_replying(&f.pool, &connections, &[&ask])
            .await
            .unwrap()
    );
    let asked = work.task(&admin, task.id).await.unwrap();
    assert_eq!(asked.status, "needs_you");
    assert!(!asked.reading);
    let question = work.room_messages(&admin, task.room_id, 0).await.unwrap();
    assert_eq!(question.last().unwrap().message, "Which city?");

    work.post_room_message(&admin, task.room_id, &message("Lisbon"))
        .await
        .unwrap();
    let garbled = [
        advance_replying(&f.pool, &connections, &["not json"])
            .await
            .unwrap(),
        advance_replying(&f.pool, &connections, &["not json"])
            .await
            .unwrap(),
        advance_replying(&f.pool, &connections, &["not json"])
            .await
            .unwrap(),
    ];
    assert_eq!(garbled, [false, false, true]);
    let told = work.task(&admin, task.id).await.unwrap();
    assert_eq!(told.status, "needs_you");
    assert!(!told.reading);

    let stopped = work.stop_task(&admin, task.id).await.unwrap();
    assert_eq!(stopped.status, "stopped");
    assert!(!advance(&f.pool, &connections).await.unwrap());
}

async fn delivery_is(work: &Work, admin: &Actor, room: Uuid, status: &str) {
    for _ in 0..200 {
        let messages = work.room_messages(admin, room, 0).await.unwrap();
        if messages
            .iter()
            .rev()
            .flat_map(|message| &message.deliveries)
            .next()
            .is_some_and(|delivery| delivery.status == status)
        {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("the delivery never became {status}");
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn an_agent_works_on_several_tasks_and_its_chat_at_once() {
    let f = fixture().await;
    let (auth, work, admin, agent) = native_chat_setup(&f, "Main hello").await;
    let connections = Connections::new(f.pool.clone(), Credentials::new([7; 32]));
    let model = Arc::new(Model::default());
    let replies = |answer: &str| (vec![Step::Reply(json!([text(answer)]))], json!([]));
    let (steps, extracted) = replies("Main answer");
    model.turn(steps, extracted);
    model.turn(vec![Step::Gated(json!([text("First")]))], json!([]));
    let (provider, _provider) = http_server(
        Router::new()
            .route("/responses", axum::routing::post(respond))
            .with_state(model.clone()),
    )
    .await;
    let (origin, _server) = runtime_server(auth).await;
    let _child = spawn_native_text(&origin, &provider);
    for _ in 0..200 {
        let turns = work.history(&admin, agent, 0).await.unwrap();
        if turns.last().is_some_and(|turn| turn.status == "complete") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }

    let start = async |request: &str| {
        let task = work
            .create_task(
                &admin,
                &CreateTask {
                    request_id: Uuid::new_v4(),
                    request: request.into(),
                },
            )
            .await
            .unwrap();
        let plan = json!({"action":"assign","assignments":[{"agent":agent,"brief":request,"items":["Do it"]}]});
        assert!(
            advance_replying(&f.pool, &connections, &[&plan.to_string()])
                .await
                .unwrap()
        );
        task
    };

    // The first task's model call never answers, so its lane stays taken.
    let first = start("First task").await;
    delivery_is(&work, &admin, first.room_id, "running").await;
    tokio::time::timeout(Duration::from_secs(20), model.gated.notified())
        .await
        .expect("the first task reached its model");

    let (steps, extracted) = replies("Second answer");
    model.turn(steps, extracted);
    let second = start("Second task").await;
    delivery_is(&work, &admin, second.room_id, "complete").await;
    let finish = json!({"action":"finish"}).to_string();
    assert!(
        advance_replying(&f.pool, &connections, &[&finish])
            .await
            .unwrap()
    );
    let (steps, extracted) = replies("Chat answer");
    model.turn(steps, extracted);
    let conversation = work.conversation(&admin, AgentId(agent)).await.unwrap();
    work.send(&admin, conversation.id, &message("Still there?"))
        .await
        .unwrap();
    for _ in 0..200 {
        let turns = work.history(&admin, agent, 0).await.unwrap();
        if turns.last().is_some_and(|turn| turn.status == "complete") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let turns = work.history(&admin, agent, 0).await.unwrap();
    assert_eq!(turns.last().unwrap().status, "complete", "chat is not held");

    let name = sqlx::query_scalar!("SELECT name FROM agents WHERE id=$1", agent)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    work.post_room_message(
        &admin,
        first.room_id,
        &message(&format!("@{name} also this")),
    )
    .await
    .unwrap();
    tokio::time::sleep(Duration::from_secs(3)).await;
    let queued = work.room_messages(&admin, first.room_id, 0).await.unwrap();
    let last = queued.last().unwrap().deliveries.first().unwrap();
    assert_eq!(last.status, "queued", "one turn at a time within a task");
    let (steps, extracted) = (vec![Step::Gated(json!([text("Third")]))], json!([]));
    model.turn(steps, extracted);
    let third = start("Third task").await;
    delivery_is(&work, &admin, third.room_id, "running").await;
    let fourth = start("Fourth task").await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    delivery_is(&work, &admin, fourth.room_id, "queued").await;
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn when_the_model_fails_a_task_goes_to_the_least_busy_agent() {
    let f = fixture().await;
    let (_auth, work, admin, _busy) = native_chat_setup(&f, "hello").await;
    let connections = Connections::new(f.pool.clone(), Credentials::new([7; 32]));
    let free = crate::rooms::agent(&f.pool, &admin, "Zed").await;
    let task = work
        .create_task(
            &admin,
            &CreateTask {
                request_id: Uuid::new_v4(),
                request: "Do this".into(),
            },
        )
        .await
        .unwrap();
    for _ in 0..3 {
        advance_replying(&f.pool, &connections, &["not json"])
            .await
            .unwrap();
    }
    let handed = work.task(&admin, task.id).await.unwrap();
    assert_eq!(handed.items[0].agent_id, free);
    let said = work.room_messages(&admin, task.room_id, 0).await.unwrap();
    assert_eq!(
        said.last().unwrap().message,
        "My model gave an answer I could not use, so I handed this straight to Zed."
    );
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn a_refused_reply_is_repaired_without_the_person_and_costs_no_round() {
    let f = fixture().await;
    let (_auth, work, admin, byte) = native_chat_setup(&f, "hello").await;
    let connections = Connections::new(f.pool.clone(), Credentials::new([7; 32]));
    let anvil = crate::rooms::agent(&f.pool, &admin, "Anvil").await;
    let lumen = crate::rooms::agent(&f.pool, &admin, "Lumen").await;
    let task = work
        .create_task(
            &admin,
            &CreateTask {
                request_id: Uuid::new_v4(),
                request: "Ship the site".into(),
            },
        )
        .await
        .unwrap();
    let state = async || {
        sqlx::query_as::<_, (i32, i16, String)>(
            "SELECT rounds, attempts, status FROM tasks WHERE id=$1",
        )
        .bind(task.id)
        .fetch_one(&f.pool)
        .await
        .unwrap()
    };
    let mislabelled = json!({"title":"Site","action":"assign","assignments":[
        {"agent":byte,"brief":"Build it.","items":["Build"]},
        {"agent":anvil,"brief":"Test it.","items":["Test"]},
        {"agent":"a9","brief":"Wrong agent id, ignore","items":["Ignore"]},
    ]})
    .to_string();
    assert!(
        !advance_replying(&f.pool, &connections, &[&mislabelled])
            .await
            .unwrap(),
        "a reply and its repair both mislabelled are refused"
    );
    assert_eq!(state().await, (0, 1, "working".to_owned()));
    let untouched = work.task(&admin, task.id).await.unwrap();
    assert!(untouched.items.is_empty(), "no part of it ran");
    assert!(
        work.room_messages(&admin, task.room_id, 0)
            .await
            .unwrap()
            .iter()
            .all(|message| !message.orchestrator),
        "nobody was told they are on it"
    );

    let draft_then_answer = format!(
        "Draft: {{\"assignments\":[]}}\nFinal:\n{}",
        json!({"title":"Site","action":"assign","assignments":[
            {"agent":byte,"brief":"Build it.","items":["Build"]},
            {"agent":lumen,"brief":"Write the copy.","items":["Copy"]},
        ]})
    );
    assert!(
        advance_replying(&f.pool, &connections, &["not json", &draft_then_answer])
            .await
            .unwrap(),
        "the repair reply advances the task without the person"
    );
    assert_eq!(state().await, (1, 0, "working".to_owned()));
    let planned = work.task(&admin, task.id).await.unwrap();
    let mut agents: Vec<Uuid> = planned.items.iter().map(|item| item.agent_id).collect();
    agents.dedup();
    assert_eq!(agents, [byte, lumen]);
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn tasks_belong_to_their_person_and_reach_only_agents_they_may_use() {
    let f = fixture().await;
    let (_auth, work, admin, agent) = native_chat_setup(&f, "hello").await;
    let identity = Identity::new(f.pool.clone());
    let mut people = Vec::new();
    for login in ["owner", "other"] {
        identity
            .create_account(&admin, login, "member password", false, Uuid::new_v4())
            .await
            .unwrap();
        let session = identity.login(login, "member password").await.unwrap();
        people.push(identity.authenticate(&session.token).await.unwrap());
    }
    let (owner, other) = (&people[0], &people[1]);
    let request = |text: &str| CreateTask {
        request_id: Uuid::new_v4(),
        request: text.into(),
    };

    assert!(matches!(
        work.create_task(owner, &request("Do it")).await,
        Err(IdentityError::Conflict)
    ));
    assert!(matches!(
        work.create_task(&admin, &request("  ")).await,
        Err(IdentityError::InvalidInput)
    ));
    identity
        .grant(
            &admin,
            &GrantRequest {
                request_id: Uuid::new_v4(),
                recipient: Recipient::User { id: owner.id },
                scope: Scope::Conversation { id: agent },
                capability: Capability::ConversationSend,
            },
        )
        .await
        .unwrap();
    let task = work.create_task(owner, &request("Do it")).await.unwrap();

    assert_eq!(work.tasks(owner).await.unwrap().len(), 1);
    // Neither an administrator nor anyone else reads somebody's task.
    assert!(work.tasks(&admin).await.unwrap().is_empty());
    assert!(matches!(
        work.task(&admin, task.id).await,
        Err(IdentityError::NotFound)
    ));
    assert!(work.tasks(other).await.unwrap().is_empty());
    assert!(matches!(
        work.task(other, task.id).await,
        Err(IdentityError::NotFound)
    ));
    assert!(matches!(
        work.stop_task(other, task.id).await,
        Err(IdentityError::NotFound)
    ));
    assert!(matches!(
        work.room_messages(other, task.room_id, 0).await,
        Err(IdentityError::NotFound)
    ));
    assert!(work.room_messages(owner, task.room_id, 0).await.is_ok());
    let name: String = sqlx::query_scalar("SELECT name FROM agents WHERE id=$1")
        .bind(agent)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    let go = message(&format!("@{name} go"));
    assert!(matches!(
        work.post_room_message(&admin, task.room_id, &go).await,
        Err(IdentityError::NotFound)
    ));
    let posted = work
        .post_room_message(owner, task.room_id, &go)
        .await
        .unwrap();
    let delivered = posted.deliveries[0].turn;
    let actor: Uuid = sqlx::query_scalar("SELECT actor_id FROM chat_turns WHERE id=$1")
        .bind(delivered)
        .fetch_one(&f.pool)
        .await
        .unwrap();
    assert_eq!(actor, owner.id);

    for capability in [Capability::ConversationRead, Capability::ConversationSend] {
        identity
            .grant(
                &admin,
                &GrantRequest {
                    request_id: Uuid::new_v4(),
                    recipient: Recipient::User { id: other.id },
                    scope: Scope::Conversation { id: agent },
                    capability,
                },
            )
            .await
            .unwrap();
    }
    let seen = work.situation(other).await.unwrap();
    let busy = seen
        .work
        .iter()
        .find(|item| item.turn == delivered)
        .unwrap();
    assert_eq!(busy.message, "On a task");
    assert!(busy.room.is_none());
    assert!(matches!(
        work.cancel(other, agent, delivered).await,
        Err(IdentityError::NotFound)
    ));
    sqlx::query("UPDATE chat_turns SET status='waiting', error='provider_unavailable' WHERE id=$1")
        .bind(delivered)
        .execute(&f.pool)
        .await
        .unwrap();
    assert!(
        work.activity(other)
            .await
            .unwrap()
            .iter()
            .all(|item| item.turn != Some(delivered)),
        "a stuck task turn is for its owner, not everyone who uses the agent"
    );
    assert_eq!(
        work.activity(owner)
            .await
            .unwrap()
            .iter()
            .find(|item| item.turn == Some(delivered))
            .unwrap()
            .task,
        Some(task.id)
    );
    assert!(work.stop_task(owner, task.id).await.is_ok());

    assert!(work.task_settings(owner).await.is_err());
    let settings = work.task_settings(&admin).await.unwrap();
    assert_eq!((settings.max_agents, settings.max_rounds), (3, 3));
    let change = |revision| TaskSettings {
        provider: None,
        model: None,
        max_agents: 5,
        max_rounds: 2,
        instructions: "Ask before spending.".into(),
        revision,
    };
    let saved = work
        .save_task_settings(&admin, &change(settings.revision))
        .await
        .unwrap();
    assert_eq!(saved.max_agents, 5);
    assert_eq!(saved.revision, settings.revision + 1);
    assert!(matches!(
        work.save_task_settings(&admin, &change(settings.revision))
            .await,
        Err(IdentityError::Conflict)
    ));
    assert!(matches!(
        work.save_task_settings(owner, &change(saved.revision))
            .await,
        Err(IdentityError::Forbidden | IdentityError::NotFound)
    ));
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn work_moved_to_another_agent_starts_by_asking_for_the_earlier_files() {
    let f = fixture().await;
    let (_auth, work, admin, _busy) = native_chat_setup(&f, "hello").await;
    let connections = Connections::new(f.pool.clone(), Credentials::new([7; 32]));
    let prism = crate::rooms::agent(&f.pool, &admin, "Prism").await;
    let pixel = crate::rooms::agent(&f.pool, &admin, "Pixel").await;
    work.create_task(
        &admin,
        &CreateTask {
            request_id: Uuid::new_v4(),
            request: "Build the app".into(),
        },
    )
    .await
    .unwrap();
    let first = json!({"title":"App","action":"assign","assignments":[
        {"agent":prism,"brief":"Write the geometry and its tests.","items":["Write geometry.ts"]},
    ]});
    assert!(
        advance_replying(&f.pool, &connections, &[&first.to_string()])
            .await
            .unwrap()
    );
    sqlx::query("UPDATE chat_turns SET status='cancelled' WHERE conversation_id=$1")
        .bind(prism)
        .execute(&f.pool)
        .await
        .unwrap();
    let second = json!({"action":"assign","assignments":[
        {"agent":pixel,"brief":"Build the frontend on Prism's geometry.","items":["Ask Prism to share geometry.ts and its tests","Build the frontend"]},
    ]});
    assert!(
        advance_replying(&f.pool, &connections, &[&second.to_string()])
            .await
            .unwrap()
    );
    let part: String =
        sqlx::query_scalar("SELECT message FROM chat_turns WHERE conversation_id=$1")
            .bind(pixel)
            .fetch_one(&f.pool)
            .await
            .unwrap();
    assert!(
        part.contains("#2 Ask Prism to share geometry.ts and its tests"),
        "{part}"
    );
    assert!(part.contains("Earlier rounds were done by Prism"), "{part}");
    assert!(
        part.contains("files_share") && part.contains("files_get"),
        "{part}"
    );
}
