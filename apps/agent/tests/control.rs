use axum::{
    Json, Router,
    extract::{
        State, WebSocketUpgrade,
        ws::{Message, WebSocket},
    },
    http::HeaderMap,
    response::Response,
    routing::{get, post},
};
use cubebot_agent::control::{Config, Error, RuntimeClient};
use serde_json::{Value, json};
use std::{
    os::unix::fs::{DirBuilderExt, MetadataExt},
    path::PathBuf,
    sync::Arc,
    time::Duration,
};
use tokio::sync::{Mutex, mpsc};
use uuid::Uuid;

fn issued() -> Value {
    json!({"token":format!("cb_runtime_{}", "a".repeat(64)),"agent":Uuid::from_u128(1),"attempt":Uuid::from_u128(2),"epoch":1,"version":1})
}

#[derive(Clone)]
struct Channel {
    reports: mpsc::UnboundedSender<Value>,
    deliveries: Arc<Mutex<mpsc::UnboundedReceiver<Value>>>,
    provider: Arc<std::sync::Mutex<Vec<Value>>>,
}
struct Fake {
    origin: String,
    reports: mpsc::UnboundedReceiver<Value>,
    deliveries: mpsc::UnboundedSender<Value>,
    provider: Arc<std::sync::Mutex<Vec<Value>>>,
    task: tokio::task::JoinHandle<()>,
}
async fn fake(replies: Vec<Value>) -> Fake {
    let (reports, received) = mpsc::unbounded_channel();
    let (deliveries, scripted) = mpsc::unbounded_channel();
    let provider = Arc::new(std::sync::Mutex::new(replies));
    let router = Router::new()
        .route(
            "/api/runtime/bootstrap",
            post(|Json(body): Json<Value>| async move {
                assert_eq!(body["token"], "projected-token");
                Json(issued())
            }),
        )
        .route("/api/runtime/channel", get(upgrade))
        .route(
            "/api/runtime/provider",
            get(|| async {
                Json(json!({"provider":"chatgpt","api_key":"renewed-key","api_key_expires_at":now() + 3600}))
            }),
        )
        .route("/responses", post(model))
        .route("/messages", post(model))
        .route(
            "/models/{id}",
            get(|| async { Json(json!({"max_input_tokens":1_000_000,"max_tokens":64})) }),
        )
        .route(
            "/api/runtime/skills/coding",
            get(|| async {
                Json(json!({"name":"coding","revision":1,"files":{"SKILL.md":"Change code with care."}}))
            }),
        )
        .with_state(Channel {
            reports,
            deliveries: Arc::new(Mutex::new(scripted)),
            provider: provider.clone(),
        });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    Fake {
        origin,
        reports: received,
        deliveries,
        provider,
        task,
    }
}
async fn upgrade(
    State(channel): State<Channel>,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> Response {
    assert_eq!(
        headers["authorization"],
        format!("Bearer cb_runtime_{}", "a".repeat(64))
    );
    upgrade.on_upgrade(move |socket| relay(channel, socket))
}
async fn relay(channel: Channel, mut socket: WebSocket) {
    let mut scripted = channel.deliveries.lock().await;
    loop {
        tokio::select! {
            incoming = socket.recv() => match incoming {
                Some(Ok(Message::Text(text))) => {
                    let report: Value = serde_json::from_str(&text).unwrap();
                    // Periodic reports arrive on their own clock; the tests follow the work.
                    if !matches!(report["type"].as_str(), Some("vitals" | "sightings")) {
                        channel.reports.send(report).unwrap();
                    }
                }
                _ => return,
            },
            delivery = scripted.recv() => match delivery {
                Some(Value::Null) | None => return,
                Some(delivery) => {
                    socket.send(Message::Text(delivery.to_string().into())).await.unwrap();
                }
            },
        }
    }
}
async fn model(
    State(channel): State<Channel>,
    headers: HeaderMap,
    Json(mut body): Json<Value>,
) -> Response {
    use axum::response::IntoResponse;
    let mut replies = channel.provider.lock().unwrap();
    let reply = replies.remove(0);
    body["_authorization"] = json!(
        headers
            .get("authorization")
            .and_then(|value| value.to_str().ok())
    );
    replies.push(body);
    if let Some(status) = reply["status"].as_u64() {
        let status = axum::http::StatusCode::from_u16(status as u16).unwrap();
        let retry = reply["retry_after"].as_str().unwrap().to_owned();
        return (status, [("retry-after", retry)], "controlled failure").into_response();
    }
    let body: String = reply
        .as_array()
        .unwrap()
        .iter()
        .map(|event| format!("data: {event}\n\n"))
        .collect();
    ([("content-type", "text/event-stream")], body).into_response()
}
fn responses(output: Value, usage: Value) -> Value {
    let mut events: Vec<Value> = output
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["type"] == "message")
        .map(|item| json!({"type":"response.output_text.delta","delta":item["content"][0]["text"]}))
        .collect();
    events.push(json!({"type":"response.completed","response":{"status":"completed","output":output,"usage":usage}}));
    events.into()
}
fn messages(text: &str, input_tokens: u64, output_tokens: u64) -> Value {
    json!([
        {"type":"message_start","message":{"usage":{"input_tokens":input_tokens,"output_tokens":1}}},
        {"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}},
        {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":text}},
        {"type":"content_block_stop","index":0},
        {"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":output_tokens}},
        {"type":"message_stop"}
    ])
}

impl Fake {
    async fn expect(&mut self) -> Value {
        tokio::time::timeout(Duration::from_secs(15), self.reports.recv())
            .await
            .expect("agent report")
            .unwrap()
    }
    fn deliver(&self, delivery: Value) {
        self.deliveries.send(delivery).unwrap();
    }
    async fn event(&mut self, sequence: u64) -> Value {
        let report = self.expect().await;
        assert_eq!(report["type"], "event", "{report}");
        assert_eq!(report["sequence"], sequence, "{report}");
        report["event"].clone()
    }
    fn ack(&self, turn: Uuid, sequences: impl IntoIterator<Item = u64>) {
        for sequence in sequences {
            self.deliver(json!({"type":"ack","turn":turn,"sequence":sequence}));
        }
    }
    async fn drain(&mut self, child: &mut std::process::Child) {
        let request = Uuid::new_v4();
        self.deliver(json!({"type":"drain","request_id":request}));
        assert_eq!(
            self.expect().await,
            json!({"type":"drained","request_id":request})
        );
        self.deliver(json!({"type":"revoked"}));
        assert!(child_exit(child).await.success());
        self.task.abort();
    }
}

fn root() -> PathBuf {
    let root = std::env::temp_dir().join(format!("cubebot-native-{}", Uuid::new_v4()));
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(&root)
        .unwrap();
    std::fs::write(root.join("token"), "projected-token").unwrap();
    std::fs::create_dir(root.join("workspace")).unwrap();
    root
}
fn spawn(origin: &str, root: &std::path::Path) -> std::process::Child {
    let owner = std::fs::metadata(root).unwrap();
    std::process::Command::new(env!("CARGO_BIN_EXE_cubebot-agent"))
        .env("CUBEBOT_ORCHESTRATOR_ORIGIN", origin)
        .env("CUBEBOT_BOOTSTRAP_TOKEN_FILE", root.join("token"))
        .env("CUBEBOT_JOURNAL_DIRECTORY", root)
        .env("CUBEBOT_WORKSPACE_DIRECTORY", root.join("workspace"))
        .env("CUBEBOT_TEST_PROVIDER_ORIGIN", format!("{origin}/"))
        .env("CUBEBOT_TERMINAL_ENABLED", "1")
        .env(
            "CUBEBOT_TOOL_USER",
            format!("{}:{}", owner.uid(), owner.gid()),
        )
        .spawn()
        .unwrap()
}
async fn child_exit(child: &mut std::process::Child) -> std::process::ExitStatus {
    for _ in 0..500 {
        if let Some(status) = child.try_wait().unwrap() {
            return status;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    child.kill().unwrap();
    child.wait().unwrap();
    panic!("native runtime did not exit");
}
fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}
fn turn(id: Uuid, sequence: u64, message: &str) -> Value {
    json!({"type":"turn","turn":id,"sequence":sequence,"message":message,"instructions":"Be brief.",
        "provider":"openai","model":"test-model","api_key":"test-key","context_window":100000,
        "history":[{"message":"Earlier","response":"Before"}],"prior":[]})
}

#[tokio::test]
async fn native_turn_streams_events_and_resends_unacknowledged_ones_after_reconnect() {
    let mut fake = fake(vec![
        responses(
            json!([{"type":"message","content":[{"type":"output_text","text":"Hello back"}]}]),
            json!({"input_tokens":9,"output_tokens":2}),
        ),
        responses(
            json!([{"type":"message","content":[{"type":"output_text","text":"[\"Likes short greetings\"]"}]}]),
            json!({"input_tokens":12,"output_tokens":3}),
        ),
    ])
    .await;
    let root = root();
    let mut child = spawn(&fake.origin, &root);
    assert_eq!(fake.expect().await, json!({"type":"pull"}));
    let id = Uuid::new_v4();
    fake.deliver(turn(id, 3, "Hello"));
    assert_eq!(
        fake.event(3).await,
        json!({"kind":"text_delta","text":"Hello back"})
    );
    assert_eq!(
        fake.event(4).await,
        json!({"kind":"usage","input_tokens":9,"output_tokens":2,"cached_input_tokens":0,"cache_write_tokens":0,"cost_usd":null,"stage":"reply"})
    );
    assert_eq!(
        fake.event(5).await,
        json!({"kind":"usage","input_tokens":12,"output_tokens":3,"cached_input_tokens":0,"cache_write_tokens":0,"cost_usd":null,"stage":"memory"})
    );
    let done = json!({"kind":"done","response":"Hello back",
        "memories":[{"op":"remember","content":"Likes short greetings"}]});
    assert_eq!(fake.event(6).await, done);
    assert_eq!(fake.expect().await, json!({"type":"pull"}));
    let extraction = fake.provider.lock().unwrap()[1].clone();
    let asked = extraction["input"].as_array().unwrap().last().unwrap();
    assert!(
        asked["content"]
            .as_str()
            .unwrap()
            .starts_with("Before this turn ends")
    );
    let request = fake.provider.lock().unwrap()[0].clone();
    let tools: Vec<&Value> = request["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| &tool["name"])
        .collect();
    assert_eq!(tools[..3], ["search_memory", "remember", "forget"]);
    assert_eq!(request["model"], "test-model");
    assert_eq!(request["stream"], true);
    assert!(request.get("max_output_tokens").is_none());
    let system = request["input"][0]["content"].as_str().unwrap();
    assert!(system.starts_with("You are an autonomous agent") && system.ends_with("\n\nBe brief."));
    assert_eq!(
        request["input"].as_array().unwrap()[1..],
        json!([{"role":"user","content":"Earlier"},
            {"role":"assistant","content":"Before"},{"role":"user","content":"Hello"}])
        .as_array()
        .unwrap()[..]
    );
    fake.ack(id, [3]);
    fake.deliver(Value::Null);
    fake.event(4).await;
    fake.event(5).await;
    assert_eq!(fake.event(6).await, done);
    assert_eq!(fake.expect().await, json!({"type":"pull"}));
    fake.ack(id, [4, 5, 6]);
    fake.drain(&mut child).await;
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn a_silent_channel_is_replaced_by_a_new_connection() {
    let mut fake = fake(Vec::new()).await;
    let root = root();
    let mut child = spawn(&fake.origin, &root);
    assert_eq!(fake.expect().await, json!({"type":"pull"}));
    // The fake switchboard never pings, so the agent hears nothing and reconnects.
    let again = tokio::time::timeout(Duration::from_secs(25), fake.reports.recv())
        .await
        .expect("reconnect after silence");
    assert_eq!(again, Some(json!({"type":"pull"})));
    fake.drain(&mut child).await;
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn crash_recovery_reports_unfinished_tool_effects_once_and_cancel_stops_parallel_calls() {
    let root = root();
    let earlier = Uuid::new_v4();
    let call = Uuid::new_v4();
    let mut journal = cubebot_agent::journal::Journal::open(&root.join("tools")).unwrap();
    journal
        .append(
            json!({"turn":earlier,"sequence":7,"event":{"kind":"tool_call","id":call,"name":"bash","input":{"command":"touch effect"}}})
                .to_string()
                .as_bytes(),
        )
        .unwrap();
    drop(journal);
    let mut fake = fake(vec![responses(
        json!([{"type":"function_call","name":"bash","call_id":"c1","arguments":"{\"command\":\"sleep 30\"}"},
            {"type":"function_call","name":"edit_file","call_id":"c2","arguments":"{\"path\":\"notes.txt\",\"old_string\":\"world\",\"new_string\":\"there\",\"replace_all\":false}"}]),
        json!({"input_tokens":9,"output_tokens":2}),
    )])
    .await;
    std::fs::write(root.join("workspace/notes.txt"), "hello world").unwrap();
    let mut child = spawn(&fake.origin, &root);
    assert_eq!(fake.event(7).await["kind"], "tool_call");
    assert_eq!(
        fake.event(8).await,
        json!({"kind":"tool_result","id":call,"outcome":{"status":"uncertain"}})
    );
    assert_eq!(fake.expect().await, json!({"type":"pull"}));
    fake.ack(earlier, [7, 8]);

    let id = Uuid::new_v4();
    fake.deliver(turn(id, 1, "Wait"));
    assert_eq!(fake.event(1).await["kind"], "usage");
    let started = fake.event(2).await;
    assert_eq!(started["kind"], "tool_call");
    assert_eq!(started["input"], json!({"command":"sleep 30"}));
    let edit = fake.event(3).await;
    assert_eq!(edit["name"], "edit_file");
    let edited = fake.event(4).await;
    assert_eq!(edited["id"], edit["id"]);
    assert_eq!(edited["outcome"]["code"], 0, "{edited}");
    assert_eq!(
        std::fs::read_to_string(root.join("workspace/notes.txt")).unwrap(),
        "hello there"
    );
    fake.deliver(json!({"type":"cancel","turn":id}));
    let stopped = fake.event(5).await;
    assert_eq!(stopped["id"], started["id"]);
    assert_eq!(stopped["outcome"]["status"], "stopped");
    assert_eq!(stopped["outcome"]["reason"], "cancelled");
    assert_eq!(
        fake.event(6).await,
        json!({"kind":"error","code":"cancelled"})
    );
    assert_eq!(fake.expect().await, json!({"type":"pull"}));
    fake.ack(id, 1..=6);
    fake.drain(&mut child).await;
    let journal = cubebot_agent::journal::Journal::open(&root.join("tools")).unwrap();
    assert!(journal.pending().is_empty());
    drop(journal);
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn a_malformed_call_answers_the_model_while_the_other_calls_run() {
    let mut fake = fake(vec![
        responses(
            json!([{"type":"function_call","name":"nope","call_id":"c1","arguments":"{}"},
                {"type":"function_call","name":"bash","call_id":"c2","arguments":"{\"command\":\"printf hi\"}"},
                {"type":"function_call","name":"bash","call_id":"c3","arguments":"not json"}]),
            json!({"input_tokens":9,"output_tokens":2}),
        ),
        responses(
            json!([{"type":"message","content":[{"type":"output_text","text":"Fixed"}]}]),
            json!({"input_tokens":20,"output_tokens":1}),
        ),
        responses(
            json!([{"type":"message","content":[{"type":"output_text","text":"DONE"}]}]),
            json!({"input_tokens":22,"output_tokens":1}),
        ),
        responses(
            json!([{"type":"message","content":[{"type":"output_text","text":"[]"}]}]),
            json!({"input_tokens":25,"output_tokens":1}),
        ),
    ])
    .await;
    let root = root();
    let mut child = spawn(&fake.origin, &root);
    assert_eq!(fake.expect().await, json!({"type":"pull"}));
    let id = Uuid::new_v4();
    fake.deliver(turn(id, 1, "Go"));
    assert_eq!(fake.event(1).await["kind"], "usage");
    let unknown = fake.event(2).await;
    assert_eq!(
        (&unknown["name"], &unknown["input"]),
        (&json!("nope"), &json!({}))
    );
    let ran = fake.event(3).await;
    let garbled = fake.event(4).await;
    assert_eq!(garbled["input"], "not json");
    let mut results = [
        fake.event(5).await,
        fake.event(6).await,
        fake.event(7).await,
    ];
    let order = |result: &Value| {
        [&unknown, &ran, &garbled]
            .iter()
            .position(|call| call["id"] == result["id"])
    };
    results.sort_by_key(order);
    assert_eq!(
        results[0]["outcome"],
        json!({"status":"exited","code":null,"output":"The call was not run: no tool has this name."})
    );
    assert_eq!(results[1]["outcome"]["code"], 0);
    assert_eq!(
        results[2]["outcome"]["output"],
        "The call was not run: arguments are not valid JSON: expected ident at line 1 column 2."
    );
    assert_eq!(fake.event(8).await["kind"], "text_delta");
    assert_eq!(fake.event(9).await["stage"], "reply");
    assert_eq!(
        fake.event(10).await,
        json!({"kind":"review","outcome":"asked"})
    );
    assert_eq!(fake.event(11).await["stage"], "review");
    assert_eq!(
        fake.event(12).await,
        json!({"kind":"review","outcome":"complete"})
    );
    assert_eq!(fake.event(13).await["stage"], "memory");
    assert_eq!(
        fake.event(14).await,
        json!({"kind":"done","response":"Fixed"}),
        "a review that finds nothing missing keeps the answer"
    );
    assert_eq!(fake.expect().await, json!({"type":"pull"}));
    let review = fake.provider.lock().unwrap()[2]["input"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()["content"]
        .clone();
    assert!(
        review
            .as_str()
            .unwrap()
            .starts_with("Before you finish, review")
    );
    let request = fake.provider.lock().unwrap()[1].clone();
    let outputs: Vec<&Value> = request["input"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["type"] == "function_call_output")
        .collect();
    let ids: Vec<&Value> = outputs.iter().map(|output| &output["call_id"]).collect();
    assert_eq!(ids, [&json!("c1"), &json!("c2"), &json!("c3")]);
    assert!(
        outputs[0]["output"]
            .as_str()
            .unwrap()
            .contains("no tool has this name")
    );
    fake.ack(id, 1..=12);
    fake.drain(&mut child).await;
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn a_routine_command_runs_before_the_model_and_alone_needs_no_model() {
    let answer = responses(
        json!([{"type":"message","content":[{"type":"output_text","text":"Seen"}]}]),
        json!({"input_tokens":9,"output_tokens":1}),
    );
    let mut fake = fake(vec![
        answer.clone(),
        responses(
            json!([{"type":"message","content":[{"type":"output_text","text":"[]"}]}]),
            json!({"input_tokens":9,"output_tokens":1}),
        ),
    ])
    .await;
    let root = root();
    let mut child = spawn(&fake.origin, &root);
    assert_eq!(fake.expect().await, json!({"type":"pull"}));
    let only = Uuid::new_v4();
    let mut delivery = turn(only, 1, "Routine disk (schedule) runs its command");
    delivery["command"] = json!("printf routine-ran");
    delivery["command_only"] = json!(true);
    delivery["provider"] = json!("anthropic");
    delivery["model"] = json!("");
    delivery["api_key"] = json!("");
    fake.deliver(delivery);
    let call = fake.event(1).await;
    assert_eq!(
        (&call["kind"], &call["name"], &call["input"]),
        (
            &json!("tool_call"),
            &json!("bash"),
            &json!({"command":"printf routine-ran"})
        )
    );
    assert_eq!(fake.event(2).await["outcome"]["code"], 0);
    let done = fake.event(3).await;
    let response = done["response"].as_str().unwrap();
    assert!(
        response.starts_with("Exit status 0.\n\nroutine-ran"),
        "{done}"
    );
    assert_eq!(fake.expect().await, json!({"type":"pull"}));
    fake.ack(only, 1..=3);
    assert_eq!(
        fake.provider.lock().unwrap()[0],
        answer,
        "no provider request"
    );

    let prompted = Uuid::new_v4();
    let mut delivery = turn(prompted, 1, "Routine disk (person):\n\nSummarize");
    delivery["command"] = json!("printf prompted-ran");
    fake.deliver(delivery);
    assert_eq!(fake.event(1).await["kind"], "tool_call");
    assert_eq!(fake.event(2).await["kind"], "tool_result");
    assert_eq!(fake.event(3).await["kind"], "text_delta");
    assert_eq!(fake.event(4).await["kind"], "usage");
    assert_eq!(fake.event(5).await["kind"], "usage");
    assert_eq!(fake.event(6).await["response"], "Seen");
    assert_eq!(fake.expect().await, json!({"type":"pull"}));
    let request = fake.provider.lock().unwrap()[0].clone();
    let input = request["input"].as_array().unwrap();
    let text = |item: &Value| item["content"].as_str().unwrap().to_owned();
    let (asked, ran) = (text(&input[input.len() - 2]), text(&input[input.len() - 1]));
    assert_eq!(
        asked, "Routine disk (person):\n\nSummarize",
        "the message stays as the next turn's history repeats it"
    );
    assert!(
        ran.starts_with("The routine's command already ran") && ran.contains("prompted-ran"),
        "{ran}"
    );
    fake.ack(prompted, 1..=6);
    fake.drain(&mut child).await;
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn anthropic_turn_discovers_limits_retries_a_rate_limit_and_compacts_at_eighty_percent() {
    let mut fake = fake(vec![
        json!({"status":429,"retry_after":"0"}),
        messages("Hello back", 799_990, 20),
        messages("[]", 800_010, 2),
        messages("The gist", 800_000, 5),
    ])
    .await;
    let root = root();
    let mut child = spawn(&fake.origin, &root);
    assert_eq!(fake.expect().await, json!({"type":"pull"}));
    let id = Uuid::new_v4();
    let mut work = turn(id, 1, "Hello");
    work["provider"] = json!("anthropic");
    work["context_window"] = Value::Null;
    fake.deliver(work);
    assert_eq!(
        fake.event(1).await,
        json!({"kind":"text_delta","text":"Hello back"})
    );
    assert_eq!(
        fake.event(2).await,
        json!({"kind":"usage","input_tokens":799_990,"output_tokens":20,"cached_input_tokens":0,"cache_write_tokens":0,"cost_usd":null,"stage":"reply"})
    );
    assert_eq!(fake.event(3).await["stage"], "memory");
    assert_eq!(fake.event(4).await["stage"], "summary");
    assert_eq!(
        fake.event(5).await,
        json!({"kind":"summary","text":"The gist"})
    );
    assert_eq!(
        fake.event(6).await,
        json!({"kind":"done","response":"Hello back"})
    );
    assert_eq!(fake.expect().await, json!({"type":"pull"}));
    let requests = fake.provider.lock().unwrap().clone();
    assert_eq!(requests[0], requests[1]);
    assert_eq!(requests[0]["model"], "test-model");
    assert_eq!(requests[0]["max_tokens"], 64);
    assert_eq!(requests[0]["tool_choice"]["type"], "auto");
    assert_eq!(requests[2]["tool_choice"], json!({"type":"none"}));
    let summary = &requests[3];
    assert_eq!(summary["model"], "test-model");
    assert_eq!(summary["tool_choice"], json!({"type":"none"}));
    let sent = summary["messages"].as_array().unwrap();
    assert_eq!(
        sent[sent.len() - 2]["content"],
        json!([{"type":"text","text":"Hello back"}])
    );
    assert!(
        sent.last().unwrap()["content"]
            .as_str()
            .unwrap()
            .starts_with("Write a structured summary")
    );
    fake.ack(id, 1..=6);
    fake.drain(&mut child).await;
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn a_dropped_stream_is_retried_and_a_cut_off_reply_goes_on_where_it_stopped() {
    let mut dropped = messages("Hel", 10, 1);
    dropped.as_array_mut().unwrap().truncate(3);
    // 799,990 in and 64 out pass 80% of the 1M-token window, so the cut-off is summarized
    // before the model goes on, and the cut-off text stays as the recent step.
    let mut cut = messages("Hello", 799_990, 64);
    cut[4]["delta"]["stop_reason"] = json!("max_tokens");
    let mut fake = fake(vec![
        dropped,
        cut,
        messages("The gist", 30, 5),
        messages(" back", 20, 2),
        messages("[]", 30, 2),
    ])
    .await;
    let root = root();
    let mut child = spawn(&fake.origin, &root);
    assert_eq!(fake.expect().await, json!({"type":"pull"}));
    let id = Uuid::new_v4();
    let mut work = turn(id, 1, "Hello");
    work["provider"] = json!("anthropic");
    work["context_window"] = Value::Null;
    fake.deliver(work);
    let texts: Vec<Value> = ["Hel", "\n\n", "Hello"]
        .iter()
        .map(|text| json!({"kind":"text_delta","text":text}))
        .collect();
    for (sequence, text) in (1..).zip(&texts) {
        assert_eq!(&fake.event(sequence).await, text);
    }
    assert_eq!(fake.event(4).await["stage"], "reply");
    assert_eq!(fake.event(5).await["stage"], "summary");
    assert_eq!(fake.event(6).await["kind"], "summary");
    assert_eq!(fake.event(7).await["text"], " back");
    assert_eq!(fake.event(8).await["stage"], "reply");
    assert_eq!(fake.event(9).await["stage"], "memory");
    assert_eq!(
        fake.event(10).await,
        json!({"kind":"done","response":"Hello back"})
    );
    assert_eq!(fake.expect().await, json!({"type":"pull"}));
    let requests = fake.provider.lock().unwrap().clone();
    assert_eq!(requests[0]["messages"], requests[1]["messages"]);
    let sent = requests[3]["messages"].as_array().unwrap();
    assert_eq!(
        sent[sent.len() - 2],
        json!({"role":"assistant","content":"Hello"})
    );
    let asked = sent.last().unwrap()["content"].as_str().unwrap();
    assert!(asked.starts_with("Your last response reached the output token limit"));
    fake.ack(id, 1..=10);
    fake.drain(&mut child).await;
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn rejects_nonconfidential_remote_origins_and_access_bearing_urls() {
    for origin in [
        "http://example.test",
        "https://user:password@example.test",
        "https://example.test/path",
        "https://example.test?token=secret",
        "https://example.test/#fragment",
    ] {
        assert!(Config::new(origin, "/token".into()).is_err());
    }
    assert!(Config::new("https://example.test", "/token".into()).is_ok());
    assert!(Config::new("http://127.0.0.1:1234", "/token".into()).is_ok());
}

#[derive(Clone, Copy)]
enum BadReply {
    Oversized,
    Redirect,
}
async fn bad_bootstrap(State(reply): State<BadReply>) -> axum::response::Response {
    use axum::response::IntoResponse;
    match reply {
        BadReply::Oversized => "x".repeat(20 * 1024 + 1).into_response(),
        BadReply::Redirect => (
            axum::http::StatusCode::TEMPORARY_REDIRECT,
            [("location", "/leak")],
        )
            .into_response(),
    }
}
#[tokio::test]
async fn bootstrap_rejects_oversized_and_redirected_responses() {
    for case in [BadReply::Oversized, BadReply::Redirect] {
        let router = Router::new()
            .route("/api/runtime/bootstrap", post(bad_bootstrap))
            .route("/leak", axum::routing::any(|| async { Json(issued()) }))
            .with_state(case);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let task = tokio::spawn(async move {
            axum::serve(listener, router).await.unwrap();
        });
        let path = std::env::temp_dir().join(format!("cubebot-bad-control-{}", Uuid::new_v4()));
        std::fs::write(&path, "projected").unwrap();
        let mut client = RuntimeClient::new(Config::new(&origin, path.clone()).unwrap()).unwrap();
        let result = client.bootstrap().await;
        assert!(matches!(
            (case, result),
            (BadReply::Oversized, Err(Error::Protocol(_)))
                | (BadReply::Redirect, Err(Error::Unavailable(_)))
        ));
        assert!(matches!(client.connect().await, Err(Error::Credential(_))));
        task.abort();
        std::fs::remove_file(path).unwrap();
    }
}

#[tokio::test]
async fn a_chatgpt_turn_takes_the_renewed_token_before_its_own_lapses() {
    let mut fake = fake(vec![
        responses(
            json!([{"type":"message","content":[{"type":"output_text","text":"Hi"}]}]),
            json!({"input_tokens":9,"output_tokens":2}),
        ),
        responses(
            json!([{"type":"message","content":[{"type":"output_text","text":"[]"}]}]),
            json!({"input_tokens":9,"output_tokens":2}),
        ),
    ])
    .await;
    let root = root();
    let mut child = spawn(&fake.origin, &root);
    assert_eq!(fake.expect().await, json!({"type":"pull"}));
    let id = Uuid::new_v4();
    let mut delivery = turn(id, 1, "Hello");
    delivery["provider"] = json!("chatgpt");
    delivery["api_key"] = json!("expiring-key");
    delivery["api_key_expires_at"] = json!(now() + 60);
    fake.deliver(delivery);
    assert_eq!(
        fake.event(1).await,
        json!({"kind":"text_delta","text":"Hi"})
    );
    fake.event(2).await;
    fake.event(3).await;
    assert_eq!(fake.event(4).await["kind"], "done");
    let request = fake.provider.lock().unwrap()[0].clone();
    assert_eq!(request["_authorization"], "Bearer renewed-key");
    assert!(
        request["instructions"]
            .as_str()
            .unwrap()
            .ends_with("Be brief.")
    );
    assert_eq!(
        request["input"][0],
        json!({"role":"user","content":"Earlier"})
    );
    assert_eq!(
        (request["store"].as_bool(), request["stream"].as_bool()),
        (Some(false), Some(true))
    );
    fake.ack(id, [1, 2, 3, 4]);
    assert_eq!(fake.expect().await, json!({"type":"pull"}));
    fake.drain(&mut child).await;
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn a_review_that_finds_work_left_keeps_working_and_its_reply_stands_alone() {
    let mut fake = fake(vec![
        responses(
            json!([{"type":"function_call","name":"bash","call_id":"c1","arguments":"{\"command\":\"printf draft\"}"}]),
            json!({"input_tokens":9,"output_tokens":2}),
        ),
        responses(
            json!([{"type":"message","content":[{"type":"output_text","text":"Drafted. Want me to save it?"}]}]),
            json!({"input_tokens":20,"output_tokens":3}),
        ),
        responses(
            json!([{"type":"function_call","name":"bash","call_id":"c2","arguments":"{\"command\":\"printf draft > notes.txt\"}"}]),
            json!({"input_tokens":30,"output_tokens":2}),
        ),
        responses(
            json!([{"type":"message","content":[{"type":"output_text","text":"Drafted and saved it to notes.txt."}]}]),
            json!({"input_tokens":40,"output_tokens":4}),
        ),
        responses(
            json!([{"type":"message","content":[{"type":"output_text","text":"[]"}]}]),
            json!({"input_tokens":45,"output_tokens":1}),
        ),
    ])
    .await;
    let root = root();
    let mut child = spawn(&fake.origin, &root);
    assert_eq!(fake.expect().await, json!({"type":"pull"}));
    let id = Uuid::new_v4();
    fake.deliver(turn(id, 1, "Draft the notes"));
    let mut sequence = 1;
    let done = loop {
        let event = fake.event(sequence).await;
        if event["kind"] == "done" {
            break event;
        }
        sequence += 1;
    };
    assert_eq!(done["response"], "Drafted and saved it to notes.txt.");
    assert_eq!(
        std::fs::read_to_string(root.join("workspace/notes.txt")).unwrap(),
        "draft"
    );
    assert_eq!(fake.provider.lock().unwrap().len(), 5);
    assert_eq!(fake.expect().await, json!({"type":"pull"}));
    fake.ack(id, 1..=sequence);
    fake.drain(&mut child).await;
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn a_review_answered_with_tools_and_then_done_keeps_the_report() {
    let mut fake = fake(vec![
        responses(
            json!([{"type":"function_call","name":"bash","call_id":"c1","arguments":"{\"command\":\"printf draft\"}"}]),
            json!({"input_tokens":9,"output_tokens":2}),
        ),
        responses(
            json!([{"type":"message","content":[{"type":"output_text","text":"Report: the draft reads well."}]}]),
            json!({"input_tokens":20,"output_tokens":3}),
        ),
        responses(
            json!([{"type":"function_call","name":"bash","call_id":"c2","arguments":"{\"command\":\"printf again\"}"}]),
            json!({"input_tokens":30,"output_tokens":2}),
        ),
        responses(
            json!([{"type":"message","content":[{"type":"output_text","text":"DONE"}]}]),
            json!({"input_tokens":40,"output_tokens":1}),
        ),
        responses(
            json!([{"type":"message","content":[{"type":"output_text","text":"[]"}]}]),
            json!({"input_tokens":45,"output_tokens":1}),
        ),
    ])
    .await;
    let root = root();
    let mut child = spawn(&fake.origin, &root);
    assert_eq!(fake.expect().await, json!({"type":"pull"}));
    let id = Uuid::new_v4();
    fake.deliver(turn(id, 1, "Review the draft"));
    let mut sequence = 1;
    let done = loop {
        let event = fake.event(sequence).await;
        if event["kind"] == "done" {
            break event;
        }
        sequence += 1;
    };
    assert_eq!(done["response"], "Report: the draft reads well.");
    assert_eq!(fake.expect().await, json!({"type":"pull"}));
    fake.ack(id, 1..=sequence);
    fake.drain(&mut child).await;
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn changed_code_is_sent_back_until_a_marked_check_passes_and_its_review_is_scoped() {
    let call = |id: &str, name: &str, arguments: Value| {
        responses(
            json!([{"type":"function_call","name":name,"call_id":id,"arguments":arguments.to_string()}]),
            json!({"input_tokens":9,"output_tokens":2}),
        )
    };
    let say = |text: &str| {
        responses(
            json!([{"type":"message","content":[{"type":"output_text","text":text}]}]),
            json!({"input_tokens":20,"output_tokens":3}),
        )
    };
    let mut fake = fake(vec![
        call(
            "c1",
            "write_file",
            json!({"path":"app.sh","content":"printf ok"}),
        ),
        say("Done."),
        call(
            "c2",
            "bash",
            json!({"command":"bash app.sh","timeout":null,"verify":true}),
        ),
        say("Wrote app.sh; it prints ok."),
        say("DONE"),
        say("[]"),
    ])
    .await;
    let root = root();
    let mut child = spawn(&fake.origin, &root);
    assert_eq!(fake.expect().await, json!({"type":"pull"}));
    let id = Uuid::new_v4();
    fake.deliver(turn(id, 1, "Write app.sh"));
    let mut reviews = Vec::new();
    let mut sequence = 1;
    let done = loop {
        let event = fake.event(sequence).await;
        if event["kind"] == "review" {
            reviews.push(event["outcome"].clone());
        }
        if event["kind"] == "done" {
            break event;
        }
        sequence += 1;
    };
    assert_eq!(reviews, ["unverified", "asked", "complete"]);
    assert_eq!(done["response"], "Wrote app.sh; it prints ok.");
    let last_input = |index: usize| {
        fake.provider.lock().unwrap()[index]["input"]
            .as_array()
            .unwrap()
            .last()
            .unwrap()["content"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    assert!(last_input(2).starts_with("You changed code in this turn"));
    assert!(last_input(4).starts_with("Before you finish, review your change for correctness"));
    assert_eq!(fake.expect().await, json!({"type":"pull"}));
    fake.ack(id, 1..=sequence);
    fake.drain(&mut child).await;
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn coding_state_reaches_the_model_and_the_attached_skill_survives_compaction() {
    let call = |id: &str, name: &str, arguments: Value, input_tokens: u64| {
        responses(
            json!([{"type":"function_call","name":name,"call_id":id,"arguments":arguments.to_string()}]),
            json!({"input_tokens":input_tokens,"output_tokens":2}),
        )
    };
    let say = |text: &str| {
        responses(
            json!([{"type":"message","content":[{"type":"output_text","text":text}]}]),
            json!({"input_tokens":20,"output_tokens":3}),
        )
    };
    let mut fake = fake(vec![
        call(
            "c1",
            "write_file",
            json!({"path":"proj/app.sh","content":"printf ok"}),
            900_000,
        ),
        say("the gist"),
        call(
            "c2",
            "bash",
            json!({"command":"bash proj/app.sh","timeout":null,"verify":true}),
            9,
        ),
        say("Wrote proj/app.sh."),
        say("DONE"),
        say("[]"),
    ])
    .await;
    let root = root();
    std::fs::create_dir(root.join("workspace/proj")).unwrap();
    std::fs::write(root.join("workspace/proj/AGENTS.md"), "Test with bats.").unwrap();
    let mut child = spawn(&fake.origin, &root);
    assert_eq!(fake.expect().await, json!({"type":"pull"}));
    let id = Uuid::new_v4();
    let mut delivered = turn(id, 1, "Now fix the script");
    delivered["context_window"] = json!(1_000_000);
    delivered["worked"] = json!({"edited":["proj/old.sh"],"verify":"bats test",
        "plan":[{"content":"Fix the script","status":"in_progress"}]});
    fake.deliver(delivered);
    let mut loaded = Vec::new();
    let mut sequence = 1;
    loop {
        let event = fake.event(sequence).await;
        if event["kind"] == "tool_call" {
            loaded.push(event["name"].clone());
        }
        if event["kind"] == "done" {
            assert_eq!(event["response"], "Wrote proj/app.sh.");
            break;
        }
        sequence += 1;
    }
    assert_eq!(loaded, ["write_file", "load_skill", "bash"]);
    let input = |index: usize| fake.provider.lock().unwrap()[index]["input"].to_string();
    let first = input(0);
    for part in [
        "Files you changed, most recent first: proj/old.sh",
        "The last check that passed: bats test",
        "[>] Fix the script",
        "Test with bats.",
    ] {
        assert!(first.contains(part), "{part} missing from {first}");
    }
    let compacted = input(2);
    for part in [
        "the gist",
        "proj/app.sh, proj/old.sh",
        "Test with bats.",
        "Skills you loaded earlier in this turn",
        "Change code with care.",
    ] {
        assert!(compacted.contains(part), "{part} missing from {compacted}");
    }
    assert_eq!(fake.expect().await, json!({"type":"pull"}));
    fake.ack(id, 1..=sequence);
    fake.drain(&mut child).await;
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn old_tool_output_is_cleared_before_the_call_that_would_carry_it() {
    let command =
        json!({"command":"head -c 12000 /dev/zero | tr '\\0' y","timeout":null,"verify":false});
    let mut replies: Vec<Value> = (0..13)
        .map(|index| {
            responses(
                json!([{"type":"function_call","name":"bash","call_id":format!("c{index}"),"arguments":command.to_string()}]),
                json!({"input_tokens":60_000,"output_tokens":2}),
            )
        })
        .collect();
    for text in ["Done.", "DONE", "[]"] {
        replies.push(responses(
            json!([{"type":"message","content":[{"type":"output_text","text":text}]}]),
            json!({"input_tokens":60_000,"output_tokens":2}),
        ));
    }
    let mut fake = fake(replies).await;
    let root = root();
    let mut child = spawn(&fake.origin, &root);
    assert_eq!(fake.expect().await, json!({"type":"pull"}));
    let id = Uuid::new_v4();
    fake.deliver(turn(id, 1, "Print a lot"));
    let mut sequence = 1;
    while fake.event(sequence).await["kind"] != "done" {
        sequence += 1;
    }
    // Past half the 100k window, the 10 most recent steps stay and 3 older ones free ~12k tokens.
    let cleared = |index: usize| -> Vec<bool> {
        fake.provider.lock().unwrap()[index]["input"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|item| item["type"] == "function_call_output")
            .map(|item| {
                item["output"]
                    .as_str()
                    .unwrap()
                    .contains("was cleared to save context")
            })
            .collect()
    };
    assert!(
        !cleared(12).contains(&true),
        "two old steps are not worth a cache rewrite"
    );
    let mut expected = vec![true; 3];
    expected.extend([false; 10]);
    assert_eq!(cleared(13), expected);
    assert_eq!(fake.expect().await, json!({"type":"pull"}));
    fake.ack(id, 1..=sequence);
    fake.drain(&mut child).await;
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn a_provider_without_deferral_gets_rare_tools_only_after_find_tools() {
    let search = json!({"query":"schedule a routine"});
    let mut replies = vec![responses(
        json!([{"type":"function_call","name":"find_tools","call_id":"c1","arguments":search.to_string()}]),
        json!({"input_tokens":10,"output_tokens":2}),
    )];
    for text in ["Done.", "DONE", "[]"] {
        replies.push(responses(
            json!([{"type":"message","content":[{"type":"output_text","text":text}]}]),
            json!({"input_tokens":10,"output_tokens":2}),
        ));
    }
    let mut fake = fake(replies).await;
    let root = root();
    let mut child = spawn(&fake.origin, &root);
    assert_eq!(fake.expect().await, json!({"type":"pull"}));
    let id = Uuid::new_v4();
    fake.deliver(turn(id, 1, "Remind me daily"));
    let mut sequence = 1;
    while fake.event(sequence).await["kind"] != "done" {
        sequence += 1;
    }
    let names = |index: usize| -> Vec<String> {
        fake.provider.lock().unwrap()[index]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|tool| tool["name"].as_str().unwrap().to_owned())
            .collect()
    };
    let first = names(0);
    assert!(first.iter().any(|name| name == "find_tools"));
    assert!(first.iter().any(|name| name == "remember"));
    assert!(!first.iter().any(|name| name.starts_with("routine_")));
    assert!(names(1).iter().any(|name| name == "routine_create"));
    let system = fake.provider.lock().unwrap()[0]["input"][0]["content"].clone();
    assert!(
        system
            .as_str()
            .unwrap()
            .contains("load on demand: call find_tools")
    );
    assert_eq!(fake.expect().await, json!({"type":"pull"}));
    fake.ack(id, 1..=sequence);
    fake.drain(&mut child).await;
    std::fs::remove_dir_all(root).unwrap();
}
