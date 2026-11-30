//! Immich, the self-hosted photo library, through its REST API with an API key
//! (https://api.immich.app/). Searching by meaning needs Immich's machine-learning service;
//! searching by date, place or album works without it.
use crate::{
    Account, Answer, Auth, Category, Connector, Context, Error, Field, FieldKind, Level, Manifest,
    PRIVATE_ADDRESS, Risk, Step, ToolSpec,
};
use reqwest::{Method, RequestBuilder};
use serde::Deserialize;
use serde_json::{Map, Value, json};

pub struct Immich;

static MANIFEST: Manifest = Manifest {
    id: "immich",
    name: "Immich",
    description: "Search your Immich photo library, save photos to the workspace and organise albums.",
    category: Category::Files,
    auth: &[Auth::ApiKey {
        fields: &[Field {
            key: "token",
            label: "API key",
            kind: FieldKind::Secret,
            required: true,
            placeholder: "",
            help: "From Account Settings › API Keys in Immich.",
        }],
    }],
    config: &[Field {
        key: "url",
        label: "Server address",
        kind: FieldKind::Url,
        required: true,
        placeholder: "http://immich.lan:2283",
        help: "The address you open Immich at.",
    }],
    products: &[],
    tools: &[
        ToolSpec {
            name: "search_photos",
            description: "Find photos and videos by what they show (such as \"receipt\" or \"dog on the beach\"), by when and where they were taken, or in an album. Newest first.",
            risk: Risk::Read,
            product: None,
            input: r#"{"type":"object","properties":{"query":{"type":"string","description":"What the photo shows; needs Immich's machine learning."},"taken_after":{"type":"string","description":"RFC 3339, such as 2026-03-01T00:00:00Z."},"taken_before":{"type":"string"},"city":{"type":"string"},"album_id":{"type":"string"},"favorite":{"type":"boolean"},"limit":{"type":"integer","minimum":1,"maximum":100}},"additionalProperties":false}"#,
        },
        ToolSpec {
            name: "list_albums",
            description: "The albums the account owns or shares, with how many items each holds.",
            risk: Risk::Read,
            product: None,
            input: r#"{"type":"object","properties":{},"additionalProperties":false}"#,
        },
        ToolSpec {
            name: "save_photo",
            description: "Save a photo or video's original file to the workspace, up to 25 MiB.",
            risk: Risk::Read,
            product: None,
            input: r#"{"type":"object","properties":{"id":{"type":"string","description":"The item's id from search_photos."}},"required":["id"],"additionalProperties":false}"#,
        },
        ToolSpec {
            name: "create_album",
            description: "Make an album, optionally with photos in it.",
            risk: Risk::Write,
            product: None,
            input: r#"{"type":"object","properties":{"name":{"type":"string"},"description":{"type":"string"},"photo_ids":{"type":"array","items":{"type":"string"}}},"required":["name"],"additionalProperties":false}"#,
        },
        ToolSpec {
            name: "add_to_album",
            description: "Add photos or videos to an album; ones already in it are left as they are.",
            risk: Risk::Write,
            product: None,
            input: r#"{"type":"object","properties":{"album_id":{"type":"string"},"photo_ids":{"type":"array","items":{"type":"string"},"minItems":1,"maxItems":500}},"required":["album_id","photo_ids"],"additionalProperties":false}"#,
        },
    ],
    events: &[],
    level: Level::Read,
    guide: &[
        Step {
            title: "Create an API key",
            body: "In Immich open Account Settings › API Keys, choose New API Key, name it Cubebot and give it the permissions below (or all). Copy it: it is shown only once.",
            link: None,
            copy: Some(
                "user.read\nasset.read\nasset.download\nalbum.read\nalbum.create\nalbumAsset.create",
            ),
        },
        Step {
            title: "Enter the server's address",
            body: "Use the address you open Immich at, such as http://192.168.1.20:2283, then paste the key.",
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
    query: Option<String>,
    taken_after: Option<String>,
    taken_before: Option<String>,
    city: Option<String>,
    album_id: Option<String>,
    favorite: Option<bool>,
    limit: Option<u8>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Save {
    id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewAlbum {
    name: String,
    description: Option<String>,
    #[serde(default)]
    photo_ids: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Add {
    album_id: String,
    photo_ids: Vec<String>,
}

impl Connector for Immich {
    fn manifest(&self) -> &'static Manifest {
        &MANIFEST
    }

    fn check<'a>(&'a self, cx: &'a Context) -> Answer<'a, Account> {
        Box::pin(async move {
            let me = cx.json(api(cx, Method::GET, "/users/me")?).await?;
            let name = me["email"].as_str().unwrap_or("Immich account");
            Ok(Account { name: name.into() })
        })
    }

    fn call<'a>(&'a self, cx: &'a Context, tool: &'a str, input: Value) -> Answer<'a, Value> {
        Box::pin(async move {
            match tool {
                "search_photos" => search(cx, input).await,
                "list_albums" => list_albums(cx, input).await,
                "save_photo" => save(cx, input).await,
                "create_album" => create_album(cx, input).await,
                "add_to_album" => add(cx, input).await,
                _ => Err(Error::UnknownTool),
            }
        })
    }
}

/// A request to `/api<path>` on the configured server, with the key.
fn api(cx: &Context, method: Method, path: &str) -> Result<RequestBuilder, Error> {
    let server = cx
        .setting("url")
        .ok_or_else(|| Error::Invalid("the connection has no server address".into()))?;
    let url = format!("{}/api{path}", server.trim_end_matches('/'));
    Ok(cx.request(method, &url)?.header("x-api-key", cx.token()?))
}

/// Immich's ids are UUIDs; anything else could change the path.
fn id(text: &str) -> Result<&str, Error> {
    let hex =
        |part: &str, len: usize| part.len() == len && part.bytes().all(|b| b.is_ascii_hexdigit());
    let parts: Vec<&str> = text.split('-').collect();
    let valid = parts.len() == 5
        && [8, 4, 4, 4, 12]
            .iter()
            .zip(&parts)
            .all(|(len, part)| hex(part, *len));
    valid
        .then_some(text)
        .ok_or_else(|| Error::Invalid(format!("{text:?} is not an Immich id")))
}

fn asset(asset: &Value) -> Value {
    let exif = &asset["exifInfo"];
    json!({
        "id": asset["id"],
        "type": asset["type"],
        "file_name": asset["originalFileName"],
        "taken_at": asset["localDateTime"],
        "favorite": asset["isFavorite"],
        "city": exif["city"],
        "country": exif["country"],
        "camera": exif["model"],
        "description": exif["description"],
    })
}

async fn search(cx: &Context, input: Value) -> Result<Value, Error> {
    let search: Search = crate::input(input)?;
    let mut body = Map::new();
    body.insert(
        "size".into(),
        json!(search.limit.unwrap_or(25).clamp(1, 100)),
    );
    body.insert("withExif".into(), json!(true));
    let filters = [
        ("takenAfter", search.taken_after.map(Value::from)),
        ("takenBefore", search.taken_before.map(Value::from)),
        ("city", search.city.map(Value::from)),
        ("isFavorite", search.favorite.map(Value::from)),
    ];
    body.extend(
        filters
            .into_iter()
            .filter_map(|(key, value)| Some((key.into(), value?))),
    );
    if let Some(album) = &search.album_id {
        body.insert("albumIds".into(), json!([id(album)?]));
    }
    let path = match search.query {
        Some(query) => {
            body.insert("query".into(), json!(query));
            "/search/smart"
        }
        None => "/search/metadata",
    };
    let found = cx.json(api(cx, Method::POST, path)?.json(&body)).await?;
    let items = found["assets"]["items"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    Ok(json!({
        "photos": items.iter().map(asset).collect::<Vec<_>>(),
        "more": !found["assets"]["nextPage"].is_null(),
    }))
}

async fn list_albums(cx: &Context, input: Value) -> Result<Value, Error> {
    crate::input::<Map<String, Value>>(input)?;
    let found = cx.json(api(cx, Method::GET, "/albums")?).await?;
    let albums: Vec<Value> = found
        .as_array()
        .into_iter()
        .flatten()
        .map(|album| {
            json!({
                "id": album["id"],
                "name": album["albumName"],
                "description": album["description"],
                "items": album["assetCount"],
                "shared": album["shared"],
                "updated_at": album["updatedAt"],
            })
        })
        .collect();
    Ok(json!({"albums": albums}))
}

async fn save(cx: &Context, input: Value) -> Result<Value, Error> {
    let save: Save = crate::input(input)?;
    let path = format!("/assets/{}", id(&save.id)?);
    let found = cx.json(api(cx, Method::GET, &path)?).await?;
    let (bytes, kind) = cx
        .bytes(api(cx, Method::GET, &format!("{path}/original"))?)
        .await?;
    let name = found["originalFileName"].as_str().unwrap_or("photo");
    Ok(crate::file(name, kind.as_deref(), &bytes))
}

fn ids(list: &[String]) -> Result<Vec<&str>, Error> {
    list.iter().map(|item| id(item)).collect()
}

async fn create_album(cx: &Context, input: Value) -> Result<Value, Error> {
    let album: NewAlbum = crate::input(input)?;
    let mut body = json!({"albumName": album.name, "assetIds": ids(&album.photo_ids)?});
    if let Some(description) = album.description {
        body["description"] = json!(description);
    }
    let made = cx
        .json(api(cx, Method::POST, "/albums")?.json(&body))
        .await?;
    Ok(json!({"id": made["id"], "name": made["albumName"], "items": made["assetCount"]}))
}

async fn add(cx: &Context, input: Value) -> Result<Value, Error> {
    let add: Add = crate::input(input)?;
    let path = format!("/albums/{}/assets", id(&add.album_id)?);
    let body = json!({"ids": ids(&add.photo_ids)?});
    let results = cx.json(api(cx, Method::PUT, &path)?.json(&body)).await?;
    let results = results.as_array().map(Vec::as_slice).unwrap_or_default();
    let added = results
        .iter()
        .filter(|result| result["success"] == true)
        .count();
    let already: Vec<&Value> = results
        .iter()
        .filter(|result| result["error"] == "duplicate")
        .map(|result| &result["id"])
        .collect();
    Ok(json!({"added": added, "already_in_album": already}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Credential,
        testing::{Exchange, Fixture},
    };

    const RECEIPT: &str = "4f1d9a3e-2b7c-4d1e-8f6a-0c3b5e7d9a12";
    const ALBUM: &str = "b5e3c1d2-6f4a-4b8e-9c7d-1a2b3c4d5e6f";

    fn cx(fixture: &Fixture) -> Context {
        let credential = Credential::Fields {
            fields: [("token".into(), "immich-api-key".into())].into(),
        };
        Context::new(json!({"url": fixture.origin()}), credential).with_origin(&fixture.origin())
    }

    /// Answers shaped from Immich's OpenAPI document (3.4); this sandbox could not pull its images.
    fn recorded(name: &str) -> Value {
        let path = format!("{}/fixtures/immich/{name}.json", env!("CARGO_MANIFEST_DIR"));
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    #[tokio::test]
    async fn a_query_searches_by_meaning_and_filters_alone_by_metadata() {
        let fixture = Fixture::start(vec![
            Exchange::new("POST", "/api/search/smart", 200, recorded("search")),
            Exchange::new("POST", "/api/search/metadata", 200, recorded("search")),
        ])
        .await;
        let cx = cx(&fixture);
        let found = Immich
            .call(
                &cx,
                "search_photos",
                json!({"query": "receipt", "city": "Curitiba", "limit": 5}),
            )
            .await
            .unwrap();
        assert_eq!(found["photos"][0]["file_name"], "PXL_20260314_receipt.jpg");
        assert_eq!(found["photos"][0]["city"], "Curitiba");
        assert_eq!(found["more"], false);
        let input = json!({"taken_after": "2026-03-01T00:00:00Z", "album_id": ALBUM});
        Immich.call(&cx, "search_photos", input).await.unwrap();
        let seen = fixture.finish().await;
        assert_eq!(seen[0].header("x-api-key"), Some("immich-api-key"));
        assert_eq!(
            seen[0].json(),
            json!({"size": 5, "withExif": true, "city": "Curitiba", "query": "receipt"})
        );
        assert_eq!(
            seen[1].json(),
            json!({"size": 25, "withExif": true, "takenAfter": "2026-03-01T00:00:00Z", "albumIds": [ALBUM]})
        );
    }

    #[tokio::test]
    async fn albums_are_listed_made_and_filled() {
        let fixture = Fixture::start(vec![
            Exchange::new("GET", "/api/albums", 200, recorded("albums")),
            Exchange::new("POST", "/api/albums", 201, recorded("albums")[0].clone()),
            Exchange::new(
                "PUT",
                &format!("/api/albums/{ALBUM}/assets"),
                200,
                recorded("added"),
            ),
        ])
        .await;
        let cx = cx(&fixture);
        let albums = Immich.call(&cx, "list_albums", json!({})).await.unwrap();
        assert_eq!(albums["albums"][0]["name"], "Homelab build");
        assert_eq!(albums["albums"][0]["items"], 2);
        Immich
            .call(
                &cx,
                "create_album",
                json!({"name": "Homelab build", "photo_ids": [RECEIPT]}),
            )
            .await
            .unwrap();
        let photos = [RECEIPT, "7c2e8b41-9d3f-4a6b-b1e5-3f8a0d6c2e74"];
        let added = Immich
            .call(
                &cx,
                "add_to_album",
                json!({"album_id": ALBUM, "photo_ids": photos}),
            )
            .await
            .unwrap();
        assert_eq!(
            added,
            json!({"added": 1, "already_in_album": ["7c2e8b41-9d3f-4a6b-b1e5-3f8a0d6c2e74"]})
        );
        let seen = fixture.finish().await;
        assert_eq!(
            seen[1].json(),
            json!({"albumName": "Homelab build", "assetIds": [RECEIPT]})
        );
        assert_eq!(seen[2].json(), json!({"ids": photos}));
    }

    #[tokio::test]
    async fn a_photo_is_saved_under_its_own_name() {
        let fixture = Fixture::start(vec![
            Exchange::new(
                "GET",
                &format!("/api/assets/{RECEIPT}"),
                200,
                recorded("asset"),
            ),
            Exchange::raw(
                "GET",
                &format!("/api/assets/{RECEIPT}/original"),
                200,
                "JPEGDATA",
            )
            .header("content-type", "image/jpeg"),
        ])
        .await;
        let saved = Immich
            .call(&cx(&fixture), "save_photo", json!({"id": RECEIPT}))
            .await
            .unwrap();
        assert_eq!(
            saved,
            crate::file("PXL_20260314_receipt.jpg", Some("image/jpeg"), b"JPEGDATA")
        );
        fixture.finish().await;
    }

    #[tokio::test]
    async fn ids_that_are_not_uuids_never_reach_the_server() {
        let fixture = Fixture::start(Vec::new()).await;
        let cx = cx(&fixture);
        for (tool, input) in [
            ("save_photo", json!({"id": "../users/me"})),
            (
                "add_to_album",
                json!({"album_id": ALBUM, "photo_ids": ["x"]}),
            ),
            ("search_photos", json!({"album_id": "all"})),
        ] {
            let refused = Immich.call(&cx, tool, input).await;
            assert!(
                matches!(refused, Err(Error::Invalid(_))),
                "{tool}: {refused:?}"
            );
        }
        assert!(fixture.finish().await.is_empty());
    }

    /// The read tools against a real server: set `CUBEBOT_LIVE_IMMICH_URL` and
    /// `CUBEBOT_LIVE_IMMICH_TOKEN`, then run `cargo test -p cubebot-connectors live_immich -- --ignored`.
    #[tokio::test]
    #[ignore = "needs an Immich server"]
    async fn live_immich() {
        let env = |key: &str| std::env::var(format!("CUBEBOT_LIVE_IMMICH_{key}")).unwrap();
        let credential = Credential::Fields {
            fields: [("token".into(), env("TOKEN"))].into(),
        };
        let cx = Context::new(json!({"url": env("URL")}), credential);
        println!("check: {:?}", Immich.check(&cx).await.unwrap());
        let found = Immich
            .call(&cx, "search_photos", json!({"limit": 1}))
            .await
            .unwrap();
        println!("search_photos: {found}");
        println!(
            "list_albums: {}",
            Immich.call(&cx, "list_albums", json!({})).await.unwrap()
        );
        if let Some(id) = found["photos"][0]["id"].as_str() {
            let saved = Immich
                .call(&cx, "save_photo", json!({"id": id}))
                .await
                .unwrap();
            println!("save_photo: {}", saved["name"]);
        }
    }
}
