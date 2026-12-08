//! The attempt is recorded before the container is created; the epoch in its name makes creation
//! idempotent, so a lost reply is recovered by lookup, never by a second run.
use super::{ExecChannel, Runtime, Sandbox, Status};
use crate::agents::{
    AgentId,
    kubernetes::{AttemptId, Error},
    runtime::{sandbox_digest, sandbox_token},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{io::Read, process::Stdio};
use tokio::process::Command;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DockerConfig {
    image: String,
    orchestrator_origin: String,
    runtime: Runtime,
    #[serde(default)]
    terminal_enabled: bool,
    #[serde(default)]
    computer_use_enabled: bool,
    #[serde(default)]
    control_ca_file: Option<String>,
    #[serde(default)]
    network: Option<String>,
    #[serde(default)]
    memory_mib: Option<u32>,
}
/// A kvm guest gets the container's memory less this for its VMM, as the default 3 GiB holds a 2 GiB guest.
const VMM_MIB: u32 = 1024;
const CONTROL_CA: &str = "/run/cubebot/control-ca/ca.crt";
impl DockerConfig {
    pub fn parse(input: &str) -> Result<Self, Error> {
        let config: Self =
            serde_json::from_str(input).map_err(|error| Error::Configuration(error.into()))?;
        // Values become docker arguments; a leading '-' would be read as a flag.
        let argument = |value: &str| {
            !value.is_empty()
                && value.len() <= 512
                && !value.starts_with('-')
                && !value
                    .bytes()
                    .any(|byte| byte.is_ascii_whitespace() || byte.is_ascii_control())
        };
        let origin = openidconnect::reqwest::Url::parse(&config.orchestrator_origin)
            .map_err(|error| Error::Configuration(error.into()))?;
        // The guest is on the container's own network, where the host's loopback is unreachable;
        // host networking would redirect the host's interface to the guest.
        if !argument(&config.image)
            || !argument(&config.orchestrator_origin)
            || origin.scheme() != "https"
            || loopback(&origin)
            || config.runtime.validate().is_err()
            || config
                .network
                .as_deref()
                .is_some_and(|name| !argument(name))
            || config.memory_mib.is_some_and(|mib| {
                // A kvm guest's RAM ends below the device hole at 3.25 GiB.
                let most = if config.runtime == (Runtime::Kvm {}) {
                    3072
                } else {
                    16384
                };
                !(VMM_MIB + 256..=VMM_MIB + most).contains(&mib)
            })
            || config.control_ca_file.as_deref().is_some_and(|path| {
                // `--mount` is CSV: a comma or quote would end the source and start another option.
                !argument(path) || !path.starts_with('/') || path.contains([',', '"'])
            })
        {
            return Err(Error::InvalidConfiguration);
        }
        Ok(config)
    }
    pub fn environment() -> Result<Option<Self>, Error> {
        let Some(path) = std::env::var_os("CUBEBOT_DOCKER_CONFIG") else {
            return Ok(None);
        };
        let mut input = String::new();
        std::fs::File::open(path)
            .and_then(|file| file.take(65537).read_to_string(&mut input))
            .map_err(|error| Error::Configuration(error.into()))?;
        if input.len() > 65536 {
            return Err(Error::InvalidConfiguration);
        }
        Self::parse(&input).map(Some)
    }
}
fn loopback(origin: &openidconnect::reqwest::Url) -> bool {
    origin.host_str().is_some_and(|host| {
        host.trim_matches(['[', ']'])
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
    })
}

pub struct Docker {
    pool: PgPool,
    config: DockerConfig,
    program: String,
}
struct Attempt {
    id: AttemptId,
    name: String,
    target_generation: i64,
    phase: String,
}
impl Docker {
    pub fn terminal_enabled(&self) -> bool {
        self.config.terminal_enabled
    }
    pub fn computer_use_enabled(&self) -> bool {
        self.config.computer_use_enabled
    }
    pub fn runtime(&self) -> &Runtime {
        &self.config.runtime
    }
    pub fn new(pool: PgPool, config: DockerConfig) -> Self {
        Self {
            pool,
            config,
            program: "docker".into(),
        }
    }
    pub fn with_program(mut self, program: &str) -> Self {
        self.program = program.into();
        self
    }
    async fn docker(&self, args: &[&str]) -> Result<String, Error> {
        self.docker_with(args, &[]).await
    }
    /// `env` reaches the CLI's environment only, so `--env NAME` passes a value off its argv.
    #[tracing::instrument(skip_all, fields(command = args.first().copied().unwrap_or_default(), action = args.get(1).copied().unwrap_or_default()))]
    async fn docker_with(&self, args: &[&str], env: &[(&str, &str)]) -> Result<String, Error> {
        let output = Command::new(&self.program)
            .args(args)
            .envs(env.iter().copied())
            .stdin(Stdio::null())
            .output()
            .await
            .map_err(Error::Sandbox)?;
        if !output.status.success() {
            let message = String::from_utf8_lossy(&output.stderr).trim().to_owned();
            return Err(Error::Sandbox(std::io::Error::other(message)));
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    }
    async fn inspect(&self, name: &str) -> Result<Option<Value>, Error> {
        let format = r#"{"State":{{json .State}},"Image":{{json .Config.Image}}}"#;
        match self
            .docker(&["container", "inspect", "--format", format, name])
            .await
        {
            Ok(found) => serde_json::from_str::<Value>(&found)
                .map(|mut found| {
                    let mut state = found["State"].take();
                    state["Image"] = found["Image"].take();
                    Some(state)
                })
                .map_err(|error| Error::Configuration(error.into())),
            Err(Error::Sandbox(error)) if error.to_string().contains("No such container") => {
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }
    async fn current(&self, agent: AgentId) -> Result<Option<Attempt>, Error> {
        Ok(sqlx::query_as!(
            Attempt,
            r#"
            SELECT id AS "id: AttemptId", name, target_generation, phase
            FROM agent_resources
            WHERE agent_id = $1
              AND kind = 'pod'
              AND namespace = 'docker'
              AND phase <> 'stopped'
            "#,
            agent.0,
        )
        .fetch_optional(&self.pool)
        .await?)
    }
    async fn intent(&self, agent: AgentId) -> Result<(i64, i64), Error> {
        sqlx::query!(
            "
            SELECT revision, restart_generation
            FROM agents
            WHERE id = $1
            ",
            agent.0,
        )
        .fetch_optional(&self.pool)
        .await?
        .map(|row| (row.revision, row.restart_generation))
        .ok_or(Error::Conflict)
    }
    async fn record(&self, agent: AgentId) -> Result<Attempt, Error> {
        let (revision, generation) = self.intent(agent).await?;
        let epoch = sqlx::query_scalar!(
            r#"
            SELECT COALESCE(MAX(epoch), 0) + 1 AS "epoch!"
            FROM agent_resources
            WHERE agent_id = $1
              AND kind = 'pod'
            "#,
            agent.0,
        )
        .fetch_one(&self.pool)
        .await?;
        let name = format!("cubebot-agent-{}-{epoch}", agent.0);
        let manifest =
            json!({"apiVersion":"v1","kind":"Pod","metadata":{"name":name,"namespace":"docker"}});
        let id = AttemptId(Uuid::new_v4());
        sqlx::query!(
            "
            INSERT INTO agent_resources
                (id, agent_id, kind, epoch, target_generation, definition_revision, namespace,
                 name, manifest, source_manifest, phase, prepared)
            VALUES ($1, $2, 'pod', $3, $4, $5, 'docker', $6, $7, $7, 'creating', true)
            ",
            id.0,
            agent.0,
            epoch,
            generation,
            revision,
            name,
            manifest,
        )
        .execute(&self.pool)
        .await?;
        Ok(Attempt {
            id,
            name,
            target_generation: generation,
            phase: "creating".into(),
        })
    }
    async fn bind(&self, agent: AgentId, attempt: &Attempt) -> Result<(), Error> {
        if self.inspect(&attempt.name).await?.is_none() {
            let token = sandbox_token();
            sqlx::query!(
                "
                INSERT INTO docker_sandbox_tokens (attempt_id, token_hash)
                VALUES ($1, $2)
                ON CONFLICT (attempt_id) DO UPDATE
                SET token_hash = EXCLUDED.token_hash
                ",
                attempt.id.0,
                sandbox_digest(&token)?,
            )
            .execute(&self.pool)
            .await?;
            self.create_container(agent, &attempt.name, &token).await?;
        }
        let uid = self
            .docker(&["container", "inspect", "--format", "{{.Id}}", &attempt.name])
            .await?;
        sqlx::query!(
            "
            UPDATE agent_resources
            SET uid = $2,
                resource_version = '1',
                phase = 'bound',
                updated_at = clock_timestamp()
            WHERE id = $1
              AND phase = 'creating'
            ",
            attempt.id.0,
            uid,
        )
        .execute(&self.pool)
        .await?;
        Ok(())
    }
    async fn create_container(&self, agent: AgentId, name: &str, token: &str) -> Result<(), Error> {
        let label = format!("cubebot.dev/agent={}", agent.0);
        let mount = format!(
            "type=volume,source={},target=/var/lib/cubebot",
            volume(agent)
        );
        let origin = format!(
            "CUBEBOT_ORCHESTRATOR_ORIGIN={}",
            self.config.orchestrator_origin
        );
        let mut args = vec![
            "container",
            "create",
            "--name",
            name,
            "--label",
            &label,
            "--cap-drop",
            "ALL",
            "--security-opt",
            "no-new-privileges",
            "--cpus",
            "2",
            "--log-driver",
            "json-file",
            "--log-opt",
            "max-size=10m",
            "--log-opt",
            "max-file=3",
            "--mount",
            &mount,
            "--env",
            &origin,
            "--env",
            "CUBEBOT_BOOTSTRAP_TOKEN",
            "--env",
            "CUBEBOT_JOURNAL_DIRECTORY=/var/lib/cubebot/runtime",
            "--env",
            "CUBEBOT_WORKSPACE_DIRECTORY=/var/lib/cubebot/workspace",
        ];
        if let Some(network) = &self.config.network {
            args.extend(["--network", network]);
        }
        let ca_mount = self
            .config
            .control_ca_file
            .as_ref()
            .map(|path| format!("type=bind,source={path},target={CONTROL_CA},readonly"));
        let ca_env = format!("CUBEBOT_CONTROL_CA_FILE={CONTROL_CA}");
        if let Some(mount) = &ca_mount {
            args.extend(["--mount", mount, "--env", &ca_env]);
        }
        let provider = std::env::var("CUBEBOT_TEST_PROVIDER_ORIGIN")
            .map(|origin| format!("CUBEBOT_TEST_PROVIDER_ORIGIN={origin}"));
        if let Ok(provider) = &provider {
            args.extend(["--env", provider]);
        }
        if self.config.terminal_enabled {
            args.extend([
                "--env",
                "CUBEBOT_TERMINAL_ENABLED=1",
                "--env",
                "CUBEBOT_TOOL_USER=10001:10001",
            ]);
            if self.config.computer_use_enabled {
                args.extend(["--env", "CUBEBOT_COMPUTER_ENABLED=1"]);
            }
        }
        args.extend(runtime_arguments(&self.config.runtime));
        let memory = self.config.memory();
        args.extend(memory.iter().map(String::as_str));
        args.push(self.config.image.as_str());
        args.extend(command(&self.config.runtime));
        // shortcut: Docker still keeps the token in the container's config under its data root
        // until the container is removed; deliver it over stdin if that root is not trusted.
        self.docker_with(&args, &[("CUBEBOT_BOOTSTRAP_TOKEN", token)])
            .await
            .map(drop)
    }
    async fn observe(&self, attempt: &Attempt, state: Option<&Value>) -> Result<(), Error> {
        sqlx::query!(
            "
            UPDATE agent_resources
            SET kubernetes_phase = $2,
                kubernetes_reason = $3,
                observed_at = clock_timestamp()
            WHERE id = $1
            ",
            attempt.id.0,
            phase(state),
            reason(state),
        )
        .execute(&self.pool)
        .await?;
        Ok(())
    }
    async fn retire(&self, attempt: &Attempt, mut state: Option<Value>) -> Result<(), Error> {
        if running(state.as_ref()) {
            sqlx::query!(
                "
                INSERT INTO agent_runtime_drains (attempt_id)
                VALUES ($1)
                ON CONFLICT (attempt_id) DO NOTHING
                ",
                attempt.id.0,
            )
            .execute(&self.pool)
            .await?;
            let acknowledged = sqlx::query_scalar!(
                r#"
                SELECT EXISTS (
                    SELECT 1 FROM agent_runtime_drains
                    WHERE attempt_id = $1 AND acknowledged_at IS NOT NULL
                ) OR NOT EXISTS (
                    SELECT 1 FROM agent_runtime_sessions WHERE attempt_id = $1
                ) AS "acknowledged!"
                "#,
                attempt.id.0,
            )
            .fetch_one(&self.pool)
            .await?;
            if !acknowledged {
                return self.observe(attempt, state.as_ref()).await;
            }
            self.docker(&["container", "stop", &attempt.name]).await?;
            state = self.inspect(&attempt.name).await?;
            if running(state.as_ref()) {
                return Err(Error::TerminationUnproven);
            }
        }
        // A removed container cannot still be running; Docker only removes running ones by force.
        let proof = state.clone().unwrap_or_else(|| json!({"Status":"removed"}));
        sqlx::query!(
            "
            UPDATE agent_resources
            SET phase = 'stopped',
                termination_proof = $2,
                kubernetes_phase = $3,
                observed_at = clock_timestamp(),
                updated_at = clock_timestamp()
            WHERE id = $1
            ",
            attempt.id.0,
            proof,
            phase(state.as_ref()),
        )
        .execute(&self.pool)
        .await?;
        if state.is_some() {
            self.docker(&["container", "rm", &attempt.name]).await?;
        }
        Ok(())
    }
}
impl DockerConfig {
    /// Unset keeps the 3 GiB limit and the guest's default size, so upgrading replaces no container.
    fn memory(&self) -> Vec<String> {
        let Some(mib) = self.memory_mib else {
            return vec!["--memory".into(), "3g".into()];
        };
        let mut args = vec!["--memory".into(), format!("{mib}m")];
        if self.runtime == (Runtime::Kvm {}) {
            let guest = mib - VMM_MIB;
            args.extend(["--env".into(), format!("CUBEBOT_GUEST_MEMORY_MIB={guest}")]);
        }
        args
    }
}
fn runtime_arguments(runtime: &Runtime) -> Vec<&str> {
    match runtime {
        // Root with only NET_ADMIN creates the guest's tap; group 10001 writes the workspace volume.
        Runtime::Kvm {} => vec![
            "--pids-limit",
            "256",
            "--read-only",
            "--tmpfs",
            "/tmp",
            "--user",
            "0:10001",
            "--cap-add",
            "NET_ADMIN",
            "--device",
            "/dev/kvm",
            "--device",
            "/dev/net/tun",
            "--env",
            "CUBEBOT_GUEST_WORKSPACE=/var/lib/cubebot/workspace.ext4",
        ],
        Runtime::Container { class } => {
            let mut args = vec![
                "--pids-limit",
                "1024",
                "--tmpfs",
                "/tmp:exec",
                "--shm-size",
                "1g",
                "--user",
                "0:0",
                "--cap-add",
                "SETUID",
                "--cap-add",
                "SETGID",
                "--cap-add",
                "CHOWN",
            ];
            if let Some(class) = class {
                args.extend(["--runtime", class]);
            }
            args
        }
    }
}
fn command(runtime: &Runtime) -> &'static [&'static str] {
    match runtime {
        Runtime::Kvm {} => &["run"],
        Runtime::Container { .. } => &["/usr/local/bin/cubebot-agent", "container"],
    }
}
fn volume(agent: AgentId) -> String {
    format!("cubebot-workspace-{}", agent.0)
}
fn status(state: Option<&Value>) -> &str {
    state
        .and_then(|state| state["Status"].as_str())
        .unwrap_or("removed")
}
fn running(state: Option<&Value>) -> bool {
    matches!(
        status(state),
        "running" | "paused" | "restarting" | "removing"
    )
}
enum Next {
    Retire,
    Start,
    Observe,
}
/// A refused volume would refuse every new attempt too, so it stays until a restart.
fn next(stale: bool, state: Option<&Value>) -> Next {
    match status(state) {
        _ if stale => Next::Retire,
        _ if reason(state).is_some() => Next::Observe,
        "created" => Next::Start,
        "running" | "paused" | "restarting" => Next::Observe,
        _ => Next::Retire,
    }
}
fn outdated(state: Option<&Value>, image: &str) -> bool {
    state
        .and_then(|state| state["Image"].as_str())
        .is_some_and(|running| running != image)
}
fn reason(state: Option<&Value>) -> Option<&'static str> {
    state
        .filter(|state| {
            status(Some(state)) == "exited"
                && state["ExitCode"] == cubebot_protocol::LAYOUT_MISMATCH
        })
        .map(|_| LAYOUT_MISMATCH)
}
pub(crate) const LAYOUT_MISMATCH: &str = "RuntimeLayoutMismatch";
fn phase(state: Option<&Value>) -> &'static str {
    match status(state) {
        "created" => "Pending",
        "running" | "paused" | "restarting" | "removing" => "Running",
        "exited" if state.is_some_and(|state| state["ExitCode"] == 0) => "Succeeded",
        "exited" | "dead" | "removed" => "Failed",
        _ => "Unknown",
    }
}

impl Sandbox for Docker {
    #[tracing::instrument(skip_all, fields(agent = %agent.0))]
    async fn create(&self, agent: AgentId) -> Result<(), Error> {
        if self.current(agent).await?.is_some() {
            return Ok(());
        }
        let label = format!("cubebot.dev/agent={}", agent.0);
        self.docker(&["volume", "create", "--label", &label, &volume(agent)])
            .await
            .map(drop)
    }
    #[tracing::instrument(skip_all, fields(agent = %agent.0))]
    async fn start(&self, agent: AgentId) -> Result<(), Error> {
        let attempt = match self.current(agent).await? {
            Some(attempt) => attempt,
            None => self.record(agent).await?,
        };
        if attempt.phase == "creating" {
            self.bind(agent, &attempt).await?;
        }
        let state = self.inspect(&attempt.name).await?;
        let (_, generation) = self.intent(agent).await?;
        let stale =
            attempt.target_generation != generation || outdated(state.as_ref(), &self.config.image);
        let state = match next(stale, state.as_ref()) {
            Next::Retire => return self.retire(&attempt, state).await,
            Next::Start => {
                self.docker(&["container", "start", &attempt.name]).await?;
                self.inspect(&attempt.name).await?
            }
            Next::Observe => state,
        };
        self.observe(&attempt, state.as_ref()).await
    }
    #[tracing::instrument(skip_all, fields(agent = %agent.0))]
    async fn stop(&self, agent: AgentId) -> Result<(), Error> {
        let Some(attempt) = self.current(agent).await? else {
            return Ok(());
        };
        if attempt.phase == "creating" && self.inspect(&attempt.name).await?.is_some() {
            self.bind(agent, &attempt).await?;
        }
        let state = self.inspect(&attempt.name).await?;
        self.retire(&attempt, state).await
    }
    #[tracing::instrument(skip_all, fields(agent = %agent.0))]
    async fn exec_channel(&self, agent: AgentId, command: &[&str]) -> Result<ExecChannel, Error> {
        let attempt = self.current(agent).await?.ok_or(Error::Conflict)?;
        let mut session = Command::new(&self.program)
            .args(["container", "exec", "--interactive", &attempt.name])
            .args(command)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(Error::Sandbox)?;
        let stdin = session.stdin.take().ok_or(Error::InvalidConfiguration)?;
        let stdout = session.stdout.take().ok_or(Error::InvalidConfiguration)?;
        Ok(ExecChannel {
            stdin: Box::new(stdin),
            stdout: Box::new(stdout),
            _session: Box::new(session),
        })
    }
    #[tracing::instrument(skip_all, fields(agent = %agent.0))]
    async fn workspace(&self, agent: AgentId) -> Result<Option<String>, Error> {
        let filter = format!("name=^{}$", volume(agent));
        let found = self
            .docker(&["volume", "ls", "--filter", &filter, "--format", "{{.Name}}"])
            .await?;
        Ok((!found.is_empty()).then_some(found))
    }
    #[tracing::instrument(skip_all, fields(agent = %agent.0))]
    async fn status(&self, agent: AgentId) -> Result<Status, Error> {
        let Some(attempt) = self.current(agent).await? else {
            return Ok(Status::Absent);
        };
        let state = self.inspect(&attempt.name).await?;
        Ok(match status(state.as_ref()) {
            "running" | "paused" => Status::Running,
            "created" | "restarting" => Status::Starting,
            "removing" => Status::Stopping,
            _ if attempt.phase == "creating" => Status::Starting,
            _ => Status::Stopped,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn configuration_rejects_values_docker_would_read_as_flags() {
        let valid = serde_json::json!({"image":"cubebot-sandbox:dev","orchestrator_origin":"https://cubebot.test","runtime":{"kind":"kvm"}});
        assert!(DockerConfig::parse(&valid.to_string()).is_ok());
        for (key, value) in [
            ("image", serde_json::json!("--privileged")),
            ("image", serde_json::json!("image with space")),
            (
                "orchestrator_origin",
                serde_json::json!("file:///etc/passwd"),
            ),
            (
                "orchestrator_origin",
                serde_json::json!("http://host.docker.internal:8080"),
            ),
            (
                "orchestrator_origin",
                serde_json::json!("https://127.0.0.1:8443"),
            ),
            (
                "orchestrator_origin",
                serde_json::json!("http://cubebot.test"),
            ),
            ("control_ca_file", serde_json::json!("ca.crt")),
            ("control_ca_file", serde_json::json!("/a,target=/etc")),
            ("network", serde_json::json!("--privileged")),
            ("unexpected", serde_json::json!(true)),
            ("backend", serde_json::json!("kvm")),
        ] {
            let mut input = valid.clone();
            input[key] = value;
            assert!(DockerConfig::parse(&input.to_string()).is_err(), "{key}");
        }
    }

    #[test]
    fn configuration_requires_a_runtime_and_a_safe_class() {
        let valid = serde_json::json!({"image":"cubebot-agent:dev","orchestrator_origin":"https://cubebot.test"});
        assert!(DockerConfig::parse(&valid.to_string()).is_err());
        for runtime in [
            json!({"kind":"kvm"}),
            json!({"kind":"container"}),
            json!({"kind":"container","class":"runsc"}),
        ] {
            let mut input = valid.clone();
            input["runtime"] = runtime.clone();
            let config = DockerConfig::parse(&input.to_string()).unwrap();
            assert_eq!(config.runtime.kind(), runtime["kind"]);
        }
        for runtime in [
            json!({"kind":"kvm","class":"runsc"}),
            json!({"kind":"container","class":"--privileged"}),
            json!({"kind":"container","class":"Run SC"}),
            json!({"kind":"vm"}),
        ] {
            let mut input = valid.clone();
            input["runtime"] = runtime.clone();
            assert!(
                DockerConfig::parse(&input.to_string()).is_err(),
                "{runtime}"
            );
        }
    }

    #[test]
    fn memory_sizes_the_container_and_a_kvm_guest_inside_it() {
        let config = |extra: serde_json::Value| {
            let mut input = serde_json::json!({"image":"cubebot-sandbox:dev","orchestrator_origin":"https://cubebot.test","runtime":{"kind":"kvm"}});
            input
                .as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            DockerConfig::parse(&input.to_string())
        };
        assert_eq!(
            config(serde_json::json!({})).unwrap().memory(),
            ["--memory", "3g"]
        );
        assert_eq!(
            config(serde_json::json!({"memory_mib":4096}))
                .unwrap()
                .memory(),
            [
                "--memory",
                "4096m",
                "--env",
                "CUBEBOT_GUEST_MEMORY_MIB=3072"
            ]
        );
        let container =
            config(serde_json::json!({"memory_mib":8192,"runtime":{"kind":"container"}}));
        assert_eq!(container.unwrap().memory(), ["--memory", "8192m"]);
        for refused in [1279, 4097] {
            assert!(
                config(serde_json::json!({"memory_mib":refused})).is_err(),
                "{refused}"
            );
        }
    }

    #[test]
    fn a_container_runs_the_agent_image_without_devices_or_net_admin() {
        let kvm = runtime_arguments(&Runtime::Kvm {});
        assert!(kvm.contains(&"/dev/kvm") && kvm.contains(&"NET_ADMIN"));
        assert_eq!(command(&Runtime::Kvm {}), ["run"]);
        let container = Runtime::Container {
            class: Some("runsc".into()),
        };
        let args = runtime_arguments(&container);
        for absent in ["/dev/kvm", "/dev/net/tun", "NET_ADMIN", "--read-only"] {
            assert!(!args.contains(&absent), "{absent}");
        }
        let added: Vec<_> = args
            .windows(2)
            .filter(|pair| pair[0] == "--cap-add")
            .map(|pair| pair[1])
            .collect();
        assert_eq!(added, ["SETUID", "SETGID", "CHOWN"]);
        assert!(args.windows(2).any(|pair| pair == ["--user", "0:0"]));
        assert!(args.windows(2).any(|pair| pair == ["--runtime", "runsc"]));
        assert_eq!(
            command(&container),
            ["/usr/local/bin/cubebot-agent", "container"]
        );
        let plain = runtime_arguments(&Runtime::Container { class: None });
        assert!(!plain.contains(&"--runtime"));
    }

    #[test]
    fn a_refused_volume_is_its_reason_and_stays_until_a_restart() {
        let refused = json!({"Status":"exited","ExitCode":78});
        assert_eq!(reason(Some(&refused)), Some("RuntimeLayoutMismatch"));
        assert!(matches!(next(false, Some(&refused)), Next::Observe));
        let running = json!({"Status":"running","Image":"ghcr.io/vicotrbb/cubebot-agent:v0.1.2"});
        assert!(outdated(
            Some(&running),
            "ghcr.io/vicotrbb/cubebot-agent:v0.1.3"
        ));
        assert!(!outdated(
            Some(&running),
            "ghcr.io/vicotrbb/cubebot-agent:v0.1.2"
        ));
        assert!(!outdated(None, "ghcr.io/vicotrbb/cubebot-agent:v0.1.3"));
        assert!(matches!(next(true, Some(&refused)), Next::Retire));
        let failed = json!({"Status":"exited","ExitCode":1});
        assert!(matches!(next(false, Some(&failed)), Next::Retire));
        assert_eq!(reason(Some(&json!({"Status":"exited","ExitCode":1}))), None);
        assert_eq!(
            reason(Some(&json!({"Status":"running","ExitCode":78}))),
            None
        );
        assert_eq!(reason(None), None);
    }

    #[test]
    fn exited_and_removed_containers_are_never_reported_running() {
        assert_eq!(phase(None), "Failed");
        assert!(!running(None));
        let exited = json!({"Status":"exited","ExitCode":0});
        assert_eq!(phase(Some(&exited)), "Succeeded");
        assert!(running(Some(&json!({"Status":"removing"}))));
    }
}
