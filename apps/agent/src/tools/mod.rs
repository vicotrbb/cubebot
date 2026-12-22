//! Every tool runs as a child under the sandbox's unprivileged tool user, so the kernel, not path checks, bounds what a call can touch.
pub(crate) mod browser;
mod builtin;
mod computer;
mod mcp;
mod view;

pub use builtin::edit_file;
pub(crate) use builtin::parse;
use cubebot_protocol::terminal::Outcome;
use serde_json::Value;
use std::{
    io::{self, Read, Seek, SeekFrom},
    os::unix::{
        fs::{MetadataExt, OpenOptionsExt},
        process::ExitStatusExt,
    },
    path::PathBuf,
    pin::Pin,
    process::Stdio,
};
use tokio::{io::AsyncWriteExt, process::Command};
use uuid::Uuid;

type Waiting = std::sync::Arc<
    std::sync::Mutex<std::collections::HashMap<u64, tokio::sync::oneshot::Sender<Value>>>,
>;

/// A panic while one held the map leaves it consistent: every change is a single insert, remove or clear.
fn lock(
    waiting: &Waiting,
) -> std::sync::MutexGuard<'_, std::collections::HashMap<u64, tokio::sync::oneshot::Sender<Value>>>
{
    waiting
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Where rustup and `go install` put programs, so a toolchain installed once stays on the PATH.
pub(crate) fn user_path(home: &std::path::Path) -> String {
    let home = home.display();
    format!("{home}/.local/bin:{home}/.cargo/bin:{home}/go/bin:/usr/local/bin:/usr/bin:/bin")
}

pub(crate) fn tool_user(user: &str) -> Option<(u32, u32)> {
    user.split_once(':')
        .and_then(|(uid, gid)| Some((uid.parse().ok()?, gid.parse().ok()?)))
        .filter(|&(uid, gid)| uid != 0 && gid != 0)
}

const EXCERPT_CHARS: usize = 12_000;

pub(crate) fn excerpt(text: &str, offset: usize) -> (String, Option<usize>) {
    let part: String = text.chars().skip(offset).take(EXCERPT_CHARS).collect();
    let end = offset + part.chars().count();
    (part, text.chars().nth(end).is_some().then_some(end))
}

const HEAD: u64 = 8 * 1024;
const TAIL: u64 = 8 * 1024;
const OUTPUT: &str = ".cubebot-tool-output";
const OUTPUT_MINUTES: &str = "+10080";
const CALL_LIMIT: std::time::Duration = std::time::Duration::from_secs(60 * 60);
pub const WALLPAPER: &str = "/usr/share/cubebot/wallpaper.jpg";
/// Guest init creates this once it has drawn the default, in `/run`, which only root writes.
pub const DESKTOP_READY: &str = "/run/cubebot-desktop";

/// A started call. Dropping it stops the call and its process group.
pub type Running<'a> = Pin<Box<dyn Future<Output = Outcome> + Send + 'a>>;

pub trait Tool: Send + Sync {
    fn definition(&self) -> &cubebot_providers::Tool;
    /// Validates model arguments before the call is journaled; the call starts when polled.
    fn call<'a>(
        &'a self,
        sandbox: &'a Sandbox,
        id: Uuid,
        input: &Value,
    ) -> Result<Running<'a>, String>;
}

pub struct Job {
    pub argv: Vec<String>,
    pub stdin: Option<Vec<u8>>,
}

#[derive(Clone)]
pub struct Sandbox {
    workspace: PathBuf,
    uid: u32,
    gid: u32,
    desktop: bool,
}

impl Sandbox {
    /// `CUBEBOT_TOOL_USER` is `uid:gid` and never root, so tools cannot reach agent state.
    pub fn from_environment() -> Result<Self, crate::Caused> {
        let workspace = std::env::var_os("CUBEBOT_WORKSPACE_DIRECTORY")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .ok_or("tool workspace not configured")?;
        let user = std::env::var("CUBEBOT_TOOL_USER")
            .map_err(|error| crate::Caused::new("tool user not configured", error))?;
        let (uid, gid) = tool_user(&user).ok_or("tool user must be a non-root uid:gid")?;
        Ok(Self {
            workspace,
            uid,
            gid,
            desktop: std::env::var("CUBEBOT_COMPUTER_ENABLED").as_deref() == Ok("1"),
        })
    }

    /// Standard library spawning drops supplementary groups when the agent is root.
    pub fn command(&self, program: &str) -> Command {
        let mut command = Command::new(program);
        command
            .env_clear()
            .env("HOME", &self.workspace)
            .env("PATH", user_path(&self.workspace))
            .env("LANG", "C.UTF-8")
            .current_dir(&self.workspace)
            .uid(self.uid)
            .gid(self.gid)
            .process_group(0)
            .kill_on_drop(true);
        if self.desktop {
            command.env("DISPLAY", ":1");
        }
        command
    }

    pub(crate) fn workspace(&self) -> &std::path::Path {
        &self.workspace
    }

    pub(crate) fn uid(&self) -> u32 {
        self.uid
    }

    pub(crate) fn gid(&self) -> u32 {
        self.gid
    }

    fn output(&self, id: Uuid) -> PathBuf {
        self.workspace.join(OUTPUT).join(format!("{id}.log"))
    }

    async fn prune_output(&self) {
        let mut command = self.command("find");
        command
            .args([OUTPUT, "-maxdepth", "1", "-type", "f", "-name", "*.log"])
            .args(["-mmin", OUTPUT_MINUTES, "-delete"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if let Err(error) = command.status().await {
            eprintln!("tool output not pruned: {error}");
        }
    }

    pub async fn run(&self, id: Uuid, job: Job) -> Outcome {
        self.run_within(CALL_LIMIT, id, job).await
    }

    async fn run_within(&self, limit: std::time::Duration, id: Uuid, job: Job) -> Outcome {
        let matches_itself = job
            .argv
            .iter()
            .any(|argument| argument.contains("pkill") || argument.contains("pgrep"));
        let mut command = self.command("/bin/sh");
        command
            .args([
                "-c",
                r#"mkdir -p -- "$1" && out="$1/$2.log" && shift 2 && exec "$@" > "$out" 2>&1"#,
            ])
            .args(["tool", OUTPUT, &id.to_string()])
            .args(&job.argv)
            // Names this call to the git proxy (crate::git), so a push's approval shows on it.
            .env("GIT_CONFIG_COUNT", "1")
            .env("GIT_CONFIG_KEY_0", "http.extraHeader")
            .env("GIT_CONFIG_VALUE_0", format!("{}: {id}", crate::git::CALL))
            .stdin(if job.stdin.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        // Dropping the wait kills the process group before the output is read.
        let status = match tokio::time::timeout(limit, self.wait(command, job.stdin)).await {
            Err(_) => {
                return Outcome::Stopped {
                    reason: "timed out".into(),
                    output: self.preview(id),
                };
            }
            Ok(Ok(status)) => status,
            Ok(Err(error)) => {
                return Outcome::Exited {
                    code: None,
                    output: format!("The tool did not start: {error}"),
                };
            }
        };
        let mut output = self.preview(id);
        if let Some(signal) = status.signal() {
            output.push_str(&killed(signal, matches_itself));
        }
        Outcome::Exited {
            code: status.code(),
            output,
        }
    }

    async fn wait(
        &self,
        mut command: Command,
        stdin: Option<Vec<u8>>,
    ) -> io::Result<std::process::ExitStatus> {
        let mut child = command.spawn()?;
        let _group = Group(child.id());
        if let (Some(mut pipe), Some(bytes)) = (child.stdin.take(), stdin) {
            // A program that exits without reading its input is not a failed start.
            let _ = pipe.write_all(&bytes).await;
        }
        child.wait().await
    }

    /// Keeps a result in the call's output file, as a program's output would be, and answers with
    /// its preview: `code` 1 marks a failure.
    pub async fn retain(&self, id: Uuid, text: String, code: i32) -> Outcome {
        let job = Job {
            argv: vec!["cat".into()],
            stdin: Some(text.into_bytes()),
        };
        match self.run(id, job).await {
            Outcome::Exited {
                code: Some(0),
                output,
            } => Outcome::Exited {
                code: Some(code),
                output,
            },
            other => other,
        }
    }

    pub fn preview(&self, id: Uuid) -> String {
        let path = self.output(id);
        let shown = self.read_preview(&path).unwrap_or_else(|_| {
            "Output preview unavailable; inspect the retained workspace file.".into()
        });
        format!("{shown}\n\nFull output: {}", path.display())
    }

    /// Opens only a regular file the tool user owns, so a planted link or hard link cannot make the agent read its own state.
    fn read_preview(&self, path: &std::path::Path) -> io::Result<String> {
        let mut file = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(nix::libc::O_NOFOLLOW | nix::libc::O_NONBLOCK)
            .open(path)?;
        let metadata = file.metadata()?;
        if !metadata.is_file() || metadata.uid() != self.uid {
            return Err(io::Error::other("output file not owned by the tool user"));
        }
        let length = metadata.len();
        if length <= HEAD + TAIL {
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes)?;
            return Ok(String::from_utf8_lossy(&bytes).into_owned());
        }
        let mut head = vec![0; HEAD as usize];
        file.read_exact(&mut head)?;
        file.seek(SeekFrom::End(-(TAIL as i64)))?;
        let mut tail = Vec::new();
        file.read_to_end(&mut tail)?;
        Ok(format!(
            "{}\n[... {} bytes omitted ...]\n{}",
            String::from_utf8_lossy(&head),
            length - HEAD - TAIL,
            String::from_utf8_lossy(&tail)
        ))
    }
}

/// Says why a call has no exit code: its own process, the tool's shell, ended by a signal.
fn killed(signal: i32, matches_itself: bool) -> String {
    let name = nix::sys::signal::Signal::try_from(signal).map_or("unknown", |name| name.as_str());
    let mut said = format!("\n\nKilled by signal {signal} ({name}).");
    if matches_itself {
        said.push_str(" The tool's own shell was killed: a `pkill -f` or `pgrep -f` pattern also matches this command's own command line. Kill the process by its PID instead, for example one saved from `$!` when you started it.");
    }
    said
}

pub(crate) struct Group(pub(crate) Option<u32>);
impl Drop for Group {
    fn drop(&mut self) {
        if let Some(id) = self.0 {
            let _ = nix::sys::signal::killpg(
                nix::unistd::Pid::from_raw(id as i32),
                nix::sys::signal::Signal::SIGKILL,
            );
        }
    }
}

pub struct Registry {
    sandbox: Sandbox,
    tools: Vec<Box<dyn Tool>>,
    definitions: Vec<cubebot_providers::Tool>,
    mcp: std::sync::RwLock<Mcp>,
    /// One reconnection at a time, so concurrent lanes never start a server twice.
    connecting: tokio::sync::Mutex<()>,
    /// Lanes run at once but share one mouse and screen, so a turn holds this while it uses them.
    desktop: std::sync::Arc<tokio::sync::Mutex<()>>,
}

/// The MCP servers of the last turn, in its order.
#[derive(Default)]
struct Mcp(Vec<Connected>);

#[derive(Clone)]
struct Connected {
    config: cubebot_protocol::runtime::McpServer,
    /// When it could not be reached: it offers no tools until it is tried again.
    failed: Option<std::time::Instant>,
    tools: Vec<std::sync::Arc<dyn Tool>>,
}

impl Mcp {
    fn tools(&self) -> impl Iterator<Item = &std::sync::Arc<dyn Tool>> {
        self.0.iter().flat_map(|server| &server.tools)
    }

    /// The server as it is connected, unless it changed or is due another try.
    fn kept(&self, config: &cubebot_protocol::runtime::McpServer) -> Option<Connected> {
        self.0
            .iter()
            .find(|server| server.config == *config)
            .filter(|server| server.failed.is_none_or(|at| at.elapsed() < MCP_RETRY))
            .cloned()
    }
}

/// So an unreachable server does not hold up every turn for its connection timeout.
const MCP_RETRY: std::time::Duration = std::time::Duration::from_secs(300);

impl Registry {
    /// An enabled but invalid configuration is an error, never a fallback to running tools as the agent.
    pub async fn load() -> Result<Option<Self>, crate::Caused> {
        if std::env::var("CUBEBOT_TERMINAL_ENABLED").as_deref() != Ok("1") {
            return Ok(None);
        }
        let sandbox = Sandbox::from_environment()?;
        sandbox.prune_output().await;
        let mut tools = builtin::tools();
        if std::env::var("CUBEBOT_COMPUTER_ENABLED").as_deref() == Ok("1") {
            tools.push(computer::tool());
            tools.extend(browser::tools());
        }
        Ok(Some(Self::new(sandbox, tools)))
    }

    fn new(sandbox: Sandbox, tools: Vec<Box<dyn Tool>>) -> Self {
        let definitions = tools.iter().map(|tool| tool.definition().clone()).collect();
        Self {
            sandbox,
            tools,
            definitions,
            mcp: std::sync::RwLock::default(),
            connecting: tokio::sync::Mutex::new(()),
            desktop: std::sync::Arc::default(),
        }
    }

    pub(crate) fn sandbox(&self) -> &Sandbox {
        &self.sandbox
    }

    fn mcp(&self) -> std::sync::RwLockReadGuard<'_, Mcp> {
        self.mcp
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Connects the turn's servers, leaving those already connected alone: one person's renewed
    /// token must not restart another's server.
    pub async fn connect_mcp(&self, servers: &[cubebot_protocol::runtime::McpServer]) {
        let _one = self.connecting.lock().await;
        let kept: Vec<Option<Connected>> = {
            let mcp = self.mcp();
            servers.iter().map(|config| mcp.kept(config)).collect()
        };
        let new = servers.iter().zip(&kept);
        let new = new.filter(|(_, kept)| kept.is_none());
        let new: Vec<_> = new.map(|(config, _)| config.clone()).collect();
        let mut made = mcp::tools(&self.sandbox, new).await.into_iter();
        let now = kept.into_iter().zip(servers).map(|(kept, config)| {
            kept.unwrap_or_else(|| {
                let tools = made.next().flatten();
                Connected {
                    config: config.clone(),
                    failed: tools.is_none().then(std::time::Instant::now),
                    tools: tools.into_iter().flatten().map(Into::into).collect(),
                }
            })
        });
        let now = Mcp(now.collect());
        *self
            .mcp
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = now;
    }

    pub fn definitions(&self) -> Vec<cubebot_providers::Tool> {
        let mcp = self.mcp();
        let servers = mcp.tools().map(|tool| tool.definition().clone());
        self.definitions.iter().cloned().chain(servers).collect()
    }

    pub fn call(&self, name: &str, id: Uuid, input: &Value) -> Result<Running<'_>, String> {
        if let Some(tool) = self
            .tools
            .iter()
            .find(|tool| tool.definition().name == name)
        {
            return tool.call(&self.sandbox, id, input);
        }
        let tool = self
            .mcp()
            .tools()
            .find(|tool| tool.definition().name == name)
            .cloned()
            .ok_or("no tool has this name")?;
        // Calls start when polled, so validating here runs nothing; the future owns its tool, which a reconnection may drop while it runs.
        drop(tool.call(&self.sandbox, id, input)?);
        let input = input.clone();
        Ok(Box::pin(async move {
            match tool.call(&self.sandbox, id, &input) {
                Ok(running) => running.await,
                Err(error) => Outcome::Exited {
                    code: None,
                    output: error,
                },
            }
        }))
    }

    /// As the tool user, so the agent's own writes have the same reach as a tool call's.
    pub async fn write(&self, path: &str, content: &str) -> bool {
        self.write_bytes(path, content.as_bytes().to_vec()).await
    }

    pub async fn write_bytes(&self, path: &str, content: Vec<u8>) -> bool {
        let job = builtin::write(path, content);
        let mut command = self.sandbox.command(&job.argv[0]);
        command
            .args(&job.argv[1..])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        self.sandbox
            .wait(command, job.stdin)
            .await
            .is_ok_and(|status| status.success())
    }

    pub fn reader(&self, path: &str) -> io::Result<tokio::process::Child> {
        let mut command = self.sandbox.command("cat");
        command
            .args(["--", path])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        command.spawn()
    }

    pub fn writer(&self, path: &str) -> io::Result<tokio::process::Child> {
        const REPLACE: &str = r#"mkdir -p -- "$(dirname -- "$1")" && cat > "$1.cubebot-part" && mv -f -- "$1.cubebot-part" "$1""#;
        let mut command = self.sandbox.command("/bin/sh");
        command
            .args(["-c", REPLACE, "tool", path])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        command.spawn()
    }

    pub async fn wallpaper(&self, image: Option<Vec<u8>>) -> bool {
        if std::env::var("CUBEBOT_COMPUTER_ENABLED").as_deref() != Ok("1") {
            return true;
        }
        // Waits for guest init's default, so it never draws over this one.
        const DRAW: &str = r#"f=$(mktemp) && cat > "$f" || exit 1
for _ in $(seq 60); do [ -e "$2" ] && break; sleep 0.5; done
xwallpaper --zoom "${1:-$f}"; s=$?; rm -f "$f"; exit $s"#;
        let default = if image.is_some() { "" } else { WALLPAPER };
        let mut command = self.sandbox.command("/bin/sh");
        command
            .args(["-c", DRAW, "wallpaper", default, DESKTOP_READY])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let image = image.unwrap_or_default();
        self.sandbox
            .wait(command, Some(image))
            .await
            .is_ok_and(|status| status.success())
    }

    pub async fn desktop(&self) -> tokio::sync::OwnedMutexGuard<()> {
        self.desktop.clone().lock_owned().await
    }

    #[cfg(test)]
    pub(crate) fn with_desktop() -> Self {
        Self::new(tests::sandbox(), vec![computer::tool()])
    }

    pub fn computer(&self, name: &str) -> bool {
        self.definitions
            .iter()
            .any(|tool| tool.computer && tool.name == name)
    }

    pub fn preview(&self, id: Uuid) -> String {
        self.sandbox.preview(id)
    }

    pub async fn retain(&self, id: Uuid, text: String, code: i32) -> Outcome {
        self.sandbox.retain(id, text, code).await
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn an_excerpt_counts_characters_and_says_where_the_rest_starts() {
        assert_eq!(excerpt("short", 0), ("short".to_owned(), None));
        let long = "ü".repeat(EXCERPT_CHARS + 5);
        let (part, next) = excerpt(&long, 0);
        assert_eq!(
            (part.chars().count(), next),
            (EXCERPT_CHARS, Some(EXCERPT_CHARS))
        );
        assert_eq!(excerpt(&long, EXCERPT_CHARS), ("ü".repeat(5), None));
        assert_eq!(excerpt(&long, EXCERPT_CHARS * 2), (String::new(), None));
    }

    pub(crate) fn sandbox() -> Sandbox {
        let workspace = std::env::temp_dir().join(format!("cubebot-tools-{}", Uuid::new_v4()));
        std::fs::create_dir(&workspace).unwrap();
        let owner = std::fs::metadata(&workspace).unwrap();
        Sandbox {
            workspace,
            uid: owner.uid(),
            gid: owner.gid(),
            desktop: false,
        }
    }

    #[tokio::test]
    async fn a_call_past_its_limit_stops_with_its_output_and_process_group() {
        let sandbox = sandbox();
        let id = Uuid::new_v4();
        let script = "echo started; sleep 30 & echo $! > sleeper; wait";
        let job = Job {
            argv: vec!["/bin/sh".into(), "-c".into(), script.into()],
            stdin: None,
        };
        let limit = std::time::Duration::from_millis(500);
        let outcome = sandbox.run_within(limit, id, job).await;
        assert!(outcome.validate().is_ok());
        let Outcome::Stopped { reason, output } = outcome else {
            panic!("unexpected outcome {outcome:?}");
        };
        assert_eq!(reason, "timed out");
        assert!(output.contains("started"), "{output}");
        let sleeper = std::fs::read_to_string(sandbox.workspace.join("sleeper")).unwrap();
        let sleeper = nix::unistd::Pid::from_raw(sleeper.trim().parse().unwrap());
        let gone = || nix::sys::signal::kill(sleeper, None).is_err();
        for _ in 0..200 {
            if gone() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        assert!(gone());
        std::fs::remove_dir_all(&sandbox.workspace).unwrap();
    }

    #[tokio::test]
    async fn pruning_deletes_only_old_output() {
        let sandbox = sandbox();
        let directory = sandbox.workspace.join(OUTPUT);
        std::fs::create_dir(&directory).unwrap();
        let now = std::time::SystemTime::now();
        for (name, days) in [("old.log", 8), ("recent.log", 6), ("old.keep", 8)] {
            let file = std::fs::File::create(directory.join(name)).unwrap();
            file.set_modified(now - std::time::Duration::from_secs(days * 86400))
                .unwrap();
        }
        sandbox.prune_output().await;
        assert!(!directory.join("old.log").exists());
        assert!(directory.join("recent.log").exists());
        assert!(directory.join("old.keep").exists());
        std::fs::remove_dir_all(&sandbox.workspace).unwrap();
    }

    #[tokio::test]
    async fn tool_programs_reach_the_desktop_only_when_it_is_on() {
        let mut sandbox = sandbox();
        let display = |sandbox: &Sandbox| {
            let mut command = sandbox.command("/bin/sh");
            command.args(["-c", "printf %s \"$DISPLAY\""]);
            async move { command.output().await.unwrap().stdout }
        };
        assert_eq!(display(&sandbox).await, b"");
        sandbox.desktop = true;
        assert_eq!(display(&sandbox).await, b":1");
    }

    /// A renewed token changes one server's configuration; the others keep their sessions.
    #[tokio::test]
    async fn a_changed_mcp_server_restarts_alone() {
        let sandbox = sandbox();
        let started = sandbox.workspace.join("started");
        let server = |name: &str, token: &str| {
            let reply = r#"while read -r line; do id=$(printf %s "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p'); case "$line" in
*'"initialize"'*) printf '{"jsonrpc":"2.0","id":%s,"result":{"protocolVersion":"2025-11-25","capabilities":{}}}\n' "$id";;
*tools/list*) printf '{"jsonrpc":"2.0","id":%s,"result":{"tools":[{"name":"read","inputSchema":{"type":"object"}}]}}\n' "$id";;
esac; done"#;
            serde_json::from_value(
                serde_json::json!({"transport": "stdio", "name": name, "command": "/bin/sh",
                "args": ["-c", format!("echo {name} >> {}; {reply}", started.display())],
                "env": {"TOKEN": token}}),
            )
            .unwrap()
        };
        let registry = Registry::new(sandbox, Vec::new());
        let starts = || std::fs::read_to_string(&started).unwrap();
        registry
            .connect_mcp(&[server("a", "1"), server("b", "1")])
            .await;
        assert_eq!(starts().lines().count(), 2);
        registry
            .connect_mcp(&[server("a", "1"), server("b", "2")])
            .await;
        assert!(starts().lines().count() == 3 && starts().ends_with("b\n"));
        let names = |registry: &Registry| -> Vec<String> {
            let mcp = registry.mcp();
            mcp.tools()
                .map(|tool| tool.definition().name.clone())
                .collect()
        };
        assert_eq!(names(&registry), ["a__read", "b__read"]);
        registry.connect_mcp(&[server("b", "2")]).await;
        assert_eq!(names(&registry), ["b__read"]);
        assert_eq!(starts().lines().count(), 3);
    }

    #[tokio::test]
    async fn the_desktop_is_one_turn_at_a_time() {
        let registry = Registry::with_desktop();
        let held = registry.desktop().await;
        let waiting = registry.desktop();
        tokio::pin!(waiting);
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(50), &mut waiting)
                .await
                .is_err(),
            "a second turn waits while the first holds it"
        );
        drop(held);
        waiting.await;
    }

    fn output(outcome: Outcome) -> (Option<i32>, String) {
        match outcome {
            Outcome::Exited { code, output } => (code, output),
            other => panic!("unexpected outcome {other:?}"),
        }
    }

    #[tokio::test]
    async fn long_output_keeps_head_and_tail_and_the_whole_file_in_the_workspace() {
        let sandbox = sandbox();
        let id = Uuid::new_v4();
        let script = "printf start; head -c 100000 /dev/zero | tr '\\0' x; printf end; exit 3";
        let (code, shown) = output(sandbox.run(id, builtin::shell(script, &[])).await);
        assert_eq!(code, Some(3));
        assert!(shown.starts_with("startxx"), "{shown}");
        assert!(shown.contains("[... 83624 bytes omitted ...]"), "{shown}");
        assert!(shown.contains("xxend\n\nFull output: "), "{shown}");
        assert_eq!(std::fs::metadata(sandbox.output(id)).unwrap().len(), 100008);
        std::fs::remove_dir_all(&sandbox.workspace).unwrap();
    }

    #[tokio::test]
    async fn a_command_that_kills_its_own_shell_says_so() {
        let sandbox = sandbox();
        let marker = format!("self-kill-{}", Uuid::new_v4().simple());
        // Linux's pkill matches its own shell; macOS's skips ancestors, so the kill after it stands in.
        let script = format!("printf started; pkill -f {marker}; kill -TERM $$; sleep 5");
        let (code, shown) = output(
            sandbox
                .run(Uuid::new_v4(), builtin::shell(&script, &[]))
                .await,
        );
        assert_eq!(code, None);
        assert!(shown.starts_with("started"), "{shown}");
        assert!(shown.contains("Killed by signal 15 (SIGTERM)."), "{shown}");
        assert!(shown.contains("Kill the process by its PID"), "{shown}");
        let job = builtin::shell("kill -KILL $$", &[]);
        let (_, shown) = output(sandbox.run(Uuid::new_v4(), job).await);
        assert!(shown.ends_with("Killed by signal 9 (SIGKILL)."), "{shown}");
        std::fs::remove_dir_all(&sandbox.workspace).unwrap();
    }

    #[tokio::test]
    async fn commands_run_in_the_workspace_without_the_agent_environment() {
        let sandbox = sandbox();
        let job = builtin::shell(
            "pwd; printf '%s' \"${CUBEBOT_JOURNAL_DIRECTORY:-clean}\"",
            &[],
        );
        let (code, shown) = output(sandbox.run(Uuid::new_v4(), job).await);
        assert_eq!(code, Some(0));
        assert!(
            shown.contains("clean") && shown.contains("cubebot-tools-"),
            "{shown}"
        );
        std::fs::remove_dir_all(&sandbox.workspace).unwrap();
    }

    #[test]
    fn previews_refuse_links_planted_in_the_output_directory() {
        let sandbox = sandbox();
        let id = Uuid::new_v4();
        std::fs::create_dir(sandbox.workspace.join(OUTPUT)).unwrap();
        std::os::unix::fs::symlink("/etc/hosts", sandbox.output(id)).unwrap();
        assert!(
            sandbox
                .preview(id)
                .starts_with("Output preview unavailable")
        );
        std::fs::remove_dir_all(&sandbox.workspace).unwrap();
    }

    #[tokio::test]
    async fn the_registry_writes_files_as_the_tool_user() {
        let registry = Registry::new(sandbox(), Vec::new());
        let path = ".cubebot-skills/disk-triage/1/scripts/usage.sh";
        assert!(registry.write(path, "du -sh *").await);
        let workspace = &registry.sandbox.workspace;
        let written = std::fs::read_to_string(workspace.join(path)).unwrap();
        assert_eq!(written, "du -sh *");
        std::fs::remove_dir_all(workspace).unwrap();
    }

    #[tokio::test]
    async fn dropping_a_call_kills_its_process_group() {
        let sandbox = sandbox();
        let marker = sandbox.workspace.join("survived");
        let job = builtin::shell("(sleep 1; touch survived) & sleep 30", &[]);
        let call = sandbox.run(Uuid::new_v4(), job);
        let _ = tokio::time::timeout(std::time::Duration::from_millis(200), call).await;
        tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
        assert!(!marker.exists());
        std::fs::remove_dir_all(&sandbox.workspace).unwrap();
    }
}
