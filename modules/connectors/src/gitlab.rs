//! GitLab's REST API (https://docs.gitlab.com/api/rest/) with a personal, project or group access
//! token, on gitlab.com or a self-managed instance. Projects are named by their path, such as
//! `acme/api`, which goes into URLs percent-encoded as GitLab asks.
use crate::{
    Account, Answer, Auth, Category, Connector, Context, Error, Event, EventSpec, Field, FieldKind,
    Level, Manifest, Poll, Risk, Step, ToolSpec,
    github::{LONGEST, clip},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use reqwest::{Method, RequestBuilder, Url};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const GITLAB: &str = "https://gitlab.com";
/// The most characters of each failed job's log, from its end.
const LONGEST_LOG: usize = 12_000;

pub struct Gitlab;

/// A tool's input schema: an object with `project` and the rest given.
macro_rules! concat_schema {
    ($rest:literal) => {
        concat!(
            r#"{"type":"object","properties":{"project":{"type":"string","description":"The project's path, such as acme/api."}"#,
            $rest
        )
    };
}

static MANIFEST: Manifest = Manifest {
    id: "gitlab",
    name: "GitLab",
    description: "Issues, merge requests, files and pipelines on gitlab.com or your own GitLab.",
    category: Category::Dev,
    auth: &[Auth::ApiKey {
        fields: &[Field {
            key: "token",
            label: "Access token",
            kind: FieldKind::Secret,
            required: true,
            placeholder: "glpat-…",
            help: "A personal, project or group access token with the api scope.",
        }],
    }],
    config: &[Field {
        key: "url",
        label: "Server address",
        kind: FieldKind::Url,
        required: false,
        placeholder: "https://gitlab.com",
        help: "Only for a self-managed GitLab: the address you open it at.",
    }],
    products: &[],
    tools: &[
        ToolSpec {
            name: "search_projects",
            description: "Projects the account is a member of whose name or path contains a text.",
            risk: Risk::Read,
            product: None,
            input: r#"{"type":"object","properties":{"query":{"type":"string"},"limit":{"type":"integer","minimum":1,"maximum":100}},"required":["query"],"additionalProperties":false}"#,
        },
        ToolSpec {
            name: "list_issues",
            description: "A project's issues, newest first, by state, labels or assignee.",
            risk: Risk::Read,
            product: None,
            input: concat_schema!(
                r#","state":{"type":"string","enum":["opened","closed","all"]},"labels":{"type":"string","description":"Comma-separated label names."},"assignee":{"type":"string","description":"A username."},"limit":{"type":"integer","minimum":1,"maximum":100}},"required":["project"],"additionalProperties":false}"#
            ),
        },
        ToolSpec {
            name: "list_merge_requests",
            description: "A project's merge requests, newest first, with their branches.",
            risk: Risk::Read,
            product: None,
            input: concat_schema!(
                r#","state":{"type":"string","enum":["opened","merged","closed","all"]},"limit":{"type":"integer","minimum":1,"maximum":100}},"required":["project"],"additionalProperties":false}"#
            ),
        },
        ToolSpec {
            name: "get_issue",
            description: "An issue or merge request with its description and its most recent comments.",
            risk: Risk::Read,
            product: None,
            input: concat_schema!(
                r#","number":{"type":"integer","minimum":1,"description":"The issue's or merge request's number in the project (its iid)."},"merge_request":{"type":"boolean","description":"The number is a merge request's."}},"required":["project","number"],"additionalProperties":false}"#
            ),
        },
        ToolSpec {
            name: "get_merge_request_diff",
            description: "A merge request's changes as unified diffs per file, cut short when very large.",
            risk: Risk::Read,
            product: None,
            input: concat_schema!(
                r#","number":{"type":"integer","minimum":1}},"required":["project","number"],"additionalProperties":false}"#
            ),
        },
        ToolSpec {
            name: "get_file",
            description: "A file's text at a branch, tag or commit.",
            risk: Risk::Read,
            product: None,
            input: concat_schema!(
                r#","path":{"type":"string","description":"Such as src/main.rs."},"ref":{"type":"string","description":"A branch, tag or commit; the default branch when absent."}},"required":["project","path"],"additionalProperties":false}"#
            ),
        },
        ToolSpec {
            name: "list_pipelines",
            description: "A project's latest CI pipelines with their status, branch and commit.",
            risk: Risk::Read,
            product: None,
            input: concat_schema!(
                r#","ref":{"type":"string","description":"Only this branch or tag."},"status":{"type":"string","enum":["running","pending","success","failed","canceled"]},"limit":{"type":"integer","minimum":1,"maximum":50}},"required":["project"],"additionalProperties":false}"#
            ),
        },
        ToolSpec {
            name: "failed_job_logs",
            description: "A pipeline's failed jobs, each with the end of its log, to see why it failed.",
            risk: Risk::Read,
            product: None,
            input: concat_schema!(
                r#","pipeline":{"type":"integer","minimum":1}},"required":["project","pipeline"],"additionalProperties":false}"#
            ),
        },
        ToolSpec {
            name: "create_issue",
            description: "Open an issue with a title, a Markdown description and labels.",
            risk: Risk::Write,
            product: None,
            input: concat_schema!(
                r#","title":{"type":"string"},"description":{"type":"string"},"labels":{"type":"string","description":"Comma-separated label names."}},"required":["project","title"],"additionalProperties":false}"#
            ),
        },
        ToolSpec {
            name: "update_issue",
            description: "Change an issue's title, description or labels, or close or reopen it.",
            risk: Risk::Write,
            product: None,
            input: concat_schema!(
                r#","number":{"type":"integer","minimum":1},"title":{"type":"string"},"description":{"type":"string"},"labels":{"type":"string","description":"Comma-separated; replaces the current ones."},"state_event":{"type":"string","enum":["close","reopen"]}},"required":["project","number"],"additionalProperties":false}"#
            ),
        },
        ToolSpec {
            name: "comment",
            description: "Comment on an issue or merge request; participants are notified.",
            risk: Risk::Send,
            product: None,
            input: concat_schema!(
                r#","number":{"type":"integer","minimum":1},"merge_request":{"type":"boolean"},"body":{"type":"string","description":"Markdown."}},"required":["project","number","body"],"additionalProperties":false}"#
            ),
        },
        // Send: opening a merge request asks reviewers and starts its pipeline.
        ToolSpec {
            name: "create_merge_request",
            description: "Open a merge request from an existing branch; reviewers are asked and the pipeline starts.",
            risk: Risk::Send,
            product: None,
            input: concat_schema!(
                r#","source_branch":{"type":"string"},"target_branch":{"type":"string"},"title":{"type":"string"},"description":{"type":"string"}},"required":["project","source_branch","target_branch","title"],"additionalProperties":false}"#
            ),
        },
    ],
    events: &[
        EventSpec {
            kind: "issue.assigned",
            description: "An issue or merge request was assigned to the account.",
            product: None,
        },
        EventSpec {
            kind: "review.requested",
            description: "The account was asked to review a merge request.",
            product: None,
        },
        EventSpec {
            kind: "pipeline.failed",
            description: "A pipeline the account started or owns failed.",
            product: None,
        },
        EventSpec {
            kind: "comment.mentioned",
            description: "Someone mentioned the account in an issue, merge request or comment.",
            product: None,
        },
        EventSpec {
            kind: "todo.created",
            description: "Any other new to-do, such as a merge request that can no longer merge.",
            product: None,
        },
    ],
    level: Level::Full,
    guide: &[Step {
        title: "Create an access token",
        body: "In GitLab open Preferences › Access tokens, add a token named Cubebot with the api scope, and copy it. A project or group token limits agents to that project or group. For a self-managed GitLab, enter its address too.",
        link: Some("https://gitlab.com/-/user_settings/personal_access_tokens"),
        copy: Some("api"),
    }],
    warning: None,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Search {
    query: String,
    limit: Option<u8>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Listed {
    project: String,
    state: Option<String>,
    labels: Option<String>,
    assignee: Option<String>,
    #[serde(rename = "ref")]
    reference: Option<String>,
    status: Option<String>,
    limit: Option<u8>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Numbered {
    project: String,
    number: u64,
    #[serde(default)]
    merge_request: bool,
    body: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    project: String,
    path: String,
    #[serde(rename = "ref")]
    reference: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pipeline {
    project: String,
    pipeline: u64,
}

/// Sent as it is, without the project and number, which are in the path.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Change {
    #[serde(skip_serializing)]
    project: String,
    #[serde(skip_serializing)]
    number: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    labels: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    state_event: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source_branch: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    target_branch: Option<String>,
}

impl Connector for Gitlab {
    fn manifest(&self) -> &'static Manifest {
        &MANIFEST
    }

    fn check<'a>(&'a self, cx: &'a Context) -> Answer<'a, Account> {
        Box::pin(async move {
            let me = cx.json(api(cx, Method::GET, &["user"])?).await?;
            let name = me["username"].as_str().unwrap_or("GitLab account");
            Ok(Account { name: name.into() })
        })
    }

    fn call<'a>(&'a self, cx: &'a Context, tool: &'a str, input: Value) -> Answer<'a, Value> {
        Box::pin(async move {
            match tool {
                "search_projects" => search(cx, input).await,
                "list_issues" => listed(cx, "issues", input).await,
                "list_merge_requests" => listed(cx, "merge_requests", input).await,
                "list_pipelines" => listed(cx, "pipelines", input).await,
                "get_issue" => get_issue(cx, input).await,
                "get_merge_request_diff" => diff(cx, input).await,
                "get_file" => file(cx, input).await,
                "failed_job_logs" => failed_jobs(cx, input).await,
                "create_issue" => change(cx, Method::POST, "issues", input).await,
                "update_issue" => change(cx, Method::PUT, "issues", input).await,
                "create_merge_request" => change(cx, Method::POST, "merge_requests", input).await,
                "comment" => comment(cx, input).await,
                _ => Err(Error::UnknownTool),
            }
        })
    }

    /// Pending to-dos newer than the newest seen; to-do ids only grow.
    fn poll<'a>(&'a self, cx: &'a Context, cursor: Option<&'a str>) -> Answer<'a, Poll> {
        Box::pin(async move {
            let request = api(cx, Method::GET, &["todos"])?
                .query(&[("state", "pending"), ("per_page", "50")]);
            let found = cx.json(request).await?;
            let todos = found.as_array().map(Vec::as_slice).unwrap_or_default();
            let since: u64 = cursor.and_then(|cursor| cursor.parse().ok()).unwrap_or(0);
            let id = |todo: &Value| todo["id"].as_u64().unwrap_or(0);
            let newest = todos.iter().map(id).max().unwrap_or(0).max(since);
            let events = todos
                .iter()
                .filter(|todo| cursor.is_some() && id(todo) > since)
                .map(event)
                .collect();
            Ok(Poll {
                events,
                cursor: Some(newest.to_string()),
            })
        })
    }
}

/// A request to `/api/v4/<segments>`, each percent-encoded, so a project path's `/` becomes
/// `%2F` as GitLab expects.
fn api(cx: &Context, method: Method, segments: &[&str]) -> Result<RequestBuilder, Error> {
    let server = cx.setting("url").unwrap_or(GITLAB);
    let invalid = || Error::Invalid("the server address is not valid".into());
    let mut url = Url::parse(server).map_err(|_| invalid())?;
    url.path_segments_mut()
        .map_err(|_| invalid())?
        .pop_if_empty()
        .extend(["api", "v4"])
        .extend(segments);
    Ok(cx.request(method, url.as_str())?.bearer_auth(cx.token()?))
}

/// A project path such as `group/sub/project`, refused when a part could step outside it.
fn project(path: &str) -> Result<&str, Error> {
    let parts: Vec<&str> = path.split('/').collect();
    let valid = parts.len() >= 2
        && parts.iter().all(|part| {
            !matches!(*part, "" | "." | "..")
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        });
    valid
        .then_some(path)
        .ok_or_else(|| Error::Invalid(format!("{path:?} is not a project path such as acme/api")))
}

fn limit(limit: Option<u8>, default: u8) -> String {
    limit.unwrap_or(default).clamp(1, 100).to_string()
}

fn brief(item: &Value) -> Value {
    json!({
        "number": item["iid"],
        "title": item["title"],
        "state": item["state"],
        "author": item["author"]["username"],
        "assignees": item["assignees"].as_array().into_iter().flatten().map(|user| &user["username"]).collect::<Vec<_>>(),
        "labels": item["labels"],
        "source_branch": item["source_branch"],
        "target_branch": item["target_branch"],
        "updated_at": item["updated_at"],
        "url": item["web_url"],
    })
}

fn pipeline(item: &Value) -> Value {
    json!({
        "id": item["id"],
        "status": item["status"],
        "ref": item["ref"],
        "commit": item["sha"],
        "source": item["source"],
        "updated_at": item["updated_at"],
        "url": item["web_url"],
    })
}

async fn search(cx: &Context, input: Value) -> Result<Value, Error> {
    let search: Search = crate::input(input)?;
    let query = [
        ("search", search.query),
        ("membership", "true".into()),
        ("simple", "true".into()),
        ("per_page", limit(search.limit, 20)),
    ];
    let found = cx
        .json(api(cx, Method::GET, &["projects"])?.query(&query))
        .await?;
    let shown: Vec<Value> = found
        .as_array()
        .into_iter()
        .flatten()
        .map(|item| {
            json!({
                "project": item["path_with_namespace"],
                "description": item["description"],
                "default_branch": item["default_branch"],
                "updated_at": item["last_activity_at"],
                "url": item["web_url"],
            })
        })
        .collect();
    Ok(json!({"projects": shown}))
}

/// A project's issues, merge requests or pipelines.
async fn listed(cx: &Context, kind: &str, input: Value) -> Result<Value, Error> {
    let listed: Listed = crate::input(input)?;
    let path = project(&listed.project)?;
    let mut query = vec![("per_page", limit(listed.limit, 30))];
    let optional = [
        ("state", listed.state),
        ("labels", listed.labels),
        ("assignee_username", listed.assignee),
        ("ref", listed.reference),
        ("status", listed.status),
    ];
    query.extend(
        optional
            .into_iter()
            .filter_map(|(key, value)| Some((key, value?))),
    );
    let found = cx
        .json(api(cx, Method::GET, &["projects", path, kind])?.query(&query))
        .await?;
    let shown: fn(&Value) -> Value = if kind == "pipelines" { pipeline } else { brief };
    let list: Vec<Value> = found.as_array().into_iter().flatten().map(shown).collect();
    Ok(json!({ kind: list }))
}

async fn get_issue(cx: &Context, input: Value) -> Result<Value, Error> {
    let wanted: Numbered = crate::input(input)?;
    let kind = if wanted.merge_request {
        "merge_requests"
    } else {
        "issues"
    };
    let number = wanted.number.to_string();
    let segments = ["projects", project(&wanted.project)?, kind, number.as_str()];
    let found = cx.json(api(cx, Method::GET, &segments)?).await?;
    let notes = api(cx, Method::GET, &[&segments[..], &["notes"]].concat())?
        .query(&[("sort", "desc"), ("per_page", "40")]);
    let notes = cx.json(notes).await?;
    // System notes ("changed the label") are noise; the newest 20 comments, oldest first.
    let mut recent: Vec<Value> = notes
        .as_array()
        .into_iter()
        .flatten()
        .filter(|note| note["system"] != true)
        .take(20)
        .map(|note| {
            json!({
                "author": note["author"]["username"],
                "created_at": note["created_at"],
                "body": clip(note["body"].as_str().unwrap_or_default(), 4000),
            })
        })
        .collect();
    recent.reverse();
    let mut shown = brief(&found);
    shown["description"] = json!(clip(
        found["description"].as_str().unwrap_or_default(),
        LONGEST
    ));
    shown["recent_comments"] = json!(recent);
    Ok(shown)
}

async fn diff(cx: &Context, input: Value) -> Result<Value, Error> {
    let wanted: Numbered = crate::input(input)?;
    let number = wanted.number.to_string();
    let segments = [
        "projects",
        project(&wanted.project)?,
        "merge_requests",
        &number,
        "diffs",
    ];
    let found = cx
        .json(api(cx, Method::GET, &segments)?.query(&[("per_page", "100")]))
        .await?;
    let text: String = found
        .as_array()
        .into_iter()
        .flatten()
        .map(|file| {
            format!(
                "--- a/{}\n+++ b/{}\n{}",
                file["old_path"].as_str().unwrap_or_default(),
                file["new_path"].as_str().unwrap_or_default(),
                file["diff"].as_str().unwrap_or_default()
            )
        })
        .collect();
    Ok(json!({"diff": clip(&text, LONGEST)}))
}

async fn file(cx: &Context, input: Value) -> Result<Value, Error> {
    let file: File = crate::input(input)?;
    let path = file.path.trim_matches('/');
    if path.is_empty() || path.split('/').any(|part| matches!(part, "." | "..")) {
        return Err(Error::Invalid(
            "a file path inside the repository, without . or ..".into(),
        ));
    }
    let segments = [
        "projects",
        project(&file.project)?,
        "repository",
        "files",
        path,
    ];
    let reference = file.reference.unwrap_or_else(|| "HEAD".into());
    let found = cx
        .json(api(cx, Method::GET, &segments)?.query(&[("ref", reference)]))
        .await?;
    let bytes = STANDARD
        .decode(found["content"].as_str().unwrap_or_default())
        .map_err(|_| Error::Unavailable("GitLab sent content that is not base64".into()))?;
    Ok(match String::from_utf8(bytes) {
        Ok(text) => {
            json!({"path": found["file_path"], "ref": found["ref"], "text": clip(&text, LONGEST)})
        }
        Err(binary) => crate::file(
            found["file_name"].as_str().unwrap_or("file"),
            None,
            binary.as_bytes(),
        ),
    })
}

async fn failed_jobs(cx: &Context, input: Value) -> Result<Value, Error> {
    let wanted: Pipeline = crate::input(input)?;
    let path = project(&wanted.project)?;
    let pipeline = wanted.pipeline.to_string();
    let segments = ["projects", path, "pipelines", pipeline.as_str(), "jobs"];
    let jobs = cx
        .json(api(cx, Method::GET, &segments)?.query(&[("scope[]", "failed")]))
        .await?;
    let mut shown = Vec::new();
    // shortcut: the first five failed jobs; enough to see why, page if a matrix of failures matters.
    for job in jobs.as_array().into_iter().flatten().take(5) {
        let id = job["id"].as_u64().unwrap_or_default().to_string();
        let trace = api(cx, Method::GET, &["projects", path, "jobs", &id, "trace"])?;
        let (bytes, _) = cx.bytes(trace).await?;
        let log = String::from_utf8_lossy(&bytes);
        let skip = log.chars().count().saturating_sub(LONGEST_LOG);
        shown.push(json!({
            "job": job["name"],
            "stage": job["stage"],
            "failure_reason": job["failure_reason"],
            "url": job["web_url"],
            "log_end": log.chars().skip(skip).collect::<String>(),
        }));
    }
    Ok(json!({"failed_jobs": shown}))
}

/// Opens an issue or merge request (`POST <kind>`), or changes an issue (`PUT issues/<number>`).
async fn change(cx: &Context, method: Method, kind: &str, input: Value) -> Result<Value, Error> {
    let change: Change = crate::input(input)?;
    let number = change.number.map(|number| number.to_string());
    let mut segments = vec!["projects", project(&change.project)?, kind];
    if method == Method::PUT {
        segments.push(
            number
                .as_deref()
                .ok_or_else(|| Error::Invalid("number is required".into()))?,
        );
    }
    let made = cx.json(api(cx, method, &segments)?.json(&change)).await?;
    Ok(brief(&made))
}

async fn comment(cx: &Context, input: Value) -> Result<Value, Error> {
    let wanted: Numbered = crate::input(input)?;
    let body = wanted
        .body
        .ok_or_else(|| Error::Invalid("body is required".into()))?;
    let kind = if wanted.merge_request {
        "merge_requests"
    } else {
        "issues"
    };
    let number = wanted.number.to_string();
    let segments = [
        "projects",
        project(&wanted.project)?,
        kind,
        &number,
        "notes",
    ];
    let made = cx
        .json(api(cx, Method::POST, &segments)?.json(&json!({"body": body})))
        .await?;
    Ok(json!({"id": made["id"]}))
}

/// GitLab files every notice for the account as a to-do; its action names the kind.
fn kind(action: &str) -> &'static str {
    match action {
        "assigned" => "issue.assigned",
        "review_requested" => "review.requested",
        "build_failed" => "pipeline.failed",
        "mentioned" | "directly_addressed" => "comment.mentioned",
        _ => "todo.created",
    }
}

fn event(todo: &Value) -> Event {
    let target = &todo["target"];
    Event {
        kind: kind(todo["action_name"].as_str().unwrap_or_default()),
        id: todo["id"].to_string(),
        summary: format!(
            "{} in {}: {}",
            todo["action_name"]
                .as_str()
                .unwrap_or("to-do")
                .replace('_', " "),
            todo["project"]["path_with_namespace"]
                .as_str()
                .unwrap_or("GitLab"),
            target["title"].as_str().unwrap_or_default()
        )
        .chars()
        .take(200)
        .collect(),
        data: json!({
            "action": todo["action_name"],
            "type": todo["target_type"],
            "project": todo["project"]["path_with_namespace"],
            "number": target["iid"],
            "title": target["title"],
            "author": todo["author"]["username"],
            "body": clip(todo["body"].as_str().unwrap_or_default(), 2000),
            "url": todo["target_url"],
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Credential,
        testing::{Exchange, Fixture},
    };

    const TOKEN: &str = "glpat-gitlab-access-token";
    const PROJECT: &str = "/api/v4/projects/root%2Fhomelab";

    fn cx(fixture: &Fixture) -> Context {
        let credential = Credential::Fields {
            fields: [("token".into(), TOKEN.into())].into(),
        };
        Context::new(json!({"url": fixture.origin()}), credential).with_origin(&fixture.origin())
    }

    /// Answers recorded from GitLab CE 18.6.1 with a homelab project, an issue and a merge request.
    fn recorded(name: &str) -> Value {
        let path = format!("{}/fixtures/gitlab/{name}", env!("CARGO_MANIFEST_DIR"));
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    #[tokio::test]
    async fn issues_are_listed_and_read_with_their_comments() {
        let fixture = Fixture::start(vec![
            Exchange::new(
                "GET",
                &format!("{PROJECT}/issues?per_page=30&state=opened"),
                200,
                recorded("issues.json"),
            ),
            Exchange::new(
                "GET",
                &format!("{PROJECT}/issues/1"),
                200,
                recorded("issue.json"),
            ),
            Exchange::new(
                "GET",
                &format!("{PROJECT}/issues/1/notes?sort=desc&per_page=40"),
                200,
                recorded("notes.json"),
            ),
        ])
        .await;
        let cx = cx(&fixture);
        let listed = Gitlab
            .call(
                &cx,
                "list_issues",
                json!({"project": "root/homelab", "state": "opened"}),
            )
            .await
            .unwrap();
        assert_eq!(listed["issues"][0]["title"], "Backups stopped running");
        assert_eq!(listed["issues"][0]["labels"][0], "backup");
        let read = Gitlab
            .call(
                &cx,
                "get_issue",
                json!({"project": "root/homelab", "number": 1}),
            )
            .await
            .unwrap();
        assert_eq!(
            read["description"],
            "The nightly job has not run since Friday."
        );
        assert_eq!(
            read["recent_comments"][0]["body"],
            "Restic exits with a lock error."
        );
        let seen = fixture.finish().await;
        let bearer = format!("Bearer {TOKEN}");
        assert_eq!(seen[0].header("authorization"), Some(bearer.as_str()));
    }

    #[tokio::test]
    async fn files_are_decoded_and_diffs_read_as_text() {
        let fixture = Fixture::start(vec![
            Exchange::new(
                "GET",
                &format!("{PROJECT}/repository/files/README.md?ref=HEAD"),
                200,
                recorded("file.json"),
            ),
            Exchange::new(
                "GET",
                &format!("{PROJECT}/merge_requests/1/diffs?per_page=100"),
                200,
                recorded("diffs.json"),
            ),
        ])
        .await;
        let cx = cx(&fixture);
        let file = Gitlab
            .call(
                &cx,
                "get_file",
                json!({"project": "root/homelab", "path": "README.md"}),
            )
            .await
            .unwrap();
        assert!(file["text"].as_str().unwrap().starts_with("# homelab"));
        let diff = Gitlab
            .call(
                &cx,
                "get_merge_request_diff",
                json!({"project": "root/homelab", "number": 1}),
            )
            .await
            .unwrap();
        assert_eq!(
            diff["diff"],
            "--- a/backup.sh\n+++ b/backup.sh\n@@ -0,0 +1,2 @@\n+#!/bin/sh\n+restic backup /srv\n"
        );
        fixture.finish().await;
    }

    #[tokio::test]
    async fn nested_file_paths_are_encoded_as_one_segment() {
        let fixture = Fixture::start(vec![Exchange::new(
            "GET",
            &format!("{PROJECT}/repository/files/deploy%2Fcompose.yaml?ref=main"),
            200,
            json!({"file_path": "deploy/compose.yaml", "ref": "main", "content": "c2VydmljZXM6Cg=="}),
        )])
        .await;
        let input =
            json!({"project": "root/homelab", "path": "/deploy/compose.yaml", "ref": "main"});
        let file = Gitlab.call(&cx(&fixture), "get_file", input).await.unwrap();
        assert_eq!(file["text"], "services:\n");
        fixture.finish().await;
    }

    #[tokio::test]
    async fn failed_jobs_bring_the_end_of_their_logs() {
        let fixture = Fixture::start(vec![
            Exchange::new(
                "GET",
                &format!("{PROJECT}/pipelines/7/jobs?scope%5B%5D=failed"),
                200,
                json!([{"id": 31, "name": "test", "stage": "test", "failure_reason": "script_failure"}]),
            ),
            Exchange::raw("GET", &format!("{PROJECT}/jobs/31/trace"), 200, "running\nerror: 2 tests failed\n"),
        ])
        .await;
        let input = json!({"project": "root/homelab", "pipeline": 7});
        let found = Gitlab
            .call(&cx(&fixture), "failed_job_logs", input)
            .await
            .unwrap();
        assert_eq!(found["failed_jobs"][0]["job"], "test");
        assert!(
            found["failed_jobs"][0]["log_end"]
                .as_str()
                .unwrap()
                .ends_with("2 tests failed\n")
        );
        fixture.finish().await;
    }

    #[tokio::test]
    async fn writes_send_only_what_the_server_takes() {
        let issue = recorded("issue.json");
        let fixture = Fixture::start(vec![
            Exchange::new("POST", &format!("{PROJECT}/issues"), 201, issue.clone()),
            Exchange::new("PUT", &format!("{PROJECT}/issues/1"), 200, issue),
            Exchange::new(
                "POST",
                &format!("{PROJECT}/merge_requests/1/notes"),
                201,
                json!({"id": 9}),
            ),
            Exchange::new(
                "POST",
                &format!("{PROJECT}/merge_requests"),
                201,
                json!({"iid": 2}),
            ),
        ])
        .await;
        let cx = cx(&fixture);
        let calls = [
            (
                "create_issue",
                json!({"project": "root/homelab", "title": "Back up", "labels": "backup"}),
            ),
            (
                "update_issue",
                json!({"project": "root/homelab", "number": 1, "state_event": "close"}),
            ),
            (
                "comment",
                json!({"project": "root/homelab", "number": 1, "merge_request": true, "body": "Done"}),
            ),
            (
                "create_merge_request",
                json!({"project": "root/homelab", "title": "T", "source_branch": "a", "target_branch": "main"}),
            ),
        ];
        for (tool, input) in calls {
            Gitlab.call(&cx, tool, input).await.unwrap();
        }
        let seen = fixture.finish().await;
        assert_eq!(
            seen[0].json(),
            json!({"title": "Back up", "labels": "backup"})
        );
        assert_eq!(seen[1].json(), json!({"state_event": "close"}));
        assert_eq!(seen[2].json(), json!({"body": "Done"}));
        assert_eq!(
            seen[3].json(),
            json!({"title": "T", "source_branch": "a", "target_branch": "main"})
        );
        assert_eq!(Gitlab.manifest().tool("comment").unwrap().risk, Risk::Send);
    }

    #[tokio::test]
    async fn poll_starts_at_the_newest_to_do_then_reports_newer_ones() {
        let todos = recorded("todos.json");
        let path = "/api/v4/todos?state=pending&per_page=50";
        let fixture = Fixture::start(vec![
            Exchange::new("GET", path, 200, json!([todos[1]])),
            Exchange::new("GET", path, 200, todos),
        ])
        .await;
        let cx = cx(&fixture);
        let started = Gitlab.poll(&cx, None).await.unwrap();
        assert!(started.events.is_empty());
        assert_eq!(started.cursor.as_deref(), Some("1"));
        let polled = Gitlab.poll(&cx, started.cursor.as_deref()).await.unwrap();
        assert_eq!(polled.cursor.as_deref(), Some("2"));
        assert_eq!(polled.events.len(), 1);
        assert_eq!(polled.events[0].kind, "todo.created");
        assert_eq!(
            polled.events[0].summary,
            "marked in root/homelab: Backups stopped running"
        );
        fixture.finish().await;
    }

    #[test]
    fn each_to_do_action_becomes_a_declared_event() {
        let declared: Vec<&str> = MANIFEST.events.iter().map(|spec| spec.kind).collect();
        for (action, expected) in [
            ("assigned", "issue.assigned"),
            ("review_requested", "review.requested"),
            ("build_failed", "pipeline.failed"),
            ("directly_addressed", "comment.mentioned"),
            ("unmergeable", "todo.created"),
        ] {
            assert_eq!(kind(action), expected);
            assert!(declared.contains(&expected));
        }
        let recorded = recorded("todos.json");
        assert_eq!(event(&recorded[1]).kind, "issue.assigned");
    }

    #[tokio::test]
    async fn bad_input_never_reaches_the_server() {
        let fixture = Fixture::start(Vec::new()).await;
        let cx = cx(&fixture);
        let bad = [
            ("get_issue", json!({"project": "../admin", "number": 1})),
            ("get_issue", json!({"project": "homelab", "number": 1})),
            (
                "get_file",
                json!({"project": "root/homelab", "path": "../../etc"}),
            ),
            (
                "update_issue",
                json!({"project": "root/homelab", "title": "no number"}),
            ),
            ("comment", json!({"project": "root/homelab", "number": 1})),
        ];
        for (tool, input) in bad {
            let refused = Gitlab.call(&cx, tool, input).await;
            assert!(
                matches!(refused, Err(Error::Invalid(_))),
                "{tool}: {refused:?}"
            );
        }
        assert!(fixture.finish().await.is_empty());
    }

    /// Every read tool and the poll against a real server: set `CUBEBOT_LIVE_GITLAB_URL`,
    /// `CUBEBOT_LIVE_GITLAB_TOKEN` and `CUBEBOT_LIVE_GITLAB_PROJECT` (group/name), then run
    /// `cargo test -p cubebot-connectors live_gitlab -- --ignored`.
    #[tokio::test]
    #[ignore = "needs a GitLab server"]
    async fn live_gitlab() {
        let env = |key: &str| std::env::var(format!("CUBEBOT_LIVE_GITLAB_{key}")).unwrap();
        let credential = Credential::Fields {
            fields: [("token".into(), env("TOKEN"))].into(),
        };
        let cx = Context::new(json!({"url": env("URL")}), credential);
        println!("check: {:?}", Gitlab.check(&cx).await.unwrap());
        let project = env("PROJECT");
        for (tool, input) in [
            (
                "search_projects",
                json!({"query": project.rsplit_once('/').unwrap().1}),
            ),
            ("list_issues", json!({"project": project})),
            ("list_merge_requests", json!({"project": project})),
            ("list_pipelines", json!({"project": project})),
            ("get_issue", json!({"project": project, "number": 1})),
            (
                "get_merge_request_diff",
                json!({"project": project, "number": 1}),
            ),
            ("get_file", json!({"project": project, "path": "README.md"})),
        ] {
            println!("{tool}: {:?}", Gitlab.call(&cx, tool, input).await.unwrap());
        }
        let baseline = Gitlab.poll(&cx, None).await.unwrap();
        println!(
            "poll: {:?}",
            Gitlab.poll(&cx, Some("0")).await.unwrap().events.len()
        );
        assert!(baseline.cursor.is_some());
    }
}
