use crate::{
    Capabilities, Decoder, Error, Event, Limits, Message, Model, Provider, Request, Usage, call,
    reply,
};
use futures_util::Stream;
use reqwest::{Client, RequestBuilder, Url};
use serde_json::{Value, json};
use std::collections::VecDeque;

const VERSION: &str = "2026-10-21";
const THINKING_BINDING: &str = "thinking-binding-controls-2026-08-01";

const PRICES: crate::prices::Columns = crate::prices::Columns {
    input: &["Base input tokens"],
    cached: &["Cache hits and refreshes"],
    output: &["Output tokens"],
};

/// `Claude Opus 5.5` as the API's `claude-opus-5.5`; dots and dates are matched up when stored.
fn model_id(name: &str) -> String {
    name.to_lowercase().replace(' ', "-")
}

pub struct Anthropic {
    http: Client,
    pub(crate) base: Url,
    pricing: Url,
    dialect: Dialect,
}

/// How an Anthropic-compatible endpoint differs from Anthropic's own.
#[derive(Clone, Copy)]
pub(crate) struct Dialect {
    pub provider: &'static str,
    /// Anthropic's own extensions: the computer toolset, strict tools, the cache breakpoint,
    /// `tool_choice: none` and limits read from the Models API.
    pub native: bool,
    /// The context window and output limit of a non-native endpoint, which reports neither.
    pub limits: (u64, u64),
    pub prices: fn(&str) -> Result<Vec<crate::Price>, Error>,
}

const API: Dialect = Dialect {
    provider: "anthropic",
    native: true,
    limits: (0, 0),
    prices: |page| crate::prices::from_markdown(page, "## Model pricing", &PRICES, model_id),
};

impl Anthropic {
    pub fn new() -> Result<Self, Error> {
        let parse = |url| Url::parse(url).map_err(|error| Error::Configuration(Some(error.into())));
        Self::base(
            parse("https://api.anthropic.com/v1/")?,
            parse("https://platform.claude.com/docs/en/about-claude/pricing.md")?,
        )
    }

    pub fn for_loopback_tests(origin: &str) -> Result<Self, Error> {
        let base = crate::loopback(origin)?;
        let pricing = base
            .join("pricing.md")
            .map_err(|error| Error::Configuration(Some(error.into())))?;
        Self::base(base, pricing)
    }

    pub(crate) fn base(base: Url, pricing: Url) -> Result<Self, Error> {
        Ok(Self {
            http: crate::client()?,
            base,
            pricing,
            dialect: API,
        })
    }

    pub(crate) fn with(self, dialect: Dialect) -> Self {
        Self { dialect, ..self }
    }

    #[tracing::instrument(name = "provider_request", skip_all, fields(provider = self.dialect.provider))]
    pub async fn prices(&self) -> Result<Vec<crate::Price>, Error> {
        let page = crate::prices::page(&self.http, self.pricing.clone()).await?;
        (self.dialect.prices)(&page)
    }

    fn authorized(&self, request: RequestBuilder, key: &str) -> RequestBuilder {
        request
            .header("x-api-key", key)
            .header("anthropic-version", VERSION)
    }
}

impl Provider for Anthropic {
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            tool_calls: true,
            model_limits: true,
            deferred_tools: self.dialect.native,
        }
    }

    #[tracing::instrument(name = "provider_request", skip_all, fields(provider = self.dialect.provider, model = model))]
    async fn limits(&self, model: &str, key: &str) -> Result<Limits, Error> {
        if !self.dialect.native {
            let (window, output) = self.dialect.limits;
            return Ok(Limits {
                context_window: Some(window),
                max_output_tokens: Some(output),
            });
        }
        let mut url = self
            .base
            .join("models/")
            .map_err(|error| Error::Configuration(Some(error.into())))?;
        // A pushed segment is percent-encoded, so a model ID cannot change the path.
        url.path_segments_mut()
            .map_err(|()| Error::Configuration(None))?
            .pop_if_empty()
            .push(model);
        let response = crate::send(self.authorized(self.http.get(url), key)).await?;
        let model = crate::json(response).await?;
        Ok(Limits {
            context_window: model["max_input_tokens"].as_u64(),
            max_output_tokens: model["max_tokens"].as_u64(),
        })
    }

    #[tracing::instrument(name = "provider_request", skip_all, fields(provider = self.dialect.provider))]
    async fn models(&self, key: &str) -> Result<Vec<Model>, Error> {
        let mut url = self
            .base
            .join("models")
            .map_err(|error| Error::Configuration(Some(error.into())))?;
        url.query_pairs_mut().append_pair("limit", "1000");
        let response = crate::send(self.authorized(self.http.get(url), key)).await?;
        let body = crate::json(response).await?;
        let fixed = (!self.dialect.native).then_some(self.dialect.limits.0);
        crate::models(&body, |entry| entry["max_input_tokens"].as_u64().or(fixed))
    }

    fn stream<'a>(
        &'a self,
        request: &'a Request<'a>,
    ) -> impl Stream<Item = Result<Event, Error>> + Send + 'a {
        crate::events::<Messages>(self.dialect.provider, request.model, async move {
            let url = self
                .base
                .join("messages")
                .map_err(|error| Error::Configuration(Some(error.into())))?;
            let body = body(request, self.dialect.native)?;
            let mut post = self.authorized(self.http.post(url), request.key);
            if body.get("thinking").is_some() {
                post = post.header("anthropic-beta", THINKING_BINDING);
            }
            crate::send(post.json(&body)).await
        })
    }
}

fn turn(message: &Message) -> Value {
    match message {
        Message::User(text) => json!({"role":"user","content":text}),
        Message::Image { media_type, data } => json!({"role":"user","content":[
            {"type":"image","source":{"type":"base64","media_type":media_type,"data":data}}
        ]}),
        Message::Assistant(reply) if reply.native.is_array() => {
            json!({"role":"assistant","content":reply.native})
        }
        Message::Assistant(reply) => json!({"role":"assistant","content":reply.text}),
        Message::ToolResult { output, .. } => json!({"role":"user","content":output}),
    }
}

fn body(request: &Request, native: bool) -> Result<Value, Error> {
    // The Messages API requires an output limit; callers pass the model's own.
    let limit = request
        .max_output_tokens
        .ok_or(Error::Configuration(None))?;
    let mut body = json!({"model":request.model,"max_tokens":limit,"messages":messages(request, native),"stream":true});
    if native {
        // One breakpoint moves to the end of the history each turn, so the resent prefix is read from cache.
        body["cache_control"] = json!({"type":"ephemeral"});
    }
    if !request.system.is_empty() {
        body["system"] = match native {
            true => {
                json!([{"type":"text","text":request.system,"cache_control":system_cache(request)}])
            }
            false => json!(request.system),
        };
    }
    if let Some(effort) = request.effort.filter(|_| native) {
        body["output_config"] = json!({"effort":effort});
    }
    if native && binds_thinking(request.model) {
        // Masking and compaction rewrite history before replayed thinking; the API drops those blocks instead of a 400.
        body["thinking"] =
            json!({"type":"adaptive","block_binding":{"prefix_mismatch_behavior":"drop_block"}});
    }
    if !request.tools.is_empty() {
        body["tools"] = if native {
            native_tools(request.tools)
        } else {
            plain_tools(request.tools)
        };
        // A compatible endpoint may accept only `auto`; a call made anyway is an ordinary stray call.
        body["tool_choice"] = if request.tools_disabled && native {
            json!({"type":"none"})
        } else {
            json!({"type":"auto"})
        };
    }
    Ok(body)
}

/// Models that bind thinking blocks to the history before them; each already thinks adaptively by default.
/// shortcut: a named list, add each new model that binds its thinking blocks.
fn binds_thinking(model: &str) -> bool {
    [
        "claude-opus-5-5",
        "claude-sonnet-5-5",
        "claude-haiku-5-5",
        "claude-fable-5-1",
        "claude-fable-5-2",
        "claude-mythos-5-1",
        "claude-mythos-5-2",
    ]
    .iter()
    .any(|binding| model.starts_with(binding))
}

fn messages(request: &Request, native: bool) -> Vec<Value> {
    let computer = crate::computer_calls(request.messages, |block| {
        (block["toolset_name"] == "computer").then(|| block["id"].as_str())?
    });
    let mut messages: Vec<Value> = Vec::new();
    for (index, message) in request.messages.iter().enumerate() {
        let value = match message {
            Message::ToolResult {
                call_id,
                output,
                image,
                loaded,
            } => {
                let result = tool_result(
                    call_id,
                    output,
                    image.as_deref(),
                    computer.contains(&&**call_id),
                    if native { loaded } else { &[] },
                );
                // Parallel results answer one assistant message, so they share one user message.
                if let Some(Value::Array(content)) = messages
                    .last_mut()
                    .filter(|last| last["content"][0]["type"] == "tool_result")
                    .map(|last| &mut last["content"])
                {
                    content.push(result);
                    continue;
                }
                json!({"role":"user","content":[result]})
            }
            other if native && request.anchor == Some(index) => cached(turn(other)),
            other => turn(other),
        };
        messages.push(value);
    }
    messages
}

fn native_tools(tools: &[crate::Tool]) -> Value {
    tools
        .iter()
        .zip(strict_within_limits(tools))
        .map(|(tool, strict)| {
            if tool.computer {
                json!({"type":"computer_toolset_20260801","configs":unserved()})
            } else if tool.deferred {
                json!({"name":tool.name,"description":tool.description,"input_schema":tool.parameters,"strict":strict,"defer_loading":true})
            } else {
                json!({"name":tool.name,"description":tool.description,"input_schema":tool.parameters,"strict":strict})
            }
        })
        .collect()
}

/// A conversation's tools and instructions stay the same across wakes further apart than the
/// 5-minute default; a one-off call (a dream, the room coordinator) would pay the 1-hour write for nothing.
fn system_cache(request: &Request) -> Value {
    match request.anchor {
        Some(_) => json!({"type":"ephemeral","ttl":"1h"}),
        None => json!({"type":"ephemeral"}),
    }
}

fn cached(mut message: Value) -> Value {
    let content = &mut message["content"];
    if let Some(text) = content.as_str().map(str::to_owned) {
        *content = json!([{"type":"text","text":text}]);
    }
    if let Some(last) = content.as_array_mut().and_then(|blocks| blocks.last_mut()) {
        last["cache_control"] = json!({"type":"ephemeral"});
    }
    message
}

/// Without the computer toolset the computer is the ordinary function Chat Completions providers
/// get, and its calls still arrive as `{"action": member, ...input}`.
fn plain_tools(tools: &[crate::Tool]) -> Value {
    tools
        .iter()
        .map(|tool| {
            let function = crate::completions::function(tool);
            let function = &function["function"];
            json!({"name":function["name"],"description":function["description"],"input_schema":function["parameters"]})
        })
        .collect()
}

/// The API refuses a request with more than 20 strict tools, or 24 optional or 16 union
/// parameters across their schemas; tools past those limits are sent advisory.
fn strict_within_limits(tools: &[crate::Tool]) -> Vec<bool> {
    let mut spent = Cost::default();
    tools
        .iter()
        .map(|tool| {
            if !tool.strict || tool.computer {
                return false;
            }
            let next = spent.add(&cost(&tool.parameters));
            let fits = next.tools <= 20 && next.optional <= 24 && next.unions <= 16;
            if fits {
                spent = next;
            }
            fits
        })
        .collect()
}

#[derive(Default)]
struct Cost {
    tools: usize,
    optional: usize,
    unions: usize,
}

impl Cost {
    fn add(&self, other: &Cost) -> Cost {
        Cost {
            tools: self.tools + 1,
            optional: self.optional + other.optional,
            unions: self.unions + other.unions,
        }
    }
    fn merge(&mut self, other: Cost) {
        self.optional += other.optional;
        self.unions += other.unions;
    }
}

fn cost(schema: &Value) -> Cost {
    let mut total = Cost::default();
    match schema {
        Value::Object(node) => {
            if node.get("anyOf").is_some() || node.get("type").is_some_and(Value::is_array) {
                total.unions += 1;
            }
            if let Some(Value::Object(properties)) = node.get("properties") {
                let required = node.get("required").and_then(Value::as_array);
                total.optional += properties
                    .keys()
                    .filter(|name| !required.is_some_and(|names| names.iter().any(|n| n == *name)))
                    .count();
            }
            node.values().for_each(|child| total.merge(cost(child)));
        }
        Value::Array(items) => items.iter().for_each(|child| total.merge(cost(child))),
        _ => {}
    }
    total
}

fn tool_use(block: &Value) -> Result<crate::FunctionCall, Error> {
    let field = |name: &str| block[name].as_str().ok_or(Error::InvalidResponse(None));
    if !block["input"].is_object() {
        return Err(Error::InvalidResponse(None));
    }
    if block["toolset_name"] != "computer" {
        return call(field("id")?, field("name")?, block["input"].to_string());
    }
    let mut input = block["input"].clone();
    let input = input.as_object_mut().ok_or(Error::InvalidResponse(None))?;
    input.insert("action".into(), json!(field("name")?));
    call(
        field("id")?,
        "computer",
        Value::Object(input.clone()).to_string(),
    )
}

fn unserved() -> Value {
    [
        "zoom",
        "left_mouse_down",
        "left_mouse_up",
        "cursor_position",
    ]
    .into_iter()
    .map(|member| (member.to_owned(), json!({"enabled":false})))
    .collect::<serde_json::Map<_, _>>()
    .into()
}

fn tool_result(
    call_id: &str,
    output: &str,
    image: Option<&str>,
    computer: bool,
    loaded: &[String],
) -> Value {
    let mut result = json!({"type":"tool_result","tool_use_id":call_id,"content":output});
    if !loaded.is_empty() {
        result["content"] = loaded
            .iter()
            .map(|name| json!({"type":"tool_reference","tool_name":name}))
            .collect();
    } else if let Some(image) = image {
        result["content"] = json!([
            {"type":"text","text":output},
            {"type":"image","source":{"type":"base64","media_type":"image/png","data":image}}
        ]);
    }
    if computer {
        result["toolset_name"] = json!("computer");
    }
    result
}

#[derive(Default)]
struct Messages {
    blocks: Vec<Value>,
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
    cached_input_tokens: u64,
    cache_write_tokens: u64,
    stop: Option<String>,
}
impl Decoder for Messages {
    fn decode(&mut self, data: Value, events: &mut VecDeque<Event>) -> Result<bool, Error> {
        match data["type"].as_str() {
            Some("message_start") => self.usage(&data["message"]["usage"]),
            Some("content_block_start") => self.start(&data)?,
            Some("content_block_delta") => self.delta(&data, events)?,
            Some("content_block_stop") => self.stop(&data)?,
            Some("message_delta") => {
                self.stop = data["delta"]["stop_reason"].as_str().map(Into::into);
                self.usage(&data["usage"]);
            }
            Some("message_stop") => {
                events.push_back(self.finish()?);
                return Ok(true);
            }
            Some("error") => {
                return Err(match data["error"]["type"].as_str() {
                    Some("overloaded_error" | "api_error" | "rate_limit_error") => {
                        Error::Transient(None)
                    }
                    _ => Error::Rejected,
                });
            }
            _ => (),
        }
        Ok(false)
    }
}

impl Messages {
    /// Counts are cumulative; input includes cache reads and writes.
    fn usage(&mut self, usage: &Value) {
        if let Some(input) = usage["input_tokens"].as_u64() {
            let cached = ["cache_creation_input_tokens", "cache_read_input_tokens"]
                .iter()
                .filter_map(|field| usage[*field].as_u64())
                .sum::<u64>();
            self.input_tokens = Some(input + cached);
            // shortcut: cache writes are priced as ordinary input, slightly under their rate.
            self.cached_input_tokens = usage["cache_read_input_tokens"].as_u64().unwrap_or(0);
            self.cache_write_tokens = usage["cache_creation_input_tokens"].as_u64().unwrap_or(0);
        }
        if let Some(output) = usage["output_tokens"].as_u64() {
            self.output_tokens = Some(output);
        }
    }

    fn block(&mut self, data: &Value) -> Result<&mut Value, Error> {
        data["index"]
            .as_u64()
            .and_then(|index| usize::try_from(index).ok())
            .and_then(|index| self.blocks.get_mut(index))
            .ok_or(Error::InvalidResponse(None))
    }

    fn start(&mut self, data: &Value) -> Result<(), Error> {
        if data["index"].as_u64() != Some(self.blocks.len() as u64) {
            return Err(Error::InvalidResponse(None));
        }
        let mut block = data["content_block"].clone();
        if block["type"] == "tool_use" {
            // Arguments arrive as JSON fragments, parsed when the block stops.
            block["input"] = json!("");
        }
        self.blocks.push(block);
        Ok(())
    }

    fn delta(&mut self, data: &Value, events: &mut VecDeque<Event>) -> Result<(), Error> {
        let delta = &data["delta"];
        let (field, piece) = match delta["type"].as_str() {
            Some("text_delta") => ("text", &delta["text"]),
            Some("input_json_delta") => ("input", &delta["partial_json"]),
            Some("thinking_delta") => ("thinking", &delta["thinking"]),
            Some("signature_delta") => ("signature", &delta["signature"]),
            _ => return Ok(()),
        };
        let piece = piece.as_str().ok_or(Error::InvalidResponse(None))?;
        match &mut self.block(data)?[field] {
            Value::String(current) => current.push_str(piece),
            slot => *slot = json!(piece),
        }
        if field == "text" {
            events.push_back(Event::Text(piece.into()));
        }
        Ok(())
    }

    fn stop(&mut self, data: &Value) -> Result<(), Error> {
        let block = self.block(data)?;
        if block["type"] == "tool_use" {
            let arguments = block["input"]
                .as_str()
                .ok_or(Error::InvalidResponse(None))?;
            // Arguments cut off at the output limit stay text; `tool_use` refuses them if the reply was not cut off.
            match arguments {
                "" => block["input"] = json!({}),
                arguments => {
                    if let Ok(input) = serde_json::from_str(arguments) {
                        block["input"] = input;
                    }
                }
            }
        }
        Ok(())
    }

    fn finish(&mut self) -> Result<Event, Error> {
        let cut_off = match self.stop.as_deref() {
            Some("end_turn" | "tool_use" | "stop_sequence") => false,
            Some("max_tokens") => true,
            Some("refusal") => return Err(Error::Rejected),
            _ => return Err(Error::InvalidResponse(None)),
        };
        let mut text = String::new();
        let mut calls = Vec::new();
        for block in &self.blocks {
            match block["type"].as_str() {
                Some("text") => text.push_str(block["text"].as_str().unwrap_or_default()),
                Some("tool_use") if !cut_off => calls.push(tool_use(block)?),
                _ => (),
            }
        }
        let usage =
            self.input_tokens
                .zip(self.output_tokens)
                .map(|(input_tokens, output_tokens)| Usage {
                    input_tokens,
                    output_tokens,
                    cached_input_tokens: self.cached_input_tokens,
                    cache_write_tokens: self.cache_write_tokens,
                    cost_usd: None,
                });
        if cut_off {
            return Ok(crate::cut_off(text, usage));
        }
        Ok(Event::Done {
            reply: reply(text, calls, Value::Array(std::mem::take(&mut self.blocks)))?,
            usage,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Reply, Tool};

    fn tool(name: String, parameters: Value) -> Tool {
        Tool {
            name,
            description: String::new(),
            parameters,
            strict: true,
            computer: false,
            deferred: false,
        }
    }

    fn sent(tools: &[Tool]) -> Vec<Value> {
        let request = Request {
            model: "claude-sonnet-5-5",
            key: "",
            system: "",
            messages: &[],
            tools,
            tools_disabled: false,
            effort: None,
            max_output_tokens: Some(1),
            anchor: None,
        };
        body(&request, true).unwrap()["tools"]
            .as_array()
            .unwrap()
            .clone()
    }

    #[test]
    fn rewritten_history_drops_bound_thinking_instead_of_failing() {
        let request = |model| Request {
            model,
            key: "",
            system: "",
            messages: &[],
            tools: &[],
            tools_disabled: false,
            effort: None,
            max_output_tokens: Some(1),
            anchor: None,
        };
        assert_eq!(
            body(&request("claude-opus-5-5"), true).unwrap()["thinking"],
            json!({"type":"adaptive","block_binding":{"prefix_mismatch_behavior":"drop_block"}})
        );
        // Older models would start thinking or refuse adaptive; other endpoints do not know the field.
        for (model, native) in [
            ("claude-opus-4-8", true),
            ("claude-haiku-4-5", true),
            ("claude-sonnet-5-5", false),
        ] {
            assert!(
                body(&request(model), native)
                    .unwrap()
                    .get("thinking")
                    .is_none(),
                "{model}"
            );
        }
    }

    #[test]
    fn effort_goes_in_output_config_and_only_to_anthropic_itself() {
        let request = Request {
            model: "claude-opus-5-5",
            key: "",
            system: "",
            messages: &[],
            tools: &[],
            tools_disabled: false,
            effort: Some("xhigh"),
            max_output_tokens: Some(1),
            anchor: None,
        };
        assert_eq!(
            body(&request, true).unwrap()["output_config"],
            json!({"effort":"xhigh"})
        );
        assert!(
            body(&request, false)
                .unwrap()
                .get("output_config")
                .is_none()
        );
        let plain = Request {
            effort: None,
            ..request
        };
        assert!(body(&plain, true).unwrap().get("output_config").is_none());
    }

    #[test]
    fn strict_tools_stay_within_the_api_limits() {
        let union = json!({"type":"object","properties":{"a":{"type":["string","null"]}},"required":["a"],"additionalProperties":false});
        let optional = json!({"type":"object","properties":{"a":{"type":"string"},"b":{"type":"string"}},"additionalProperties":false});
        let tools: Vec<Tool> = (0..46)
            .map(|index| match index % 3 {
                0 => tool(format!("union{index}"), union.clone()),
                1 => tool(format!("optional{index}"), optional.clone()),
                _ => tool(format!("plain{index}"), json!({"type":"object"})),
            })
            .collect();
        let sent = sent(&tools);
        assert_eq!(sent.len(), 46);
        let strict: Vec<&Value> = sent.iter().filter(|tool| tool["strict"] == true).collect();
        assert_eq!(strict.len(), 20);
        let named = |prefix: &str| {
            strict
                .iter()
                .filter(|tool| tool["name"].as_str().unwrap().starts_with(prefix))
                .count()
        };
        assert!(named("union") <= 16);
        assert!(named("optional") * 2 <= 24);
        assert_eq!(sent[0]["strict"], true);
    }

    fn turn_request<'a>(messages: &'a [Message], tools: &'a [Tool]) -> Request<'a> {
        Request {
            model: "claude-opus-5-5",
            key: "",
            system: "Be useful.",
            messages,
            tools,
            tools_disabled: false,
            effort: None,
            max_output_tokens: Some(1),
            anchor: Some(2),
        }
    }

    fn marked(body: &Value) -> Vec<String> {
        let mut found = Vec::new();
        if body["cache_control"].is_object() {
            found.push("automatic".to_owned());
        }
        if body["system"][0]["cache_control"].is_object() {
            found.push("system".to_owned());
        }
        for (index, message) in body["messages"].as_array().unwrap().iter().enumerate() {
            let blocks = message["content"].as_array().into_iter().flatten();
            if blocks
                .into_iter()
                .any(|block| block["cache_control"].is_object())
            {
                found.push(format!("message {index}"));
            }
        }
        found
    }

    fn history() -> Vec<Message> {
        let said = |text: &str| Reply {
            text: text.into(),
            calls: Vec::new(),
            native: Value::Null,
            cut_off: false,
        };
        vec![
            Message::User("earlier".into()),
            Message::Assistant(said("answered")),
            Message::User("now".into()),
            Message::User("present: Ana".into()),
            Message::Assistant(Reply {
                text: String::new(),
                calls: Vec::new(),
                native: json!([{"type":"tool_use","id":"toolu_1","name":"find_tools","input":{"query":"routine"}}]),
                cut_off: false,
            }),
            Message::ToolResult {
                call_id: "toolu_1".into(),
                output: "Loaded".into(),
                image: None,
                loaded: vec!["routine_create".into()],
            },
        ]
    }

    #[test]
    fn breakpoints_cover_the_instructions_the_turns_message_and_the_end() {
        let tools = [tool("bash".into(), json!({"type":"object"}))];
        let messages = history();
        let sent = body(&turn_request(&messages, &tools), true).unwrap();
        assert_eq!(marked(&sent), ["automatic", "system", "message 2"]);
        assert_eq!(
            sent["messages"][2]["content"],
            json!([{"type":"text","text":"now","cache_control":{"type":"ephemeral"}}])
        );
        assert_eq!(sent["messages"][0]["content"], "earlier");
        let compatible = body(&turn_request(&messages, &tools), false).unwrap();
        assert!(marked(&compatible).is_empty());
        assert_eq!(compatible["system"], "Be useful.");
    }

    #[test]
    fn a_conversation_keeps_its_instructions_cached_for_an_hour_and_a_one_off_call_does_not() {
        let tools = [tool("bash".into(), json!({"type":"object"}))];
        let messages = history();
        let turn = body(&turn_request(&messages, &tools), true).unwrap();
        assert_eq!(
            turn["system"][0]["cache_control"],
            json!({"type":"ephemeral","ttl":"1h"})
        );
        // Longer lifetimes must come first: the later breakpoints keep the 5-minute default.
        assert_eq!(turn["cache_control"], json!({"type":"ephemeral"}));
        assert_eq!(
            turn["messages"][2]["content"][0]["cache_control"],
            json!({"type":"ephemeral"})
        );
        let one_off = Request {
            anchor: None,
            ..turn_request(&messages, &tools)
        };
        let one_off = body(&one_off, true).unwrap();
        assert_eq!(
            one_off["system"][0]["cache_control"],
            json!({"type":"ephemeral"})
        );
    }

    #[test]
    fn a_loaded_tool_arrives_by_reference_and_leaves_the_earlier_request_unchanged() {
        let mut deferred = tool("routine_create".into(), json!({"type":"object"}));
        deferred.deferred = true;
        let tools = [tool("bash".into(), json!({"type":"object"})), deferred];
        let messages = history();
        let before = body(&turn_request(&messages[..4], &tools), true).unwrap();
        let after = body(&turn_request(&messages, &tools), true).unwrap();
        assert_eq!(before["tools"], after["tools"]);
        assert_eq!(before["system"], after["system"]);
        assert_eq!(after["tools"][1]["defer_loading"], true);
        assert!(after["tools"][0].get("defer_loading").is_none());
        let earlier = before["messages"].as_array().unwrap();
        assert_eq!(
            after["messages"].as_array().unwrap()[..earlier.len()],
            earlier[..]
        );
        assert_eq!(
            after["messages"][5]["content"],
            json!([{"type":"tool_result","tool_use_id":"toolu_1","content":[{"type":"tool_reference","tool_name":"routine_create"}]}])
        );
        let compatible = body(&turn_request(&messages, &tools), false).unwrap();
        assert_eq!(compatible["messages"][5]["content"][0]["content"], "Loaded");
    }

    #[test]
    fn a_few_strict_tools_are_all_sent_strict() {
        let tools = vec![tool("one".into(), json!({"type":"object"}))];
        assert_eq!(sent(&tools)[0]["strict"], true);
    }
}
