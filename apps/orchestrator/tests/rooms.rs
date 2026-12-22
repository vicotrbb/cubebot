use crate::support;
use cubebot_orchestrator::{
    agents::{Agents, CreateAgent},
    connections::{Connections, Credentials},
    identity::{
        Actor, Identity, IdentityError,
        access::{Capability, GrantRequest, Recipient, Scope},
        members::{Owned, Transfer},
    },
    work::{CreateRoom, RoomMembers, SendMessage, Work},
};
use uuid::Uuid;

pub(crate) async fn agent(pool: &sqlx::PgPool, admin: &Actor, name: &str) -> Uuid {
    Agents::new(pool.clone())
        .create(
            admin,
            &CreateAgent {
                request_id: Uuid::new_v4(),
                name: name.into(),
                instructions: format!("You are {name}."),
                avatar: None,
                voice: None,
            },
        )
        .await
        .unwrap()
        .id
}

fn message(text: &str) -> SendMessage {
    SendMessage {
        request_id: Uuid::new_v4(),
        message: text.into(),
        attachments: Vec::new(),
        app: None,
    }
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn several_mentions_go_to_one_lead_and_other_messages_wait_for_the_coordinator() {
    let pool = support::database().await;
    let identity = Identity::new(pool.clone());
    identity
        .bootstrap("admin", "administrator password")
        .await
        .unwrap();
    let session = identity
        .login("admin", "administrator password")
        .await
        .unwrap();
    let admin = identity.authenticate(&session.token).await.unwrap();
    let ada = agent(&pool, &admin, "Ada").await;
    let bob = agent(&pool, &admin, "Bob").await;
    let outsider = agent(&pool, &admin, "Cy").await;
    let work = Work::new(pool.clone());
    let create = CreateRoom {
        request_id: Uuid::new_v4(),
        name: "Launch".into(),
        agents: vec![ada, bob, ada],
    };
    let room = work.create_room(&admin, &create).await.unwrap();
    assert_eq!(work.create_room(&admin, &create).await.unwrap().id, room.id);
    assert_eq!(room.members.len(), 2);
    let invalid = CreateRoom {
        request_id: Uuid::new_v4(),
        name: "Invalid".into(),
        agents: vec![Uuid::new_v4()],
    };
    assert!(matches!(
        work.create_room(&admin, &invalid).await,
        Err(IdentityError::InvalidInput)
    ));
    let empty = CreateRoom {
        request_id: Uuid::new_v4(),
        name: "Empty".into(),
        agents: vec![],
    };
    let empty = work.create_room(&admin, &empty).await.unwrap();
    assert!(empty.members.is_empty());
    let unread = work
        .post_room_message(&admin, empty.id, &message("Anyone here?"))
        .await
        .unwrap();
    assert_eq!(unread.routing, "no_action");
    assert_eq!(unread.note.as_deref(), Some("no_agents"));
    assert!(unread.deliveries.is_empty());

    let mentioned = message("@Ada and @bob, then @ada again; cc @Cy");
    let (first, second) = tokio::join!(
        work.post_room_message(&admin, room.id, &mentioned),
        work.post_room_message(&admin, room.id, &mentioned)
    );
    let (first, second) = (first.unwrap(), second.unwrap());
    assert_eq!(first.id, second.id);
    assert_eq!(first.routing, "routed");
    let recipients: Vec<Uuid> = first.deliveries.iter().map(|d| d.agent_id).collect();
    assert_eq!(recipients, [ada], "the first agent mentioned leads");
    assert!(work.history(&admin, ada, 0).await.unwrap().is_empty());
    let delivered: String = sqlx::query_scalar(
        "SELECT message FROM chat_turns WHERE conversation_id=$1 AND room_message_id IS NOT NULL",
    )
    .bind(ada)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(delivered.starts_with("In room Launch, admin wrote:"));
    assert!(
        delivered.contains("you lead it. Your co-workers on it: Bob."),
        "{delivered}"
    );
    assert!(
        work.set_room_members(
            &admin,
            room.id,
            &RoomMembers {
                agents: vec![ada, bob],
                lead: Some(outsider)
            }
        )
        .await
        .is_err(),
        "the lead must be a member"
    );
    let led = work
        .set_room_members(
            &admin,
            room.id,
            &RoomMembers {
                agents: vec![ada, bob],
                lead: Some(bob),
            },
        )
        .await
        .unwrap();
    assert_eq!(led.lead, Some(bob));
    let chosen = work
        .post_room_message(&admin, room.id, &message("@Ada @Bob plan the launch"))
        .await
        .unwrap();
    let recipients: Vec<Uuid> = chosen.deliveries.iter().map(|d| d.agent_id).collect();
    assert_eq!(
        recipients,
        [bob],
        "the room's lead goes before the first mention"
    );
    let single = work
        .post_room_message(&admin, room.id, &message("@Ada alone"))
        .await
        .unwrap();
    assert_eq!(
        single.deliveries[0].agent_id, ada,
        "one mention needs no lead"
    );
    for turn in [chosen.deliveries[0].turn, single.deliveries[0].turn] {
        sqlx::query("UPDATE chat_turns SET status='cancelled' WHERE id=$1")
            .bind(turn)
            .execute(&pool)
            .await
            .unwrap();
    }
    let unread = cubebot_orchestrator::agents::Agents::new(pool.clone())
        .list(&admin, None)
        .await
        .unwrap();
    assert!(
        unread.iter().all(|agent| agent.last_sequence == 0),
        "a room message must not mark the agent's own conversation unread"
    );
    assert!(work.history(&admin, outsider, 0).await.unwrap().is_empty());
    let changed = SendMessage {
        message: "@Ada only".into(),
        ..mentioned
    };
    assert!(matches!(
        work.post_room_message(&admin, room.id, &changed).await,
        Err(IdentityError::Conflict)
    ));

    let open = work
        .post_room_message(&admin, room.id, &message("Can someone check the numbers?"))
        .await
        .unwrap();
    assert_eq!(
        (open.routing.as_str(), open.deliveries.len()),
        ("routing", 0)
    );
    let connections = Connections::new(pool.clone(), Credentials::new([7; 32]));
    let mut left_routing = Vec::new();
    for _ in 0..3 {
        left_routing.push(
            cubebot_orchestrator::work::route(&pool, &connections)
                .await
                .unwrap(),
        );
    }
    assert_eq!(left_routing, [false, false, true]);
    assert!(
        !cubebot_orchestrator::work::route(&pool, &connections)
            .await
            .unwrap()
    );
    let messages = work.room_messages(&admin, room.id, 0).await.unwrap();
    let settled = messages.iter().find(|m| m.id == open.id).unwrap();
    assert_eq!(settled.routing, "routed");
    assert_eq!(settled.note, None);
    assert_eq!(settled.deliveries.len(), 1);
    assert_eq!(settled.deliveries[0].agent, "Ada");
    assert!(work.history(&admin, ada, 0).await.unwrap().is_empty());
    assert!(work.history(&admin, bob, 0).await.unwrap().is_empty());

    identity
        .create_account(&admin, "member", "member password", false, Uuid::new_v4())
        .await
        .unwrap();
    let session = identity.login("member", "member password").await.unwrap();
    let member = identity.authenticate(&session.token).await.unwrap();
    assert!(work.rooms(&member).await.unwrap().is_empty());
    assert!(matches!(
        work.post_room_message(&member, room.id, &message("@Ada hi"))
            .await,
        Err(IdentityError::NotFound)
    ));
    for capability in [Capability::ConversationRead, Capability::ConversationSend] {
        identity
            .grant(
                &admin,
                &GrantRequest {
                    request_id: Uuid::new_v4(),
                    recipient: Recipient::User { id: member.id },
                    scope: Scope::Room { id: room.id },
                    capability,
                },
            )
            .await
            .unwrap();
    }
    let visible = work.rooms(&member).await.unwrap();
    assert_eq!(visible[0].id, room.id);
    assert_eq!(
        visible[0]
            .people
            .iter()
            .map(|p| p.name.as_str())
            .collect::<Vec<_>>(),
        ["member"]
    );
    let posted = work
        .post_room_message(&member, room.id, &message("@Bob hi"))
        .await
        .unwrap();
    assert_eq!(posted.deliveries[0].agent_id, bob);
    assert!(matches!(
        work.history(&member, bob, 0).await,
        Err(IdentityError::NotFound)
    ));

    let only_ada = RoomMembers {
        agents: vec![ada],
        lead: None,
    };
    assert!(!work.rooms(&member).await.unwrap()[0].manage);
    assert!(matches!(
        work.set_room_members(&member, room.id, &only_ada).await,
        Err(IdentityError::Forbidden)
    ));
    identity
        .grant(
            &admin,
            &GrantRequest {
                request_id: Uuid::new_v4(),
                recipient: Recipient::User { id: member.id },
                scope: Scope::Room { id: room.id },
                capability: Capability::RoomManage,
            },
        )
        .await
        .unwrap();
    let changed = work
        .set_room_members(&member, room.id, &only_ada)
        .await
        .unwrap();
    assert!(changed.manage);
    assert_eq!(
        changed.members.iter().map(|m| m.id).collect::<Vec<_>>(),
        [ada]
    );
    assert_eq!(
        work.set_room_members(&member, room.id, &only_ada)
            .await
            .unwrap()
            .members
            .len(),
        1
    );
    assert!(matches!(
        work.set_room_members(
            &admin,
            room.id,
            &RoomMembers {
                agents: vec![Uuid::new_v4()],
                lead: None,
            }
        )
        .await,
        Err(IdentityError::InvalidInput)
    ));
    let removed = work
        .post_room_message(&member, room.id, &message("@Bob are you there?"))
        .await
        .unwrap();
    assert_eq!(
        removed.routing, "routing",
        "a removed member is no longer mentionable"
    );
    assert!(work.history(&admin, bob, 0).await.unwrap().is_empty());
    let with_outsider = RoomMembers {
        agents: vec![ada, outsider],
        lead: None,
    };
    let grown = work
        .set_room_members(&admin, room.id, &with_outsider)
        .await
        .unwrap();
    assert_eq!(grown.members.len(), 2);
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn a_private_room_stays_private_to_someone_who_only_reads_the_agent() {
    let pool = support::database().await;
    let identity = Identity::new(pool.clone());
    identity
        .bootstrap("admin", "administrator password")
        .await
        .unwrap();
    let session = identity
        .login("admin", "administrator password")
        .await
        .unwrap();
    let admin = identity.authenticate(&session.token).await.unwrap();
    let ada = agent(&pool, &admin, "Ada").await;
    let work = Work::new(pool.clone());
    let create = CreateRoom {
        request_id: Uuid::new_v4(),
        name: "Board".into(),
        agents: vec![ada],
    };
    let room = work.create_room(&admin, &create).await.unwrap();
    work.post_room_message(&admin, room.id, &message("@Ada the acquisition plan"))
        .await
        .unwrap();
    let turn: Uuid = sqlx::query_scalar(
        "SELECT id FROM chat_turns WHERE conversation_id=$1 AND room_message_id IS NOT NULL",
    )
    .bind(ada)
    .fetch_one(&pool)
    .await
    .unwrap();
    identity
        .create_account(&admin, "member", "member password", false, Uuid::new_v4())
        .await
        .unwrap();
    let session = identity.login("member", "member password").await.unwrap();
    let member = identity.authenticate(&session.token).await.unwrap();
    for capability in [Capability::ConversationRead, Capability::ConversationSend] {
        identity
            .grant(
                &admin,
                &GrantRequest {
                    request_id: Uuid::new_v4(),
                    recipient: Recipient::User { id: member.id },
                    scope: Scope::Conversation { id: ada },
                    capability,
                },
            )
            .await
            .unwrap();
    }
    let seen = |situation: &cubebot_orchestrator::work::Situation| {
        situation
            .work
            .iter()
            .any(|open| open.message.contains("acquisition"))
    };
    assert!(seen(&work.situation(&admin).await.unwrap()));
    assert!(!seen(&work.situation(&member).await.unwrap()));
    assert!(matches!(
        work.cancel(&member, ada, turn).await,
        Err(IdentityError::NotFound)
    ));
    work.cancel(&admin, ada, turn).await.unwrap();
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn a_seat_counts_for_whoever_gave_it_and_the_room_names_an_agent_that_may_not_answer() {
    let pool = support::database().await;
    let identity = Identity::new(pool.clone());
    identity
        .bootstrap("admin", "administrator password")
        .await
        .unwrap();
    let session = identity
        .login("admin", "administrator password")
        .await
        .unwrap();
    let admin = identity.authenticate(&session.token).await.unwrap();
    identity
        .create_account(&admin, "carol", "carol's password", false, Uuid::new_v4())
        .await
        .unwrap();
    let session = identity.login("carol", "carol's password").await.unwrap();
    let carol = identity.authenticate(&session.token).await.unwrap();
    let ada = agent(&pool, &admin, "Ada").await;
    let cara = agent(&pool, &carol, "Cara").await;
    let dot = agent(&pool, &carol, "Dot").await;
    let work = Work::new(pool.clone());
    let create = CreateRoom {
        request_id: Uuid::new_v4(),
        name: "Launch".into(),
        agents: vec![ada],
    };
    let room = work.create_room(&admin, &create).await.unwrap().id;
    // A seat for Carol's agent that she never gave.
    sqlx::query("INSERT INTO room_members (room_id, agent_id, added_by) SELECT id, $2, created_by FROM rooms WHERE id=$1")
        .bind(room)
        .bind(dot)
        .execute(&pool)
        .await
        .unwrap();
    for capability in [Capability::ConversationRead, Capability::RoomManage] {
        let grant = GrantRequest {
            request_id: Uuid::new_v4(),
            recipient: Recipient::User { id: carol.id },
            scope: Scope::Room { id: room },
            capability,
        };
        identity.grant(&admin, &grant).await.unwrap();
    }
    // She runs the room now, and seats Cara herself.
    let seats = RoomMembers {
        agents: vec![ada, cara, dot],
        lead: None,
    };
    work.set_room_members(&carol, room, &seats).await.unwrap();
    let posted = work
        .post_room_message(&admin, room, &message("@Ada @Cara @Dot plan the launch"))
        .await
        .unwrap();
    let mut deliveries: Vec<(Uuid, &str)> = posted
        .deliveries
        .iter()
        .map(|delivery| (delivery.agent_id, delivery.status.as_str()))
        .collect();
    deliveries.sort();
    let mut expected = vec![(ada, "queued"), (dot, "failed")];
    expected.sort();
    assert_eq!(deliveries, expected, "Ada leads Cara, and Dot is named");
    let sits = async |agent: Uuid| -> bool {
        sqlx::query_scalar("SELECT sits_in_room($1, $2)")
            .bind(agent)
            .bind(room)
            .fetch_one(&pool)
            .await
            .unwrap()
    };
    assert!(sits(cara).await && !sits(dot).await);
    // The first turn is the lead's, so it is never the one that may not answer.
    let named = work
        .post_room_message(&admin, room, &message("@Dot @Ada look again"))
        .await
        .unwrap();
    let first: Uuid = sqlx::query_scalar(
        "SELECT conversation_id FROM chat_turns WHERE room_message_id=$1 ORDER BY sequence LIMIT 1",
    )
    .bind(named.id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(first, ada);
    // Whoever seated it no longer runs the room.
    sqlx::query("UPDATE access_grants SET revoked_at=clock_timestamp() WHERE scope_id=$1 AND capability='room.manage'")
        .bind(room)
        .execute(&pool)
        .await
        .unwrap();
    assert!(!sits(cara).await);
    // Given to Dot's owner, the room keeps the seat she gave Cara and not Dot's; adding it again does.
    let given = Transfer {
        request_id: Uuid::new_v4(),
        kind: Owned::Room,
        id: room,
        to: carol.id,
    };
    identity.transfer(&admin, &given).await.unwrap();
    assert!(!sits(dot).await && sits(cara).await);
    work.set_room_members(&carol, room, &seats).await.unwrap();
    assert!(!sits(dot).await, "saving the list as it was seats nobody");
    let without = RoomMembers {
        agents: vec![ada],
        lead: None,
    };
    work.set_room_members(&carol, room, &without).await.unwrap();
    let again = RoomMembers {
        agents: vec![ada, cara, dot],
        lead: None,
    };
    work.set_room_members(&carol, room, &again).await.unwrap();
    assert!(sits(dot).await && sits(cara).await);
    // A seat that still worked, but that someone else gave, does not become the new owner's either.
    let back = Transfer {
        request_id: Uuid::new_v4(),
        kind: Owned::Room,
        id: room,
        to: admin.id,
    };
    identity.transfer(&carol, &back).await.unwrap();
    assert!(!sits(ada).await, "Carol seated it");
    let given = Transfer {
        request_id: Uuid::new_v4(),
        ..given
    };
    sqlx::query("UPDATE room_members SET added_by=$1")
        .bind(admin.id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO access_grants (account_id, scope_kind, scope_id, capability) VALUES ($1, 'conversation', $2, 'conversation.send')")
        .bind(admin.id)
        .bind(dot)
        .execute(&pool)
        .await
        .unwrap();
    assert!(sits(dot).await);
    identity.transfer(&admin, &given).await.unwrap();
    assert!(!sits(dot).await);
    let shared = GrantRequest {
        request_id: Uuid::new_v4(),
        recipient: Recipient::User { id: carol.id },
        scope: Scope::Conversation { id: ada },
        capability: Capability::ConversationSend,
    };
    identity.grant(&admin, &shared).await.unwrap();
    let only = RoomMembers {
        agents: vec![cara],
        lead: None,
    };
    work.set_room_members(&carol, room, &only).await.unwrap();
    work.set_room_members(&carol, room, &again).await.unwrap();
    assert!(sits(dot).await);
    // Whom a suspended person's room was shared with still get answers from agents shared with them.
    assert!(sits(ada).await);
    sqlx::query("UPDATE human_accounts SET active=false WHERE id=$1")
        .bind(carol.id)
        .execute(&pool)
        .await
        .unwrap();
    assert!(sits(ada).await && sits(dot).await);
}
