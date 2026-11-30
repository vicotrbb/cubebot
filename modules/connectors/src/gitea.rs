//! Gitea and Forgejo, which share one REST API (https://docs.gitea.com/api/1.24/,
//! https://forgejo.org/docs/latest/user/api-usage/), with a personal access token. Every request
//! goes to the server the person entered. Shapes follow GitHub's closely, so the file and text
//! helpers are GitHub's.
use crate::{
    Account, Answer, Auth, Category, Connector, Context, Error, Event, EventSpec, Field, FieldKind,
    Level, Manifest, PRIVATE_ADDRESS, Poll, Risk, Step, ToolSpec,
    github::{LONGEST, clip, contents, names, repo},
};
use reqwest::{Method, RequestBuilder, Url};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// A notification cursor older than any notification.
const EPOCH: &str = "1970-01-01T00:00:00Z";

pub struct Gitea;

static MANIFEST: Manifest = Manifest {
    id: "gitea",
    name: "Gitea / Forgejo",
    description: "Issues, pull requests and files on your own Gitea, Forgejo or Codeberg server.",
    category: Category::Dev,
    auth: &[Auth::ApiKey {
        fields: &[Field {
            key: "token",
            label: "Access token",
            kind: FieldKind::Secret,
            required: true,
            placeholder: "a 40-character token",
            help: "From Settings › Applications › Generate new token.",
        }],
    }],
    config: &[Field {
        key: "url",
        label: "Server address",
        kind: FieldKind::Url,
        required: true,
        placeholder: "https://git.example.com",
        help: "The address you open Gitea or Forgejo at, such as https://codeberg.org.",
    }],
    products: &[],
    tools: &[
        ToolSpec {
            name: "search_repos",
            description: "Repositories whose name or description contains a text, that the account can see.",
            risk: Risk::Read,
            product: None,
            input: r#"{"type":"object","properties":{"query":{"type":"string"},"limit":{"type":"integer","minimum":1,"maximum":50}},"required":["query"],"additionalProperties":false}"#,
        },
        ToolSpec {
            name: "list_issues",
            description: "A repository's issues or pull requests, newest first, by state and labels.",
            risk: Risk::Read,
            product: None,
            input: r#"{"type":"object","properties":{"repo":{"type":"string","description":"owner/name"},"type":{"type":"string","enum":["issues","pulls"],"description":"issues when absent."},"state":{"type":"string","enum":["open","closed","all"]},"labels":{"type":"string","description":"Comma-separated label names."},"limit":{"type":"integer","minimum":1,"maximum":50}},"required":["repo"],"additionalProperties":false}"#,
        },
        ToolSpec {
            name: "get_issue",
            description: "An issue or pull request with its body and its most recent comments.",
            risk: Risk::Read,
            product: None,
            input: r#"{"type":"object","properties":{"repo":{"type":"string","description":"owner/name"},"number":{"type":"integer","minimum":1}},"required":["repo","number"],"additionalProperties":false}"#,
        },
        ToolSpec {
            name: "get_file",
            description: "A file's text at a branch, tag or commit; a directory's entries; a binary file is saved as a file.",
            risk: Risk::Read,
            product: None,
            input: r#"{"type":"object","properties":{"repo":{"type":"string","description":"owner/name"},"path":{"type":"string","description":"Such as compose.yaml; empty for the top directory."},"ref":{"type":"string","description":"A branch, tag or commit; the default branch when absent."}},"required":["repo","path"],"additionalProperties":false}"#,
        },
        ToolSpec {
            name: "get_pull_request_diff",
            description: "A pull request's changes as a unified diff, cut short when very large.",
            risk: Risk::Read,
            product: None,
            input: r#"{"type":"object","properties":{"repo":{"type":"string","description":"owner/name"},"number":{"type":"integer","minimum":1}},"required":["repo","number"],"additionalProperties":false}"#,
        },
        ToolSpec {
            name: "list_notifications",
            description: "The account's unread notifications, newest first.",
            risk: Risk::Read,
            product: None,
            input: r#"{"type":"object","properties":{"all":{"type":"boolean","description":"Include read ones."},"limit":{"type":"integer","minimum":1,"maximum":50}},"additionalProperties":false}"#,
        },
        ToolSpec {
            name: "create_issue",
            description: "Open an issue with a title, a Markdown body and assignees.",
            risk: Risk::Write,
            product: None,
            input: r#"{"type":"object","properties":{"repo":{"type":"string","description":"owner/name"},"title":{"type":"string"},"body":{"type":"string"},"assignees":{"type":"array","items":{"type":"string"}}},"required":["repo","title"],"additionalProperties":false}"#,
        },
        ToolSpec {
            name: "update_issue",
            description: "Change an issue's or pull request's title, body, state or assignees. Assignees replace the current ones.",
            risk: Risk::Write,
            product: None,
            input: r#"{"type":"object","properties":{"repo":{"type":"string","description":"owner/name"},"number":{"type":"integer","minimum":1},"title":{"type":"string"},"body":{"type":"string"},"state":{"type":"string","enum":["open","closed"]},"assignees":{"type":"array","items":{"type":"string"}}},"required":["repo","number"],"additionalProperties":false}"#,
        },
        ToolSpec {
            name: "comment",
            description: "Comment on an issue or pull request; participants and watchers are notified.",
            risk: Risk::Send,
            product: None,
            input: r#"{"type":"object","properties":{"repo":{"type":"string","description":"owner/name"},"number":{"type":"integer","minimum":1},"body":{"type":"string","description":"Markdown."}},"required":["repo","number","body"],"additionalProperties":false}"#,
        },
        // Send: opening a pull request asks reviewers and starts the repository's Actions.
        ToolSpec {
            name: "create_pull_request",
            description: "Open a pull request from an existing branch; reviewers are asked and Actions start.",
            risk: Risk::Send,
            product: None,
            input: r#"{"type":"object","properties":{"repo":{"type":"string","description":"owner/name"},"title":{"type":"string"},"head":{"type":"string","description":"The branch with the changes."},"base":{"type":"string","description":"The branch to merge into."},"body":{"type":"string"}},"required":["repo","title","head","base"],"additionalProperties":false}"#,
        },
    ],
    events: &[
        EventSpec {
            kind: "notification.received",
            description: "A new or updated notification: a mention, a comment or activity on a watched repository.",
            product: None,
        },
        EventSpec {
            kind: "issue.assigned",
            description: "An open issue was assigned to the account.",
            product: None,
        },
        EventSpec {
            kind: "review.requested",
            description: "The account was asked to review a pull request.",
            product: None,
        },
    ],
    level: Level::Full,
    guide: &[
        Step {
            title: "Generate an access token",
            body: "In Gitea or Forgejo open Settings › Applications, name a new token Cubebot, and give it the permissions below. Copy it: it is shown only once.",
            link: None,
            copy: Some(
                "issue: Read and write\nrepository: Read and write\nnotification: Read and write\nuser: Read",
            ),
        },
        Step {
            title: "Enter the server's address",
            body: "Use the address you open the server at, such as https://git.example.com or https://codeberg.org, then paste the token.",
            link: None,
            copy: None,
        },
        PRIVATE_ADDRESS,
    ],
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
struct Issues {
    repo: String,
    #[serde(rename = "type")]
    kind: Option<String>,
    state: Option<String>,
    labels: Option<String>,
    limit: Option<u8>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Numbered {
    repo: String,
    number: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    repo: String,
    path: String,
    #[serde(rename = "ref")]
    reference: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Notifications {
    #[serde(default)]
    all: bool,
    limit: Option<u8>,
}

/// Sent as it is, without the repository and number, which are in the path.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Change {
    #[serde(skip_serializing)]
    repo: String,
    #[serde(skip_serializing)]
    number: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    body: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    state: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    assignees: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    head: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    base: Option<String>,
}

impl Connector for Gitea {
    fn manifest(&self) -> &'static Manifest {
        &MANIFEST
    }

    fn check<'a>(&'a self, cx: &'a Context) -> Answer<'a, Account> {
        Box::pin(async move {
            let me = cx.json(api(cx, Method::GET, "/user")?).await?;
            let name = me["login"].as_str().unwrap_or("Gitea account");
            Ok(Account { name: name.into() })
        })
    }

    fn call<'a>(&'a self, cx: &'a Context, tool: &'a str, input: Value) -> Answer<'a, Value> {
        Box::pin(async move {
            match tool {
                "search_repos" => search_repos(cx, input).await,
                "list_issues" => list_issues(cx, input).await,
                "get_issue" => get_issue(cx, input).await,
                "get_file" => get_file(cx, input).await,
                "get_pull_request_diff" => diff(cx, input).await,
                "list_notifications" => list_notifications(cx, input).await,
                "create_issue" => change(cx, Method::POST, "issues", input).await,
                "update_issue" => change(cx, Method::PATCH, "issues", input).await,
                "comment" => comment(cx, input).await,
                "create_pull_request" => change(cx, Method::POST, "pulls", input).await,
                _ => Err(Error::UnknownTool),
            }
        })
    }

    /// New notifications since the newest one seen.
    fn poll<'a>(&'a self, cx: &'a Context, cursor: Option<&'a str>) -> Answer<'a, Poll> {
        Box::pin(poll(cx, cursor))
    }
}

/// A request to `/api/v1<path>` on the configured server, with the token.
fn api(cx: &Context, method: Method, path: &str) -> Result<RequestBuilder, Error> {
    let url = format!("{}{path}", base(cx)?);
    Ok(cx.request(method, &url)?.bearer_auth(cx.token()?))
}

fn base(cx: &Context) -> Result<String, Error> {
    let server = cx
        .setting("url")
        .ok_or_else(|| Error::Invalid("the connection has no server address".into()))?;
    Ok(format!("{}/api/v1", server.trim_end_matches('/')))
}

fn limit(limit: Option<u8>, default: u8) -> String {
    limit.unwrap_or(default).clamp(1, 50).to_string()
}

/// An issue or pull request as the model needs it.
fn issue(issue: &Value) -> Value {
    json!({
        "repo": issue["repository"]["full_name"],
        "number": issue["number"],
        "title": issue["title"],
        "state": issue["state"],
        "pull_request": issue["pull_request"].is_object(),
        "author": issue["user"]["login"],
        "labels": names(&issue["labels"], "name"),
        "assignees": names(&issue["assignees"], "login"),
        "comments": issue["comments"],
        "updated_at": issue["updated_at"],
        "url": issue["html_url"],
    })
}

fn notification(thread: &Value) -> Value {
    json!({
        "id": thread["id"],
        "unread": thread["unread"],
        "updated_at": thread["updated_at"],
        "title": thread["subject"]["title"],
        "type": thread["subject"]["type"],
        "state": thread["subject"]["state"],
        "url": thread["subject"]["html_url"],
        "repo": thread["repository"]["full_name"],
    })
}

/// Where the last poll left off: the newest notification, and the open issues assigned to the
/// account and pull requests awaiting its review, so only new ones are reported.
#[derive(Deserialize, Serialize)]
struct Seen {
    since: String,
    assigned: Vec<u64>,
    reviews: Vec<u64>,
}

async fn poll(cx: &Context, cursor: Option<&str>) -> Result<Poll, Error> {
    // An unreadable cursor starts over quietly rather than reporting everything as new.
    let seen: Option<Seen> = cursor.and_then(|cursor| serde_json::from_str(cursor).ok());
    let (since, mut events) = match &seen {
        Some(seen) => notifications(cx, &seen.since).await?,
        None => (newest_notification(cx).await?, Vec::new()),
    };
    let assigned = open_items(cx, "issues", "assigned").await?;
    let reviews = open_items(cx, "pulls", "review_requested").await?;
    if let Some(seen) = &seen {
        events.extend(fresh(&assigned, &seen.assigned, "issue.assigned"));
        events.extend(fresh(&reviews, &seen.reviews, "review.requested"));
    }
    let ids = |items: &[Value]| {
        items
            .iter()
            .filter_map(|item| item["id"].as_u64())
            .collect()
    };
    let seen = Seen {
        since,
        assigned: ids(&assigned),
        reviews: ids(&reviews),
    };
    Ok(Poll {
        events,
        cursor: Some(json!(seen).to_string()),
    })
}

async fn newest_notification(cx: &Context) -> Result<String, Error> {
    let request = api(cx, Method::GET, "/notifications")?.query(&[("all", "true"), ("limit", "1")]);
    let newest = cx.json(request).await?;
    Ok(newest[0]["updated_at"].as_str().unwrap_or(EPOCH).into())
}

/// Notifications updated since the cursor, and the newest time among them.
async fn notifications(cx: &Context, since: &str) -> Result<(String, Vec<Event>), Error> {
    // shortcut: one page of 50 per poll; more in one interval are skipped, page if that bites.
    let request = api(cx, Method::GET, "/notifications")?.query(&[
        ("since", since),
        ("all", "true"),
        ("limit", "50"),
    ]);
    let found = cx.json(request).await?;
    let list = found.as_array().map(Vec::as_slice).unwrap_or_default();
    let newest = list
        .iter()
        .filter_map(|thread| thread["updated_at"].as_str())
        .max()
        .unwrap_or(since);
    // `since` is inclusive; the event id makes a repeat recognised.
    Ok((newest.into(), list.iter().map(event).collect()))
}

/// Open issues assigned to the account, or open pull requests awaiting its review.
async fn open_items(cx: &Context, kind: &str, filter: &str) -> Result<Vec<Value>, Error> {
    // shortcut: the 50 most recently updated; a longer backlog only misses older ones.
    let query = [
        ("type", kind),
        (filter, "true"),
        ("state", "open"),
        ("limit", "50"),
    ];
    let found = cx
        .json(api(cx, Method::GET, "/repos/issues/search")?.query(&query))
        .await?;
    Ok(found.as_array().cloned().unwrap_or_default())
}

fn fresh(items: &[Value], seen: &[u64], kind: &'static str) -> Vec<Event> {
    let what = if kind == "issue.assigned" {
        "Assigned"
    } else {
        "Review requested"
    };
    items
        .iter()
        .filter(|item| item["id"].as_u64().is_some_and(|id| !seen.contains(&id)))
        .map(|item| Event {
            kind,
            // Assigned again after being unassigned is a new event.
            id: format!(
                "{}@{kind}@{}",
                item["id"],
                item["updated_at"].as_str().unwrap_or_default()
            ),
            summary: format!(
                "{what} in {}: {}",
                item["repository"]["full_name"].as_str().unwrap_or("Gitea"),
                item["title"].as_str().unwrap_or_default()
            )
            .chars()
            .take(200)
            .collect(),
            data: issue(item),
        })
        .collect()
}

fn event(thread: &Value) -> Event {
    Event {
        kind: "notification.received",
        // A thread updated again is a new event.
        id: format!(
            "{}@{}",
            thread["id"],
            thread["updated_at"].as_str().unwrap_or_default()
        ),
        summary: format!(
            "{} in {}: {}",
            thread["subject"]["type"].as_str().unwrap_or("Notification"),
            thread["repository"]["full_name"]
                .as_str()
                .unwrap_or("Gitea"),
            thread["subject"]["title"].as_str().unwrap_or_default()
        )
        .chars()
        .take(200)
        .collect(),
        data: notification(thread),
    }
}

async fn search_repos(cx: &Context, input: Value) -> Result<Value, Error> {
    let search: Search = crate::input(input)?;
    let query = [("q", search.query), ("limit", limit(search.limit, 20))];
    let found = cx
        .json(api(cx, Method::GET, "/repos/search")?.query(&query))
        .await?;
    let repos = found["data"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let shown: Vec<Value> = repos
        .iter()
        .map(|repo| {
            json!({
                "repo": repo["full_name"],
                "description": repo["description"],
                "private": repo["private"],
                "stars": repo["stars_count"],
                "default_branch": repo["default_branch"],
                "updated_at": repo["updated_at"],
                "url": repo["html_url"],
            })
        })
        .collect();
    Ok(json!({"repos": shown}))
}

async fn list_issues(cx: &Context, input: Value) -> Result<Value, Error> {
    let issues: Issues = crate::input(input)?;
    let path = format!("/repos/{}/issues", repo(&issues.repo)?);
    let mut query = vec![
        ("type", issues.kind.unwrap_or_else(|| "issues".into())),
        ("limit", limit(issues.limit, 30)),
    ];
    query.extend(issues.state.map(|state| ("state", state)));
    query.extend(issues.labels.map(|labels| ("labels", labels)));
    let found = cx.json(api(cx, Method::GET, &path)?.query(&query)).await?;
    let found = found.as_array().map(Vec::as_slice).unwrap_or_default();
    Ok(json!({"issues": found.iter().map(issue).collect::<Vec<_>>()}))
}

async fn get_issue(cx: &Context, input: Value) -> Result<Value, Error> {
    let numbered: Numbered = crate::input(input)?;
    let path = format!(
        "/repos/{}/issues/{}",
        repo(&numbered.repo)?,
        numbered.number
    );
    let found = cx.json(api(cx, Method::GET, &path)?).await?;
    let comments = cx
        .json(api(cx, Method::GET, &format!("{path}/comments"))?)
        .await?;
    let comments = comments.as_array().map(Vec::as_slice).unwrap_or_default();
    let recent: Vec<Value> = comments[comments.len().saturating_sub(20)..]
        .iter()
        .map(|comment| {
            json!({
                "author": comment["user"]["login"],
                "created_at": comment["created_at"],
                "body": clip(comment["body"].as_str().unwrap_or_default(), 4000),
            })
        })
        .collect();
    let mut shown = issue(&found);
    shown["body"] = json!(clip(found["body"].as_str().unwrap_or_default(), LONGEST));
    shown["recent_comments"] = json!(recent);
    Ok(shown)
}

async fn get_file(cx: &Context, input: Value) -> Result<Value, Error> {
    let file: File = crate::input(input)?;
    let (owner, name) = repo(&file.repo)?.split_once('/').unwrap_or_default();
    let segments: Vec<&str> = file
        .path
        .split('/')
        .filter(|part| !part.is_empty())
        .collect();
    if segments.iter().any(|part| matches!(*part, "." | "..")) {
        return Err(Error::Invalid(
            "a path inside the repository, without . or ..".into(),
        ));
    }
    // Segments are percent-encoded, so a name with `?` or `#` stays a name.
    let mut url = Url::parse(&base(cx)?)
        .map_err(|_| Error::Invalid("the server address is not valid".into()))?;
    url.path_segments_mut()
        .map_err(|_| Error::Invalid("the server address is not valid".into()))?
        .pop_if_empty()
        .extend(["repos", owner, name, "contents"])
        .extend(segments);
    let mut request = cx
        .request(Method::GET, url.as_str())?
        .bearer_auth(cx.token()?);
    if let Some(reference) = &file.reference {
        request = request.query(&[("ref", reference)]);
    }
    contents(&cx.json(request).await?)
}

async fn diff(cx: &Context, input: Value) -> Result<Value, Error> {
    let numbered: Numbered = crate::input(input)?;
    let path = format!(
        "/repos/{}/pulls/{}.diff",
        repo(&numbered.repo)?,
        numbered.number
    );
    let (body, _) = cx.bytes(api(cx, Method::GET, &path)?).await?;
    Ok(json!({"diff": clip(&String::from_utf8_lossy(&body), LONGEST)}))
}

async fn list_notifications(cx: &Context, input: Value) -> Result<Value, Error> {
    let wanted: Notifications = crate::input(input)?;
    let query = [
        ("all", wanted.all.to_string()),
        ("limit", limit(wanted.limit, 30)),
    ];
    let found = cx
        .json(api(cx, Method::GET, "/notifications")?.query(&query))
        .await?;
    let found = found.as_array().map(Vec::as_slice).unwrap_or_default();
    Ok(json!({"notifications": found.iter().map(notification).collect::<Vec<_>>()}))
}

/// Opens an issue or pull request (`POST <kind>`), or changes one (`PATCH issues/<number>`).
async fn change(cx: &Context, method: Method, kind: &str, input: Value) -> Result<Value, Error> {
    let change: Change = crate::input(input)?;
    let mut path = format!("/repos/{}/{kind}", repo(&change.repo)?);
    if method == Method::PATCH {
        let number = change
            .number
            .ok_or_else(|| Error::Invalid("number is required".into()))?;
        path = format!("{path}/{number}");
    }
    let made = cx.json(api(cx, method, &path)?.json(&change)).await?;
    Ok(issue(&made))
}

async fn comment(cx: &Context, input: Value) -> Result<Value, Error> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Comment {
        repo: String,
        number: u64,
        body: String,
    }
    let comment: Comment = crate::input(input)?;
    let path = format!(
        "/repos/{}/issues/{}/comments",
        repo(&comment.repo)?,
        comment.number
    );
    let body = json!({"body": comment.body});
    let made = cx.json(api(cx, Method::POST, &path)?.json(&body)).await?;
    Ok(json!({"id": made["id"], "url": made["html_url"]}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Credential,
        testing::{Exchange, Fixture},
    };

    const TOKEN: &str = "gitea-access-token";

    fn cx(fixture: &Fixture) -> Context {
        let credential = Credential::Fields {
            fields: [("token".into(), TOKEN.into())].into(),
        };
        Context::new(json!({"url": fixture.origin()}), credential).with_origin(&fixture.origin())
    }

    /// Answers recorded from Gitea 1.24.7 with a homelab repository, an issue and a pull request.
    fn recorded(name: &str) -> Value {
        let path = format!("{}/fixtures/gitea/{name}", env!("CARGO_MANIFEST_DIR"));
        let text = std::fs::read_to_string(path).unwrap();
        serde_json::from_str(&text).unwrap()
    }

    #[tokio::test]
    async fn issues_are_listed_and_read_with_their_comments() {
        let repo = "/api/v1/repos/victor/homelab/issues";
        let fixture = Fixture::start(vec![
            Exchange::new(
                "GET",
                &format!("{repo}?type=issues&limit=30&state=open"),
                200,
                recorded("issues.json"),
            ),
            Exchange::new("GET", &format!("{repo}/1"), 200, recorded("issue.json")),
            Exchange::new(
                "GET",
                &format!("{repo}/1/comments"),
                200,
                recorded("comments.json"),
            ),
        ])
        .await;
        let cx = cx(&fixture);
        let listed = Gitea
            .call(
                &cx,
                "list_issues",
                json!({"repo": "victor/homelab", "state": "open"}),
            )
            .await
            .unwrap();
        assert_eq!(listed["issues"][0]["repo"], "victor/homelab");
        assert_eq!(
            listed["issues"][0]["title"],
            "Upgrade Immich to the latest release"
        );
        let read = Gitea
            .call(
                &cx,
                "get_issue",
                json!({"repo": "victor/homelab", "number": 1}),
            )
            .await
            .unwrap();
        assert_eq!(read["body"], "The server is two releases behind.");
        assert_eq!(read["recent_comments"][0]["author"], "ana");
        let seen = fixture.finish().await;
        let bearer = format!("Bearer {TOKEN}");
        assert_eq!(seen[0].header("authorization"), Some(bearer.as_str()));
    }

    #[tokio::test]
    async fn files_are_decoded_and_diffs_read_as_text() {
        let fixture = Fixture::start(vec![
            Exchange::new(
                "GET",
                "/api/v1/repos/victor/homelab/contents/compose.yaml?ref=upgrade-immich",
                200,
                recorded("file.json"),
            ),
            Exchange::raw(
                "GET",
                "/api/v1/repos/victor/homelab/pulls/2.diff",
                200,
                &std::fs::read_to_string(format!(
                    "{}/fixtures/gitea/pull.diff",
                    env!("CARGO_MANIFEST_DIR")
                ))
                .unwrap(),
            ),
        ])
        .await;
        let cx = cx(&fixture);
        let input =
            json!({"repo": "victor/homelab", "path": "compose.yaml", "ref": "upgrade-immich"});
        let file = Gitea.call(&cx, "get_file", input).await.unwrap();
        assert!(
            file["text"]
                .as_str()
                .unwrap()
                .contains("immich-server:v2.2.0")
        );
        let diff = Gitea
            .call(
                &cx,
                "get_pull_request_diff",
                json!({"repo": "victor/homelab", "number": 2}),
            )
            .await
            .unwrap();
        assert!(
            diff["diff"]
                .as_str()
                .unwrap()
                .starts_with("diff --git a/compose.yaml")
        );
        fixture.finish().await;
    }

    #[tokio::test]
    async fn writes_send_only_what_the_server_takes() {
        let issue = recorded("issue.json");
        let repo = "/api/v1/repos/victor/homelab";
        let fixture = Fixture::start(vec![
            Exchange::new("POST", &format!("{repo}/issues"), 201, issue.clone()),
            Exchange::new("PATCH", &format!("{repo}/issues/1"), 201, issue),
            Exchange::new(
                "POST",
                &format!("{repo}/issues/1/comments"),
                201,
                json!({"id": 9, "html_url": "http://git/9"}),
            ),
            Exchange::new("POST", &format!("{repo}/pulls"), 201, json!({"number": 2})),
        ])
        .await;
        let cx = cx(&fixture);
        let calls = [
            (
                "create_issue",
                json!({"repo": "victor/homelab", "title": "Back up", "assignees": ["ana"]}),
            ),
            (
                "update_issue",
                json!({"repo": "victor/homelab", "number": 1, "state": "closed"}),
            ),
            (
                "comment",
                json!({"repo": "victor/homelab", "number": 1, "body": "Done"}),
            ),
            (
                "create_pull_request",
                json!({"repo": "victor/homelab", "title": "T", "head": "a", "base": "main"}),
            ),
        ];
        for (tool, input) in calls {
            Gitea.call(&cx, tool, input).await.unwrap();
        }
        let seen = fixture.finish().await;
        assert_eq!(
            seen[0].json(),
            json!({"title": "Back up", "assignees": ["ana"]})
        );
        assert_eq!(seen[1].json(), json!({"state": "closed"}));
        assert_eq!(seen[2].json(), json!({"body": "Done"}));
        assert_eq!(
            seen[3].json(),
            json!({"title": "T", "head": "a", "base": "main"})
        );
        assert_eq!(Gitea.manifest().tool("comment").unwrap().risk, Risk::Send);
    }

    #[tokio::test]
    async fn poll_starts_at_the_newest_then_reports_notifications_assignments_and_reviews() {
        let all = recorded("notifications.json");
        let assigned = "/api/v1/repos/issues/search?type=issues&assigned=true&state=open&limit=50";
        let reviews =
            "/api/v1/repos/issues/search?type=pulls&review_requested=true&state=open&limit=50";
        let fixture = Fixture::start(vec![
            Exchange::new(
                "GET",
                "/api/v1/notifications?all=true&limit=1",
                200,
                json!([all[1]]),
            ),
            Exchange::new("GET", assigned, 200, json!([])),
            Exchange::new("GET", reviews, 200, json!([])),
            Exchange::new(
                "GET",
                "/api/v1/notifications?since=2026-11-30T14%3A59%3A58Z&all=true&limit=50",
                200,
                all,
            ),
            Exchange::new("GET", assigned, 200, recorded("assigned.json")),
            Exchange::new("GET", reviews, 200, recorded("reviews.json")),
        ])
        .await;
        let cx = cx(&fixture);
        let started = Gitea.poll(&cx, None).await.unwrap();
        assert!(started.events.is_empty());
        let cursor = started.cursor.unwrap();
        assert!(cursor.contains("2026-11-30T14:59:58Z"));
        let polled = Gitea.poll(&cx, Some(&cursor)).await.unwrap();
        assert!(polled.cursor.unwrap().contains("2026-11-30T15:03:14Z"));
        let kinds: Vec<&str> = polled.events.iter().map(|event| event.kind).collect();
        assert_eq!(
            kinds,
            [
                "notification.received",
                "notification.received",
                "issue.assigned",
                "review.requested"
            ]
        );
        assert_eq!(polled.events[0].id, "3@2026-11-30T15:03:14Z");
        assert_eq!(
            polled.events[0].summary,
            "Pull in victor/homelab: Upgrade Immich to v2.2.0"
        );
        assert_eq!(
            polled.events[2].summary,
            "Assigned in victor/homelab: Nightly backup failed"
        );
        assert_eq!(polled.events[3].data["author"], "ana");
        let declared: Vec<&str> = MANIFEST.events.iter().map(|spec| spec.kind).collect();
        assert!(kinds.iter().all(|kind| declared.contains(kind)));
        fixture.finish().await;
    }

    #[tokio::test]
    async fn an_unreadable_cursor_starts_over_without_reporting_anything() {
        let fixture = Fixture::start(vec![
            Exchange::new(
                "GET",
                "/api/v1/notifications?all=true&limit=1",
                200,
                json!([]),
            ),
            Exchange::new(
                "GET",
                "/api/v1/repos/issues/search*",
                200,
                recorded("assigned.json"),
            ),
            Exchange::new("GET", "/api/v1/repos/issues/search*", 200, json!([])),
        ])
        .await;
        let polled = Gitea
            .poll(&cx(&fixture), Some("2026-11-30T14:59:58Z"))
            .await
            .unwrap();
        assert!(polled.events.is_empty());
        fixture.finish().await;
    }

    #[tokio::test]
    async fn bad_input_never_reaches_the_server() {
        let fixture = Fixture::start(Vec::new()).await;
        let cx = cx(&fixture);
        let bad = [
            ("get_issue", json!({"repo": "../admin", "number": 1})),
            (
                "get_file",
                json!({"repo": "victor/homelab", "path": "../../etc"}),
            ),
            (
                "update_issue",
                json!({"repo": "victor/homelab", "title": "no number"}),
            ),
            (
                "list_issues",
                json!({"repo": "victor/homelab", "assignee": "me"}),
            ),
        ];
        for (tool, input) in bad {
            let refused = Gitea.call(&cx, tool, input).await;
            assert!(
                matches!(refused, Err(Error::Invalid(_))),
                "{tool}: {refused:?}"
            );
        }
        assert!(fixture.finish().await.is_empty());
    }

    /// Every read tool and the poll against a real server: set `CUBEBOT_LIVE_GITEA_URL`,
    /// `CUBEBOT_LIVE_GITEA_TOKEN` and `CUBEBOT_LIVE_GITEA_REPO` (owner/name), then run
    /// `cargo test -p cubebot-connectors live_gitea -- --ignored`.
    #[tokio::test]
    #[ignore = "needs a Gitea or Forgejo server"]
    async fn live_gitea() {
        let env = |key: &str| std::env::var(format!("CUBEBOT_LIVE_GITEA_{key}")).unwrap();
        let credential = Credential::Fields {
            fields: [("token".into(), env("TOKEN"))].into(),
        };
        let cx = Context::new(json!({"url": env("URL")}), credential);
        println!("check: {:?}", Gitea.check(&cx).await.unwrap());
        let repo = env("REPO");
        for (tool, input) in [
            (
                "search_repos",
                json!({"query": repo.split_once('/').unwrap().1}),
            ),
            ("list_issues", json!({"repo": repo, "state": "all"})),
            ("get_file", json!({"repo": repo, "path": ""})),
            ("list_notifications", json!({"all": true})),
        ] {
            println!("{tool}: {:?}", Gitea.call(&cx, tool, input).await.unwrap());
        }
        let baseline = Gitea.poll(&cx, None).await.unwrap();
        println!(
            "poll: {:?}",
            Gitea.poll(&cx, baseline.cursor.as_deref()).await.unwrap()
        );
    }
}
