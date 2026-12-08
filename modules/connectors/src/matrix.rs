//! A Matrix account, usually a bot user, through the client-server API
//! (https://spec.matrix.org/v1.16/client-server-api/) with an access token, on any homeserver:
//! Synapse, Conduit, Dendrite or matrix.org. Encrypted rooms are not readable without the
//! account's keys, so agents use unencrypted rooms.
use crate::{
    Account, Answer, Auth, Category, Connector, Context, Error, Event, EventSpec, Field, FieldKind,
    Level, Manifest, PRIVATE_ADDRESS, Poll, Risk, Step, ToolSpec,
};
use reqwest::{Method, RequestBuilder, Url};
use serde::Deserialize;
use serde_json::{Value, json};

const ROOMS: usize = 50;
const LONGEST_MESSAGE: usize = 4_000;
/// Only messages, a few per room, so a sync stays small.
const SYNC_FILTER: &str = r#"{"presence":{"types":[]},"account_data":{"types":[]},"room":{"state":{"types":[]},"ephemeral":{"types":[]},"account_data":{"types":[]},"timeline":{"limit":20,"types":["m.room.message"]}}}"#;

pub struct Matrix;

static MANIFEST: Manifest = Manifest {
    id: "matrix",
    name: "Matrix",
    description: "Read and send messages in Matrix rooms, on your own homeserver or matrix.org.",
    category: Category::Chat,
    auth: &[Auth::ApiKey {
        fields: &[Field {
            key: "token",
            label: "Access token",
            kind: FieldKind::Secret,
            required: true,
            placeholder: "syt_…",
            help: "The bot account's access token, from Element's Settings › Help & About › Access token.",
        }],
    }],
    config: &[Field {
        key: "url",
        label: "Homeserver address",
        kind: FieldKind::Url,
        required: true,
        placeholder: "https://matrix.example.com",
        help: "The client API address of the account's homeserver, such as https://matrix-client.matrix.org.",
    }],
    products: &[],
    tools: &[
        ToolSpec {
            name: "list_rooms",
            description: "The rooms the account has joined, with their ids and names.",
            risk: Risk::Read,
            product: None,
            input: r#"{"type":"object","properties":{},"additionalProperties":false}"#,
        },
        ToolSpec {
            name: "read_messages",
            description: "A room's latest text messages, oldest first.",
            risk: Risk::Read,
            product: None,
            input: r##"{"type":"object","properties":{"room":{"type":"string","description":"A room id such as !abc:example.com, or an alias such as #homelab:example.com."},"limit":{"type":"integer","minimum":1,"maximum":100}},"required":["room"],"additionalProperties":false}"##,
        },
        ToolSpec {
            name: "join_room",
            description: "Join a room the account was invited to, or a public one.",
            risk: Risk::Write,
            product: None,
            input: r##"{"type":"object","properties":{"room":{"type":"string","description":"A room id or alias."}},"required":["room"],"additionalProperties":false}"##,
        },
        ToolSpec {
            name: "send_message",
            description: "Post a text message in a room; Markdown is shown as plain text.",
            risk: Risk::Send,
            product: None,
            input: r##"{"type":"object","properties":{"room":{"type":"string","description":"A room id or alias."},"text":{"type":"string"}},"required":["room","text"],"additionalProperties":false}"##,
        },
    ],
    events: &[
        EventSpec {
            kind: "message.received",
            description: "Someone else posted a message in a room the account has joined.",
            product: None,
        },
        EventSpec {
            kind: "message.mentioned",
            description: "A message mentions the account; it also counts as a message received.",
            product: None,
        },
        EventSpec {
            kind: "room.invited",
            description: "The account was invited to a room.",
            product: None,
        },
    ],
    level: Level::Full,
    guide: &[
        Step {
            title: "Make an account for your agents",
            body: "Register a user such as @cubebot on your homeserver, sign in to it with Element, and copy its access token from Settings › Help & About › Advanced. A separate account keeps your own messages out of the agents' reach.",
            link: Some("https://app.element.io"),
            copy: None,
        },
        Step {
            title: "Enter the homeserver's address",
            body: "Use the address clients connect to, such as https://matrix.example.com, then paste the token. Invite the account to the rooms agents should use; with the room.invited event an agent can join by itself.",
            link: None,
            copy: None,
        },
        PRIVATE_ADDRESS,
    ],
    warning: Some(
        "Agents cannot read end-to-end encrypted rooms: use unencrypted rooms with this account.",
    ),
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Room {
    room: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Read {
    room: String,
    limit: Option<u8>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Message {
    room: String,
    text: String,
}

impl Connector for Matrix {
    fn manifest(&self) -> &'static Manifest {
        &MANIFEST
    }

    fn check<'a>(&'a self, cx: &'a Context) -> Answer<'a, Account> {
        Box::pin(async move {
            Ok(Account {
                name: me(cx).await?,
            })
        })
    }

    fn call<'a>(&'a self, cx: &'a Context, tool: &'a str, input: Value) -> Answer<'a, Value> {
        Box::pin(async move {
            match tool {
                "list_rooms" => list_rooms(cx, input).await,
                "read_messages" => read_messages(cx, input).await,
                "join_room" => join_room(cx, input).await,
                "send_message" => send_message(cx, input).await,
                _ => Err(Error::UnknownTool),
            }
        })
    }

    /// Messages from others and invitations since the last sync; the cursor is its `next_batch`.
    fn poll<'a>(&'a self, cx: &'a Context, cursor: Option<&'a str>) -> Answer<'a, Poll> {
        Box::pin(async move {
            // The same filter every time: a room it left out before would come back as new.
            let mut query = vec![("timeout", "0"), ("filter", SYNC_FILTER)];
            query.extend(cursor.map(|since| ("since", since)));
            let synced = cx
                .json(api(cx, Method::GET, &["sync"])?.query(&query))
                .await?;
            let events = match cursor {
                Some(_) => happened(&synced, &me(cx).await?),
                None => Vec::new(),
            };
            Ok(Poll {
                events,
                cursor: synced["next_batch"].as_str().map(str::to_owned),
            })
        })
    }
}

/// A request to `/_matrix/client/v3/<segments>`, each segment percent-encoded so an alias's
/// `#` and an id's `/`-free text stay inside it.
fn api(cx: &Context, method: Method, segments: &[&str]) -> Result<RequestBuilder, Error> {
    let server = cx
        .setting("url")
        .ok_or_else(|| Error::Invalid("the connection has no homeserver address".into()))?;
    let invalid = || Error::Invalid("the homeserver address is not valid".into());
    let mut url = Url::parse(server).map_err(|_| invalid())?;
    url.path_segments_mut()
        .map_err(|_| invalid())?
        .pop_if_empty()
        .extend(["_matrix", "client", "v3"])
        .extend(segments);
    Ok(cx.request(method, url.as_str())?.bearer_auth(cx.token()?))
}

async fn me(cx: &Context) -> Result<String, Error> {
    let who = cx
        .json(api(cx, Method::GET, &["account", "whoami"])?)
        .await?;
    Ok(who["user_id"].as_str().unwrap_or("Matrix account").into())
}

/// A room id as given, or the id an alias names.
async fn room_id(cx: &Context, room: &str) -> Result<String, Error> {
    match room.chars().next() {
        // Room version 12 ids carry no server name, so `!` and a hash are enough.
        Some('!') if room.len() > 1 && !room.contains('/') => Ok(room.into()),
        Some('#') if room.contains(':') => {
            let found = cx
                .json(api(cx, Method::GET, &["directory", "room", room])?)
                .await?;
            found["room_id"]
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| Error::NotFound(format!("no room is named {room}")))
        }
        _ => Err(Error::Invalid(format!(
            "{room:?} is not a room id such as !abc:example.com or an alias such as #homelab:example.com"
        ))),
    }
}

fn message(event: &Value) -> Value {
    let body = event["content"]["body"].as_str().unwrap_or_default();
    json!({
        "id": event["event_id"],
        "sender": event["sender"],
        "sent_at_ms": event["origin_server_ts"],
        "text": crate::clip(body, LONGEST_MESSAGE, crate::CUT),
    })
}

async fn list_rooms(cx: &Context, input: Value) -> Result<Value, Error> {
    crate::input::<serde_json::Map<String, Value>>(input)?;
    let joined = cx.json(api(cx, Method::GET, &["joined_rooms"])?).await?;
    let ids = joined["joined_rooms"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let mut rooms = Vec::new();
    for id in ids.iter().filter_map(Value::as_str).take(ROOMS) {
        let path = ["rooms", id, "state", "m.room.name", ""];
        // A room without a name answers 404; it is still listed.
        let name = match cx.json(api(cx, Method::GET, &path)?).await {
            Ok(state) => state["name"].clone(),
            Err(Error::NotFound(_)) => Value::Null,
            Err(other) => return Err(other),
        };
        rooms.push(json!({"id": id, "name": name}));
    }
    Ok(json!({"rooms": rooms, "more": ids.len().saturating_sub(ROOMS)}))
}

async fn read_messages(cx: &Context, input: Value) -> Result<Value, Error> {
    let read: Read = crate::input(input)?;
    let id = room_id(cx, &read.room).await?;
    let limit = read.limit.unwrap_or(20).clamp(1, 100).to_string();
    let query = [
        ("dir", "b"),
        ("limit", limit.as_str()),
        ("filter", r#"{"types":["m.room.message"]}"#),
    ];
    let found = cx
        .json(api(cx, Method::GET, &["rooms", &id, "messages"])?.query(&query))
        .await?;
    let chunk = found["chunk"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let messages: Vec<Value> = chunk.iter().rev().map(message).collect();
    Ok(json!({"room": id, "messages": messages}))
}

async fn join_room(cx: &Context, input: Value) -> Result<Value, Error> {
    let room: Room = crate::input(input)?;
    // An alias is joined as it is, so the server can reach a room on another homeserver.
    let target = match room.room.starts_with('#') && room.room.contains(':') {
        true => room.room.clone(),
        false => room_id(cx, &room.room).await?,
    };
    let joined = cx
        .json(api(cx, Method::POST, &["join", &target])?.json(&json!({})))
        .await?;
    Ok(json!({"joined": joined["room_id"]}))
}

async fn send_message(cx: &Context, input: Value) -> Result<Value, Error> {
    let sent: Message = crate::input(input)?;
    let id = room_id(cx, &sent.room).await?;
    // The transaction id makes a retried request post once.
    let transaction = format!("cubebot-{}", crate::dav::now_nanos());
    let path = ["rooms", id.as_str(), "send", "m.room.message", &transaction];
    let body = json!({"msgtype": "m.text", "body": sent.text});
    let made = cx.json(api(cx, Method::PUT, &path)?.json(&body)).await?;
    Ok(json!({"room": id, "id": made["event_id"]}))
}

/// The sync's messages from others and its invitations, as events.
/// Clients list who a message mentions in `m.mentions`; older ones only write the user id.
fn mentions(event: &Value, me: &str) -> bool {
    let listed = event["content"]["m.mentions"]["user_ids"]
        .as_array()
        .is_some_and(|ids| ids.iter().any(|id| id == me));
    listed
        || event["content"]["body"]
            .as_str()
            .is_some_and(|body| body.contains(me))
}

fn happened(synced: &Value, me: &str) -> Vec<Event> {
    let mut events = Vec::new();
    let joined = synced["rooms"]["join"].as_object().into_iter().flatten();
    for (room, state) in joined {
        let timeline = state["timeline"]["events"].as_array().into_iter().flatten();
        for event in
            timeline.filter(|event| event["sender"] != me && event["type"] == "m.room.message")
        {
            let mut data = message(event);
            data["room"] = json!(room);
            let summary: String = format!(
                "{} in {room}: {}",
                event["sender"].as_str().unwrap_or_default(),
                data["text"].as_str().unwrap_or_default()
            )
            .chars()
            .take(200)
            .collect();
            let id = event["event_id"].as_str().unwrap_or_default();
            if mentions(event, me) {
                events.push(Event {
                    kind: "message.mentioned",
                    id: format!("{id}@mention"),
                    summary: summary.clone(),
                    data: data.clone(),
                });
            }
            events.push(Event {
                kind: "message.received",
                id: id.into(),
                summary,
                data,
            });
        }
    }
    let invites = synced["rooms"]["invite"].as_object().into_iter().flatten();
    events.extend(invites.map(|(room, _)| Event {
        kind: "room.invited",
        id: format!("invite@{room}"),
        summary: format!("Invited to {room}"),
        data: json!({"room": room}),
    }));
    events
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Credential,
        testing::{Exchange, Fixture},
    };

    const TOKEN: &str = "syt_Y3ViZWJvdA_matrix-access-token";
    const ROOM: &str = "!UiR3otk3Dbcg2i6QiFlDlJy9mZ_bikeW2aSXB-_8RqY";
    /// The room id as it appears in a path.
    const ROOM_PATH: &str = "!UiR3otk3Dbcg2i6QiFlDlJy9mZ_bikeW2aSXB-_8RqY";

    fn cx(fixture: &Fixture) -> Context {
        let credential = Credential::Fields {
            fields: [("token".into(), TOKEN.into())].into(),
        };
        Context::new(json!({"url": fixture.origin()}), credential).with_origin(&fixture.origin())
    }

    /// Answers recorded from Synapse 1.166.0 with a bot account, @victor and a Homelab room.
    fn recorded(name: &str) -> Value {
        let path = format!("{}/fixtures/matrix/{name}.json", env!("CARGO_MANIFEST_DIR"));
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    /// `path` with `query` encoded the way requests encode it.
    fn with(path: &str, query: &[(&str, &str)]) -> String {
        let url = Url::parse_with_params(&format!("http://h{path}"), query).unwrap();
        format!("{}?{}", url.path(), url.query().unwrap())
    }

    #[tokio::test]
    async fn rooms_are_listed_by_name_and_messages_read_oldest_first() {
        let v3 = "/_matrix/client/v3";
        let fixture = Fixture::start(vec![
            Exchange::new(
                "GET",
                &format!("{v3}/joined_rooms"),
                200,
                recorded("joined"),
            ),
            Exchange::new(
                "GET",
                &format!("{v3}/rooms/{ROOM_PATH}/state/m.room.name/"),
                200,
                recorded("name"),
            ),
            Exchange::new(
                "GET",
                &format!("{v3}/directory/room/%23homelab:lab.local"),
                200,
                recorded("alias"),
            ),
            Exchange::new(
                "GET",
                &with(
                    &format!("{v3}/rooms/{ROOM_PATH}/messages"),
                    &[
                        ("dir", "b"),
                        ("limit", "20"),
                        ("filter", r#"{"types":["m.room.message"]}"#),
                    ],
                ),
                200,
                recorded("messages"),
            ),
        ])
        .await;
        let cx = cx(&fixture);
        let rooms = Matrix.call(&cx, "list_rooms", json!({})).await.unwrap();
        assert_eq!(rooms["rooms"], json!([{"id": ROOM, "name": "Homelab"}]));
        let read = Matrix
            .call(&cx, "read_messages", json!({"room": "#homelab:lab.local"}))
            .await
            .unwrap();
        assert_eq!(read["messages"][0]["sender"], "@victor:lab.local");
        assert_eq!(read["messages"][0]["text"], "Is the NAS backup done?");
        let seen = fixture.finish().await;
        let bearer = format!("Bearer {TOKEN}");
        assert_eq!(seen[0].header("authorization"), Some(bearer.as_str()));
    }

    #[tokio::test]
    async fn a_message_is_sent_once_with_a_transaction_id() {
        let fixture = Fixture::start(vec![Exchange::new(
            "PUT",
            "/_matrix/client/v3/rooms/!x:lab.local/send/m.room.message/*",
            200,
            json!({"event_id": "$e1"}),
        )])
        .await;
        let sent = Matrix
            .call(
                &cx(&fixture),
                "send_message",
                json!({"room": "!x:lab.local", "text": "On it."}),
            )
            .await;
        let seen = fixture.finish().await;
        assert!(
            seen[0].target.contains("/send/m.room.message/cubebot-"),
            "{}",
            seen[0].target
        );
        assert_eq!(
            seen[0].json(),
            json!({"msgtype": "m.text", "body": "On it."})
        );
        assert_eq!(sent.unwrap()["id"], "$e1");
    }

    #[tokio::test]
    async fn poll_starts_from_now_then_reports_others_messages_and_invitations() {
        let v3 = "/_matrix/client/v3";
        let since = recorded("sync_start")["next_batch"]
            .as_str()
            .unwrap()
            .to_owned();
        let fixture = Fixture::start(vec![
            Exchange::new(
                "GET",
                &with(
                    &format!("{v3}/sync"),
                    &[("timeout", "0"), ("filter", SYNC_FILTER)],
                ),
                200,
                recorded("sync_start"),
            ),
            Exchange::new(
                "GET",
                &with(
                    &format!("{v3}/sync"),
                    &[("timeout", "0"), ("filter", SYNC_FILTER), ("since", &since)],
                ),
                200,
                recorded("sync"),
            ),
            Exchange::new(
                "GET",
                &format!("{v3}/account/whoami"),
                200,
                json!({"user_id": "@cubebot:lab.local"}),
            ),
        ])
        .await;
        let cx = cx(&fixture);
        let started = Matrix.poll(&cx, None).await.unwrap();
        assert!(started.events.is_empty());
        assert_eq!(started.cursor.as_deref(), Some(since.as_str()));
        let polled = Matrix.poll(&cx, Some(&since)).await.unwrap();
        let kinds: Vec<&str> = polled.events.iter().map(|event| event.kind).collect();
        assert_eq!(kinds, ["message.received", "room.invited"]);
        assert_eq!(
            polled.events[0].summary,
            format!("@victor:lab.local in {ROOM}: @cubebot restart Jellyfin please")
        );
        fixture.finish().await;
    }

    #[test]
    fn a_message_that_mentions_the_account_is_reported_as_a_mention_too() {
        let synced = recorded("sync_mention");
        let events = happened(&synced, "@cubebot:lab.local");
        let kinds: Vec<&str> = events.iter().map(|event| event.kind).collect();
        assert_eq!(
            kinds,
            ["message.mentioned", "message.received", "message.received"]
        );
        assert_eq!(
            events[0].summary,
            format!("@victor:lab.local in {ROOM}: cubebot: is the NAS backed up?")
        );
        assert_ne!(events[0].id, events[1].id);
        let declared: Vec<&str> = MANIFEST.events.iter().map(|spec| spec.kind).collect();
        assert!(kinds.iter().all(|kind| declared.contains(kind)));
    }

    #[tokio::test]
    async fn a_room_must_be_an_id_or_alias_before_anything_is_sent() {
        let fixture = Fixture::start(Vec::new()).await;
        let cx = cx(&fixture);
        for (tool, input) in [
            ("read_messages", json!({"room": "homelab"})),
            ("send_message", json!({"room": "../admin", "text": "x"})),
            ("join_room", json!({"room": "homelab"})),
        ] {
            let refused = Matrix.call(&cx, tool, input).await;
            assert!(
                matches!(refused, Err(Error::Invalid(_))),
                "{tool}: {refused:?}"
            );
        }
        assert!(fixture.finish().await.is_empty());
    }

    /// Every tool and the poll against a real homeserver: set `CUBEBOT_LIVE_MATRIX_URL`,
    /// `CUBEBOT_LIVE_MATRIX_TOKEN` and `CUBEBOT_LIVE_MATRIX_ROOM` (an id or alias the account
    /// joined), then run `cargo test -p cubebot-connectors live_matrix -- --ignored`. It posts.
    #[tokio::test]
    #[ignore = "needs a Matrix homeserver"]
    async fn live_matrix() {
        let env = |key: &str| std::env::var(format!("CUBEBOT_LIVE_MATRIX_{key}")).unwrap();
        let credential = Credential::Fields {
            fields: [("token".into(), env("TOKEN"))].into(),
        };
        let cx = Context::new(json!({"url": env("URL")}), credential);
        println!("check: {:?}", Matrix.check(&cx).await.unwrap());
        let start = Matrix.poll(&cx, None).await.unwrap();
        let room = env("ROOM");
        for (tool, input) in [
            ("list_rooms", json!({})),
            ("join_room", json!({"room": room})),
            (
                "send_message",
                json!({"room": room, "text": "Cubebot live test"}),
            ),
            ("read_messages", json!({"room": room, "limit": 3})),
        ] {
            println!("{tool}: {}", Matrix.call(&cx, tool, input).await.unwrap());
        }
        let polled = Matrix.poll(&cx, start.cursor.as_deref()).await.unwrap();
        println!("poll: {:?}", polled.events);
    }
}
