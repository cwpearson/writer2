use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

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
            if let Some(value) = self.metadata.get(key).and_then(Value::as_str)
                && !value.is_empty()
            {
                parts.push(format!("{label}={value}"));
            }
        }
        if let Some(raw) = self.metadata.get("raw").and_then(Value::as_str)
            && !raw.is_empty()
        {
            parts.push(format!("raw={}", provider_detail(raw)));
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
            && !message.is_empty()
        {
            return message.to_string();
        }
        if let Some(message) = envelope.get("message").and_then(Value::as_str)
            && !message.is_empty()
        {
            return message.to_string();
        }
    }
    raw.to_string()
}

// ---------------------------------------------------------------------------
// Streaming response types
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub(crate) struct ChatStreamChunk {
    #[serde(default, deserialize_with = "deserialize_vec_or_null")]
    pub(crate) choices: Vec<ChatStreamChoice>,
    #[serde(default)]
    pub(crate) error: Option<ApiError>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ChatStreamChoice {
    #[serde(default, deserialize_with = "deserialize_default_or_null")]
    pub(crate) delta: ChatStreamDelta,
    #[serde(default, deserialize_with = "deserialize_string_or_null")]
    pub(crate) finish_reason: String,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct ChatStreamDelta {
    #[serde(default, deserialize_with = "deserialize_string_or_null")]
    pub(crate) content: String,
    #[serde(default, deserialize_with = "deserialize_vec_or_null")]
    pub(crate) tool_calls: Vec<ChatStreamToolCall>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ChatStreamToolCall {
    #[serde(default)]
    pub(crate) index: i64,
    #[serde(default, deserialize_with = "deserialize_string_or_null")]
    pub(crate) id: String,
    #[serde(
        default,
        rename = "type",
        deserialize_with = "deserialize_string_or_null"
    )]
    pub(crate) kind: String,
    #[serde(default, deserialize_with = "deserialize_default_or_null")]
    pub(crate) function: ChatStreamFunction,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct ChatStreamFunction {
    #[serde(default, deserialize_with = "deserialize_string_or_null")]
    pub(crate) name: String,
    #[serde(default, deserialize_with = "deserialize_string_or_null")]
    pub(crate) arguments: String,
}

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
