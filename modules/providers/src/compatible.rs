//! Any server that speaks OpenAI's chat completions: Ollama, vLLM, LM Studio, llama.cpp, LiteLLM.
//! The address travels inside the sealed credential, `{"url":"…","key":"…"}`, so every place that
//! already stores, rotates and forgets a provider key carries it unchanged.
use crate::{
    Capabilities, Error, Event, Limits, Model, Provider, Request,
    completions::{self, Completions},
};
use futures_util::Stream;
use reqwest::{Client, RequestBuilder, Url};
use serde_json::{Value, json};

pub struct Compatible {
    http: Client,
}

/// Where the server answers and the key it wants, if any.
pub struct Endpoint {
    base: Url,
    key: Option<String>,
}

impl Endpoint {
    /// An http(s) address without credentials, query or fragment. A bare host gets `/v1/`, where
    /// every one of these servers mounts the API.
    pub fn parse(credential: &str) -> Result<Self, Error> {
        let invalid = || Error::Configuration(None);
        let credential: Value = serde_json::from_str(credential).map_err(|_| invalid())?;
        let fields = credential.as_object().ok_or_else(invalid)?;
        if fields.keys().any(|field| field != "url" && field != "key") {
            return Err(invalid());
        }
        let url = fields
            .get("url")
            .and_then(Value::as_str)
            .ok_or_else(invalid)?;
        let base = base(url).ok_or_else(invalid)?;
        let key = key(fields.get("key")).ok_or_else(invalid)?;
        Ok(Self { base, key })
    }

    fn url(&self, path: &str) -> Result<Url, Error> {
        self.base
            .join(path)
            .map_err(|error| Error::Configuration(Some(error.into())))
    }

    fn authorized(&self, request: RequestBuilder) -> RequestBuilder {
        match &self.key {
            Some(key) => request.bearer_auth(key),
            None => request,
        }
    }
}

/// A plain http(s) address, ending in `/` so paths join under it.
fn base(url: &str) -> Option<Url> {
    let mut base = Url::parse(url.trim()).ok()?;
    let plain = matches!(base.scheme(), "http" | "https")
        && base.host_str().is_some()
        && base.username().is_empty()
        && base.password().is_none()
        && base.query().is_none()
        && base.fragment().is_none();
    if !plain {
        return None;
    }
    if base.path() == "/" {
        base.set_path("/v1/");
    } else if !base.path().ends_with('/') {
        let path = format!("{}/", base.path());
        base.set_path(&path);
    }
    Some(base)
}

/// No key, or one that fits in a header; a blank key is no key.
fn key(value: Option<&Value>) -> Option<Option<String>> {
    match value {
        None | Some(Value::Null) => Some(None),
        Some(Value::String(key)) => {
            let key = key.trim();
            key.bytes()
                .all(|byte| byte.is_ascii_graphic())
                .then(|| Some(key.to_owned()).filter(|key| !key.is_empty()))
        }
        Some(_) => None,
    }
}

impl Compatible {
    pub fn new() -> Result<Self, Error> {
        Ok(Self {
            http: crate::client()?,
        })
    }

    /// The address is the person's own, so a controlled origin changes nothing.
    pub fn for_loopback_tests(_origin: &str) -> Result<Self, Error> {
        Self::new()
    }
}

impl Provider for Compatible {
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            tool_calls: true,
            model_limits: false,
            deferred_tools: false,
        }
    }

    async fn limits(&self, _model: &str, _key: &str) -> Result<Limits, Error> {
        Ok(Limits::default())
    }

    #[tracing::instrument(
        name = "provider_request",
        skip_all,
        fields(provider = "openai_compatible")
    )]
    async fn models(&self, key: &str) -> Result<Vec<Model>, Error> {
        let endpoint = Endpoint::parse(key)?;
        let request = endpoint.authorized(self.http.get(endpoint.url("models")?));
        let mut body = crate::json(crate::send(request).await?).await?;
        // Ollama with nothing pulled answers `"data": null`.
        if body["data"].is_null() {
            body["data"] = json!([]);
        }
        // vLLM reports `max_model_len`; Ollama and LM Studio report no window at all.
        crate::models(&body, |entry| {
            entry["context_length"]
                .as_u64()
                .or_else(|| entry["max_model_len"].as_u64())
        })
    }

    fn stream<'a>(
        &'a self,
        request: &'a Request<'a>,
    ) -> impl Stream<Item = Result<Event, Error>> + Send + 'a {
        crate::events::<Completions>("openai_compatible", request.model, async move {
            let endpoint = Endpoint::parse(request.key)?;
            let mut body = completions::body(request, completions::function);
            body["stream_options"] = json!({"include_usage":true});
            let builder = self.http.post(endpoint.url("chat/completions")?);
            crate::send(endpoint.authorized(builder).json(&body)).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base(credential: &str) -> Option<String> {
        Endpoint::parse(credential)
            .ok()
            .map(|endpoint| endpoint.base.to_string())
    }

    #[test]
    fn a_bare_host_gets_the_v1_path_and_a_path_keeps_its_own() {
        assert_eq!(
            base(r#"{"url":"http://192.168.1.20:11434"}"#).as_deref(),
            Some("http://192.168.1.20:11434/v1/")
        );
        assert_eq!(
            base(r#"{"url":"https://llm.home.lan/openai/v1","key":"sk-1"}"#).as_deref(),
            Some("https://llm.home.lan/openai/v1/")
        );
    }

    #[test]
    fn only_plain_web_addresses_are_endpoints() {
        for credential in [
            r#"{"url":"file:///etc/passwd"}"#,
            r#"{"url":"http://user:pass@ollama:11434"}"#,
            r#"{"url":"http://ollama:11434/v1?x=1"}"#,
            r#"{"url":"ollama:11434"}"#,
            r#"{"url":"http://ollama:11434","key":"a\nb"}"#,
            r#"{"url":"http://ollama:11434","model":"x"}"#,
            "sk-just-a-key",
        ] {
            assert!(base(credential).is_none(), "{credential}");
        }
    }

    #[test]
    fn a_blank_key_sends_no_authorization() {
        let endpoint = Endpoint::parse(r#"{"url":"http://ollama:11434","key":" "}"#).unwrap();
        assert!(endpoint.key.is_none());
    }
}
