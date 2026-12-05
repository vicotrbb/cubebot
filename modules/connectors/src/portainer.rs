//! Docker hosts through Portainer's API with an access token
//! (https://docs.portainer.io/api/access). Portainer forwards `/endpoints/<id>/docker/…` to each
//! environment's Docker Engine API (https://docs.docker.com/reference/api/engine/), so agents see
//! containers and stacks without the Docker socket ever entering their sandbox.
use crate::{
    Account, Answer, Auth, Category, Connector, Context, Error, Event, EventSpec, Field, FieldKind,
    Level, Manifest, PRIVATE_ADDRESS, Poll, Risk, Step, ToolSpec,
};
use reqwest::{Method, RequestBuilder};
use serde::Deserialize;
use serde_json::{Map, Value, json};

const LONGEST_LOG: usize = 60_000;
/// Environments read per poll.
const WATCHED: usize = 5;

pub struct Portainer;

static MANIFEST: Manifest = Manifest {
    id: "portainer",
    name: "Docker (Portainer)",
    description: "See and restart Docker containers and stacks, and read their logs, through Portainer.",
    category: Category::Home,
    auth: &[Auth::ApiKey {
        fields: &[Field {
            key: "token",
            label: "Access token",
            kind: FieldKind::Secret,
            required: true,
            placeholder: "ptr_…",
            help: "From My account › Access tokens in Portainer.",
        }],
    }],
    config: &[Field {
        key: "url",
        label: "Portainer address",
        kind: FieldKind::Url,
        required: true,
        placeholder: "https://portainer.lan:9443",
        help: "The address you open Portainer at.",
    }],
    products: &[],
    tools: &[
        ToolSpec {
            name: "list_environments",
            description: "The Docker hosts (environments) Portainer manages, with their ids and status.",
            risk: Risk::Read,
            product: None,
            input: r#"{"type":"object","properties":{},"additionalProperties":false}"#,
        },
        ToolSpec {
            name: "list_containers",
            description: "An environment's containers with their image, state, health and compose stack; running ones unless all is true.",
            risk: Risk::Read,
            product: None,
            input: r#"{"type":"object","properties":{"environment":{"type":"integer","description":"The environment's id from list_environments."},"all":{"type":"boolean","description":"Include stopped containers."}},"required":["environment"],"additionalProperties":false}"#,
        },
        ToolSpec {
            name: "container_logs",
            description: "A container's latest log lines, stdout and stderr together.",
            risk: Risk::Read,
            product: None,
            input: r#"{"type":"object","properties":{"environment":{"type":"integer"},"container":{"type":"string","description":"The container's name or id."},"lines":{"type":"integer","minimum":1,"maximum":2000,"description":"200 when absent."}},"required":["environment","container"],"additionalProperties":false}"#,
        },
        ToolSpec {
            name: "list_stacks",
            description: "The compose stacks Portainer deployed, with their environment and whether they run.",
            risk: Risk::Read,
            product: None,
            input: r#"{"type":"object","properties":{},"additionalProperties":false}"#,
        },
        ToolSpec {
            name: "control_container",
            description: "Start, stop or restart a container.",
            risk: Risk::Destructive,
            product: None,
            input: r#"{"type":"object","properties":{"environment":{"type":"integer"},"container":{"type":"string","description":"The container's name or id."},"action":{"type":"string","enum":["start","stop","restart"]}},"required":["environment","container","action"],"additionalProperties":false}"#,
        },
    ],
    events: &[
        EventSpec {
            kind: "container.stopped",
            description: "A running container stopped or exited.",
            product: None,
        },
        EventSpec {
            kind: "container.unhealthy",
            description: "A container's health check started failing.",
            product: None,
        },
        EventSpec {
            kind: "container.recovered",
            description: "A stopped or unhealthy container is running and healthy again.",
            product: None,
        },
    ],
    level: Level::Read,
    guide: &[
        Step {
            title: "Create an access token",
            body: "In Portainer open My account, choose Add access token under Access tokens, name it Cubebot and copy it. It acts as your Portainer user, so a user limited to the environments agents may touch is safer.",
            link: None,
            copy: None,
        },
        Step {
            title: "Enter Portainer's address",
            body: "Use the address you open Portainer at, such as https://192.168.1.20:9443, then paste the token. Raise the level to Read and write to let agents restart containers.",
            link: None,
            copy: None,
        },
        PRIVATE_ADDRESS,
    ],
    warning: Some(
        "With Read and write, agents can stop any container the token's user can, including the ones running Cubebot.",
    ),
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Containers {
    environment: u64,
    #[serde(default)]
    all: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Logs {
    environment: u64,
    container: String,
    lines: Option<u16>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Control {
    environment: u64,
    container: String,
    action: String,
}

impl Connector for Portainer {
    fn manifest(&self) -> &'static Manifest {
        &MANIFEST
    }

    fn check<'a>(&'a self, cx: &'a Context) -> Answer<'a, Account> {
        Box::pin(async move {
            let me = cx.json(api(cx, Method::GET, "/users/me")?).await?;
            let name = me["Username"].as_str().unwrap_or("Portainer user");
            Ok(Account { name: name.into() })
        })
    }

    fn call<'a>(&'a self, cx: &'a Context, tool: &'a str, input: Value) -> Answer<'a, Value> {
        Box::pin(async move {
            match tool {
                "list_environments" => environments(cx, input).await,
                "list_containers" => {
                    let wanted: Containers = crate::input(input)?;
                    let found = containers(cx, wanted.environment, wanted.all).await?;
                    Ok(json!({"containers": found}))
                }
                "container_logs" => logs(cx, input).await,
                "list_stacks" => stacks(cx, input).await,
                "control_container" => control(cx, input).await,
                _ => Err(Error::UnknownTool),
            }
        })
    }

    /// Containers running at the last poll that now are not, or turned unhealthy. The cursor
    /// maps container ids to `ok` or `down`.
    fn poll<'a>(&'a self, cx: &'a Context, cursor: Option<&'a str>) -> Answer<'a, Poll> {
        Box::pin(poll(cx, cursor))
    }
}

/// A request to `/api<path>` on the configured server, with the token.
fn api(cx: &Context, method: Method, path: &str) -> Result<RequestBuilder, Error> {
    let server = cx
        .setting("url")
        .ok_or_else(|| Error::Invalid("the connection has no Portainer address".into()))?;
    let url = format!("{}/api{path}", server.trim_end_matches('/'));
    Ok(cx.request(method, &url)?.header("x-api-key", cx.token()?))
}

/// A container name or id: Docker's own characters, so it stays one path segment.
fn container(text: &str) -> Result<&str, Error> {
    let name = text.trim_start_matches('/');
    let valid = !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b));
    valid
        .then_some(name)
        .ok_or_else(|| Error::Invalid(format!("{text:?} is not a container name or id")))
}

async fn environments(cx: &Context, input: Value) -> Result<Value, Error> {
    crate::input::<Map<String, Value>>(input)?;
    let found = cx.json(api(cx, Method::GET, "/endpoints")?).await?;
    let shown: Vec<Value> = found
        .as_array()
        .into_iter()
        .flatten()
        .map(|environment| {
            json!({
                "id": environment["Id"],
                "name": environment["Name"],
                // Portainer's status: 1 up, 2 down.
                "up": environment["Status"] == 1,
                "url": environment["URL"],
            })
        })
        .collect();
    Ok(json!({"environments": shown}))
}

async fn containers(cx: &Context, environment: u64, all: bool) -> Result<Vec<Value>, Error> {
    let path = format!("/endpoints/{environment}/docker/containers/json");
    let request = api(cx, Method::GET, &path)?.query(&[("all", all)]);
    let found = cx.json(request).await?;
    Ok(found
        .as_array()
        .into_iter()
        .flatten()
        .map(|item| {
            let names = item["Names"].as_array().map(Vec::as_slice).unwrap_or_default();
            json!({
                "id": item["Id"].as_str().unwrap_or_default().chars().take(12).collect::<String>(),
                "name": names.first().and_then(Value::as_str).unwrap_or_default().trim_start_matches('/'),
                "image": item["Image"],
                "state": item["State"],
                "status": item["Status"],
                "stack": item["Labels"]["com.docker.compose.project"],
            })
        })
        .collect())
}

/// Docker's log stream without its 8-byte frame headers; a TTY container's stream has none.
fn demultiplexed(mut bytes: &[u8]) -> String {
    let mut text = Vec::new();
    while bytes.len() >= 8 && bytes[0] <= 2 && bytes[1..4] == [0, 0, 0] {
        let size = u32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
        let end = (8 + size).min(bytes.len());
        text.extend_from_slice(&bytes[8..end]);
        bytes = &bytes[end..];
    }
    text.extend_from_slice(bytes);
    String::from_utf8_lossy(&text).into_owned()
}

async fn logs(cx: &Context, input: Value) -> Result<Value, Error> {
    let logs: Logs = crate::input(input)?;
    let name = container(&logs.container)?;
    let path = format!(
        "/endpoints/{}/docker/containers/{name}/logs",
        logs.environment
    );
    let lines = logs.lines.unwrap_or(200).clamp(1, 2000).to_string();
    let query = [
        ("stdout", "1"),
        ("stderr", "1"),
        ("timestamps", "1"),
        ("tail", &lines),
    ];
    let (bytes, _) = cx.bytes(api(cx, Method::GET, &path)?.query(&query)).await?;
    let text = demultiplexed(&bytes);
    // The newest lines matter most, so a long log loses its start.
    let skip = text.chars().count().saturating_sub(LONGEST_LOG);
    Ok(json!({"container": name, "log": text.chars().skip(skip).collect::<String>()}))
}

async fn stacks(cx: &Context, input: Value) -> Result<Value, Error> {
    crate::input::<Map<String, Value>>(input)?;
    let found = cx.json(api(cx, Method::GET, "/stacks")?).await?;
    let shown: Vec<Value> = found
        .as_array()
        .into_iter()
        .flatten()
        .map(|stack| {
            json!({
                "id": stack["Id"],
                "name": stack["Name"],
                "environment": stack["EndpointId"],
                // Portainer's status: 1 active, 2 inactive.
                "running": stack["Status"] == 1,
            })
        })
        .collect();
    Ok(json!({"stacks": shown}))
}

async fn control(cx: &Context, input: Value) -> Result<Value, Error> {
    let control: Control = crate::input(input)?;
    if !matches!(control.action.as_str(), "start" | "stop" | "restart") {
        return Err(Error::Invalid("action is start, stop or restart".into()));
    }
    let name = container(&control.container)?;
    let path = format!(
        "/endpoints/{}/docker/containers/{name}/{}",
        control.environment, control.action
    );
    match cx.send(api(cx, Method::POST, &path)?).await {
        Ok(_) => Ok(json!({"container": name, "done": control.action})),
        // Docker answers 304 with no body when it is already started or stopped.
        Err(Error::Rejected(reason)) if reason == "no reason given" => {
            Ok(json!({"container": name, "done": "nothing: it already was"}))
        }
        Err(other) => Err(other),
    }
}

async fn poll(cx: &Context, cursor: Option<&str>) -> Result<Poll, Error> {
    let seen: Map<String, Value> = cursor
        .and_then(|cursor| serde_json::from_str(cursor).ok())
        .unwrap_or_default();
    let found = cx.json(api(cx, Method::GET, "/endpoints")?).await?;
    let ids: Vec<u64> = found
        .as_array()
        .into_iter()
        .flatten()
        .filter(|environment| environment["Status"] == 1)
        .filter_map(|environment| environment["Id"].as_u64())
        .take(WATCHED)
        .collect();
    let mut now = Map::new();
    let mut events = Vec::new();
    for environment in ids {
        for item in containers(cx, environment, true).await? {
            let state = health(&item);
            let key = format!("{environment}/{}", item["id"].as_str().unwrap_or_default());
            let before = seen.get(&key).and_then(Value::as_str);
            if let Some(kind) = before.and_then(|before| change(before, state)) {
                events.push(event(environment, &item, kind));
            }
            now.insert(key, json!(state));
        }
    }
    Ok(Poll {
        events: if cursor.is_some() { events } else { Vec::new() },
        cursor: Some(Value::Object(now).to_string()),
    })
}

fn health(item: &Value) -> &'static str {
    let unhealthy = item["status"]
        .as_str()
        .is_some_and(|status| status.contains("(unhealthy)"));
    match (item["state"] == "running", unhealthy) {
        (false, _) => "stopped",
        (true, true) => "unhealthy",
        (true, false) => "ok",
    }
}

/// The event a move from one state to another raises, if any.
fn change(before: &str, now: &str) -> Option<&'static str> {
    match (before, now) {
        (before, now) if before == now => None,
        (_, "stopped") => Some("container.stopped"),
        (_, "unhealthy") => Some("container.unhealthy"),
        (_, "ok") => Some("container.recovered"),
        _ => None,
    }
}

fn event(environment: u64, item: &Value, kind: &'static str) -> Event {
    let name = item["name"].as_str().unwrap_or_default();
    let status = item["status"].as_str().unwrap_or_default();
    let mut data = item.clone();
    data["environment"] = json!(environment);
    let what = match kind {
        "container.stopped" => "stopped",
        "container.unhealthy" => "is unhealthy",
        _ => "recovered",
    };
    Event {
        kind,
        id: format!(
            "{environment}/{}@{status}",
            item["id"].as_str().unwrap_or_default()
        ),
        summary: format!("{name} {what}: {status}")
            .chars()
            .take(200)
            .collect(),
        data,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Credential,
        testing::{Exchange, Fixture},
    };

    fn cx(fixture: &Fixture) -> Context {
        let credential = Credential::Fields {
            fields: [("token".into(), "ptr_portainer-access-token".into())].into(),
        };
        Context::new(json!({"url": fixture.origin()}), credential).with_origin(&fixture.origin())
    }

    /// Answers recorded from Portainer CE 2.33.1 managing a local Docker host with a `cache`
    /// stack (Valkey) and a Gitea container.
    fn recorded(name: &str) -> String {
        let path = format!("{}/fixtures/portainer/{name}", env!("CARGO_MANIFEST_DIR"));
        std::fs::read_to_string(path).unwrap()
    }

    fn json_of(name: &str) -> Value {
        serde_json::from_str(&recorded(&format!("{name}.json"))).unwrap()
    }

    const CONTAINERS: &str = "/api/endpoints/1/docker/containers/json";

    #[tokio::test]
    async fn environments_containers_and_stacks_are_brief() {
        let fixture = Fixture::start(vec![
            Exchange::new("GET", "/api/endpoints", 200, json_of("endpoints")),
            Exchange::new(
                "GET",
                &format!("{CONTAINERS}?all=true"),
                200,
                json_of("containers"),
            ),
            Exchange::new("GET", "/api/stacks", 200, json_of("stacks")),
        ])
        .await;
        let cx = cx(&fixture);
        let environments = Portainer
            .call(&cx, "list_environments", json!({}))
            .await
            .unwrap();
        assert_eq!(environments["environments"][0]["name"], "homelab");
        assert_eq!(environments["environments"][0]["up"], true);
        let input = json!({"environment": 1, "all": true});
        let found = Portainer.call(&cx, "list_containers", input).await.unwrap();
        let valkey = &found["containers"][0];
        assert_eq!(valkey["name"], "cache-valkey-1");
        assert_eq!(valkey["stack"], "cache");
        assert_eq!(valkey["id"].as_str().unwrap().len(), 12);
        let stacks = Portainer.call(&cx, "list_stacks", json!({})).await.unwrap();
        assert_eq!(
            stacks["stacks"][0],
            json!({"id": 1, "name": "cache", "environment": 1, "running": true})
        );
        let seen = fixture.finish().await;
        assert_eq!(
            seen[0].header("x-api-key"),
            Some("ptr_portainer-access-token")
        );
    }

    #[tokio::test]
    async fn logs_lose_their_frame_headers_and_controls_reach_the_container() {
        let base = "/api/endpoints/1/docker/containers/cache-valkey-1";
        let fixture = Fixture::start(vec![
            Exchange::raw(
                "GET",
                &format!("{base}/logs?stdout=1&stderr=1&timestamps=1&tail=2"),
                200,
                &recorded("logs.bin"),
            ),
            Exchange::raw("POST", &format!("{base}/restart"), 204, ""),
            Exchange::raw("POST", &format!("{base}/start"), 304, ""),
        ])
        .await;
        let cx = cx(&fixture);
        let input = json!({"environment": 1, "container": "cache-valkey-1", "lines": 2});
        let logs = Portainer.call(&cx, "container_logs", input).await.unwrap();
        let log = logs["log"].as_str().unwrap();
        assert!(log.contains("Ready to accept connections"), "{log}");
        assert!(!log.contains('\u{1}'), "{log:?}");
        let restart = json!({"environment": 1, "container": "cache-valkey-1", "action": "restart"});
        assert_eq!(
            Portainer
                .call(&cx, "control_container", restart)
                .await
                .unwrap()["done"],
            "restart"
        );
        let start = json!({"environment": 1, "container": "cache-valkey-1", "action": "start"});
        assert_eq!(
            Portainer
                .call(&cx, "control_container", start)
                .await
                .unwrap()["done"],
            "nothing: it already was"
        );
        fixture.finish().await;
    }

    #[tokio::test]
    async fn poll_reports_containers_that_stop_turn_unhealthy_and_recover_once() {
        let healthy = json_of("containers");
        let mut down = healthy.clone();
        down[0]["State"] = json!("exited");
        down[0]["Status"] = json!("Exited (1) 4 seconds ago");
        down[1]["Status"] = json!("Up 20 minutes (unhealthy)");
        let fixture = Fixture::start(vec![
            Exchange::new("GET", "/api/endpoints", 200, json_of("endpoints")),
            Exchange::new("GET", &format!("{CONTAINERS}?all=true"), 200, healthy),
            Exchange::new("GET", "/api/endpoints", 200, json_of("endpoints")),
            Exchange::new("GET", &format!("{CONTAINERS}?all=true"), 200, down.clone()),
            Exchange::new("GET", "/api/endpoints", 200, json_of("endpoints")),
            Exchange::new("GET", &format!("{CONTAINERS}?all=true"), 200, down),
            Exchange::new("GET", "/api/endpoints", 200, json_of("endpoints")),
            Exchange::new(
                "GET",
                &format!("{CONTAINERS}?all=true"),
                200,
                json_of("containers"),
            ),
        ])
        .await;
        let cx = cx(&fixture);
        let start = Portainer.poll(&cx, None).await.unwrap();
        assert!(start.events.is_empty());
        let polled = Portainer.poll(&cx, start.cursor.as_deref()).await.unwrap();
        let summaries: Vec<&str> = polled
            .events
            .iter()
            .map(|event| event.summary.as_str())
            .collect();
        assert_eq!(
            summaries,
            [
                "cache-valkey-1 stopped: Exited (1) 4 seconds ago",
                "gitea is unhealthy: Up 20 minutes (unhealthy)"
            ]
        );
        let again = Portainer.poll(&cx, polled.cursor.as_deref()).await.unwrap();
        assert!(again.events.is_empty());
        let back = Portainer.poll(&cx, again.cursor.as_deref()).await.unwrap();
        let kinds: Vec<&str> = back.events.iter().map(|event| event.kind).collect();
        assert_eq!(kinds, ["container.recovered", "container.recovered"]);
        let declared: Vec<&str> = MANIFEST.events.iter().map(|spec| spec.kind).collect();
        assert!(
            declared.contains(&"container.stopped") && declared.contains(&"container.unhealthy")
        );
        fixture.finish().await;
    }

    #[tokio::test]
    async fn a_container_name_stays_one_path_segment() {
        let fixture = Fixture::start(Vec::new()).await;
        let cx = cx(&fixture);
        for input in [
            json!({"environment": 1, "container": "../../users", "action": "stop"}),
            json!({"environment": 1, "container": "x?all=1", "action": "stop"}),
            json!({"environment": 1, "container": "gitea", "action": "kill"}),
        ] {
            let refused = Portainer.call(&cx, "control_container", input).await;
            assert!(matches!(refused, Err(Error::Invalid(_))), "{refused:?}");
        }
        assert!(fixture.finish().await.is_empty());
    }

    /// Every tool and the poll against a real Portainer: set `CUBEBOT_LIVE_PORTAINER_URL`,
    /// `CUBEBOT_LIVE_PORTAINER_TOKEN` and `CUBEBOT_LIVE_PORTAINER_CONTAINER` (one it may
    /// restart, in environment 1), then run `cargo test -p cubebot-connectors live_portainer -- --ignored`.
    #[tokio::test]
    #[ignore = "needs a Portainer server"]
    async fn live_portainer() {
        let env = |key: &str| std::env::var(format!("CUBEBOT_LIVE_PORTAINER_{key}")).unwrap();
        let credential = Credential::Fields {
            fields: [("token".into(), env("TOKEN"))].into(),
        };
        let cx = Context::new(json!({"url": env("URL")}), credential);
        println!("check: {:?}", Portainer.check(&cx).await.unwrap());
        let start = Portainer.poll(&cx, None).await.unwrap();
        let name = env("CONTAINER");
        for (tool, input) in [
            ("list_environments", json!({})),
            ("list_containers", json!({"environment": 1})),
            ("list_stacks", json!({})),
            (
                "container_logs",
                json!({"environment": 1, "container": name, "lines": 3}),
            ),
            (
                "control_container",
                json!({"environment": 1, "container": name, "action": "stop"}),
            ),
            (
                "control_container",
                json!({"environment": 1, "container": name, "action": "stop"}),
            ),
        ] {
            let answer = Portainer.call(&cx, tool, input).await.unwrap();
            println!(
                "{tool}: {}",
                answer.to_string().chars().take(200).collect::<String>()
            );
        }
        let polled = Portainer.poll(&cx, start.cursor.as_deref()).await.unwrap();
        println!(
            "poll: {:?}",
            polled
                .events
                .iter()
                .map(|event| &event.summary)
                .collect::<Vec<_>>()
        );
        Portainer
            .call(
                &cx,
                "control_container",
                json!({"environment": 1, "container": name, "action": "start"}),
            )
            .await
            .unwrap();
    }
}
