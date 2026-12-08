use crate::registry_support;
use cubebot_orchestrator::agents::{
    AgentId,
    kubernetes::Error,
    runtime::{self, RuntimeAccess, RuntimeIdentity},
    sandbox::{Docker, DockerConfig, drive},
};
use std::{os::unix::fs::PermissionsExt, path::PathBuf};
use uuid::Uuid;

pub(crate) const FAKE: &str = r#"#!/bin/sh
state="$(dirname "$0")/state"; mkdir -p "$state"; echo "$1 $2" >> "$state/calls"
name() { while [ "$#" -gt 1 ]; do [ "$1" = --name ] && { echo "$2"; return; }; shift; done; }
case "$1 $2" in
"volume create") eval "echo \${$#}" ;;
"volume ls") echo "${4#name=^}" | tr -d '$' ;;
"container create") n=$(name "$@"); printf '%s\n' "$@" > "$state/$n.args"; printf '%s' "$CUBEBOT_BOOTSTRAP_TOKEN" > "$state/$n.token"; echo created > "$state/$n"; echo "id-$n" ;;
"container inspect")
  n=$5; [ -f "$state/$n" ] || { echo "Error: No such container: $n" >&2; exit 1; }
  image=cubebot-sandbox:test; [ -f "$state/$n.image" ] && image=$(cat "$state/$n.image")
  if [ "$4" = '{{.Id}}' ]; then echo "id-$n"; else printf '{"State":{"Status":"%s","ExitCode":%s},"Image":"%s"}\n' "$(cat "$state/$n")" "${EXIT:-0}" "$image"; fi ;;
"container start") echo running > "$state/$3" ;;
"container stop") echo exited > "$state/$3" ;;
"container rm") rm -f "$state/$3" "$state/$3.args" "$state/$3.token" "$state/$3.image" ;;
*) echo "unexpected: $*" >&2; exit 1 ;;
esac
"#;

struct Fixture {
    pool: sqlx::PgPool,
    agent: AgentId,
    docker: Docker,
    root: PathBuf,
}
async fn fixture() -> Fixture {
    let (pool, _, agent) = registry_support::setup().await;
    let root = std::env::temp_dir().join(format!("cubebot-docker-{}", Uuid::new_v4()));
    std::fs::create_dir(&root).unwrap();
    let program = root.join("docker");
    std::fs::write(&program, FAKE).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let config = DockerConfig::parse(
        r#"{"image":"cubebot-sandbox:test","orchestrator_origin":"https://172.17.0.1:8443","control_ca_file":"/srv/ca.crt","runtime":{"kind":"kvm"}}"#,
    )
    .unwrap();
    let docker = Docker::new(pool.clone(), config).with_program(program.to_str().unwrap());
    Fixture {
        pool,
        agent,
        docker,
        root,
    }
}
impl Fixture {
    fn container(&self, epoch: i64) -> String {
        format!("cubebot-agent-{}-{epoch}", self.agent.0)
    }
    fn token(&self, epoch: i64) -> String {
        let state = self.root.join("state");
        let read = |suffix: &str| {
            std::fs::read_to_string(state.join(format!("{}.{suffix}", self.container(epoch))))
                .unwrap()
        };
        let (args, token) = (read("args"), read("token"));
        assert!(token.starts_with("cb_sandbox_") && !args.contains("cb_sandbox_"));
        assert!(args.lines().any(|line| line == "CUBEBOT_BOOTSTRAP_TOKEN"));
        assert!(args.contains("\n/dev/kvm\n") && args.ends_with("\ncubebot-sandbox:test\nrun\n"));
        assert!(args.contains("\ntype=bind,source=/srv/ca.crt,target=/run/cubebot/control-ca/ca.crt,readonly\n--env\nCUBEBOT_CONTROL_CA_FILE=/run/cubebot/control-ca/ca.crt\n"));
        token
    }
    fn set(&self, epoch: i64, status: &str) {
        std::fs::write(self.root.join("state").join(self.container(epoch)), status).unwrap();
    }
    fn running(&self, epoch: i64) -> bool {
        std::fs::read_to_string(self.root.join("state").join(self.container(epoch)))
            .is_ok_and(|status| status.trim() == "running")
    }
    async fn phases(&self) -> Vec<(i64, String)> {
        sqlx::query!(
            "
            SELECT epoch,phase
            FROM agent_resources
            WHERE agent_id = $1 AND kind = 'pod'
            ORDER BY epoch
            ",
            self.agent as _,
        )
        .fetch_all(&self.pool)
        .await
        .unwrap()
        .into_iter()
        .map(|row| (row.epoch, row.phase))
        .collect()
    }
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn a_crash_loop_waits_longer_between_epochs_until_a_person_restarts_it() {
    let f = fixture().await;
    let crash = |epoch| f.set(epoch, "exited");
    drive(&f.docker, &f.pool, f.agent).await.unwrap();
    crash(1);
    drive(&f.docker, &f.pool, f.agent).await.unwrap();
    drive(&f.docker, &f.pool, f.agent).await.unwrap();
    assert_eq!(f.phases().await.len(), 2);
    crash(2);
    drive(&f.docker, &f.pool, f.agent).await.unwrap();
    drive(&f.docker, &f.pool, f.agent).await.unwrap();
    assert_eq!(f.phases().await.len(), 2);
    tokio::time::sleep(std::time::Duration::from_millis(2100)).await;
    drive(&f.docker, &f.pool, f.agent).await.unwrap();
    assert_eq!(f.phases().await.len(), 3);
    crash(3);
    drive(&f.docker, &f.pool, f.agent).await.unwrap();
    sqlx::query!(
        "
        UPDATE agents
        SET restart_generation = restart_generation + 1
        WHERE id = $1
        ",
        f.agent as _,
    )
    .execute(&f.pool)
    .await
    .unwrap();
    drive(&f.docker, &f.pool, f.agent).await.unwrap();
    assert_eq!(f.phases().await.len(), 4);
    std::fs::remove_dir_all(&f.root).unwrap();
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn container_token_authenticates_only_its_own_running_epoch() {
    let f = fixture().await;
    drive(&f.docker, &f.pool, f.agent).await.unwrap();
    assert!(f.running(1));
    let args = f
        .root
        .join("state")
        .join(format!("{}.args", f.container(1)));
    assert!(std::fs::read_to_string(args).unwrap().contains(&format!(
        "type=volume,source=cubebot-workspace-{},target=/var/lib/cubebot",
        f.agent.0
    )));
    let identity = RuntimeIdentity::docker(f.pool.clone());
    let first = f.token(1);
    let session = identity.bootstrap(&first, Uuid::new_v4()).await.unwrap();
    assert_eq!(session.agent, f.agent);
    assert_eq!(session.epoch, 1);
    identity
        .authenticate(&session.token, RuntimeAccess::Active)
        .await
        .unwrap();
    let forged = format!("cb_sandbox_{}", "0".repeat(64));
    assert!(matches!(
        identity.bootstrap(&forged, Uuid::new_v4()).await,
        Err(Error::Unauthorized)
    ));
    f.set(1, "exited");
    drive(&f.docker, &f.pool, f.agent).await.unwrap();
    assert!(
        identity
            .authenticate(&session.token, RuntimeAccess::Recovery)
            .await
            .is_err()
    );
    drive(&f.docker, &f.pool, f.agent).await.unwrap();
    assert_eq!(
        f.phases().await,
        vec![(1, "stopped".into()), (2, "bound".into())]
    );
    assert!(matches!(
        identity.bootstrap(&first, Uuid::new_v4()).await,
        Err(Error::Unauthorized)
    ));
    identity
        .bootstrap(&f.token(2), Uuid::new_v4())
        .await
        .unwrap();
    std::fs::remove_dir_all(&f.root).unwrap();
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn a_running_agent_costs_one_inspect_per_pass() {
    let f = fixture().await;
    drive(&f.docker, &f.pool, f.agent).await.unwrap();
    let calls = f.root.join("state").join("calls");
    std::fs::remove_file(&calls).unwrap();
    drive(&f.docker, &f.pool, f.agent).await.unwrap();
    assert_eq!(
        std::fs::read_to_string(&calls).unwrap(),
        "container inspect\n"
    );
    std::fs::remove_dir_all(&f.root).unwrap();
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn a_sandbox_on_an_older_image_is_drained_and_replaced() {
    let f = fixture().await;
    drive(&f.docker, &f.pool, f.agent).await.unwrap();
    let identity = RuntimeIdentity::docker(f.pool.clone());
    identity
        .bootstrap(&f.token(1), Uuid::new_v4())
        .await
        .unwrap();
    let state = f.root.join("state");
    let name = std::fs::read_dir(&state)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .find(|name| name.ends_with(".args"))
        .unwrap()
        .trim_end_matches(".args")
        .to_owned();
    std::fs::write(state.join(format!("{name}.image")), "cubebot-sandbox:older").unwrap();
    drive(&f.docker, &f.pool, f.agent).await.unwrap();
    assert_eq!(
        f.phases().await,
        vec![(1, "bound".into())],
        "waits for its drain"
    );
    sqlx::query!(
        "
        UPDATE agent_runtime_drains
        SET acknowledged_at = clock_timestamp(),acknowledged_session_version = 1
        WHERE attempt_id = (SELECT id FROM agent_resources WHERE agent_id = $1 AND epoch = 1)
        ",
        f.agent as _,
    )
    .execute(&f.pool)
    .await
    .unwrap();
    drive(&f.docker, &f.pool, f.agent).await.unwrap();
    drive(&f.docker, &f.pool, f.agent).await.unwrap();
    assert_eq!(
        f.phases().await,
        vec![(1, "stopped".into()), (2, "bound".into())]
    );
    assert!(f.running(2));
    std::fs::remove_dir_all(&f.root).unwrap();
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn sleep_and_restart_wait_for_drain_before_stopping_a_running_agent() {
    let f = fixture().await;
    drive(&f.docker, &f.pool, f.agent).await.unwrap();
    let identity = RuntimeIdentity::docker(f.pool.clone());
    identity
        .bootstrap(&f.token(1), Uuid::new_v4())
        .await
        .unwrap();
    sqlx::query!(
        "
        UPDATE agents
        SET restart_generation = restart_generation + 1
        WHERE id = $1
        ",
        f.agent as _,
    )
    .execute(&f.pool)
    .await
    .unwrap();
    drive(&f.docker, &f.pool, f.agent).await.unwrap();
    assert_eq!(f.phases().await, vec![(1, "bound".into())]);
    assert!(f.running(1));
    sqlx::query!(
        "
        UPDATE agent_runtime_drains
        SET acknowledged_at = clock_timestamp(),acknowledged_session_version = 1
        WHERE attempt_id = (SELECT id FROM agent_resources WHERE agent_id = $1 AND epoch = 1)
        ",
        f.agent as _,
    )
    .execute(&f.pool)
    .await
    .unwrap();
    drive(&f.docker, &f.pool, f.agent).await.unwrap();
    drive(&f.docker, &f.pool, f.agent).await.unwrap();
    assert_eq!(
        f.phases().await,
        vec![(1, "stopped".into()), (2, "bound".into())]
    );
    identity
        .bootstrap(&f.token(2), Uuid::new_v4())
        .await
        .unwrap();
    sqlx::query!(
        "
        UPDATE agents
        SET desired_state = 'stopped'
        WHERE id = $1
        ",
        f.agent as _,
    )
    .execute(&f.pool)
    .await
    .unwrap();
    drive(&f.docker, &f.pool, f.agent).await.unwrap();
    assert!(f.running(2));
    sqlx::query!(
        "
        UPDATE agent_runtime_drains
        SET acknowledged_at = clock_timestamp(),acknowledged_session_version = 1
        WHERE attempt_id = (SELECT id FROM agent_resources WHERE agent_id = $1 AND epoch = 2)
        ",
        f.agent as _,
    )
    .execute(&f.pool)
    .await
    .unwrap();
    drive(&f.docker, &f.pool, f.agent).await.unwrap();
    assert_eq!(
        f.phases().await,
        vec![(1, "stopped".into()), (2, "stopped".into())]
    );
    assert!(!f.running(2));
    std::fs::remove_dir_all(&f.root).unwrap();
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn an_agent_that_never_connected_stops_without_a_drain() {
    let f = fixture().await;
    drive(&f.docker, &f.pool, f.agent).await.unwrap();
    sqlx::query!(
        "UPDATE agents SET desired_state = 'stopped' WHERE id = $1",
        f.agent as _,
    )
    .execute(&f.pool)
    .await
    .unwrap();
    drive(&f.docker, &f.pool, f.agent).await.unwrap();
    assert_eq!(f.phases().await, vec![(1, "stopped".into())]);
    assert!(!f.running(1));
    std::fs::remove_dir_all(&f.root).unwrap();
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL; run just integration"]
async fn a_revoked_credential_authorizes_nothing_and_cannot_be_reissued() {
    let f = fixture().await;
    drive(&f.docker, &f.pool, f.agent).await.unwrap();
    let identity = RuntimeIdentity::docker(f.pool.clone());
    let instance = Uuid::new_v4();
    let session = identity.bootstrap(&f.token(1), instance).await.unwrap();
    assert_eq!(runtime::revoke(&f.pool, f.agent).await.unwrap(), 1);
    assert!(matches!(
        identity
            .authenticate(&session.token, RuntimeAccess::Recovery)
            .await,
        Err(Error::Unauthorized)
    ));
    assert!(identity.bootstrap(&f.token(1), instance).await.is_err());
    assert_eq!(runtime::revoke(&f.pool, f.agent).await.unwrap(), 0);
    std::fs::remove_dir_all(&f.root).unwrap();
}
