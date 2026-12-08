//! Web search for agents through a SearXNG instance (https://docs.searxng.org/dev/search_api.html),
//! the Brave Search API (https://api-dashboard.search.brave.com/app/documentation/web-search) or
//! Tavily (https://docs.tavily.com/documentation/api-reference/endpoint/search). One tool, so
//! agents need not drive the browser to find a page.
use crate::{
    Account, Answer, Auth, Category, Choice, Connector, Context, Error, Field, FieldKind, Level,
    Manifest, PRIVATE_ADDRESS, Risk, Step, ToolSpec,
};
use reqwest::{Method, RequestBuilder};
use serde::Deserialize;
use serde_json::{Value, json};

const BRAVE: &str = "https://api.search.brave.com/res/v1/web/search";
const TAVILY: &str = "https://api.tavily.com/search";
const LONGEST_SNIPPET: usize = 600;

pub struct WebSearch;

static MANIFEST: Manifest = Manifest {
    id: "web-search",
    name: "Web search",
    description: "Search the web through your own SearXNG, Brave Search or Tavily.",
    category: Category::Web,
    auth: &[
        Auth::Public,
        Auth::ApiKey {
            fields: &[Field {
                key: "token",
                label: "API key",
                kind: FieldKind::Secret,
                required: true,
                placeholder: "BSA… or tvly-…",
                help: "Brave Search and Tavily need a key; SearXNG needs none.",
            }],
        },
    ],
    config: &[
        Field {
            key: "provider",
            label: "Search with",
            kind: FieldKind::Choice(&[
                Choice {
                    value: "searxng",
                    label: "SearXNG (self-hosted)",
                },
                Choice {
                    value: "brave",
                    label: "Brave Search API",
                },
                Choice {
                    value: "tavily",
                    label: "Tavily",
                },
            ]),
            required: true,
            placeholder: "",
            help: "",
        },
        Field {
            key: "url",
            label: "SearXNG address",
            kind: FieldKind::Url,
            required: false,
            placeholder: "http://searxng.lan:8080",
            help: "Only for SearXNG: the address you open it at.",
        },
    ],
    products: &[],
    tools: &[ToolSpec {
        name: "search",
        description: "Search the web; answers each result's title, address and a snippet. Open a result with the browser to read it.",
        risk: Risk::Read,
        product: None,
        input: r#"{"type":"object","properties":{"query":{"type":"string"},"limit":{"type":"integer","minimum":1,"maximum":20,"description":"10 when absent."},"recent":{"type":"string","enum":["day","week","month","year"],"description":"Only pages from this last period."}},"required":["query"],"additionalProperties":false}"#,
    }],
    events: &[],
    level: Level::Read,
    guide: &[
        Step {
            title: "SearXNG: turn on its JSON answers",
            body: "SearXNG answers searches as JSON only when settings.yml allows it. Add json to search.formats, as below, and restart SearXNG. Choose No sign-in here and enter its address.",
            link: Some("https://docs.searxng.org/admin/settings/settings_search.html"),
            copy: Some("search:\n  formats:\n    - html\n    - json"),
        },
        Step {
            title: "Brave Search or Tavily: paste a key",
            body: "Brave's free plan gives 2,000 searches a month and Tavily's 1,000 credits. Make a key in their dashboard and paste it.",
            link: Some("https://api-dashboard.search.brave.com/app/keys"),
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
    recent: Option<String>,
}

impl Connector for WebSearch {
    fn manifest(&self) -> &'static Manifest {
        &MANIFEST
    }

    /// A one-result search proves the address or key; there is no account to name.
    fn check<'a>(&'a self, cx: &'a Context) -> Answer<'a, Account> {
        Box::pin(async move {
            let probe = json!({"query": "cubebot", "limit": 1});
            search(cx, probe).await?;
            let name = match provider(cx)? {
                "searxng" => "SearXNG",
                "brave" => "Brave Search",
                _ => "Tavily",
            };
            Ok(Account { name: name.into() })
        })
    }

    fn call<'a>(&'a self, cx: &'a Context, tool: &'a str, input: Value) -> Answer<'a, Value> {
        Box::pin(async move {
            match tool {
                "search" => search(cx, input).await,
                _ => Err(Error::UnknownTool),
            }
        })
    }
}

fn provider(cx: &Context) -> Result<&str, Error> {
    match cx.setting("provider") {
        Some(chosen @ ("searxng" | "brave" | "tavily")) => Ok(chosen),
        _ => Err(Error::Invalid(
            "the connection has no search provider".into(),
        )),
    }
}

async fn search(cx: &Context, input: Value) -> Result<Value, Error> {
    let search: Search = crate::input(input)?;
    let limit = search.limit.unwrap_or(10).clamp(1, 20);
    let (request, list, snippet) = match provider(cx)? {
        "searxng" => (searxng(cx, &search)?, "/results", "content"),
        "brave" => (brave(cx, &search, limit)?, "/web/results", "description"),
        _ => (tavily(cx, &search, limit)?, "/results", "content"),
    };
    let found = cx.json(request).await?;
    let results = found
        .pointer(list)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let shown: Vec<Value> = results
        .iter()
        .take(usize::from(limit))
        .map(|result| {
            let text = result[snippet].as_str().unwrap_or_default();
            json!({
                "title": result["title"],
                "url": result["url"],
                "snippet": crate::clip(text, LONGEST_SNIPPET, crate::CUT),
            })
        })
        .collect();
    Ok(json!({"results": shown}))
}

fn searxng(cx: &Context, search: &Search) -> Result<RequestBuilder, Error> {
    let server = cx
        .setting("url")
        .ok_or_else(|| Error::Invalid("SearXNG needs its address in the connection".into()))?;
    let url = format!("{}/search", server.trim_end_matches('/'));
    let mut query = vec![("q", search.query.as_str()), ("format", "json")];
    query.extend(
        search
            .recent
            .as_deref()
            .map(|recent| ("time_range", recent)),
    );
    Ok(cx.request(Method::GET, &url)?.query(&query))
}

fn brave(cx: &Context, search: &Search, limit: u8) -> Result<RequestBuilder, Error> {
    let mut query = vec![("q", search.query.clone()), ("count", limit.to_string())];
    // Brave's periods: past day, week, month or year.
    let period = search.recent.as_deref().map(|recent| match recent {
        "day" => "pd",
        "week" => "pw",
        "month" => "pm",
        _ => "py",
    });
    query.extend(period.map(|period| ("freshness", period.to_owned())));
    Ok(cx
        .request(Method::GET, BRAVE)?
        .header("x-subscription-token", cx.token()?)
        .query(&query))
}

fn tavily(cx: &Context, search: &Search, limit: u8) -> Result<RequestBuilder, Error> {
    let mut body = json!({"query": search.query, "max_results": limit});
    if let Some(recent) = &search.recent {
        body["time_range"] = json!(recent);
    }
    Ok(cx
        .request(Method::POST, TAVILY)?
        .bearer_auth(cx.token()?)
        .json(&body))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Credential,
        testing::{Exchange, Fixture},
    };

    fn cx(fixture: &Fixture, provider: &str, key: Option<&str>) -> Context {
        let fields = key
            .map(|key| ("token".to_owned(), key.to_owned()))
            .into_iter()
            .collect();
        let config = json!({"provider": provider, "url": fixture.origin()});
        Context::new(config, Credential::Fields { fields }).with_origin(&fixture.origin())
    }

    /// SearXNG's answer is a real one's shape with results added, as this sandbox reached no
    /// search engine; Brave's and Tavily's follow their API references.
    fn recorded(name: &str) -> Value {
        let path = format!(
            "{}/fixtures/web-search/{name}.json",
            env!("CARGO_MANIFEST_DIR")
        );
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    #[tokio::test]
    async fn every_provider_answers_the_same_shape() {
        let fixture = Fixture::start(vec![
            Exchange::new(
                "GET",
                "/search?q=proxmox+backup&format=json&time_range=week",
                200,
                recorded("searxng"),
            ),
            Exchange::new(
                "GET",
                "/api.search.brave.com/res/v1/web/search?q=proxmox+backup&count=5&freshness=pw",
                200,
                recorded("brave"),
            ),
            Exchange::new("POST", "/api.tavily.com/search", 200, recorded("tavily")),
        ])
        .await;
        let input = json!({"query": "proxmox backup", "limit": 5, "recent": "week"});
        for (provider, key) in [
            ("searxng", None),
            ("brave", Some("BSA-key")),
            ("tavily", Some("tvly-key")),
        ] {
            let found = WebSearch
                .call(&cx(&fixture, provider, key), "search", input.clone())
                .await
                .unwrap();
            assert_eq!(
                found["results"][0]["url"], "https://pbs.proxmox.com/docs/",
                "{provider}"
            );
            assert!(
                found["results"][0]["snippet"]
                    .as_str()
                    .unwrap()
                    .contains("enterprise"),
                "{provider}"
            );
        }
        let seen = fixture.finish().await;
        assert_eq!(seen[1].header("x-subscription-token"), Some("BSA-key"));
        assert_eq!(seen[2].header("authorization"), Some("Bearer tvly-key"));
        assert_eq!(
            seen[2].json(),
            json!({"query": "proxmox backup", "max_results": 5, "time_range": "week"})
        );
    }

    #[tokio::test]
    async fn a_provider_must_be_chosen_and_searxng_needs_its_address() {
        let none = Context::new(
            json!({}),
            Credential::Fields {
                fields: Default::default(),
            },
        );
        let refused = WebSearch.call(&none, "search", json!({"query": "x"})).await;
        assert!(matches!(refused, Err(Error::Invalid(_))));
        let no_address = Context::new(
            json!({"provider": "searxng"}),
            Credential::Fields {
                fields: Default::default(),
            },
        );
        let refused = WebSearch
            .call(&no_address, "search", json!({"query": "x"}))
            .await;
        assert!(matches!(refused, Err(Error::Invalid(_))));
    }
}
