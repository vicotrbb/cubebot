//! Sentry's API (https://docs.sentry.io/api/) with a user auth token, on sentry.io, its EU region
//! or a self-hosted server. Agents read issues with their latest stack trace, resolve, ignore or
//! assign them, and hear about new ones.
use crate::{
    Account, Answer, Auth, Category, Connector, Context, Error, Event, EventSpec, Field, FieldKind,
    Level, Manifest, Poll, Risk, Step, ToolSpec,
};
use reqwest::{Method, RequestBuilder};
use serde::Deserialize;
use serde_json::{Value, json};

const SENTRY: &str = "https://sentry.io";
/// Frames of the latest event's stack trace shown, innermost last as Sentry orders them.
const FRAMES: usize = 30;

pub struct Sentry;

static MANIFEST: Manifest = Manifest {
    id: "sentry",
    name: "Sentry",
    description: "Read Sentry issues and their stack traces, resolve or assign them, and hear about new ones.",
    category: Category::Dev,
    auth: &[Auth::ApiKey {
        fields: &[Field {
            key: "token",
            label: "User auth token",
            kind: FieldKind::Secret,
            required: true,
            placeholder: "sntryu_…",
            help: "From User settings › Personal Tokens, with the scopes in the guide.",
        }],
    }],
    config: &[
        Field {
            key: "organization",
            label: "Organization slug",
            kind: FieldKind::Text,
            required: true,
            placeholder: "acme",
            help: "As in https://acme.sentry.io or sentry.io/organizations/acme.",
        },
        Field {
            key: "url",
            label: "Server address",
            kind: FieldKind::Url,
            required: false,
            placeholder: "https://sentry.io",
            help: "Only for the EU region (https://de.sentry.io) or a self-hosted Sentry.",
        },
    ],
    products: &[],
    tools: &[
        ToolSpec {
            name: "list_issues",
            description: "Issues matching a Sentry search, such as is:unresolved project:api level:error; unresolved ones when absent, most recent first.",
            risk: Risk::Read,
            product: None,
            input: r#"{"type":"object","properties":{"query":{"type":"string"},"period":{"type":"string","enum":["1h","24h","7d","14d","30d","90d"],"description":"How far back events count; 14d when absent."},"limit":{"type":"integer","minimum":1,"maximum":100}},"additionalProperties":false}"#,
        },
        ToolSpec {
            name: "get_issue",
            description: "An issue with its counts, tags and its latest event's exception and stack trace.",
            risk: Risk::Read,
            product: None,
            input: r#"{"type":"object","properties":{"issue":{"type":"string","description":"The issue's numeric id."}},"required":["issue"],"additionalProperties":false}"#,
        },
        ToolSpec {
            name: "update_issue",
            description: "Resolve, ignore or reopen an issue, or assign it to a user (email or username) or team (#team).",
            risk: Risk::Write,
            product: None,
            input: r#"{"type":"object","properties":{"issue":{"type":"string"},"status":{"type":"string","enum":["resolved","ignored","unresolved"]},"assign_to":{"type":"string","description":"Empty to unassign."}},"required":["issue"],"additionalProperties":false}"#,
        },
    ],
    events: &[EventSpec {
        kind: "issue.created",
        description: "A new issue was first seen.",
        product: None,
    }],
    level: Level::Write,
    guide: &[Step {
        title: "Create a personal token",
        body: "In Sentry open User settings › Personal Tokens, create a token with the scopes below and copy it. Enter your organization's slug; for the EU region or a self-hosted Sentry, enter its address too.",
        link: Some("https://sentry.io/settings/account/api/auth-tokens/"),
        copy: Some("org:read\nproject:read\nevent:read\nevent:write"),
    }],
    warning: None,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Issues {
    query: Option<String>,
    period: Option<String>,
    limit: Option<u8>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Issue {
    issue: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    issue: String,
    status: Option<String>,
    assign_to: Option<String>,
}

impl Connector for Sentry {
    fn manifest(&self) -> &'static Manifest {
        &MANIFEST
    }

    fn check<'a>(&'a self, cx: &'a Context) -> Answer<'a, Account> {
        Box::pin(async move {
            let found = cx.json(api(cx, Method::GET, "/")?).await?;
            let name = found["name"].as_str().unwrap_or("Sentry organization");
            Ok(Account { name: name.into() })
        })
    }

    fn call<'a>(&'a self, cx: &'a Context, tool: &'a str, input: Value) -> Answer<'a, Value> {
        Box::pin(async move {
            match tool {
                "list_issues" => list(cx, input).await,
                "get_issue" => get(cx, input).await,
                "update_issue" => update(cx, input).await,
                _ => Err(Error::UnknownTool),
            }
        })
    }

    /// Issues first seen after the newest one seen before.
    fn poll<'a>(&'a self, cx: &'a Context, cursor: Option<&'a str>) -> Answer<'a, Poll> {
        Box::pin(async move {
            let query = [("query", "is:unresolved"), ("sort", "new"), ("limit", "25")];
            let found = cx
                .json(api(cx, Method::GET, "/issues/")?.query(&query))
                .await?;
            let issues = found.as_array().map(Vec::as_slice).unwrap_or_default();
            let first_seen =
                |issue: &Value| issue["firstSeen"].as_str().unwrap_or_default().to_owned();
            let newest = issues.iter().map(first_seen).max();
            let events = match cursor {
                Some(since) => issues
                    .iter()
                    .filter(|issue| first_seen(issue).as_str() > since)
                    .map(event)
                    .collect(),
                None => Vec::new(),
            };
            Ok(Poll {
                events,
                cursor: newest
                    .or_else(|| cursor.map(str::to_owned))
                    .or(Some(String::new())),
            })
        })
    }
}

/// A request to `/api/0/organizations/<organization><path>`.
fn api(cx: &Context, method: Method, path: &str) -> Result<RequestBuilder, Error> {
    let organization = cx
        .setting("organization")
        .filter(|slug| {
            slug.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        })
        .ok_or_else(|| Error::Invalid("the connection has no valid organization slug".into()))?;
    let server = cx.setting("url").unwrap_or(SENTRY).trim_end_matches('/');
    let url = format!("{server}/api/0/organizations/{organization}{path}");
    Ok(cx.request(method, &url)?.bearer_auth(cx.token()?))
}

/// Sentry's issue ids are numbers; anything else could change the path.
fn numeric(id: &str) -> Result<&str, Error> {
    (!id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
        .then_some(id)
        .ok_or_else(|| Error::Invalid(format!("{id:?} is not an issue's numeric id")))
}

fn issue(issue: &Value) -> Value {
    json!({
        "id": issue["id"],
        "short_id": issue["shortId"],
        "title": issue["title"],
        "culprit": issue["culprit"],
        "level": issue["level"],
        "status": issue["status"],
        "project": issue["project"]["slug"],
        "events": issue["count"],
        "users": issue["userCount"],
        "first_seen": issue["firstSeen"],
        "last_seen": issue["lastSeen"],
        "assigned_to": issue["assignedTo"]["name"],
        "url": issue["permalink"],
    })
}

fn event(found: &Value) -> Event {
    Event {
        kind: "issue.created",
        id: found["id"].as_str().unwrap_or_default().into(),
        summary: format!(
            "{} in {}: {}",
            found["shortId"].as_str().unwrap_or("New issue"),
            found["project"]["slug"].as_str().unwrap_or("Sentry"),
            found["title"].as_str().unwrap_or_default()
        )
        .chars()
        .take(200)
        .collect(),
        data: issue(found),
    }
}

async fn list(cx: &Context, input: Value) -> Result<Value, Error> {
    let issues: Issues = crate::input(input)?;
    let query = [
        (
            "query",
            issues.query.unwrap_or_else(|| "is:unresolved".into()),
        ),
        ("statsPeriod", issues.period.unwrap_or_else(|| "14d".into())),
        (
            "limit",
            issues.limit.unwrap_or(25).clamp(1, 100).to_string(),
        ),
    ];
    let found = cx
        .json(api(cx, Method::GET, "/issues/")?.query(&query))
        .await?;
    let found = found.as_array().map(Vec::as_slice).unwrap_or_default();
    Ok(json!({"issues": found.iter().map(issue).collect::<Vec<_>>()}))
}

/// The latest event's exceptions, each with its last frames.
fn exceptions(event: &Value) -> Vec<Value> {
    let entries = event["entries"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let values = entries
        .iter()
        .filter(|entry| entry["type"] == "exception")
        .flat_map(|entry| entry["data"]["values"].as_array().into_iter().flatten());
    values
        .map(|value| {
            let frames = value["stacktrace"]["frames"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default();
            let shown: Vec<Value> = frames[frames.len().saturating_sub(FRAMES)..]
                .iter()
                .map(|frame| {
                    json!({
                        "file": frame["filename"],
                        "function": frame["function"],
                        "line": frame["lineNo"],
                        "in_app": frame["inApp"],
                    })
                })
                .collect();
            json!({"type": value["type"], "value": value["value"], "frames": shown})
        })
        .collect()
}

async fn get(cx: &Context, input: Value) -> Result<Value, Error> {
    let wanted: Issue = crate::input(input)?;
    let path = format!("/issues/{}/", numeric(&wanted.issue)?);
    let found = cx.json(api(cx, Method::GET, &path)?).await?;
    let latest = cx
        .json(api(cx, Method::GET, &format!("{path}events/latest/"))?)
        .await?;
    let mut shown = issue(&found);
    shown["latest_event"] = json!({
        "id": latest["eventID"],
        "at": latest["dateCreated"],
        "message": latest["message"],
        "tags": latest["tags"],
        "exceptions": exceptions(&latest),
    });
    Ok(shown)
}

async fn update(cx: &Context, input: Value) -> Result<Value, Error> {
    let change: Change = crate::input(input)?;
    let path = format!("/issues/{}/", numeric(&change.issue)?);
    let mut body = json!({});
    if let Some(status) = change.status {
        body["status"] = json!(status);
    }
    if let Some(assignee) = change.assign_to {
        body["assignedTo"] = json!(assignee);
    }
    if body == json!({}) {
        return Err(Error::Invalid("give a status or assign_to".into()));
    }
    let changed = cx.json(api(cx, Method::PUT, &path)?.json(&body)).await?;
    Ok(
        json!({"id": change.issue, "status": changed["status"], "assigned_to": changed["assignedTo"]["name"]}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Credential,
        testing::{Exchange, Fixture},
    };

    const ORG: &str = "/api/0/organizations/acme";

    fn cx(fixture: &Fixture, url: Option<String>) -> Context {
        let credential = Credential::Fields {
            fields: [("token".into(), "sntryu_sentry-user-token".into())].into(),
        };
        let config = json!({"organization": "acme", "url": url});
        Context::new(config, credential).with_origin(&fixture.origin())
    }

    /// Answers shaped from Sentry's API reference examples; there is no Sentry to record from here.
    fn recorded(name: &str) -> Value {
        let path = format!("{}/fixtures/sentry/{name}.json", env!("CARGO_MANIFEST_DIR"));
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    #[tokio::test]
    async fn issues_are_listed_from_sentry_io_and_read_with_their_stack_trace() {
        let fixture = Fixture::start(vec![
            Exchange::new("GET", &format!("/sentry.io{ORG}/issues/?query=is%3Aunresolved+level%3Aerror&statsPeriod=24h&limit=25"), 200, recorded("issues")),
            Exchange::new("GET", &format!("/sentry.io{ORG}/issues/6012345678/"), 200, recorded("issue")),
            Exchange::new("GET", &format!("/sentry.io{ORG}/issues/6012345678/events/latest/"), 200, recorded("latest")),
        ])
        .await;
        let cx = cx(&fixture, None);
        let input = json!({"query": "is:unresolved level:error", "period": "24h"});
        let listed = Sentry.call(&cx, "list_issues", input).await.unwrap();
        assert_eq!(listed["issues"][0]["short_id"], "API-3F");
        assert_eq!(listed["issues"][0]["project"], "api");
        let read = Sentry
            .call(&cx, "get_issue", json!({"issue": "6012345678"}))
            .await
            .unwrap();
        let exception = &read["latest_event"]["exceptions"][0];
        assert_eq!(exception["type"], "KeyError");
        assert_eq!(
            exception["frames"][1],
            json!({"file": "payments/ledger.py", "function": "post_entry", "line": 41, "in_app": true})
        );
        let seen = fixture.finish().await;
        assert_eq!(
            seen[0].header("authorization"),
            Some("Bearer sntryu_sentry-user-token")
        );
    }

    #[tokio::test]
    async fn an_issue_is_resolved_or_assigned_on_a_self_hosted_server() {
        let fixture = Fixture::start(vec![Exchange::new(
            "PUT",
            &format!("{ORG}/issues/6012345678/"),
            200,
            json!({"status": "resolved", "assignedTo": {"type": "user", "name": "ana@acme.dev"}}),
        )])
        .await;
        let cx = cx(&fixture, Some(fixture.origin()));
        let input =
            json!({"issue": "6012345678", "status": "resolved", "assign_to": "ana@acme.dev"});
        let changed = Sentry.call(&cx, "update_issue", input).await.unwrap();
        assert_eq!(changed["assigned_to"], "ana@acme.dev");
        let sent = fixture.finish().await[0].json();
        assert_eq!(
            sent,
            json!({"status": "resolved", "assignedTo": "ana@acme.dev"})
        );
    }

    #[tokio::test]
    async fn poll_reports_issues_first_seen_after_the_newest_one_known() {
        let issues = recorded("issues");
        let path = format!("/sentry.io{ORG}/issues/?query=is%3Aunresolved&sort=new&limit=25");
        let fixture = Fixture::start(vec![
            Exchange::new("GET", &path, 200, json!([issues[1]])),
            Exchange::new("GET", &path, 200, issues),
        ])
        .await;
        let cx = cx(&fixture, None);
        let start = Sentry.poll(&cx, None).await.unwrap();
        assert!(start.events.is_empty());
        assert_eq!(start.cursor.as_deref(), Some("2026-11-28T09:01:12.000000Z"));
        let polled = Sentry.poll(&cx, start.cursor.as_deref()).await.unwrap();
        assert_eq!(polled.events.len(), 1);
        assert_eq!(
            polled.events[0].summary,
            "API-3F in api: KeyError: 'currency'"
        );
        fixture.finish().await;
    }

    #[tokio::test]
    async fn ids_and_slugs_never_change_the_path() {
        let fixture = Fixture::start(Vec::new()).await;
        let cx = cx(&fixture, None);
        let refused = Sentry
            .call(&cx, "get_issue", json!({"issue": "../../"}))
            .await;
        assert!(matches!(refused, Err(Error::Invalid(_))));
        let nothing = Sentry
            .call(&cx, "update_issue", json!({"issue": "1"}))
            .await;
        assert!(matches!(nothing, Err(Error::Invalid(_))));
        let bad_org = Context::new(
            json!({"organization": "acme/../x"}),
            Credential::Fields {
                fields: Default::default(),
            },
        );
        let refused = Sentry.call(&bad_org, "list_issues", json!({})).await;
        assert!(matches!(refused, Err(Error::Invalid(_))));
        assert!(fixture.finish().await.is_empty());
    }

    /// The read tools and the poll against a real organization: set `CUBEBOT_LIVE_SENTRY_TOKEN`
    /// and `CUBEBOT_LIVE_SENTRY_ORGANIZATION`, then run
    /// `cargo test -p cubebot-connectors live_sentry -- --ignored`.
    #[tokio::test]
    #[ignore = "needs a Sentry organization"]
    async fn live_sentry() {
        let env = |key: &str| std::env::var(format!("CUBEBOT_LIVE_SENTRY_{key}")).unwrap();
        let credential = Credential::Fields {
            fields: [("token".into(), env("TOKEN"))].into(),
        };
        let cx = Context::new(json!({"organization": env("ORGANIZATION")}), credential);
        println!("check: {:?}", Sentry.check(&cx).await.unwrap());
        let listed = Sentry
            .call(&cx, "list_issues", json!({"limit": 1}))
            .await
            .unwrap();
        println!("list_issues: {listed}");
        if let Some(id) = listed["issues"][0]["id"].as_str() {
            println!(
                "get_issue: {}",
                Sentry
                    .call(&cx, "get_issue", json!({"issue": id}))
                    .await
                    .unwrap()
            );
        }
        println!("poll: {:?}", Sentry.poll(&cx, None).await.unwrap().cursor);
    }
}
