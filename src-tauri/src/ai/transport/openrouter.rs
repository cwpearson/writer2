use std::collections::BTreeMap;

use futures_util::StreamExt;

use crate::ai::protocol::{
    ChatChoice, ChatMessage, ChatRequest, ChatResponse, ChatStreamChunk, ToolCall,
};

/// Sends a non-streaming chat completion request and decodes the response.
pub async fn complete(
    http: &reqwest::Client,
    base_url: &str,
    api_key: &str,
    req: ChatRequest,
) -> Result<ChatResponse, String> {
    let response = send(http, base_url, api_key, &req, None).await?;
    let status = response.status();
    let body = response.bytes().await.map_err(|err| err.to_string())?;
    if !status.is_success() {
        return Err(response_error(status, &body));
    }
    let out: ChatResponse =
        serde_json::from_slice(&body).map_err(|err| format!("decode response: {err}"))?;
    ensure_success(&out)?;
    Ok(out)
}

/// Sends a streaming chat completion request, forwarding content deltas, and
/// assembles the final response.
pub async fn complete_stream(
    http: &reqwest::Client,
    base_url: &str,
    api_key: &str,
    mut req: ChatRequest,
    on_delta: &mut dyn FnMut(&str),
) -> Result<ChatResponse, String> {
    req.stream = true;
    let response = send(http, base_url, api_key, &req, Some("text/event-stream")).await?;
    let status = response.status();
    if !status.is_success() {
        let body = response.bytes().await.map_err(|err| err.to_string())?;
        return Err(response_error(status, &body));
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

async fn send(
    http: &reqwest::Client,
    base_url: &str,
    api_key: &str,
    req: &ChatRequest,
    accept: Option<&str>,
) -> Result<reqwest::Response, String> {
    let payload = serde_json::to_vec(req).map_err(|err| err.to_string())?;
    let mut request = http
        .post(format!("{base_url}/chat/completions"))
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .header(reqwest::header::AUTHORIZATION, format!("Bearer {api_key}"));
    if let Some(accept) = accept {
        request = request.header(reqwest::header::ACCEPT, accept);
    }
    request
        .body(payload)
        .send()
        .await
        .map_err(|err| err.to_string())
}

/// Extracts the user-facing error from a non-success HTTP response, preferring
/// the OpenRouter error envelope when the body contains one.
fn response_error(status: reqwest::StatusCode, body: &[u8]) -> String {
    if let Ok(out) = serde_json::from_slice::<ChatResponse>(body)
        && let Some(error) = &out.error
        && !error.message.is_empty()
    {
        return error.to_string();
    }
    format!(
        "status {}: {}",
        status.as_u16(),
        String::from_utf8_lossy(body).trim()
    )
}

fn ensure_success(response: &ChatResponse) -> Result<(), String> {
    if let Some(error) = &response.error
        && !error.message.is_empty()
    {
        return Err(error.to_string());
    }
    Ok(())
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
    if let Some(error) = &chunk.error
        && !error.message.is_empty()
    {
        return Err(error.to_string());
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn response_error_prefers_api_error_envelope() {
        let status = reqwest::StatusCode::BAD_REQUEST;
        let body = br#"{"error":{"code":400,"message":"Invalid model"}}"#;
        assert_eq!(response_error(status, body), "Invalid model code=400");
    }

    #[test]
    fn response_error_falls_back_to_status_and_body() {
        let status = reqwest::StatusCode::BAD_GATEWAY;
        assert_eq!(
            response_error(status, b"upstream unavailable\n"),
            "status 502: upstream unavailable"
        );
    }

    #[test]
    fn success_response_with_error_is_rejected() {
        let response: ChatResponse =
            serde_json::from_str(r#"{"error":{"message":"quota exceeded"}}"#).unwrap();
        assert_eq!(ensure_success(&response).unwrap_err(), "quota exceeded");
    }

    #[test]
    fn sse_lines_assemble_content_and_tool_calls() {
        let mut content = String::new();
        let mut calls = BTreeMap::new();
        let mut finish = String::new();
        let mut deltas = Vec::new();
        let mut on_delta = |delta: &str| deltas.push(delta.to_string());

        let lines = [
            r#"data: {"choices":[{"delta":{"content":"Hel"}}]}"#,
            r#"data: {"choices":[{"delta":{"content":"lo"}}]}"#,
            r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_1","type":"function","function":{"name":"edit_scene","arguments":"{\"a\":"}}]}}]}"#,
            r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"1}"}}]},"finish_reason":"tool_calls"}]}"#,
            "data: [DONE]",
        ];
        let done = lines
            .iter()
            .try_fold(false, |done, line| {
                if done {
                    Ok(true)
                } else {
                    process_stream_line(line, &mut content, &mut calls, &mut finish, &mut on_delta)
                }
            })
            .unwrap();

        assert!(done);
        let response = assemble_stream(content, calls, finish);
        assert_eq!(deltas, ["Hel", "lo"]);
        assert_eq!(response.choices[0].message.content, "Hello");
        assert_eq!(response.choices[0].finish_reason, "tool_calls");
        let call = &response.choices[0].message.tool_calls[0];
        assert_eq!(call.id, "call_1");
        assert_eq!(call.function.name, "edit_scene");
        assert_eq!(call.function.arguments, r#"{"a":1}"#);
    }
}
