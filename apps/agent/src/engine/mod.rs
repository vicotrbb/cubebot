mod attempts;
mod dream;
mod finish;
mod turn;
mod workspace;
use crate::{
    Caused,
    control::{Channel, Config, Error, MemoryClient, RuntimeClient},
};
use attempts::Store;
use cubebot_protocol::runtime::{Delivery, Report, TurnEvent};
use futures_util::{SinkExt, StreamExt};
use std::{
    collections::HashMap,
    os::unix::fs::MetadataExt,
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    signal::unix::{Signal, SignalKind},
    sync::{mpsc, watch},
    time::Instant,
};
use tokio_tungstenite::tungstenite::Message;
use uuid::Uuid;

pub async fn run() -> Result<(), Caused> {
    let config = Config::from_environment()
        .map_err(|error| Caused::new("invalid runtime configuration", error))?;
    let root =
        std::env::var_os("CUBEBOT_JOURNAL_DIRECTORY").ok_or("runtime storage not configured")?;
    let tools = crate::tools::Registry::load().await?.map(Arc::new);
    let git = match &tools {
        Some(tools) => shell_git(tools.sandbox().gid()).await,
        None => None,
    };
    let mut agent = Agent::open(Path::new(&root), tools)?;
    agent.git = git;
    let mut client = RuntimeClient::new(config)
        .map_err(|error| Caused::new("runtime transport unavailable", error))?;
    let mut terminate = tokio::signal::unix::signal(SignalKind::terminate())
        .map_err(|error| Caused::new("runtime signal handler unavailable", error))?;
    loop {
        tokio::select! {
            _ = shutdown(&mut terminate) => return Ok(()),
            next = agent.session(&mut client) => match next {
                Ok(Next::Exit) => return Ok(()),
                Ok(Next::Reconnect) => (),
                Err(error) => eprintln!("Runtime control waiting: {error}"),
            }
        }
        tokio::select! {
            _ = shutdown(&mut terminate) => return Ok(()),
            _ = tokio::time::sleep(Duration::from_secs(5)) => (),
        }
    }
}

async fn shell_git(gid: u32) -> Option<crate::git::Git> {
    let config = crate::git::CONFIG.into();
    crate::git::Git::start(config, Some(gid), crate::git::GITHUB)
        .await
        .inspect_err(|error| eprintln!("Shell git proxy unavailable: {error}"))
        .ok()
}

async fn shutdown(terminate: &mut Signal) {
    tokio::select! {
        _ = terminate.recv() => (),
        _ = tokio::signal::ctrl_c() => (),
    }
}

/// The switchboard closes a channel silent this long.
const SILENCE: Duration = Duration::from_secs(15);
const VITALS: Duration = Duration::from_secs(3);

enum Next {
    Exit,
    Reconnect,
}
struct Active {
    cancel: watch::Sender<bool>,
    task: tokio::task::JoinHandle<()>,
    steering: crate::collaboration::Steering,
    /// Steering already queued, so a redelivery after reconnect is not applied twice.
    steered: std::collections::HashSet<Uuid>,
}
struct Agent {
    store: Arc<Mutex<Store>>,
    outbox: Vec<turn::Event>,
    sender: mpsc::UnboundedSender<turn::Event>,
    events: mpsc::UnboundedReceiver<turn::Event>,
    bootstrapped: bool,
    tools: Option<Arc<crate::tools::Registry>>,
    memory: Option<MemoryClient>,
    active: HashMap<Uuid, Active>,
    drain: Option<Uuid>,
    dream_at: Option<Instant>,
    dreaming: Option<(watch::Sender<bool>, tokio::task::JoinHandle<()>)>,
    wallpaper: Option<tokio::task::JoinHandle<()>>,
    /// Any workspace a restore left for this agent is back.
    restored: bool,
    backup: Option<tokio::task::JoinHandle<()>>,
    vitals: crate::vitals::Sampler,
    sensor: crate::sensor::Sensor,
    workspace: std::path::PathBuf,
    git: Option<crate::git::Git>,
}

impl Agent {
    fn open(root: &Path, tools: Option<Arc<crate::tools::Registry>>) -> Result<Self, Caused> {
        let metadata = std::fs::symlink_metadata(root)
            .map_err(|error| Caused::new("private runtime storage unavailable", error))?;
        if !metadata.is_dir() || metadata.mode() & 0o077 != 0 {
            return Err("private runtime storage required".into());
        }
        let mut store = Store::open(&root.join("tools")).map_err(|error| {
            Caused::new("runtime journal unavailable; recovery required", error)
        })?;
        let outbox = store
            .pending()
            .map_err(|error| Caused::new("runtime journal unreadable; recovery required", error))?
            .into_iter()
            .map(|(entry, journal)| (entry, Some(journal)))
            .collect();
        let (sender, events) = mpsc::unbounded_channel();
        let workspace: std::path::PathBuf =
            std::env::var_os("CUBEBOT_WORKSPACE_DIRECTORY").map_or_else(|| "/".into(), Into::into);
        Ok(Self {
            store: Arc::new(Mutex::new(store)),
            outbox,
            sender,
            events,
            bootstrapped: false,
            tools,
            memory: None,
            active: HashMap::new(),
            drain: None,
            dream_at: None,
            dreaming: None,
            wallpaper: None,
            restored: false,
            backup: None,
            vitals: crate::vitals::Sampler::default(),
            sensor: crate::sensor::Sensor::new(&workspace),
            workspace,
            git: None,
        })
    }

    /// Once per process: the runtime session, then any workspace a restore left, before any work.
    async fn prepare(&mut self, client: &mut RuntimeClient) -> Result<(), Error> {
        if !self.bootstrapped {
            client.bootstrap().await?;
            self.bootstrapped = true;
            self.memory = client.memory();
            let sandbox = self.tools.as_ref().map(|tools| tools.sandbox().clone());
            let apps = crate::apps::Apps::new(self.memory.clone(), sandbox);
            tokio::spawn(crate::apps::run(Arc::new(apps), client.clone()));
        }
        if !self.restored
            && let Some(memory) = &self.memory
        {
            crate::workspace::restore(memory).await?;
            self.restored = true;
        }
        Ok(())
    }

    async fn session(&mut self, client: &mut RuntimeClient) -> Result<Next, Error> {
        self.prepare(client).await?;
        let mut channel = client.connect().await?;
        // Changes while disconnected are not delivered, so each connection starts with a fetch.
        self.redraw();
        for (entry, _) in &self.outbox {
            send(&mut channel, &report(entry)).await?;
        }
        self.idle(&mut channel).await?;
        let mut heard = Instant::now();
        let mut vitals = tokio::time::interval(VITALS);
        loop {
            let dream_at = self.dream_at;
            tokio::select! {
                message = channel.next() => {
                    heard = Instant::now();
                    let text = match message {
                        Some(Ok(Message::Text(text))) => text,
                        Some(Ok(Message::Ping(_) | Message::Pong(_))) => continue,
                        _ => return Ok(Next::Reconnect),
                    };
                    let delivery = serde_json::from_str(&text).map_err(Error::protocol)?;
                    self.wake(&delivery);
                    if let Some(next) = self.deliver(&mut channel, delivery).await? {
                        return Ok(next);
                    }
                }
                Some(event) = self.events.recv() => self.forward(&mut channel, event).await?,
                _ = until(dream_at) => self.dream(),
                _ = vitals.tick() => self.sample(&mut channel).await?,
                // The switchboard pings every few seconds, so silence means a dead connection.
                _ = tokio::time::sleep_until(heard + SILENCE) => return Ok(Next::Reconnect),
            }
        }
    }

    /// The sandbox's vitals and its sensor's report, which doubles as the sensor's heartbeat.
    async fn sample(&mut self, channel: &mut Channel) -> Result<(), Error> {
        let sample = self.vitals.sample(&self.workspace);
        send(channel, &Report::Vitals(sample)).await?;
        let sightings = self.sensor.sample();
        send(channel, &Report::Sightings { sightings }).await
    }

    /// A wallpaper change or a backup is not work, so it neither disarms the idle timer nor makes a dream yield.
    fn wake(&mut self, delivery: &Delivery) {
        if matches!(
            delivery,
            Delivery::WallpaperChanged | Delivery::Backup { .. }
        ) {
            return;
        }
        self.dream_at = None;
        if let Some((stop, _)) = &self.dreaming {
            let _ = stop.send(true);
        }
    }

    fn dream(&mut self) {
        self.dream_at = None;
        let dreaming = self
            .dreaming
            .as_ref()
            .is_some_and(|(_, task)| !task.is_finished());
        let Some(client) = self.memory.clone() else {
            return;
        };
        if dreaming || !self.active.is_empty() || self.drain.is_some() || !self.outbox.is_empty() {
            return;
        }
        let (stop, stopped) = watch::channel(false);
        let task = tokio::spawn(dream::run(client, Uuid::new_v4(), stopped));
        self.dreaming = Some((stop, task));
    }

    async fn forward(&mut self, channel: &mut Channel, event: turn::Event) -> Result<(), Error> {
        let finished = matches!(
            event.0.event,
            TurnEvent::Done { .. } | TurnEvent::Error { .. }
        );
        let message = report(&event.0);
        let turn = event.0.turn;
        self.outbox.push(event);
        // Before sending, so a failed send still leaves the lane idle for the next connection.
        if finished {
            self.active.remove(&turn);
        }
        send(channel, &message).await?;
        if finished {
            self.idle(channel).await?;
        }
        Ok(())
    }

    async fn idle(&mut self, channel: &mut Channel) -> Result<(), Error> {
        // A turn that ended without a final event, such as one that panicked, holds no lane; with events queued it may yet report its end.
        if self.events.is_empty() {
            self.active.retain(|_, active| !active.task.is_finished());
        }
        if !self.active.is_empty() {
            return Ok(());
        }
        let report = match self.drain {
            Some(request_id) => Report::Drained { request_id },
            None => Report::Pull,
        };
        send(channel, &report).await
    }

    async fn deliver(
        &mut self,
        channel: &mut Channel,
        delivery: Delivery,
    ) -> Result<Option<Next>, Error> {
        match delivery {
            Delivery::Turn(work) => {
                if self.active.contains_key(&work.turn) || self.drain.is_some() {
                    return Err(Error::Protocol(None));
                }
                self.start(*work);
            }
            Delivery::Ack { turn, sequence } => self.acknowledge(turn, sequence)?,
            Delivery::Cancel { turn } => {
                if let Some(active) = self.active.get(&turn) {
                    let _ = active.cancel.send(true);
                }
            }
            Delivery::Steer { turn, id, message } => self.steer(turn, id, message),
            Delivery::Drain { request_id } => {
                self.drain = Some(request_id);
                self.idle(channel).await?;
            }
            Delivery::Idle { .. } | Delivery::WallpaperChanged | Delivery::Backup { .. } => {
                self.signal(delivery);
            }
            Delivery::Revoked => {
                // Unreported effects stay uncertain in the ledger; stopping the sandbox ends them.
                for active in self.active.values() {
                    active.task.abort();
                }
                return Ok(Some(Next::Exit));
            }
        }
        Ok(None)
    }

    /// Deliveries that are not work.
    fn signal(&mut self, delivery: Delivery) {
        match delivery {
            Delivery::Idle {
                dream_after_seconds,
            } => self.rest(dream_after_seconds),
            Delivery::WallpaperChanged => self.redraw(),
            Delivery::Backup { backup } => self.back_up(backup),
            _ => {}
        }
    }

    fn rest(&mut self, dream_after_seconds: u64) {
        if self.active.is_empty() {
            let delay = Duration::from_secs(dream_after_seconds);
            self.dream_at = Some(Instant::now() + delay);
        }
    }

    /// One backup at a time; it runs beside any work, never in its way.
    fn back_up(&mut self, backup: String) {
        let running = self.backup.as_ref().is_some_and(|task| !task.is_finished());
        if let (false, Some(client)) = (running, self.memory.clone()) {
            self.backup = Some(tokio::spawn(crate::workspace::back_up(client, backup)));
        }
    }

    fn redraw(&mut self) {
        let (Some(client), Some(tools)) = (self.memory.clone(), self.tools.clone()) else {
            return;
        };
        if let Some(previous) = self.wallpaper.take() {
            previous.abort();
        }
        self.wallpaper = Some(tokio::spawn(async move {
            match client.wallpaper().await {
                Ok(image) => {
                    if !tools.wallpaper(image).await {
                        eprintln!("Wallpaper not drawn");
                    }
                }
                Err(error) => eprintln!("Wallpaper unavailable: {error}"),
            }
        }));
    }

    fn start(&mut self, work: cubebot_protocol::runtime::Turn) {
        let (cancel, cancelled) = watch::channel(false);
        let turn = work.turn;
        let steering = crate::collaboration::Steering::default();
        // A talk-only turn carries no connections, which says nothing about the agent's grants.
        if let Some(git) = self.git.as_ref().filter(|_| !work.talk_only) {
            let connections =
                crate::connections::Connections::new(self.memory.clone(), &work.connections);
            git.turn(connections, work.committer.as_ref());
        }
        let knowledge = (
            crate::memory::Memories::new(self.memory.clone()),
            crate::skills::Skills::new(self.memory.clone(), turn),
            crate::collaboration::Collaboration::new(self.memory.clone(), turn, steering.clone()),
            crate::connections::Connections::new(self.memory.clone(), &work.connections)
                .for_turn(turn),
        );
        let task = tokio::spawn(turn::run(
            work,
            self.sender.clone(),
            self.store.clone(),
            self.tools.clone(),
            knowledge,
            cancelled,
        ));
        self.active.insert(
            turn,
            Active {
                cancel,
                task,
                steering,
                steered: Default::default(),
            },
        );
    }

    fn steer(&mut self, turn: Uuid, id: Uuid, message: String) {
        if let Some(active) = self.active.get_mut(&turn)
            && active.steered.insert(id)
        {
            active.steering.lock().unwrap().push((id, message));
        }
    }

    fn acknowledge(&mut self, turn: Uuid, sequence: u64) -> Result<(), Error> {
        let Some(index) = self
            .outbox
            .iter()
            .position(|(entry, _)| entry.turn == turn && entry.sequence == sequence)
        else {
            return Ok(());
        };
        if let (_, Some(journal)) = self.outbox.remove(index) {
            self.store
                .lock()
                .map_err(|_| Error::Journal(None))?
                .acknowledge(journal)
                .map_err(Error::journal)?;
        }
        Ok(())
    }
}

async fn until(at: Option<Instant>) {
    match at {
        Some(at) => tokio::time::sleep_until(at).await,
        None => std::future::pending().await,
    }
}

fn report(entry: &attempts::Entry) -> Report {
    Report::Event {
        turn: entry.turn,
        sequence: entry.sequence,
        event: entry.event.clone(),
    }
}
async fn send(channel: &mut Channel, report: &Report) -> Result<(), Error> {
    let text = serde_json::to_string(report).map_err(Error::protocol)?;
    channel
        .send(Message::Text(text.into()))
        .await
        .map_err(Error::unavailable)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::DirBuilderExt;

    async fn closed() -> Channel {
        use axum::{Router, extract::WebSocketUpgrade, routing::get};
        let upgrade = |upgrade: WebSocketUpgrade| async move {
            upgrade.on_upgrade(|mut socket| async move {
                let _ = socket.send(axum::extract::ws::Message::Close(None)).await;
                while socket.recv().await.is_some() {}
            })
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}/", listener.local_addr().unwrap());
        tokio::spawn(async move {
            axum::serve(listener, Router::new().route("/", get(upgrade)))
                .await
                .unwrap()
        });
        let (mut channel, _) = tokio_tungstenite::connect_async(url).await.unwrap();
        while channel.next().await.is_some_and(|message| message.is_ok()) {}
        channel
    }

    fn active(task: tokio::task::JoinHandle<()>) -> Active {
        Active {
            cancel: watch::channel(false).0,
            task,
            steering: Default::default(),
            steered: Default::default(),
        }
    }

    #[tokio::test]
    async fn a_finished_turn_frees_its_lane_even_when_its_report_is_not_sent() {
        let root = std::env::temp_dir().join(format!("cubebot-engine-{}", Uuid::new_v4()));
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&root)
            .unwrap();
        let mut agent = Agent::open(&root, None).unwrap();
        let mut channel = closed().await;
        let turn = Uuid::new_v4();
        agent
            .active
            .insert(turn, active(tokio::spawn(std::future::pending())));
        let done = attempts::Entry {
            turn,
            sequence: 1,
            event: TurnEvent::Done {
                response: "ok".into(),
                memories: Vec::new(),
            },
        };
        assert!(agent.forward(&mut channel, (done, None)).await.is_err());
        assert!(agent.active.is_empty());
        let ended = tokio::spawn(async {});
        while !ended.is_finished() {
            tokio::task::yield_now().await;
        }
        agent.active.insert(Uuid::new_v4(), active(ended));
        assert!(agent.idle(&mut channel).await.is_err());
        assert!(agent.active.is_empty());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
