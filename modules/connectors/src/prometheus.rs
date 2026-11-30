//! Prometheus's HTTP API (https://prometheus.io/docs/prometheus/latest/querying/api/) and, when
//! its address is given, Alertmanager's v2 API for silences
//! (https://github.com/prometheus/alertmanager/blob/main/api/v2/openapi.yaml). Both usually run
//! without authentication on a private network; basic auth or a bearer token covers a proxy.
use crate::{
    Account, Answer, Auth, Category, Connector, Context, Error, Event, EventSpec, Field, FieldKind,
    Level, Manifest, PRIVATE_ADDRESS, Poll, Risk, Step, ToolSpec,
};
use reqwest::{Method, RequestBuilder};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

/// The most series or targets one answer carries.
const SERIES: usize = 100;
/// The most points per series a range query asks for.
const POINTS: u64 = 120;
const LONGEST_HOURS: u64 = 7 * 24;

pub struct Prometheus;

static MANIFEST: Manifest = Manifest {
    id: "prometheus",
    name: "Prometheus",
    description: "Query metrics, see firing alerts and down targets, and silence alerts in Alertmanager.",
    category: Category::Home,
    auth: &[
        Auth::Public,
        Auth::Password {
            fields: &[
                Field {
                    key: "username",
                    label: "Username",
                    kind: FieldKind::Text,
                    required: true,
                    placeholder: "",
                    help: "For a server behind a proxy with basic authentication.",
                },
                Field {
                    key: "password",
                    label: "Password",
                    kind: FieldKind::Secret,
                    required: true,
                    placeholder: "",
                    help: "",
                },
            ],
        },
        Auth::ApiKey {
            fields: &[Field {
                key: "token",
                label: "Bearer token",
                kind: FieldKind::Secret,
                required: true,
                placeholder: "",
                help: "For a server behind a proxy that takes a bearer token, such as Grafana Cloud.",
            }],
        },
    ],
    config: &[
        Field {
            key: "url",
            label: "Prometheus address",
            kind: FieldKind::Url,
            required: true,
            placeholder: "http://prometheus.lan:9090",
            help: "The address you open Prometheus at.",
        },
        Field {
            key: "alertmanager_url",
            label: "Alertmanager address",
            kind: FieldKind::Url,
            required: false,
            placeholder: "http://alertmanager.lan:9093",
            help: "Optional: lets agents silence alerts. It takes the same sign-in.",
        },
    ],
    products: &[],
    tools: &[
        ToolSpec {
            name: "query",
            description: "Run a PromQL query at one moment, such as up == 0 or node_filesystem_avail_bytes. Answers up to 100 series.",
            risk: Risk::Read,
            product: None,
            input: r#"{"type":"object","properties":{"query":{"type":"string","description":"PromQL."},"time":{"type":"string","description":"RFC 3339 or Unix seconds; now when absent."}},"required":["query"],"additionalProperties":false}"#,
        },
        ToolSpec {
            name: "query_range",
            description: "Run a PromQL query over the last hours, as up to 120 points per series; for trends such as disk filling up.",
            risk: Risk::Read,
            product: None,
            input: r#"{"type":"object","properties":{"query":{"type":"string","description":"PromQL."},"hours":{"type":"integer","minimum":1,"maximum":168,"description":"How far back to look; 1 when absent."}},"required":["query"],"additionalProperties":false}"#,
        },
        ToolSpec {
            name: "list_alerts",
            description: "Alerts that are firing or pending, with their labels, summary and since when.",
            risk: Risk::Read,
            product: None,
            input: r#"{"type":"object","properties":{},"additionalProperties":false}"#,
        },
        ToolSpec {
            name: "list_targets",
            description: "Scrape targets with their health and last error; down ones only unless all is true.",
            risk: Risk::Read,
            product: None,
            input: r#"{"type":"object","properties":{"all":{"type":"boolean","description":"Include healthy targets."}},"additionalProperties":false}"#,
        },
        ToolSpec {
            name: "silence_alert",
            description: "Silence alerts whose labels match, for some hours, in Alertmanager. Needs the Alertmanager address.",
            risk: Risk::Write,
            product: None,
            input: r#"{"type":"object","properties":{"labels":{"type":"object","additionalProperties":{"type":"string"},"minProperties":1,"description":"Labels that must equal these values, such as {\"alertname\": \"TargetDown\", \"instance\": \"nas.lan:9100\"}."},"hours":{"type":"integer","minimum":1,"maximum":168},"comment":{"type":"string","description":"Why, shown in Alertmanager."}},"required":["labels","hours","comment"],"additionalProperties":false}"#,
        },
    ],
    events: &[
        EventSpec {
            kind: "alert.firing",
            description: "An alert started firing.",
            product: None,
        },
        EventSpec {
            kind: "alert.resolved",
            description: "An alert that was firing stopped.",
            product: None,
        },
        EventSpec {
            kind: "target.down",
            description: "A scrape target, such as a host's exporter, stopped answering.",
            product: None,
        },
    ],
    level: Level::Read,
    guide: &[
        Step {
            title: "Enter Prometheus's address",
            body: "Use the address you open Prometheus at, such as http://192.168.1.20:9090. Add Alertmanager's address too if agents may silence alerts, and raise the connection's level to Read and write.",
            link: None,
            copy: None,
        },
        Step {
            title: "Wake an agent when an alert fires",
            body: "Make a routine triggered by this connection's alert.firing event, such as: investigate the alert with query and list_targets, then post what you found.",
            link: None,
            copy: None,
        },
        PRIVATE_ADDRESS,
    ],
    warning: None,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Query {
    query: String,
    time: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Range {
    query: String,
    hours: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Targets {
    #[serde(default)]
    all: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Silence {
    labels: Map<String, Value>,
    hours: u64,
    comment: String,
}

impl Connector for Prometheus {
    fn manifest(&self) -> &'static Manifest {
        &MANIFEST
    }

    fn check<'a>(&'a self, cx: &'a Context) -> Answer<'a, Account> {
        Box::pin(async move {
            let info = data(cx, api(cx, "url", Method::GET, "/api/v1/status/buildinfo")?).await?;
            let version = info["version"].as_str().unwrap_or("unknown version");
            Ok(Account {
                name: format!("Prometheus {version}"),
            })
        })
    }

    fn call<'a>(&'a self, cx: &'a Context, tool: &'a str, input: Value) -> Answer<'a, Value> {
        Box::pin(async move {
            match tool {
                "query" => query(cx, input).await,
                "query_range" => query_range(cx, input).await,
                "list_alerts" => {
                    crate::input::<Map<String, Value>>(input)?;
                    Ok(json!({"alerts": alerts(cx).await?}))
                }
                "list_targets" => targets(cx, input).await,
                "silence_alert" => silence(cx, input).await,
                _ => Err(Error::UnknownTool),
            }
        })
    }

    /// Alerts firing now that were not at the last poll. The cursor is the keys of those firing.
    fn poll<'a>(&'a self, cx: &'a Context, cursor: Option<&'a str>) -> Answer<'a, Poll> {
        Box::pin(poll(cx, cursor))
    }
}

/// A request to `path` on the server in setting `server`, signed in as the connection is.
fn api(cx: &Context, server: &str, method: Method, path: &str) -> Result<RequestBuilder, Error> {
    let address = cx.setting(server).ok_or_else(|| match server {
        "url" => Error::Invalid("the connection has no Prometheus address".into()),
        _ => Error::Forbidden(
            "silencing needs the connection's Alertmanager address; ask an administrator to add it"
                .into(),
        ),
    })?;
    let request = cx.request(method, &format!("{}{path}", address.trim_end_matches('/')))?;
    Ok(
        match (cx.token(), cx.secret("username"), cx.secret("password")) {
            (Ok(token), _, _) => request.bearer_auth(token),
            (_, Ok(user), Ok(password)) => request.basic_auth(user, Some(password)),
            _ => request,
        },
    )
}

/// Prometheus's `data`, or its own error message for a bad query.
async fn data(cx: &Context, request: RequestBuilder) -> Result<Value, Error> {
    match cx.json(request).await {
        Ok(mut answer) => Ok(answer["data"].take()),
        // Prometheus answers 400 or 422 for a query it cannot run, with the reason.
        Err(Error::Rejected(reason)) => Err(Error::Invalid(reason)),
        Err(other) => Err(other),
    }
}

/// A result's series, at most [`SERIES`], with how many more there were.
fn series(found: &Value) -> Value {
    let result = &found["result"];
    let Some(list) = result.as_array() else {
        // A scalar or string answers as it is.
        return json!({"type": found["resultType"], "result": result});
    };
    json!({
        "type": found["resultType"],
        "result": list.iter().take(SERIES).collect::<Vec<_>>(),
        "more": list.len().saturating_sub(SERIES),
    })
}

async fn query(cx: &Context, input: Value) -> Result<Value, Error> {
    let query: Query = crate::input(input)?;
    let mut form = vec![("query", query.query)];
    form.extend(query.time.map(|time| ("time", time)));
    let request = api(cx, "url", Method::POST, "/api/v1/query")?.form(&form);
    Ok(series(&data(cx, request).await?))
}

async fn query_range(cx: &Context, input: Value) -> Result<Value, Error> {
    let range: Range = crate::input(input)?;
    let hours = range.hours.unwrap_or(1).clamp(1, LONGEST_HOURS);
    let end = (crate::dav::now_nanos() / 1_000_000_000) as u64;
    let step = (hours * 3600).div_ceil(POINTS);
    let form = [
        ("query", range.query),
        ("start", (end - hours * 3600).to_string()),
        ("end", end.to_string()),
        ("step", step.to_string()),
    ];
    let request = api(cx, "url", Method::POST, "/api/v1/query_range")?.form(&form);
    let mut shown = series(&data(cx, request).await?);
    shown["step_seconds"] = json!(step);
    Ok(shown)
}

async fn alerts(cx: &Context) -> Result<Vec<Value>, Error> {
    let found = data(cx, api(cx, "url", Method::GET, "/api/v1/alerts")?).await?;
    let list = found["alerts"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    Ok(list
        .iter()
        .map(|alert| {
            json!({
                "name": alert["labels"]["alertname"],
                "state": alert["state"],
                "labels": alert["labels"],
                "summary": alert["annotations"]["summary"],
                "description": alert["annotations"]["description"],
                "active_since": alert["activeAt"],
                "value": alert["value"],
            })
        })
        .collect())
}

/// What was firing and which targets were down at the last poll.
#[derive(Deserialize, Serialize)]
struct Seen {
    firing: Vec<String>,
    down: Vec<String>,
}

async fn poll(cx: &Context, cursor: Option<&str>) -> Result<Poll, Error> {
    // An unreadable cursor starts over quietly rather than reporting everything as new.
    let seen: Option<Seen> = cursor.and_then(|cursor| serde_json::from_str(cursor).ok());
    let firing: Vec<Value> = alerts(cx)
        .await?
        .into_iter()
        .filter(|alert| alert["state"] == "firing")
        .collect();
    let request = api(cx, "url", Method::GET, "/api/v1/targets")?.query(&[("state", "active")]);
    let found = data(cx, request).await?;
    let down: Vec<&Value> = found["activeTargets"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|target| target["health"] == "down")
        .collect();
    let now = Seen {
        firing: firing.iter().map(key).collect(),
        down: down.iter().map(|target| target_key(target)).collect(),
    };
    let mut events = Vec::new();
    if let Some(seen) = &seen {
        events.extend(
            firing
                .iter()
                .filter(|alert| !seen.firing.contains(&key(alert)))
                .map(event),
        );
        events.extend(
            seen.firing
                .iter()
                .filter(|key| !now.firing.contains(key))
                .map(|key| resolved(key)),
        );
        events.extend(
            down.iter()
                .filter(|target| !seen.down.contains(&target_key(target)))
                .map(|target| target_down(target)),
        );
    }
    Ok(Poll {
        events,
        cursor: Some(json!(now).to_string()),
    })
}

fn target_key(target: &Value) -> String {
    target["scrapeUrl"].as_str().unwrap_or_default().to_owned()
}

/// A firing alert's key holds its labels, which is all that is left once it stops.
fn resolved(key: &str) -> Event {
    let (labels, active) = key.rsplit_once('@').unwrap_or((key, ""));
    let labels: Value = serde_json::from_str(labels).unwrap_or_default();
    let name = labels["alertname"].as_str().unwrap_or("alert");
    Event {
        kind: "alert.resolved",
        id: format!("{key}@resolved"),
        summary: format!("{name} resolved").chars().take(200).collect(),
        data: json!({"name": name, "labels": labels, "active_since": active}),
    }
}

fn target_down(target: &Value) -> Event {
    let instance = target["labels"]["instance"].as_str().unwrap_or("a target");
    let error = target["lastError"]
        .as_str()
        .filter(|error| !error.is_empty());
    Event {
        kind: "target.down",
        // Down again after recovering is a new event.
        id: format!(
            "{}@{}",
            target_key(target),
            target["lastScrape"].as_str().unwrap_or_default()
        ),
        summary: format!(
            "{instance} is down{}",
            error.map(|error| format!(": {error}")).unwrap_or_default()
        )
        .chars()
        .take(200)
        .collect(),
        data: json!({
            "job": target["labels"]["job"],
            "instance": instance,
            "last_error": error,
            "last_scrape": target["lastScrape"],
        }),
    }
}

/// An alert's identity: its labels and when it became active, so firing again is new.
fn key(alert: &Value) -> String {
    format!(
        "{}@{}",
        alert["labels"],
        alert["active_since"].as_str().unwrap_or_default()
    )
}

fn event(alert: &Value) -> Event {
    let name = alert["name"].as_str().unwrap_or("alert");
    let summary = alert["summary"]
        .as_str()
        .map(|summary| format!(": {summary}"));
    Event {
        kind: "alert.firing",
        id: key(alert),
        summary: format!("{name} is firing{}", summary.unwrap_or_default())
            .chars()
            .take(200)
            .collect(),
        data: alert.clone(),
    }
}

async fn targets(cx: &Context, input: Value) -> Result<Value, Error> {
    let wanted: Targets = crate::input(input)?;
    let request = api(cx, "url", Method::GET, "/api/v1/targets")?.query(&[("state", "active")]);
    let found = data(cx, request).await?;
    let list = found["activeTargets"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let shown: Vec<Value> = list
        .iter()
        .filter(|target| wanted.all || target["health"] != "up")
        .map(|target| {
            json!({
                "job": target["labels"]["job"],
                "instance": target["labels"]["instance"],
                "health": target["health"],
                "last_error": target["lastError"],
                "last_scrape": target["lastScrape"],
            })
        })
        .collect();
    let total = shown.len();
    Ok(json!({
        "targets": shown.into_iter().take(SERIES).collect::<Vec<_>>(),
        "more": total.saturating_sub(SERIES),
    }))
}

async fn silence(cx: &Context, input: Value) -> Result<Value, Error> {
    let silence: Silence = crate::input(input)?;
    let mut matchers = Vec::new();
    for (name, value) in &silence.labels {
        let value = value
            .as_str()
            .ok_or_else(|| Error::Invalid(format!("label {name} needs a text value")))?;
        matchers.push(json!({"name": name, "value": value, "isRegex": false, "isEqual": true}));
    }
    let now = (crate::dav::now_nanos() / 1_000_000_000) as i64;
    let hours = silence.hours.clamp(1, LONGEST_HOURS) as i64;
    let body = json!({
        "matchers": matchers,
        "startsAt": crate::dav::stamp(now),
        "endsAt": crate::dav::stamp(now + hours * 3600),
        "createdBy": "Cubebot",
        "comment": silence.comment,
    });
    let request = api(cx, "alertmanager_url", Method::POST, "/api/v2/silences")?.json(&body);
    let made = cx.json(request).await?;
    Ok(json!({"silence_id": made["silenceID"], "ends_at": body["endsAt"]}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Credential,
        testing::{Exchange, Fixture},
    };

    fn cx(fixture: &Fixture, fields: &[(&str, &str)]) -> Context {
        let credential = Credential::Fields {
            fields: fields
                .iter()
                .map(|(k, v)| ((*k).into(), (*v).into()))
                .collect(),
        };
        let config = json!({"url": fixture.origin(), "alertmanager_url": fixture.origin()});
        Context::new(config, credential).with_origin(&fixture.origin())
    }

    /// Answers recorded from Prometheus 3.5.0 and Alertmanager 0.28.1, with a `node` job whose
    /// target is unreachable and a TargetDown rule on `up == 0`.
    fn recorded(name: &str) -> Value {
        let path = format!(
            "{}/fixtures/prometheus/{name}.json",
            env!("CARGO_MANIFEST_DIR")
        );
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    #[tokio::test]
    async fn queries_answer_series_and_a_bad_query_says_why() {
        let fixture = Fixture::start(vec![
            Exchange::new("POST", "/api/v1/query", 200, recorded("query")),
            Exchange::new("POST", "/api/v1/query", 400, recorded("bad_query")),
            Exchange::new("POST", "/api/v1/query_range", 200, recorded("range")),
        ])
        .await;
        let cx = cx(
            &fixture,
            &[("username", "admin"), ("password", "secret-password")],
        );
        let up = Prometheus
            .call(&cx, "query", json!({"query": "up"}))
            .await
            .unwrap();
        assert_eq!(up["type"], "vector");
        assert_eq!(up["result"].as_array().unwrap().len(), 2);
        let bad = Prometheus
            .call(&cx, "query", json!({"query": "up =="}))
            .await;
        assert!(
            matches!(&bad, Err(Error::Invalid(reason)) if reason.contains("parse error")),
            "{bad:?}"
        );
        let range = Prometheus
            .call(&cx, "query_range", json!({"query": "up{job=\"node\"}"}))
            .await
            .unwrap();
        assert_eq!(range["type"], "matrix");
        assert_eq!(range["step_seconds"], 30);
        let seen = fixture.finish().await;
        assert_eq!(seen[0].text(), "query=up");
        assert!(
            seen[0]
                .header("authorization")
                .unwrap()
                .starts_with("Basic ")
        );
        assert!(seen[2].text().ends_with("&step=30"));
    }

    #[tokio::test]
    async fn alerts_and_down_targets_are_brief() {
        let fixture = Fixture::start(vec![
            Exchange::new("GET", "/api/v1/alerts", 200, recorded("alerts")),
            Exchange::new(
                "GET",
                "/api/v1/targets?state=active",
                200,
                recorded("targets"),
            ),
            Exchange::new(
                "GET",
                "/api/v1/targets?state=active",
                200,
                recorded("targets"),
            ),
        ])
        .await;
        let cx = cx(&fixture, &[("token", "bearer-token")]);
        let alerts = Prometheus
            .call(&cx, "list_alerts", json!({}))
            .await
            .unwrap();
        assert_eq!(alerts["alerts"][0]["name"], "TargetDown");
        assert_eq!(alerts["alerts"][0]["summary"], "nas.lan:9100 is down");
        let down = Prometheus
            .call(&cx, "list_targets", json!({}))
            .await
            .unwrap();
        assert_eq!(down["targets"].as_array().unwrap().len(), 1);
        assert_eq!(down["targets"][0]["instance"], "nas.lan:9100");
        let all = Prometheus
            .call(&cx, "list_targets", json!({"all": true}))
            .await
            .unwrap();
        assert_eq!(all["targets"].as_array().unwrap().len(), 2);
        let seen = fixture.finish().await;
        assert_eq!(seen[0].header("authorization"), Some("Bearer bearer-token"));
    }

    #[tokio::test]
    async fn silences_go_to_alertmanager_and_need_its_address() {
        let fixture = Fixture::start(vec![Exchange::new(
            "POST",
            "/api/v2/silences",
            200,
            recorded("silence"),
        )])
        .await;
        let input = json!({"labels": {"alertname": "TargetDown"}, "hours": 2, "comment": "NAS is being rebuilt"});
        let made = Prometheus
            .call(&cx(&fixture, &[]), "silence_alert", input.clone())
            .await
            .unwrap();
        assert_eq!(made["silence_id"], "0d0a8d80-7031-4fae-bf83-baa51dcc55c1");
        let sent = fixture.finish().await[0].json();
        assert_eq!(
            sent["matchers"],
            json!([{"name": "alertname", "value": "TargetDown", "isRegex": false, "isEqual": true}])
        );
        assert_eq!(sent["createdBy"], "Cubebot");
        let fixture = Fixture::start(Vec::new()).await;
        let only_prometheus = Context::new(
            json!({"url": fixture.origin()}),
            Credential::Fields {
                fields: Default::default(),
            },
        );
        let refused = Prometheus
            .call(&only_prometheus, "silence_alert", input)
            .await;
        assert!(matches!(refused, Err(Error::Forbidden(_))));
        assert!(fixture.finish().await.is_empty());
    }

    #[tokio::test]
    async fn poll_reports_firing_resolved_and_down_once_each() {
        let firing = recorded("alerts");
        let none = json!({"status": "success", "data": {"alerts": []}});
        let targets = recorded("targets");
        let healthy = json!({"status": "success", "data": {"activeTargets": []}});
        let alerts = "/api/v1/alerts";
        let active = "/api/v1/targets?state=active";
        let fixture = Fixture::start(vec![
            Exchange::new("GET", alerts, 200, none.clone()),
            Exchange::new("GET", active, 200, healthy.clone()),
            Exchange::new("GET", alerts, 200, firing.clone()),
            Exchange::new("GET", active, 200, targets.clone()),
            Exchange::new("GET", alerts, 200, firing),
            Exchange::new("GET", active, 200, targets),
            Exchange::new("GET", alerts, 200, none),
            Exchange::new("GET", active, 200, healthy),
        ])
        .await;
        let cx = cx(&fixture, &[]);
        let quiet = Prometheus.poll(&cx, None).await.unwrap();
        assert!(quiet.events.is_empty());
        let fired = Prometheus.poll(&cx, quiet.cursor.as_deref()).await.unwrap();
        let kinds: Vec<&str> = fired.events.iter().map(|event| event.kind).collect();
        assert_eq!(kinds, ["alert.firing", "target.down"]);
        assert_eq!(
            fired.events[0].summary,
            "TargetDown is firing: nas.lan:9100 is down"
        );
        assert!(fired.events[1].summary.starts_with("nas.lan:9100 is down"));
        let again = Prometheus.poll(&cx, fired.cursor.as_deref()).await.unwrap();
        assert!(again.events.is_empty());
        let cleared = Prometheus.poll(&cx, again.cursor.as_deref()).await.unwrap();
        assert_eq!(cleared.events.len(), 1);
        assert_eq!(cleared.events[0].kind, "alert.resolved");
        assert_eq!(cleared.events[0].summary, "TargetDown resolved");
        assert_eq!(cleared.events[0].data["labels"]["instance"], "nas.lan:9100");
        let declared: Vec<&str> = MANIFEST.events.iter().map(|spec| spec.kind).collect();
        assert!(kinds.iter().all(|kind| declared.contains(kind)));
        fixture.finish().await;
    }

    /// Every tool and the poll against real servers: set `CUBEBOT_LIVE_PROMETHEUS_URL` and
    /// `CUBEBOT_LIVE_ALERTMANAGER_URL`, then run
    /// `cargo test -p cubebot-connectors live_prometheus -- --ignored`. It adds a one-hour silence.
    #[tokio::test]
    #[ignore = "needs Prometheus and Alertmanager"]
    async fn live_prometheus() {
        let env = |key: &str| std::env::var(format!("CUBEBOT_LIVE_{key}_URL")).unwrap();
        let config = json!({"url": env("PROMETHEUS"), "alertmanager_url": env("ALERTMANAGER")});
        let cx = Context::new(
            config,
            Credential::Fields {
                fields: Default::default(),
            },
        );
        println!("check: {:?}", Prometheus.check(&cx).await.unwrap());
        for (tool, input) in [
            ("query", json!({"query": "up"})),
            ("query_range", json!({"query": "up", "hours": 1})),
            ("list_alerts", json!({})),
            ("list_targets", json!({"all": true})),
            (
                "silence_alert",
                json!({"labels": {"alertname": "CubebotLiveTest"}, "hours": 1, "comment": "live test"}),
            ),
        ] {
            let answer = Prometheus.call(&cx, tool, input).await.unwrap();
            println!(
                "{tool}: {}",
                answer.to_string().chars().take(200).collect::<String>()
            );
        }
        println!(
            "poll: {:?}",
            Prometheus.poll(&cx, Some("[]")).await.unwrap().events
        );
    }
}
