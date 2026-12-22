use crate::support;

use cubebot_orchestrator::{
    agents::{Agents, CreateAgent},
    identity::{
        Actor, Identity, IdentityError,
        access::{Capability, GrantRequest, Recipient, Scope},
        groups::{CreateGroup, GroupId, MembershipChange},
    },
};
use uuid::Uuid;

async fn people(
    identity: &Identity,
) -> (
    cubebot_orchestrator::identity::Actor,
    cubebot_orchestrator::identity::Actor,
) {
    identity
        .bootstrap("access-admin", "long administrator password")
        .await
        .unwrap();
    let admin = identity
        .login("access-admin", "long administrator password")
        .await
        .unwrap();
    let admin = identity.authenticate(&admin.token).await.unwrap();
    identity
        .create_account(
            &admin,
            "access-member",
            "long member password",
            false,
            uuid::Uuid::new_v4(),
        )
        .await
        .unwrap();
    let member = identity
        .login("access-member", "long member password")
        .await
        .unwrap();
    (admin, identity.authenticate(&member.token).await.unwrap())
}

fn membership(
    group: GroupId,
    account_id: Uuid,
    expected_revision: i64,
    present: bool,
) -> MembershipChange {
    MembershipChange {
        request_id: Uuid::new_v4(),
        group,
        account_id,
        expected_revision,
        present,
        manager: None,
    }
}

/// An agent `owner` made, which they may share.
async fn agent(pool: &sqlx::PgPool, owner: &Actor) -> Scope {
    let input = CreateAgent {
        request_id: Uuid::new_v4(),
        name: "Shared".into(),
        instructions: String::new(),
        avatar: None,
        voice: None,
    };
    let made = Agents::new(pool.clone()).create(owner, &input).await;
    Scope::Agent {
        id: made.unwrap().id,
    }
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn team_access_is_scoped_explainable_and_revoked_without_relogin() {
    let pool = support::database().await;
    let identity = Identity::new(pool.clone());
    let (admin, member) = people(&identity).await;
    let team = identity
        .create_group(
            &admin,
            &CreateGroup {
                request_id: Uuid::new_v4(),
                name: "Engineering".into(),
                source: None,
                external_id: None,
            },
        )
        .await
        .unwrap();
    let team_id = GroupId(team.id);
    identity
        .change_membership(&admin, &membership(team_id, member.id, team.revision, true))
        .await
        .unwrap();
    let scope = agent(&pool, &admin).await;
    let grant = identity
        .grant(
            &admin,
            &GrantRequest {
                request_id: Uuid::new_v4(),
                recipient: Recipient::Group { id: team_id },
                scope,
                capability: Capability::MemoryRead,
            },
        )
        .await
        .unwrap();
    let explanation = identity
        .explain_access(&member, scope, Capability::MemoryRead)
        .await
        .unwrap();
    assert!(explanation.allowed);
    assert_eq!(explanation.grants[0].group_id, Some(team_id));
    assert!(
        !identity
            .explain_access(&member, scope, Capability::MemoryEdit)
            .await
            .unwrap()
            .allowed
    );
    assert!(
        !identity
            .explain_access(
                &member,
                Scope::Agent { id: Uuid::new_v4() },
                Capability::MemoryRead
            )
            .await
            .unwrap()
            .allowed
    );
    identity
        .change_membership(&admin, &membership(team_id, member.id, 2, false))
        .await
        .unwrap();
    assert!(
        !identity
            .explain_access(&member, scope, Capability::MemoryRead)
            .await
            .unwrap()
            .allowed
    );
    let own = identity.explain_access(&admin, scope, Capability::MemoryRead);
    assert!(own.await.unwrap().owner);
    let retained: i64 = sqlx::query_scalar!(
        r#"
        SELECT count(*) AS "count!"
        FROM access_grants
        WHERE id = $1
        "#,
        grant.id,
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(retained, 1);
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn team_commands_replay_after_reconnect_and_reject_changed_input_or_stale_revision() {
    let pool = support::database().await;
    let identity = Identity::new(pool.clone());
    let (admin, member) = people(&identity).await;
    let command = CreateGroup {
        request_id: Uuid::new_v4(),
        name: "Research".into(),
        source: None,
        external_id: None,
    };
    let (first, second) = tokio::join!(
        identity.create_group(&admin, &command),
        identity.create_group(&admin, &command)
    );
    let team = first.unwrap();
    assert_eq!(team, second.unwrap());
    let identity = Identity::new(
        sqlx::PgPool::connect_with(pool.connect_options().as_ref().clone())
            .await
            .unwrap(),
    );
    assert_eq!(team, identity.create_group(&admin, &command).await.unwrap());
    let changed = CreateGroup {
        name: "Changed".into(),
        source: None,
        external_id: None,
        ..command
    };
    assert!(matches!(
        identity.create_group(&admin, &changed).await,
        Err(IdentityError::Conflict)
    ));
    let add = membership(GroupId(team.id), member.id, 1, true);
    let added = identity.change_membership(&admin, &add).await.unwrap();
    assert_eq!(
        added,
        identity.change_membership(&admin, &add).await.unwrap()
    );
    assert!(matches!(
        identity
            .change_membership(&admin, &membership(GroupId(team.id), member.id, 1, false))
            .await,
        Err(IdentityError::Conflict)
    ));
    let count: i64 = sqlx::query_scalar!(
        r#"
        SELECT count(*) AS "count!"
        FROM identity_events
        WHERE kind = 'team.membership'
        "#
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(count, 1);
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn manager_permissions_never_confer_administration_or_content_and_suspension_wins() {
    let pool = support::database().await;
    let identity = Identity::new(pool.clone());
    let (admin, member) = people(&identity).await;
    let scope = agent(&pool, &admin).await;
    let command = GrantRequest {
        request_id: Uuid::new_v4(),
        recipient: Recipient::User { id: member.id },
        scope,
        capability: Capability::AgentManage,
    };
    identity.grant(&admin, &command).await.unwrap();
    assert!(
        identity
            .explain_access(&member, scope, Capability::AgentManage)
            .await
            .unwrap()
            .allowed
    );
    assert!(
        !identity
            .explain_access(&member, scope, Capability::MemoryRead)
            .await
            .unwrap()
            .allowed
    );
    // Whoever manages it shares it, but nothing they do not hold.
    let read = GrantRequest {
        request_id: Uuid::new_v4(),
        capability: Capability::MemoryRead,
        ..command
    };
    assert!(matches!(
        identity.grant(&member, &read).await,
        Err(IdentityError::Forbidden)
    ));
    identity
        .suspend(&admin, member.id, 1, uuid::Uuid::new_v4())
        .await
        .unwrap();
    assert!(matches!(
        identity
            .explain_access(&member, scope, Capability::AgentManage)
            .await,
        Err(IdentityError::Unauthorized)
    ));
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn revoking_a_direct_grant_preserves_team_access_until_team_deletion() {
    use cubebot_orchestrator::identity::{
        access::{GrantId, RevokeGrant},
        groups::DeleteGroup,
    };
    let pool = support::database().await;
    let identity = Identity::new(pool.clone());
    let (admin, member) = people(&identity).await;
    let team = identity
        .create_group(
            &admin,
            &CreateGroup {
                request_id: Uuid::new_v4(),
                name: "Shared".into(),
                source: None,
                external_id: None,
            },
        )
        .await
        .unwrap();
    identity
        .change_membership(&admin, &membership(GroupId(team.id), member.id, 1, true))
        .await
        .unwrap();
    let scope = agent(&pool, &admin).await;
    let direct = identity
        .grant(
            &admin,
            &GrantRequest {
                request_id: Uuid::new_v4(),
                recipient: Recipient::User { id: member.id },
                scope,
                capability: Capability::BrowserView,
            },
        )
        .await
        .unwrap();
    identity
        .grant(
            &admin,
            &GrantRequest {
                request_id: Uuid::new_v4(),
                recipient: Recipient::Group {
                    id: GroupId(team.id),
                },
                scope,
                capability: Capability::BrowserView,
            },
        )
        .await
        .unwrap();
    assert_eq!(
        identity
            .explain_access(&member, scope, Capability::BrowserView)
            .await
            .unwrap()
            .grants
            .len(),
        2
    );
    assert!(
        !identity
            .explain_access(&member, scope, Capability::BrowserControl)
            .await
            .unwrap()
            .allowed
    );
    let revoke = RevokeGrant {
        request_id: Uuid::new_v4(),
        id: GrantId(direct.id),
        expected_revision: 1,
    };
    let result = identity.revoke_grant(&admin, &revoke).await.unwrap();
    assert_eq!(
        result,
        identity.revoke_grant(&admin, &revoke).await.unwrap()
    );
    let explanation = identity
        .explain_access(&member, scope, Capability::BrowserView)
        .await
        .unwrap();
    assert!(explanation.allowed);
    assert_eq!(explanation.grants.len(), 1);
    identity
        .delete_group(
            &admin,
            &DeleteGroup {
                request_id: Uuid::new_v4(),
                group: GroupId(team.id),
                expected_revision: 2,
            },
        )
        .await
        .unwrap();
    assert!(
        !identity
            .explain_access(&member, scope, Capability::BrowserView)
            .await
            .unwrap()
            .allowed
    );
    let count: i64 = sqlx::query_scalar!(
        r#"
        SELECT count(*) AS "count!"
        FROM access_grants
        "#
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(count, 2);
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn replay_and_receipt_reads_recheck_current_administrator_authority() {
    let identity = Identity::new(support::database().await);
    let (owner, _) = people(&identity).await;
    identity
        .create_account(
            &owner,
            "second-admin",
            "second administrator password",
            true,
            uuid::Uuid::new_v4(),
        )
        .await
        .unwrap();
    let session = identity
        .login("second-admin", "second administrator password")
        .await
        .unwrap();
    let admin = identity.authenticate(&session.token).await.unwrap();
    let command = CreateGroup {
        request_id: Uuid::new_v4(),
        name: "Private".into(),
        source: None,
        external_id: None,
    };
    identity.create_group(&admin, &command).await.unwrap();
    // Only the installation owner suspends an administrator.
    identity
        .suspend(&owner, admin.id, 1, uuid::Uuid::new_v4())
        .await
        .unwrap();
    assert!(matches!(
        identity.create_group(&admin, &command).await,
        Err(IdentityError::Forbidden)
    ));
    assert!(matches!(
        identity
            .command_receipt(&admin, "team.create", command.request_id)
            .await,
        Err(IdentityError::Forbidden)
    ));
    assert!(matches!(
        identity
            .command_receipt(&owner, "team.create", command.request_id)
            .await,
        Err(IdentityError::NotFound)
    ));
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn team_listing_pages_and_denies_non_administrators() {
    let pool = support::database().await;
    let identity = Identity::new(pool.clone());
    let (admin, member) = people(&identity).await;
    sqlx::query!(
        "
        INSERT INTO human_teams (name)
        SELECT 'Page ' || n
        FROM generate_series(1, 105) n
        "
    )
    .execute(&pool)
    .await
    .unwrap();
    let page = identity.groups(&admin, None).await.unwrap();
    assert_eq!(page.len(), 100);
    let tail = identity.groups(&admin, Some(page[99].id)).await.unwrap();
    assert_eq!(tail.len(), 5);
    // Members see only the groups they manage.
    assert!(identity.groups(&member, None).await.unwrap().is_empty());
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn publication_barrier_prevents_cursor_gaps_between_administrators() {
    let pool = support::database().await;
    let identity = Identity::new(pool.clone());
    let (admin, _) = people(&identity).await;
    identity
        .create_account(
            &admin,
            "event-admin",
            "long event administrator password",
            true,
            uuid::Uuid::new_v4(),
        )
        .await
        .unwrap();
    let session = identity
        .login("event-admin", "long event administrator password")
        .await
        .unwrap();
    let second = identity.authenticate(&session.token).await.unwrap();
    let cursor = identity
        .access_events(&admin, 0)
        .await
        .unwrap()
        .last()
        .unwrap()
        .sequence;
    let mut blocker = pool.begin().await.unwrap();
    sqlx::query!(
        "
        SELECT singleton
        FROM installation
        WHERE singleton
        FOR UPDATE
        "
    )
    .fetch_all(&mut *blocker)
    .await
    .unwrap();
    let other = identity.clone();
    let actor_id = admin.id;
    let mut first = tokio::spawn(async move {
        other
            .create_group(
                &cubebot_orchestrator::identity::Actor {
                    id: actor_id,
                    administrator: true,
                    role: cubebot_orchestrator::identity::Role::Administrator,
                },
                &CreateGroup {
                    request_id: Uuid::new_v4(),
                    name: "First".into(),
                    source: None,
                    external_id: None,
                },
            )
            .await
    });
    let other = identity.clone();
    let later = tokio::spawn(async move {
        other
            .create_group(
                &second,
                &CreateGroup {
                    request_id: Uuid::new_v4(),
                    name: "Second".into(),
                    source: None,
                    external_id: None,
                },
            )
            .await
    });
    let observed = tokio::time::timeout(std::time::Duration::from_millis(200), &mut first).await;
    assert!(
        observed.is_err(),
        "publication must wait for the shared commit-order barrier"
    );
    assert!(
        identity
            .access_events(&admin, cursor)
            .await
            .unwrap()
            .is_empty()
    );
    blocker.commit().await.unwrap();
    first.await.unwrap().unwrap();
    later.await.unwrap().unwrap();
    let events = identity.access_events(&admin, cursor).await.unwrap();
    assert_eq!(events.len(), 2);
    let tail = identity
        .access_events(&admin, events[0].sequence)
        .await
        .unwrap();
    assert_eq!(tail.len(), 1);
    assert_eq!(tail[0].sequence, events[1].sequence);
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn membership_cleanup_accepts_suspended_accounts() {
    let identity = Identity::new(support::database().await);
    let (admin, member) = people(&identity).await;
    let team = identity
        .create_group(
            &admin,
            &CreateGroup {
                request_id: Uuid::new_v4(),
                name: "Cleanup".into(),
                source: None,
                external_id: None,
            },
        )
        .await
        .unwrap();
    let id = GroupId(team.id);
    identity
        .change_membership(&admin, &membership(id, member.id, 1, true))
        .await
        .unwrap();
    identity
        .suspend(&admin, member.id, 1, uuid::Uuid::new_v4())
        .await
        .unwrap();
    identity
        .change_membership(&admin, &membership(id, member.id, 2, false))
        .await
        .unwrap();
}
