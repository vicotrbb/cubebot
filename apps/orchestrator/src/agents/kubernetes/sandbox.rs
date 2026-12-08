use super::{Error, Phase, ReconcileResult, Reconciler, ResourceKind};
use crate::agents::{
    AgentId,
    sandbox::{ExecChannel, Sandbox},
};

impl Sandbox for Reconciler {
    #[tracing::instrument(skip_all, fields(agent = %agent.0))]
    async fn create(&self, agent: AgentId) -> Result<(), Error> {
        let (revision, _, _) = self.intent(agent).await?;
        match self.prepare_workspace(agent, revision).await? {
            Ok(_) => Ok(()),
            Err(_) => Err(Error::Conflict),
        }
    }
    #[tracing::instrument(skip_all, fields(agent = %agent.0))]
    async fn start(&self, agent: AgentId) -> Result<(), Error> {
        // Boxed, as is `stop`: inline, the server future's layout overflows the depth limit.
        settled(Box::pin(self.launch(agent)).await?)
    }
    #[tracing::instrument(skip_all, fields(agent = %agent.0))]
    async fn stop(&self, agent: AgentId) -> Result<(), Error> {
        settled(Box::pin(self.halt(agent)).await?)
    }
    #[tracing::instrument(skip_all, fields(agent = %agent.0))]
    async fn exec_channel(&self, agent: AgentId, command: &[&str]) -> Result<ExecChannel, Error> {
        let name = self
            .current_name(agent, ResourceKind::Pod)
            .await?
            .ok_or(Error::Conflict)?;
        self.api.exec(&name, command).await
    }
}

fn settled(result: ReconcileResult) -> Result<(), Error> {
    match result {
        ReconcileResult::Uncertain { .. } => Err(Error::Conflict),
        _ => Ok(()),
    }
}

impl Reconciler {
    pub(super) async fn launch(&self, agent: AgentId) -> Result<ReconcileResult, Error> {
        let (revision, generation, _) = self.intent(agent).await?;
        let verified = match self.settle(agent, generation, true).await? {
            Ok(verified) => verified,
            Err(outcome) => return Ok(outcome),
        };
        let workspace = self
            .registry
            .current(agent, ResourceKind::Workspace)
            .await?
            .filter(|workspace| workspace.phase == Phase::Bound)
            .ok_or(Error::Conflict)?;
        self.provision(agent, revision, &workspace, verified).await
    }
    pub(super) async fn halt(&self, agent: AgentId) -> Result<ReconcileResult, Error> {
        let (_, generation, _) = self.intent(agent).await?;
        Ok(match self.settle(agent, generation, false).await? {
            Ok(_) => ReconcileResult::Idle,
            Err(outcome) => outcome,
        })
    }
    async fn current_name(
        &self,
        agent: AgentId,
        kind: ResourceKind,
    ) -> Result<Option<String>, Error> {
        Ok(self
            .registry
            .current(agent, kind)
            .await?
            .and_then(|attempt| attempt.object.metadata().name.clone()))
    }
}
