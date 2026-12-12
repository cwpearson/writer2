use std::collections::BTreeMap;

use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::models::Settings;

// ---------------------------------------------------------------------------
// OpenRouter request/response types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: String,
    #[serde(
        default,
        deserialize_with = "deserialize_string_or_null",
        skip_serializing_if = "String::is_empty"
    )]
    pub content: String,
    #[serde(
        default,
        deserialize_with = "deserialize_vec_or_null",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub tool_calls: Vec<ToolCall>,
    #[serde(
        default,
        deserialize_with = "deserialize_string_or_null",
        skip_serializing_if = "String::is_empty"
    )]
    pub tool_call_id: String,
}

fn deserialize_string_or_null<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(Option::<String>::deserialize(deserializer)?.unwrap_or_default())
}

fn deserialize_vec_or_null<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(Option::<Vec<T>>::deserialize(deserializer)?.unwrap_or_default())
}

fn deserialize_default_or_null<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

impl ChatMessage {
    pub fn system(content: impl Into<String>) -> Self {
        Self {
            role: "system".into(),
            content: content.into(),
            tool_calls: Vec::new(),
            tool_call_id: String::new(),
        }
    }

    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: "user".into(),
            content: content.into(),
            tool_calls: Vec::new(),
            tool_call_id: String::new(),
        }
    }

    pub fn assistant(content: impl Into<String>, tool_calls: Vec<ToolCall>) -> Self {
        Self {
            role: "assistant".into(),
            content: content.into(),
            tool_calls,
            tool_call_id: String::new(),
        }
    }

    pub fn tool(call_id: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            role: "tool".into(),
            content: content.into(),
            tool_calls: Vec::new(),
            tool_call_id: call_id.into(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ToolCallFunction {
    #[serde(default, deserialize_with = "deserialize_string_or_null")]
    pub name: String,
    #[serde(default, deserialize_with = "deserialize_string_or_null")]
    pub arguments: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ToolCall {
    #[serde(default, deserialize_with = "deserialize_string_or_null")]
    pub id: String,
    #[serde(
        default,
        rename = "type",
        deserialize_with = "deserialize_string_or_null"
    )]
    pub kind: String,
    #[serde(default, deserialize_with = "deserialize_default_or_null")]
    pub function: ToolCallFunction,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolSchema {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolDef {
    #[serde(rename = "type")]
    pub kind: String,
    pub function: ToolSchema,
}

// OpenRouter's unified reasoning control. `effort` selects a provider-recognized
// level; `enabled` false switches reasoning off explicitly.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReasoningRequest {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub effort: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
}

// OpenRouter provider routing. `data_collection` "deny" excludes providers that
// may train on or retain request data; `zdr` restricts routing to zero data
// retention endpoints.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderPrefs {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub data_collection: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub zdr: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ChatRequest {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub model: String,
    pub messages: Vec<ChatMessage>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<ToolDef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<ReasoningRequest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<ProviderPrefs>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub stream: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ChatChoice {
    #[serde(default, deserialize_with = "deserialize_default_or_null")]
    pub message: ChatMessage,
    #[serde(default, deserialize_with = "deserialize_string_or_null")]
    pub finish_reason: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ChatResponse {
    #[serde(default, deserialize_with = "deserialize_vec_or_null")]
    pub choices: Vec<ChatChoice>,
    #[serde(default)]
    pub error: Option<ApiError>,
}

/// OpenRouter's error envelope. `message` is often generic; the useful detail
/// lives in `metadata`, including the upstream provider's verbatim payload.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ApiError {
    #[serde(default)]
    pub code: i64,
    #[serde(default)]
    pub message: String,
    #[serde(default, deserialize_with = "deserialize_metadata")]
    pub metadata: serde_json::Map<String, Value>,
}

fn deserialize_metadata<'de, D>(deserializer: D) -> Result<serde_json::Map<String, Value>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Option::<serde_json::Map<String, Value>>::deserialize(deserializer)?;
    Ok(value.unwrap_or_default())
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut parts = vec![self.message.clone()];
        if self.code != 0 {
            parts.push(format!("code={}", self.code));
        }
        for (label, key) in [
            ("provider", "provider_name"),
            ("provider_code", "provider_code"),
            ("type", "error_type"),
        ] {
            if let Some(value) = self.metadata.get(key).and_then(Value::as_str) {
                if !value.is_empty() {
                    parts.push(format!("{label}={value}"));
                }
            }
        }
        if let Some(raw) = self.metadata.get("raw").and_then(Value::as_str) {
            if !raw.is_empty() {
                parts.push(format!("raw={}", provider_detail(raw)));
            }
        }
        write!(f, "{}", parts.join(" "))
    }
}

/// Unwraps the upstream provider's error payload. OpenRouter keeps it in
/// `metadata.raw`, frequently as a JSON string nested inside the envelope.
fn provider_detail(raw: &str) -> String {
    if let Ok(envelope) = serde_json::from_str::<Value>(raw) {
        if let Some(message) = envelope
            .get("error")
            .and_then(|error| error.get("message"))
            .and_then(Value::as_str)
        {
            if !message.is_empty() {
                return message.to_string();
            }
        }
        if let Some(message) = envelope.get("message").and_then(Value::as_str) {
            if !message.is_empty() {
                return message.to_string();
            }
        }
    }
    raw.to_string()
}

// ---------------------------------------------------------------------------
// Configuration mapping
// ---------------------------------------------------------------------------

/// Builds the provider routing preferences. By default requests are restricted
/// to providers that neither train on nor retain the data.
pub fn provider_config(data_collection: &str, zdr: bool) -> ProviderPrefs {
    ProviderPrefs {
        data_collection: data_collection.trim().to_lowercase(),
        zdr,
    }
}

/// Maps a configured effort onto the OpenRouter reasoning object. Empty or
/// "default" leaves the provider default untouched; "off", "none", "disabled"
/// and "false" switch reasoning off explicitly.
pub fn reasoning_config(effort: &str) -> Option<ReasoningRequest> {
    let value = effort.trim().to_lowercase();
    match value.as_str() {
        "" | "default" => None,
        "off" | "none" | "disabled" | "false" => Some(ReasoningRequest {
            effort: String::new(),
            enabled: Some(false),
        }),
        _ => Some(ReasoningRequest {
            effort: value,
            enabled: None,
        }),
    }
}

// ---------------------------------------------------------------------------
// Client trait
// ---------------------------------------------------------------------------

/// The seam the harness talks to, so tests can drive scripted tool calls
/// without a network round trip.
pub trait LlmClient: Send + Sync {
    fn complete(&self, req: ChatRequest) -> Result<ChatResponse, String>;
    fn complete_stream(
        &self,
        req: ChatRequest,
        on_delta: &mut dyn FnMut(&str),
    ) -> Result<ChatResponse, String>;
}

// ---------------------------------------------------------------------------
// OpenRouter HTTP client
// ---------------------------------------------------------------------------

#[derive(Clone)]
pub struct OpenRouterClient {
    pub api_key: String,
    pub model: String,
    pub base_url: String,
    pub reasoning: Option<ReasoningRequest>,
    pub provider: Option<ProviderPrefs>,
    pub http: reqwest::Client,
}

const DEFAULT_BASE_URL: &str = "https://openrouter.ai/api/v1";

impl OpenRouterClient {
    pub fn new(http: reqwest::Client, settings: &Settings) -> Self {
        Self {
            api_key: settings.openrouter_api_key.clone(),
            model: settings.openrouter_model.clone(),
            base_url: DEFAULT_BASE_URL.to_string(),
            reasoning: reasoning_config(&settings.reasoning_effort),
            provider: Some(provider_config(&settings.data_collection, settings.zdr)),
            http,
        }
    }

    fn apply_defaults(&self, req: &mut ChatRequest) {
        if req.model.is_empty() {
            req.model = self.model.clone();
        }
        if req.reasoning.is_none() {
            req.reasoning = self.reasoning.clone();
        }
        if req.provider.is_none() {
            req.provider = self.provider.clone();
        }
    }

    async fn complete_async(&self, mut req: ChatRequest) -> Result<ChatResponse, String> {
        self.apply_defaults(&mut req);
        let payload = serde_json::to_vec(&req).map_err(|err| err.to_string())?;
        let response = self
            .http
            .post(format!("{}/chat/completions", self.base_url))
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .header(
                reqwest::header::AUTHORIZATION,
                format!("Bearer {}", self.api_key),
            )
            .body(payload)
            .send()
            .await
            .map_err(|err| err.to_string())?;
        let status = response.status();
        let body = response.bytes().await.map_err(|err| err.to_string())?;
        let out: ChatResponse =
            serde_json::from_slice(&body).map_err(|err| format!("decode response: {err}"))?;
        if !status.is_success() {
            if let Some(error) = &out.error {
                if !error.message.is_empty() {
                    return Err(error.to_string());
                }
            }
            return Err(format!(
                "status {}: {}",
                status.as_u16(),
                String::from_utf8_lossy(&body).trim()
            ));
        }
        if let Some(error) = &out.error {
            if !error.message.is_empty() {
                return Err(error.to_string());
            }
        }
        Ok(out)
    }

    async fn complete_stream_async(
        &self,
        mut req: ChatRequest,
        on_delta: &mut dyn FnMut(&str),
    ) -> Result<ChatResponse, String> {
        self.apply_defaults(&mut req);
        req.stream = true;
        let payload = serde_json::to_vec(&req).map_err(|err| err.to_string())?;
        let response = self
            .http
            .post(format!("{}/chat/completions", self.base_url))
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .header(
                reqwest::header::AUTHORIZATION,
                format!("Bearer {}", self.api_key),
            )
            .header(reqwest::header::ACCEPT, "text/event-stream")
            .body(payload)
            .send()
            .await
            .map_err(|err| err.to_string())?;
        let status = response.status();
        if !status.is_success() {
            let body = response.bytes().await.map_err(|err| err.to_string())?;
            if let Ok(out) = serde_json::from_slice::<ChatResponse>(&body) {
                if let Some(error) = out.error {
                    if !error.message.is_empty() {
                        return Err(error.to_string());
                    }
                }
            }
            return Err(format!(
                "status {}: {}",
                status.as_u16(),
                String::from_utf8_lossy(&body).trim()
            ));
        }

        let mut stream = response.bytes_stream();
        let mut buffer: Vec<u8> = Vec::new();
        let mut content = String::new();
        let mut calls: BTreeMap<i64, ToolCall> = BTreeMap::new();
        let mut finish = String::new();

        loop {
            let next = stream.next().await;
            let Some(chunk) = next else { break };
            let chunk = chunk.map_err(|err| err.to_string())?;
            buffer.extend_from_slice(&chunk);
            while let Some(pos) = buffer.iter().position(|byte| *byte == b'\n') {
                let line: Vec<u8> = buffer.drain(..=pos).collect();
                let line = String::from_utf8_lossy(&line);
                if process_stream_line(&line, &mut content, &mut calls, &mut finish, on_delta)? {
                    return Ok(assemble_stream(content, calls, finish));
                }
            }
        }
        if !buffer.is_empty() {
            let line = String::from_utf8_lossy(&buffer);
            process_stream_line(&line, &mut content, &mut calls, &mut finish, on_delta)?;
        }
        Ok(assemble_stream(content, calls, finish))
    }
}

fn assemble_stream(
    content: String,
    calls: BTreeMap<i64, ToolCall>,
    finish: String,
) -> ChatResponse {
    let message = ChatMessage::assistant(content, calls.into_values().collect());
    ChatResponse {
        choices: vec![ChatChoice {
            message,
            finish_reason: finish,
        }],
        error: None,
    }
}

/// Processes one SSE line. Returns true when the stream sent `[DONE]`.
fn process_stream_line(
    raw_line: &str,
    content: &mut String,
    calls: &mut BTreeMap<i64, ToolCall>,
    finish: &mut String,
    on_delta: &mut dyn FnMut(&str),
) -> Result<bool, String> {
    let line = raw_line.trim();
    if line.is_empty() || line.starts_with(':') {
        return Ok(false);
    }
    let Some(data) = line.strip_prefix("data:") else {
        return Ok(false);
    };
    let data = data.trim();
    if data == "[DONE]" {
        return Ok(true);
    }
    let Ok(chunk) = serde_json::from_str::<ChatStreamChunk>(data) else {
        return Ok(false);
    };
    if let Some(error) = &chunk.error {
        if !error.message.is_empty() {
            return Err(error.to_string());
        }
    }
    let Some(choice) = chunk.choices.into_iter().next() else {
        return Ok(false);
    };
    if !choice.delta.content.is_empty() {
        content.push_str(&choice.delta.content);
        on_delta(&choice.delta.content);
    }
    for fragment in choice.delta.tool_calls {
        let call = calls.entry(fragment.index).or_default();
        if !fragment.id.is_empty() {
            call.id = fragment.id;
        }
        if !fragment.kind.is_empty() {
            call.kind = fragment.kind;
        }
        call.function.name.push_str(&fragment.function.name);
        call.function
            .arguments
            .push_str(&fragment.function.arguments);
    }
    if !choice.finish_reason.is_empty() {
        *finish = choice.finish_reason;
    }
    Ok(false)
}

impl LlmClient for OpenRouterClient {
    fn complete(&self, req: ChatRequest) -> Result<ChatResponse, String> {
        tauri::async_runtime::block_on(self.complete_async(req))
    }

    fn complete_stream(
        &self,
        req: ChatRequest,
        on_delta: &mut dyn FnMut(&str),
    ) -> Result<ChatResponse, String> {
        tauri::async_runtime::block_on(self.complete_stream_async(req, on_delta))
    }
}

// ---------------------------------------------------------------------------
// Streaming response types
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct ChatStreamChunk {
    #[serde(default, deserialize_with = "deserialize_vec_or_null")]
    choices: Vec<ChatStreamChoice>,
    #[serde(default)]
    error: Option<ApiError>,
}

#[derive(Debug, Deserialize)]
struct ChatStreamChoice {
    #[serde(default, deserialize_with = "deserialize_default_or_null")]
    delta: ChatStreamDelta,
    #[serde(default, deserialize_with = "deserialize_string_or_null")]
    finish_reason: String,
}

#[derive(Debug, Default, Deserialize)]
struct ChatStreamDelta {
    #[serde(default, deserialize_with = "deserialize_string_or_null")]
    content: String,
    #[serde(default, deserialize_with = "deserialize_vec_or_null")]
    tool_calls: Vec<ChatStreamToolCall>,
}

#[derive(Debug, Deserialize)]
struct ChatStreamToolCall {
    #[serde(default)]
    index: i64,
    #[serde(default, deserialize_with = "deserialize_string_or_null")]
    id: String,
    #[serde(
        default,
        rename = "type",
        deserialize_with = "deserialize_string_or_null"
    )]
    kind: String,
    #[serde(default, deserialize_with = "deserialize_default_or_null")]
    function: ChatStreamFunction,
}

#[derive(Debug, Default, Deserialize)]
struct ChatStreamFunction {
    #[serde(default, deserialize_with = "deserialize_string_or_null")]
    name: String,
    #[serde(default, deserialize_with = "deserialize_string_or_null")]
    arguments: String,
}

// ---------------------------------------------------------------------------
// Helpers shared with the harness
// ---------------------------------------------------------------------------

/// Encodes a tool result for a `role: "tool"` message.
pub fn tool_result_content(data: &Value) -> String {
    match serde_json::to_string(data) {
        Ok(encoded) => encoded,
        Err(_) => json!({"error": "result could not be encoded"}).to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reasoning_mapping() {
        assert!(reasoning_config("").is_none());
        assert!(reasoning_config("default").is_none());
        assert_eq!(reasoning_config("low").unwrap().effort, "low");
        assert_eq!(reasoning_config("HIGH").unwrap().effort, "high");
        assert_eq!(reasoning_config(" off ").unwrap().enabled, Some(false));
        assert_eq!(reasoning_config("none").unwrap().enabled, Some(false));
    }

    #[test]
    fn provider_mapping() {
        let prefs = provider_config(" DENY ", true);
        assert_eq!(prefs.data_collection, "deny");
        assert!(prefs.zdr);
        let encoded = serde_json::to_value(&prefs).unwrap();
        assert_eq!(encoded["data_collection"], "deny");
        assert_eq!(encoded["zdr"], true);
    }

    #[test]
    fn api_error_metadata_is_rendered() {
        let error = ApiError {
            code: 502,
            message: "Provider returned error".into(),
            metadata: serde_json::from_value(json!({
                "provider_name": "Crucible",
                "provider_code": "rate_limited",
                "error_type": "provider_unavailable",
                "raw": "{\"error\":{\"message\":\"Model supports at most 1 image per prompt.\"}}"
            }))
            .unwrap(),
        };
        let rendered = error.to_string();
        for want in [
            "Provider returned error",
            "code=502",
            "provider=Crucible",
            "provider_code=rate_limited",
            "type=provider_unavailable",
            "Model supports at most 1 image per prompt.",
        ] {
            assert!(rendered.contains(want), "{rendered:?} missing {want:?}");
        }
    }

    #[test]
    fn tauri_runtime_can_block() {
        assert_eq!(tauri::async_runtime::block_on(async { 1 + 1 }), 2);
    }

    #[test]
    fn null_content_deserializes_as_empty() {
        let raw = r#"{"choices":[{"message":{"role":"assistant","content":null,"tool_calls":[{"id":"call_1","type":"function","function":{"name":"edit_scene","arguments":"{}"}}]},"finish_reason":null}]}"#;
        let response: ChatResponse = serde_json::from_str(raw).unwrap();
        assert_eq!(response.choices.len(), 1);
        assert!(response.choices[0].message.content.is_empty());
        assert_eq!(response.choices[0].message.tool_calls.len(), 1);
        assert_eq!(
            response.choices[0].message.tool_calls[0].function.name,
            "edit_scene"
        );
    }
}
