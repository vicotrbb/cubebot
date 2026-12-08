//! Agents never see audio; a finished sentence becomes an ordinary chat turn.
mod embedded;
mod external;
mod models;
mod pipeline;
mod session;
pub(crate) mod settings;

pub use embedded::{Kokoro, Piper, Silero, Whisper, Zipformer, kokoro, piper, recognizer, whisper};
pub use models::{Asset, KOKORO, LESSAC, Models, RYAN, SILERO, WHISPER, ZIPFORMER};
pub use pipeline::{Activity, Heard, Listener, Sentences, Vad};
pub(crate) use pipeline::{listen, samples};
pub use session::Session;
pub use settings::{AgentSpeech, Route, SaveSpeech, SpeechSettings};

use crate::connections::Connections;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

pub const SAMPLE_RATE: u32 = 16_000;

fn http() -> reqwest::Client {
    reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(10))
        .read_timeout(std::time::Duration::from_secs(60))
        .build()
        .unwrap_or_default()
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type, utoipa::ToSchema,
)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
pub enum Provider {
    Embedded,
    Openai,
    Elevenlabs,
}

impl Provider {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Embedded => "embedded",
            Self::Openai => "openai",
            Self::Elevenlabs => "elevenlabs",
        }
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type, utoipa::ToSchema,
)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
pub enum Voice {
    Male,
    Female,
}

impl Voice {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Male => "male",
            Self::Female => "female",
        }
    }
}

/// The language people speak; only the embedded engines need to know it.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, sqlx::Type, utoipa::ToSchema,
)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
pub enum Language {
    #[default]
    English,
    Portuguese,
}

impl Language {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::English => "english",
            Self::Portuguese => "portuguese",
        }
    }
}

pub struct Audio {
    pub rate: u32,
    pub pcm: Vec<u8>,
}

pub trait Stt: Send {
    fn accept(&mut self, samples: &[f32]) -> Result<Option<String>, SpeechError>;
    fn finish(&mut self) -> Result<String, SpeechError>;
}

pub trait Tts: Send {
    fn speak(&self, text: &str, sink: &mut dyn FnMut(Audio) -> bool) -> Result<(), SpeechError>;
}

#[derive(Debug)]
pub enum SpeechError {
    NoDirectory,
    Io(std::io::Error),
    Http(reqwest::Error),
    /// A provider refused the request: its status and its own explanation, with the key removed.
    Refused(u16, Option<String>),
    Checksum(&'static str),
    Model(&'static str),
    NoKey(Provider),
}

impl std::fmt::Display for SpeechError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoDirectory => {
                formatter.write_str("this installation has no data directory for speech models")
            }
            Self::Io(_) => formatter.write_str("the speech models could not be stored"),
            Self::Http(_) => formatter.write_str("the speech provider could not be reached"),
            Self::Refused(status, None) => {
                write!(
                    formatter,
                    "the speech provider refused the request ({status})"
                )
            }
            Self::Refused(status, Some(reason)) => {
                write!(
                    formatter,
                    "the speech provider refused the request ({status}): {reason}"
                )
            }
            Self::Checksum(name) => {
                write!(
                    formatter,
                    "the download of {name} failed its integrity check"
                )
            }
            Self::Model(name) => write!(formatter, "the speech model {name} could not be loaded"),
            Self::NoKey(provider) => {
                write!(formatter, "no usable key for {} speech", provider.as_str())
            }
        }
    }
}

impl std::error::Error for SpeechError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Http(error) => Some(error),
            _ => None,
        }
    }
}

impl From<std::io::Error> for SpeechError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<reqwest::Error> for SpeechError {
    fn from(error: reqwest::Error) -> Self {
        Self::Http(error)
    }
}

pub struct Engines {
    pub vad: Box<dyn Vad>,
    pub stt: Box<dyn Stt>,
    pub tts: Box<dyn Tts>,
}

pub type StandIn = Arc<dyn Fn() -> Engines + Send + Sync>;

pub(crate) type Hearing = (Box<dyn Vad>, Box<dyn Stt>);

#[derive(Clone)]
pub struct Speech {
    models: Option<Arc<Models>>,
    loaded: Arc<embedded::Loaded>,
    connections: Option<Connections>,
    stand_in: Option<StandIn>,
    endpoints: external::Endpoints,
}

impl Speech {
    pub fn environment(connections: Option<Connections>) -> Self {
        let models = std::env::var_os("CUBEBOT_STORAGE_DIRECTORY").map(|root| {
            Arc::new(Models::new(
                std::path::Path::new(&root).join("speech-models"),
            ))
        });
        Self {
            models,
            loaded: Arc::default(),
            connections,
            stand_in: None,
            endpoints: external::Endpoints::default(),
        }
    }

    /// Calls run on `stand_in` instead of real providers. Proves nothing about speech.
    pub fn stand_in(stand_in: StandIn) -> Self {
        Self {
            models: None,
            loaded: Arc::default(),
            connections: None,
            stand_in: Some(stand_in),
            endpoints: external::Endpoints::default(),
        }
    }

    #[tracing::instrument(skip_all, fields(agent = %agent.0))]
    pub(crate) async fn engines(
        &self,
        agent: crate::agents::AgentId,
        route: Route,
        progress: &(dyn Fn(&'static str, u64, u64) + Sync),
    ) -> Result<Engines, SpeechError> {
        if let Some(stand_in) = &self.stand_in {
            return Ok(stand_in());
        }
        let vad = self.silero(progress).await?;
        let stt = self.stt(agent, route.stt, route.language, progress).await?;
        let tts = self.tts(agent, route, progress).await?;
        Ok(Engines { vad, stt, tts })
    }

    #[tracing::instrument(skip_all, fields(provider = provider.as_str()))]
    pub(crate) async fn hearing(
        &self,
        agents: &[crate::agents::AgentId],
        provider: Provider,
        language: Language,
        progress: &(dyn Fn(&'static str, u64, u64) + Sync),
    ) -> Result<Hearing, SpeechError> {
        if let Some(stand_in) = &self.stand_in {
            let engines = stand_in();
            return Ok((engines.vad, engines.stt));
        }
        let vad = self.silero(progress).await?;
        for agent in agents {
            match self.stt(*agent, provider, language, progress).await {
                Ok(stt) => return Ok((vad, stt)),
                Err(SpeechError::NoKey(_)) => {}
                Err(error) => return Err(error),
            }
        }
        Ok((vad, self.listening(language, progress).await?))
    }

    #[tracing::instrument(skip_all, fields(agent = %agent.0))]
    pub(crate) async fn voice(
        &self,
        agent: crate::agents::AgentId,
        route: Route,
        progress: &(dyn Fn(&'static str, u64, u64) + Sync),
    ) -> Result<Box<dyn Tts>, SpeechError> {
        match &self.stand_in {
            Some(stand_in) => Ok(stand_in().tts),
            None => self.tts(agent, route, progress).await,
        }
    }

    async fn stt(
        &self,
        agent: crate::agents::AgentId,
        provider: Provider,
        language: Language,
        progress: &(dyn Fn(&'static str, u64, u64) + Sync),
    ) -> Result<Box<dyn Stt>, SpeechError> {
        Ok(match provider {
            Provider::Embedded => self.listening(language, progress).await?,
            provider => Box::new(
                self.endpoints
                    .listener(provider, self.key(agent, provider).await?),
            ),
        })
    }

    async fn tts(
        &self,
        agent: crate::agents::AgentId,
        route: Route,
        progress: &(dyn Fn(&'static str, u64, u64) + Sync),
    ) -> Result<Box<dyn Tts>, SpeechError> {
        Ok(match route.tts {
            Provider::Embedded => self.speaking(route.language, route.voice, progress).await?,
            provider => Box::new(self.endpoints.speaker(
                provider,
                self.key(agent, provider).await?,
                route.voice,
            )),
        })
    }

    fn models(&self) -> Result<&Models, SpeechError> {
        self.models.as_deref().ok_or(SpeechError::NoDirectory)
    }

    async fn key(
        &self,
        agent: crate::agents::AgentId,
        provider: Provider,
    ) -> Result<String, SpeechError> {
        let connections = self
            .connections
            .as_ref()
            .ok_or(SpeechError::NoKey(provider))?;
        connections
            .speech_key(agent, provider)
            .await
            .map_err(|error| {
                tracing::warn!(
                    ?error,
                    provider = provider.as_str(),
                    "speech key unavailable"
                );
                SpeechError::NoKey(provider)
            })
    }
}
