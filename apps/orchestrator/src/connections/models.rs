use super::{Connections, For, administrator, provider_key_valid};
use crate::identity::{Actor, IdentityError};
use cubebot_protocol::runtime::ProviderKind;
use cubebot_providers::{Dispatch, Provider, dispatch};
use serde::{Deserialize, Serialize};

#[derive(Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ListModels {
    pub provider: ProviderKind,
    /// The key to list with; without one, the saved key when it belongs to `provider`, or for a
    /// subscription, the caller's own signed-in plan.
    #[serde(default)]
    pub api_key: Option<String>,
}

#[derive(Serialize, utoipa::ToSchema)]
pub struct ModelChoice {
    pub id: String,
    /// Reported by the provider; OpenAI reports none.
    pub context_window: Option<u64>,
    /// Whether it can call tools; a model that cannot only talks.
    pub tools: bool,
}

impl From<cubebot_providers::Model> for ModelChoice {
    fn from(model: cubebot_providers::Model) -> Self {
        Self {
            id: model.id,
            context_window: model.context_window,
            tools: model.tools,
        }
    }
}

pub enum ModelsError {
    Identity(IdentityError),
    Provider(cubebot_providers::Error),
}

impl From<IdentityError> for ModelsError {
    fn from(error: IdentityError) -> Self {
        Self::Identity(error)
    }
}

pub(super) async fn listed(
    provider: ProviderKind,
    key: &str,
) -> Result<Vec<cubebot_providers::Model>, cubebot_providers::Error> {
    dispatch(provider, None, Listed(key)).await
}

struct Listed<'a>(&'a str);

impl Dispatch for Listed<'_> {
    type Output = Result<Vec<cubebot_providers::Model>, cubebot_providers::Error>;
    async fn with<P: Provider>(
        self,
        provider: Result<P, cubebot_providers::Error>,
    ) -> Self::Output {
        provider?.models(self.0).await
    }
}

impl Connections {
    #[tracing::instrument(skip_all, fields(actor = %actor.id))]
    pub async fn models(
        &self,
        actor: &Actor,
        input: &ListModels,
    ) -> Result<Vec<ModelChoice>, ModelsError> {
        let key = self.listing_key(actor, input).await?;
        let models = listed(input.provider, &key)
            .await
            .map_err(ModelsError::Provider)?;
        Ok(models.into_iter().map(ModelChoice::from).collect())
    }

    async fn listing_key(
        &self,
        actor: &Actor,
        input: &ListModels,
    ) -> Result<String, IdentityError> {
        let mut tx = self.pool.begin().await?;
        administrator(&mut tx, actor).await?;
        if input.provider.subscription() {
            if input.api_key.is_some() {
                return Err(IdentityError::InvalidInput);
            }
            self.refresh_due(input.provider).await?;
            let (token, _) = self
                .subscription_token(&mut tx, input.provider, For::Person(actor.id))
                .await
                .map_err(|_| IdentityError::NotFound)?;
            tx.commit().await?;
            return Ok(token);
        }
        if let Some(key) = &input.api_key {
            return if provider_key_valid(input.provider, key) {
                Ok(key.clone())
            } else {
                Err(IdentityError::InvalidInput)
            };
        }
        let saved = self
            .saved_key(&mut tx, input.provider)
            .await
            .map_err(|error| match error {
                IdentityError::InvalidInput => IdentityError::NotFound,
                error => error,
            })?;
        tx.commit().await?;
        Ok(saved)
    }
}
