//! Answers shaped like Ollama's OpenAI-compatible API (`/v1/models`, streamed `/v1/chat/completions`).
use axum::{
    Json, Router,
    http::HeaderMap,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use cubebot_providers::{Compatible, Error, Event, Message, Provider, Request, Tool};
use futures_util::StreamExt;
use serde_json::{Value, json};

async fn serve(router: Router) -> (String, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (origin, task)
}

fn sse(chunks: &[Value]) -> Response {
    let mut text = String::new();
    for chunk in chunks {
        text.push_str(&format!("data: {chunk}\n\n"));
    }
    text.push_str("data: [DONE]\n\n");
    ([("content-type", "text/event-stream")], text).into_response()
}

fn request<'a>(key: &'a str, messages: &'a [Message], tools: &'a [Tool]) -> Request<'a> {
    Request {
        model: "qwen3:8b",
        key,
        system: "Be brief.",
        messages,
        tools,
        tools_disabled: false,
        effort: None,
        max_output_tokens: None,
        anchor: None,
    }
}

#[tokio::test]
async fn a_keyless_server_lists_its_models_under_v1() {
    let router = Router::new().route(
        "/v1/models",
        get(|headers: HeaderMap| async move {
            assert!(headers.get("authorization").is_none());
            Json(json!({"object":"list","data":[
                {"id":"qwen3:8b","object":"model","created":1764500000,"owned_by":"library"},
                {"id":"Qwen/Qwen3-32B","object":"model","created":1764500000,"owned_by":"vllm","max_model_len":32768}
            ]}))
        }),
    );
    let (origin, task) = serve(router).await;
    let credential = json!({"url": origin}).to_string();
    let models = Compatible::new()
        .unwrap()
        .models(&credential)
        .await
        .unwrap();
    assert_eq!(models[0].id, "qwen3:8b");
    assert_eq!(models[0].context_window, None);
    assert_eq!(models[1].context_window, Some(32768));
    task.abort();
}

#[tokio::test]
async fn ollama_with_nothing_pulled_lists_no_models() {
    let router = Router::new().route(
        "/v1/models",
        get(|| async { Json(json!({"object":"list","data":null})) }),
    );
    let (origin, task) = serve(router).await;
    let credential = json!({"url": origin}).to_string();
    let models = Compatible::new()
        .unwrap()
        .models(&credential)
        .await
        .unwrap();
    assert!(models.is_empty());
    task.abort();
}

#[tokio::test]
async fn a_tool_call_streams_back_with_the_key_as_bearer() {
    let router = Router::new().route(
        "/llm/v1/chat/completions",
        post(|headers: HeaderMap, Json(body): Json<Value>| async move {
            assert_eq!(headers["authorization"], "Bearer sk-local");
            assert_eq!(body["model"], "qwen3:8b");
            assert_eq!(body["stream_options"]["include_usage"], true);
            assert_eq!(body["tools"][0]["function"]["name"], "read");
            // Ollama sends a whole tool call in one chunk.
            sse(&[
                json!({"choices":[{"index":0,"delta":{"role":"assistant","content":"Reading."},"finish_reason":null}]}),
                json!({"choices":[{"index":0,"delta":{"role":"assistant","content":"","tool_calls":[{"id":"call_1","index":0,"type":"function","function":{"name":"read","arguments":"{\"path\":\"a\"}"}}]},"finish_reason":null}]}),
                json!({"choices":[{"index":0,"delta":{"role":"assistant","content":""},"finish_reason":"tool_calls"}]}),
                json!({"choices":[],"usage":{"prompt_tokens":40,"completion_tokens":12,"total_tokens":52}}),
            ])
        }),
    );
    let (origin, task) = serve(router).await;
    let credential = json!({"url": format!("{origin}/llm/v1"), "key": "sk-local"}).to_string();
    let tools = [Tool::strict("read", "d", json!({"path":{"type":"string"}}))];
    let messages = [Message::User("Read a".into())];
    let provider = Compatible::new().unwrap();
    let events: Vec<Event> = provider
        .stream(&request(&credential, &messages, &tools))
        .map(|event| event.unwrap())
        .collect()
        .await;
    let Some(Event::Done { reply, usage }) = events.last() else {
        panic!("unexpected events: {}", events.len());
    };
    assert_eq!(reply.text, "Reading.");
    assert_eq!(reply.calls[0].name, "read");
    assert_eq!(reply.calls[0].arguments, "{\"path\":\"a\"}");
    assert_eq!(usage.as_ref().unwrap().input_tokens, 40);
    task.abort();
}

#[tokio::test]
async fn a_credential_without_an_address_never_leaves_the_process() {
    let provider = Compatible::new().unwrap();
    assert!(matches!(
        provider.models("sk-only-a-key").await,
        Err(Error::Configuration(_))
    ));
    let messages = [Message::User("x".into())];
    let last = provider
        .stream(&request(r#"{"url":"ftp://x"}"#, &messages, &[]))
        .collect::<Vec<_>>()
        .await
        .pop();
    assert!(matches!(last, Some(Err(Error::Configuration(_)))));
}

/// Lists and, when `CUBEBOT_LIVE_COMPATIBLE_MODEL` is set, talks to a real server:
/// `CUBEBOT_LIVE_COMPATIBLE_URL=http://127.0.0.1:11434 cargo test -p cubebot-providers live_compatible -- --ignored`.
#[tokio::test]
#[ignore = "needs an Ollama or other OpenAI-compatible server"]
async fn live_compatible() {
    let url = std::env::var("CUBEBOT_LIVE_COMPATIBLE_URL").unwrap();
    let credential = json!({"url": url}).to_string();
    let provider = Compatible::new().unwrap();
    println!("models: {:?}", provider.models(&credential).await.unwrap());
    let Ok(model) = std::env::var("CUBEBOT_LIVE_COMPATIBLE_MODEL") else {
        return;
    };
    let messages = [Message::User("Say hi in two words.".into())];
    let mut request = request(&credential, &messages, &[]);
    request.model = &model;
    let last = provider.stream(&request).collect::<Vec<_>>().await.pop();
    match last {
        Some(Ok(Event::Done { reply, .. })) => println!("reply: {}", reply.text),
        Some(Err(error)) => println!("failed: {error}"),
        _ => println!("no reply"),
    }
}
