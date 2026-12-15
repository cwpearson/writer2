use crate::models::Settings;

use super::protocol::{ChatRequest, ChatResponse, ProviderPrefs, ReasoningRequest};
use super::transport::openrouter;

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
// OpenRouter blocking adapter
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
}

impl LlmClient for OpenRouterClient {
    fn complete(&self, mut req: ChatRequest) -> Result<ChatResponse, String> {
        self.apply_defaults(&mut req);
        tauri::async_runtime::block_on(openrouter::complete(
            &self.http,
            &self.base_url,
            &self.api_key,
            req,
        ))
    }

    fn complete_stream(
        &self,
        mut req: ChatRequest,
        on_delta: &mut dyn FnMut(&str),
    ) -> Result<ChatResponse, String> {
        self.apply_defaults(&mut req);
        tauri::async_runtime::block_on(openrouter::complete_stream(
            &self.http,
            &self.base_url,
            &self.api_key,
            req,
            on_delta,
        ))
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
    fn tauri_runtime_can_block() {
        assert_eq!(tauri::async_runtime::block_on(async { 1 + 1 }), 2);
    }
}
