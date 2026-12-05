//! Proxmox VE's API (https://pve.proxmox.com/pve-docs/api-viewer/) with an API token
//! (https://pve.proxmox.com/wiki/Proxmox_VE_API#API_Tokens). Most servers keep their self-signed
//! certificate, so the connection can pin its fingerprint instead of trusting any certificate.
use crate::{
    Account, Answer, Auth, Category, Connector, Context, Error, Event, EventSpec, Field, FieldKind,
    Level, Manifest, PRIVATE_ADDRESS, Poll, Risk, Step, ToolSpec,
};
use reqwest::{Method, RequestBuilder};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const TASKS: usize = 50;

pub struct Proxmox;

static MANIFEST: Manifest = Manifest {
    id: "proxmox",
    name: "Proxmox VE",
    description: "See Proxmox VE's nodes, VMs and containers, start or stop them, snapshot them and follow tasks.",
    category: Category::Home,
    auth: &[Auth::ApiKey {
        fields: &[
            Field {
                key: "token_id",
                label: "Token ID",
                kind: FieldKind::Text,
                required: true,
                placeholder: "cubebot@pve!agents",
                help: "The user, realm and token name, as Proxmox shows it.",
            },
            Field {
                key: "token",
                label: "Secret",
                kind: FieldKind::Secret,
                required: true,
                placeholder: "xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx",
                help: "Shown once when the token is made.",
            },
        ],
    }],
    config: &[
        Field {
            key: "url",
            label: "Server address",
            kind: FieldKind::Url,
            required: true,
            placeholder: "https://pve.lan:8006",
            help: "The address you open Proxmox at, with its port.",
        },
        Field {
            key: "fingerprint",
            label: "Certificate fingerprint",
            kind: FieldKind::Text,
            required: false,
            placeholder: "AB:CD:…",
            help: "For the self-signed certificate Proxmox makes: its SHA-256 fingerprint, from the node's System › Certificates. Leave empty for a certificate from a public authority.",
        },
    ],
    products: &[],
    tools: &[
        ToolSpec {
            name: "list_resources",
            description: "Nodes, VMs, containers or storage across the cluster, with status, CPU, memory and disk use.",
            risk: Risk::Read,
            product: None,
            input: r#"{"type":"object","properties":{"type":{"type":"string","enum":["vm","node","storage"],"description":"vm covers VMs and containers; all kinds when absent."}},"additionalProperties":false}"#,
        },
        ToolSpec {
            name: "list_tasks",
            description: "Recent cluster tasks, such as backups, migrations and starts, with whether they succeeded.",
            risk: Risk::Read,
            product: None,
            input: r#"{"type":"object","properties":{"failed_only":{"type":"boolean"}},"additionalProperties":false}"#,
        },
        ToolSpec {
            name: "list_snapshots",
            description: "A VM's or container's snapshots.",
            risk: Risk::Read,
            product: None,
            input: r#"{"type":"object","properties":{"node":{"type":"string"},"vmid":{"type":"integer","minimum":100},"kind":{"type":"string","enum":["qemu","lxc"],"description":"qemu for a VM, lxc for a container."}},"required":["node","vmid","kind"],"additionalProperties":false}"#,
        },
        ToolSpec {
            name: "control_guest",
            description: "Start, shut down, stop (pull the plug) or reboot a VM or container. Answers the task id.",
            risk: Risk::Destructive,
            product: None,
            input: r#"{"type":"object","properties":{"node":{"type":"string"},"vmid":{"type":"integer","minimum":100},"kind":{"type":"string","enum":["qemu","lxc"]},"action":{"type":"string","enum":["start","shutdown","stop","reboot"]}},"required":["node","vmid","kind","action"],"additionalProperties":false}"#,
        },
        ToolSpec {
            name: "snapshot_guest",
            description: "Take a snapshot of a VM or container, such as before an upgrade. Answers the task id.",
            risk: Risk::Write,
            product: None,
            input: r#"{"type":"object","properties":{"node":{"type":"string"},"vmid":{"type":"integer","minimum":100},"kind":{"type":"string","enum":["qemu","lxc"]},"name":{"type":"string","description":"Letters, digits, - and _, starting with a letter."},"description":{"type":"string"}},"required":["node","vmid","kind","name"],"additionalProperties":false}"#,
        },
    ],
    events: &[
        EventSpec {
            kind: "task.failed",
            description: "A cluster task, such as a backup, ended with an error.",
            product: None,
        },
        EventSpec {
            kind: "guest.stopped",
            description: "A running VM or container stopped, whether shut down or crashed.",
            product: None,
        },
        EventSpec {
            kind: "node.offline",
            description: "A cluster node stopped answering.",
            product: None,
        },
    ],
    level: Level::Read,
    guide: &[
        Step {
            title: "Create an API token",
            body: "In Proxmox open Datacenter › Permissions › API Tokens and add a token for a user, such as cubebot@pve, with Privilege Separation on. Copy the Token ID and the Secret: the secret is shown only once.",
            link: None,
            copy: None,
        },
        Step {
            title: "Give the token a role",
            body: "Under Datacenter › Permissions add an API Token Permission on / for the token. PVEAuditor lets agents see; PVEVMUser also lets them start, stop and snapshot (raise the connection's level to Read and write).",
            link: None,
            copy: Some("PVEAuditor"),
        },
        Step {
            title: "Pin the certificate",
            body: "Unless the server has a certificate from a public authority, copy its fingerprint from the node's System › Certificates (pve-ssl.pem) into Certificate fingerprint. Only a server holding that certificate is trusted.",
            link: None,
            copy: None,
        },
        PRIVATE_ADDRESS,
    ],
    warning: None,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Resources {
    #[serde(rename = "type")]
    kind: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Tasks {
    #[serde(default)]
    failed_only: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Guest {
    node: String,
    vmid: u32,
    kind: String,
    action: Option<String>,
    name: Option<String>,
    description: Option<String>,
}

impl Connector for Proxmox {
    fn manifest(&self) -> &'static Manifest {
        &MANIFEST
    }

    fn check<'a>(&'a self, cx: &'a Context) -> Answer<'a, Account> {
        Box::pin(async move {
            let version = data(cx, Method::GET, "/version", None).await?;
            let release = version["version"].as_str().unwrap_or("unknown version");
            let token = cx.secret("token_id").unwrap_or("API token");
            Ok(Account {
                name: format!("{token} on Proxmox VE {release}"),
            })
        })
    }

    fn call<'a>(&'a self, cx: &'a Context, tool: &'a str, input: Value) -> Answer<'a, Value> {
        Box::pin(async move {
            match tool {
                "list_resources" => resources(cx, input).await,
                "list_tasks" => {
                    let wanted: Tasks = crate::input(input)?;
                    let tasks = tasks(cx).await?;
                    let shown: Vec<Value> = tasks
                        .into_iter()
                        .filter(|task| !wanted.failed_only || failed(task))
                        .collect();
                    Ok(json!({"tasks": shown}))
                }
                "list_snapshots" => snapshots(cx, input).await,
                "control_guest" => control(cx, input).await,
                "snapshot_guest" => snapshot(cx, input).await,
                _ => Err(Error::UnknownTool),
            }
        })
    }

    /// Tasks that failed and ended after the newest end time seen.
    fn poll<'a>(&'a self, cx: &'a Context, cursor: Option<&'a str>) -> Answer<'a, Poll> {
        Box::pin(poll(cx, cursor))
    }
}

/// A request to `/api2/json<path>`, with the token, trusting only the pinned certificate when
/// one is set.
async fn data(
    cx: &Context,
    method: Method,
    path: &str,
    body: Option<Value>,
) -> Result<Value, Error> {
    let pinned = match cx.setting("fingerprint") {
        Some(fingerprint) => Some(cx.pinned(fingerprint)?),
        None => None,
    };
    let cx = pinned.as_ref().unwrap_or(cx);
    let mut request = api(cx, method, path)?;
    if let Some(body) = body {
        request = request.form(&body);
    }
    Ok(cx.json(request).await?["data"].take())
}

fn api(cx: &Context, method: Method, path: &str) -> Result<RequestBuilder, Error> {
    let server = cx
        .setting("url")
        .ok_or_else(|| Error::Invalid("the connection has no server address".into()))?;
    let url = format!("{}/api2/json{path}", server.trim_end_matches('/'));
    let token = format!("PVEAPIToken={}={}", cx.secret("token_id")?, cx.token()?);
    Ok(cx.request(method, &url)?.header("authorization", token))
}

/// `/nodes/<node>/<kind>/<vmid>`, with each part checked so it stays one path segment.
fn guest_path(guest: &Guest) -> Result<String, Error> {
    let node_ok = !guest.node.is_empty()
        && guest
            .node
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.');
    if !node_ok || !matches!(guest.kind.as_str(), "qemu" | "lxc") {
        return Err(Error::Invalid(
            "node is a node's name and kind is qemu or lxc".into(),
        ));
    }
    Ok(format!(
        "/nodes/{}/{}/{}",
        guest.node, guest.kind, guest.vmid
    ))
}

fn failed(task: &Value) -> bool {
    task["status"]
        .as_str()
        .is_some_and(|status| status != "OK" && status != "running")
}

async fn resources(cx: &Context, input: Value) -> Result<Value, Error> {
    let wanted: Resources = crate::input(input)?;
    let mut path = "/cluster/resources".to_owned();
    if let Some(kind) = wanted.kind {
        if !matches!(kind.as_str(), "vm" | "node" | "storage") {
            return Err(Error::Invalid("type is vm, node or storage".into()));
        }
        path = format!("{path}?type={kind}");
    }
    let found = data(cx, Method::GET, &path, None).await?;
    let shown: Vec<Value> = found
        .as_array()
        .into_iter()
        .flatten()
        .map(|item| {
            json!({
                "id": item["id"],
                "type": item["type"],
                "name": item["name"].as_str().or(item["node"].as_str()).or(item["storage"].as_str()),
                "node": item["node"],
                "vmid": item["vmid"],
                "status": item["status"],
                "cpu": item["cpu"],
                "cpus": item["maxcpu"],
                "memory_bytes": item["mem"],
                "memory_max_bytes": item["maxmem"],
                "disk_bytes": item["disk"],
                "disk_max_bytes": item["maxdisk"],
                "uptime_seconds": item["uptime"],
            })
        })
        .collect();
    Ok(json!({"resources": shown}))
}

async fn tasks(cx: &Context) -> Result<Vec<Value>, Error> {
    let found = data(cx, Method::GET, "/cluster/tasks", None).await?;
    let list = found.as_array().map(Vec::as_slice).unwrap_or_default();
    Ok(list
        .iter()
        .take(TASKS)
        .map(|task| {
            json!({
                "id": task["upid"],
                "type": task["type"],
                "guest": task["id"],
                "node": task["node"],
                "user": task["user"],
                "started": task["starttime"],
                "ended": task["endtime"],
                // Running tasks have no status yet.
                "status": task["status"].as_str().unwrap_or("running"),
            })
        })
        .collect())
}

/// The newest task end, and the guests running and nodes online at the last poll.
#[derive(Deserialize, Serialize)]
struct Seen {
    ended: u64,
    running: Vec<String>,
    online: Vec<String>,
}

async fn poll(cx: &Context, cursor: Option<&str>) -> Result<Poll, Error> {
    // An unreadable cursor starts over quietly rather than reporting everything as new.
    let seen: Option<Seen> = cursor.and_then(|cursor| serde_json::from_str(cursor).ok());
    let tasks = tasks(cx).await?;
    let found = data(cx, Method::GET, "/cluster/resources", None).await?;
    let resources = found.as_array().map(Vec::as_slice).unwrap_or_default();
    let ended = |task: &Value| task["ended"].as_u64().unwrap_or(0);
    let since = seen.as_ref().map_or(0, |seen| seen.ended);
    let ids = |wanted: fn(&Value) -> bool| {
        resources
            .iter()
            .filter(|item| wanted(item))
            .filter_map(|item| item["id"].as_str().map(str::to_owned))
            .collect()
    };
    let now = Seen {
        ended: tasks.iter().map(ended).max().unwrap_or(since).max(since),
        running: ids(|item| guest(item) && item["status"] == "running"),
        online: ids(|item| item["type"] == "node" && item["status"] == "online"),
    };
    let mut events = Vec::new();
    if let Some(seen) = &seen {
        events.extend(
            tasks
                .iter()
                .filter(|task| ended(task) > since && failed(task))
                .map(event),
        );
        let gone = |item: &&Value, before: &[String], after: &[String]| {
            let id = item["id"].as_str().unwrap_or_default().to_owned();
            before.contains(&id) && !after.contains(&id)
        };
        events.extend(
            resources
                .iter()
                .filter(|item| gone(item, &seen.running, &now.running) && guest(item))
                .map(|item| changed(item, "guest.stopped", now.ended)),
        );
        events.extend(
            resources
                .iter()
                .filter(|item| gone(item, &seen.online, &now.online) && item["type"] == "node")
                .map(|item| changed(item, "node.offline", now.ended)),
        );
    }
    Ok(Poll {
        events,
        cursor: Some(json!(now).to_string()),
    })
}

fn guest(item: &Value) -> bool {
    matches!(item["type"].as_str(), Some("qemu" | "lxc"))
}

/// A guest that stopped or a node that went offline; `at` keeps a later repeat a new event.
fn changed(item: &Value, kind: &'static str, at: u64) -> Event {
    let id = item["id"].as_str().unwrap_or_default();
    let name = item["name"]
        .as_str()
        .or(item["node"].as_str())
        .unwrap_or(id);
    let status = item["status"].as_str().unwrap_or("unknown");
    Event {
        kind,
        id: format!("{id}@{kind}@{at}"),
        summary: format!("{name} ({id}) is {status}")
            .chars()
            .take(200)
            .collect(),
        data: json!({
            "id": id,
            "name": name,
            "node": item["node"],
            "type": item["type"],
            "status": status,
        }),
    }
}

fn event(task: &Value) -> Event {
    let kind = task["type"].as_str().unwrap_or("task");
    let guest = task["guest"].as_str().filter(|guest| !guest.is_empty());
    let on = guest
        .map(|guest| format!(" of {guest}"))
        .unwrap_or_default();
    let status = task["status"].as_str().unwrap_or_default();
    Event {
        kind: "task.failed",
        id: task["id"].as_str().unwrap_or_default().into(),
        summary: format!(
            "{kind}{on} failed on {}: {status}",
            task["node"].as_str().unwrap_or("Proxmox")
        )
        .chars()
        .take(200)
        .collect(),
        data: task.clone(),
    }
}

async fn snapshots(cx: &Context, input: Value) -> Result<Value, Error> {
    let guest: Guest = crate::input(input)?;
    let path = format!("{}/snapshot", guest_path(&guest)?);
    let found = data(cx, Method::GET, &path, None).await?;
    let shown: Vec<Value> = found
        .as_array()
        .into_iter()
        .flatten()
        // `current` is the running state, not a snapshot.
        .filter(|snapshot| snapshot["name"] != "current")
        .map(|snapshot| {
            json!({
                "name": snapshot["name"],
                "description": snapshot["description"],
                "taken": snapshot["snaptime"],
                "parent": snapshot["parent"],
            })
        })
        .collect();
    Ok(json!({"snapshots": shown}))
}

async fn control(cx: &Context, input: Value) -> Result<Value, Error> {
    let guest: Guest = crate::input(input)?;
    let action = guest.action.as_deref().unwrap_or_default();
    if !matches!(action, "start" | "shutdown" | "stop" | "reboot") {
        return Err(Error::Invalid(
            "action is start, shutdown, stop or reboot".into(),
        ));
    }
    let path = format!("{}/status/{action}", guest_path(&guest)?);
    let task = data(cx, Method::POST, &path, None).await?;
    Ok(json!({"task": task}))
}

async fn snapshot(cx: &Context, input: Value) -> Result<Value, Error> {
    let guest: Guest = crate::input(input)?;
    let name = guest.name.clone().unwrap_or_default();
    let named = name.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if !named {
        return Err(Error::Invalid(
            "a snapshot name is letters, digits, - and _, starting with a letter".into(),
        ));
    }
    let mut body = json!({"snapname": name});
    if let Some(description) = &guest.description {
        body["description"] = json!(description);
    }
    let path = format!("{}/snapshot", guest_path(&guest)?);
    let task = data(cx, Method::POST, &path, Some(body)).await?;
    Ok(json!({"task": task}))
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
            fields: [
                ("token_id".into(), "cubebot@pve!agents".into()),
                (
                    "token".into(),
                    "5f1c9c0e-3b7a-4d2e-9f61-8a0b2c4d6e8f".into(),
                ),
            ]
            .into(),
        };
        Context::new(json!({"url": fixture.origin()}), credential).with_origin(&fixture.origin())
    }

    /// Answers shaped from Proxmox VE's API viewer; there is no Proxmox server to record from here.
    fn recorded(name: &str) -> Value {
        let path = format!(
            "{}/fixtures/proxmox/{name}.json",
            env!("CARGO_MANIFEST_DIR")
        );
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    #[tokio::test]
    async fn resources_tasks_and_snapshots_are_brief() {
        let fixture = Fixture::start(vec![
            Exchange::new(
                "GET",
                "/api2/json/cluster/resources?type=vm",
                200,
                recorded("resources"),
            ),
            Exchange::new("GET", "/api2/json/cluster/tasks", 200, recorded("tasks")),
            Exchange::new(
                "GET",
                "/api2/json/nodes/pve/qemu/101/snapshot",
                200,
                recorded("snapshots"),
            ),
        ])
        .await;
        let cx = cx(&fixture);
        let vms = Proxmox
            .call(&cx, "list_resources", json!({"type": "vm"}))
            .await
            .unwrap();
        assert_eq!(vms["resources"][1]["name"], "jellyfin");
        assert_eq!(vms["resources"][1]["status"], "stopped");
        let failed = Proxmox
            .call(&cx, "list_tasks", json!({"failed_only": true}))
            .await
            .unwrap();
        assert_eq!(failed["tasks"].as_array().unwrap().len(), 1);
        assert_eq!(failed["tasks"][0]["type"], "vzdump");
        let snapshots = Proxmox
            .call(
                &cx,
                "list_snapshots",
                json!({"node": "pve", "vmid": 101, "kind": "qemu"}),
            )
            .await
            .unwrap();
        assert_eq!(snapshots["snapshots"].as_array().unwrap().len(), 1);
        let seen = fixture.finish().await;
        let token = "PVEAPIToken=cubebot@pve!agents=5f1c9c0e-3b7a-4d2e-9f61-8a0b2c4d6e8f";
        assert_eq!(seen[0].header("authorization"), Some(token));
    }

    #[tokio::test]
    async fn guests_are_started_and_snapshotted_as_tasks() {
        let upid = "UPID:pve:0003B000:01C3E000:67F0B000:qmstart:200:cubebot@pve!agents:";
        let fixture = Fixture::start(vec![
            Exchange::new(
                "POST",
                "/api2/json/nodes/pve/lxc/200/status/start",
                200,
                json!({"data": upid}),
            ),
            Exchange::new(
                "POST",
                "/api2/json/nodes/pve/qemu/101/snapshot",
                200,
                json!({"data": upid}),
            ),
        ])
        .await;
        let cx = cx(&fixture);
        let started = Proxmox
            .call(
                &cx,
                "control_guest",
                json!({"node": "pve", "vmid": 200, "kind": "lxc", "action": "start"}),
            )
            .await
            .unwrap();
        assert_eq!(started["task"], upid);
        let input = json!({"node": "pve", "vmid": 101, "kind": "qemu", "name": "before-upgrade", "description": "TrueNAS 25.10"});
        Proxmox.call(&cx, "snapshot_guest", input).await.unwrap();
        let seen = fixture.finish().await;
        assert_eq!(
            seen[1].text(),
            "description=TrueNAS+25.10&snapname=before-upgrade"
        );
    }

    #[tokio::test]
    async fn poll_reports_failed_tasks_stopped_guests_and_offline_nodes_once() {
        let tasks = "/api2/json/cluster/tasks";
        let resources = "/api2/json/cluster/resources";
        let node = |status: &str| json!({"id": "node/pve2", "type": "node", "node": "pve2", "status": status});
        let mut before = recorded("resources");
        before["data"][1]["status"] = json!("running");
        before["data"].as_array_mut().unwrap().push(node("online"));
        let mut after = recorded("resources");
        after["data"].as_array_mut().unwrap().push(node("offline"));
        let fixture = Fixture::start(vec![
            Exchange::new(
                "GET",
                tasks,
                200,
                json!({"data": [recorded("tasks")["data"][1]]}),
            ),
            Exchange::new("GET", resources, 200, before),
            Exchange::new("GET", tasks, 200, recorded("tasks")),
            Exchange::new("GET", resources, 200, after.clone()),
            Exchange::new("GET", tasks, 200, recorded("tasks")),
            Exchange::new("GET", resources, 200, after),
        ])
        .await;
        let cx = cx(&fixture);
        let start = Proxmox.poll(&cx, None).await.unwrap();
        assert!(start.events.is_empty());
        let polled = Proxmox.poll(&cx, start.cursor.as_deref()).await.unwrap();
        let kinds: Vec<&str> = polled.events.iter().map(|event| event.kind).collect();
        assert_eq!(kinds, ["task.failed", "guest.stopped", "node.offline"]);
        assert_eq!(
            polled.events[0].summary,
            "vzdump of 101 failed on pve: ERROR: job failed with err -5 - Input/output error"
        );
        assert_eq!(polled.events[1].summary, "jellyfin (lxc/200) is stopped");
        assert_eq!(polled.events[2].summary, "pve2 (node/pve2) is offline");
        let again = Proxmox.poll(&cx, polled.cursor.as_deref()).await.unwrap();
        assert!(again.events.is_empty());
        let declared: Vec<&str> = MANIFEST.events.iter().map(|spec| spec.kind).collect();
        assert!(kinds.iter().all(|kind| declared.contains(kind)));
        fixture.finish().await;
    }

    #[tokio::test]
    async fn bad_input_and_a_bad_fingerprint_never_reach_the_server() {
        let fixture = Fixture::start(Vec::new()).await;
        let cx = cx(&fixture);
        for (tool, input) in [
            (
                "control_guest",
                json!({"node": "../access", "vmid": 101, "kind": "qemu", "action": "stop"}),
            ),
            (
                "control_guest",
                json!({"node": "pve", "vmid": 101, "kind": "qemu", "action": "destroy"}),
            ),
            (
                "snapshot_guest",
                json!({"node": "pve", "vmid": 101, "kind": "qemu", "name": "1 bad"}),
            ),
            ("list_resources", json!({"type": "sdn"})),
        ] {
            let refused = Proxmox.call(&cx, tool, input).await;
            assert!(
                matches!(refused, Err(Error::Invalid(_))),
                "{tool}: {refused:?}"
            );
        }
        let pinned = Context::new(
            json!({"url": fixture.origin(), "fingerprint": "AB:CD"}),
            cx.credential().clone(),
        );
        let refused = Proxmox.call(&pinned, "list_tasks", json!({})).await;
        assert!(matches!(refused, Err(Error::Invalid(_))), "{refused:?}");
        assert!(fixture.finish().await.is_empty());
    }

    /// The read tools and the poll against a real server: set `CUBEBOT_LIVE_PROXMOX_URL`,
    /// `CUBEBOT_LIVE_PROXMOX_TOKEN_ID`, `CUBEBOT_LIVE_PROXMOX_TOKEN` and, for a self-signed
    /// certificate, `CUBEBOT_LIVE_PROXMOX_FINGERPRINT`, then run
    /// `cargo test -p cubebot-connectors live_proxmox -- --ignored`.
    #[tokio::test]
    #[ignore = "needs a Proxmox VE server"]
    async fn live_proxmox() {
        let env = |key: &str| std::env::var(format!("CUBEBOT_LIVE_PROXMOX_{key}"));
        let credential = Credential::Fields {
            fields: [
                ("token_id".into(), env("TOKEN_ID").unwrap()),
                ("token".into(), env("TOKEN").unwrap()),
            ]
            .into(),
        };
        let config = json!({"url": env("URL").unwrap(), "fingerprint": env("FINGERPRINT").ok()});
        let cx = Context::new(config, credential);
        println!("check: {:?}", Proxmox.check(&cx).await.unwrap());
        println!(
            "list_resources: {}",
            Proxmox
                .call(&cx, "list_resources", json!({}))
                .await
                .unwrap()
        );
        println!(
            "list_tasks: {}",
            Proxmox.call(&cx, "list_tasks", json!({})).await.unwrap()
        );
        println!("poll: {:?}", Proxmox.poll(&cx, None).await.unwrap().cursor);
    }
}
