use std::time::Instant;

use serde_json::{Map, Value, json};

use super::client::LlmClient;
use super::protocol::{
    ChatMessage, ChatRequest, ChatResponse, ReasoningRequest, ToolDef, tool_result_content,
};
use super::tools::{Tool, ToolCtx};
use crate::runs::{TRACE_CALL, TRACE_COMPACT, TRACE_ERROR, TRACE_REASONING, TRACE_RESULT};

/// Estimated token count at which the harness compacts the conversation.
pub const CONTEXT_TOKEN_LIMIT: usize = 256_000;
/// Number of most recent assistant turns retained verbatim when compacting.
pub const COMPACT_KEEP_TURNS: usize = 3;
/// Rough bytes-per-token ratio used to estimate conversation size.
const COMPACT_CHARS_PER_TOKEN: usize = 4;

const COMPACTION_SYSTEM_PROMPT: &str = "You compact the transcript of an agent's tool-calling session so the agent can continue in a smaller context. Preserve facts, decisions, tool results, identifiers, names, quotes, statuses, and open threads needed to finish the task. Discard redundancy. Reply with the summary only.";

const COMPACTION_INSTRUCTION: &str = "Summarize the transcript above for the agent's own future reference. Keep concrete details (ids, names, quotes, statuses, and work still in progress) and omit chatter.";

const COMPACTION_SUMMARY_PREFIX: &str =
    "Summary of earlier turns compacted to fit the context window:\n\n";

/// Per-workflow completion settings. Empty fields fall back to the client's
/// configured defaults.
#[derive(Default)]
pub struct HarnessOptions {
    pub model: String,
    pub reasoning: Option<ReasoningRequest>,
    pub deadline: Option<Instant>,
}

/// Initial system and task messages for a fresh harness conversation.
pub struct HarnessPrompt<'a> {
    pub system: &'a str,
    pub task: &'a str,
}

/// Drives a minimal tool-calling loop over a fresh system/task conversation.
#[cfg(test)]
pub fn run_harness(
    client: &dyn LlmClient,
    context: &mut ToolCtx,
    system: &str,
    task: &str,
    tools: Vec<Tool>,
    max_turns: i64,
    trace: &mut dyn FnMut(&str, &str),
) -> Result<String, String> {
    run_harness_with_options(
        client,
        context,
        HarnessPrompt { system, task },
        tools,
        max_turns,
        trace,
        HarnessOptions::default(),
    )
}

pub fn run_harness_with_options(
    client: &dyn LlmClient,
    context: &mut ToolCtx,
    prompt: HarnessPrompt<'_>,
    tools: Vec<Tool>,
    max_turns: i64,
    trace: &mut dyn FnMut(&str, &str),
    opts: HarnessOptions,
) -> Result<String, String> {
    let messages = vec![
        ChatMessage::system(prompt.system),
        ChatMessage::user(prompt.task),
    ];
    run_harness_messages(
        client,
        context,
        messages,
        tools,
        max_turns,
        HarnessCallbacks {
            on_trace: trace,
            on_delta: None,
        },
        opts,
    )
}

/// Callbacks for harness progress tracing and optional streamed content.
pub struct HarnessCallbacks<'a> {
    pub on_trace: &'a mut dyn FnMut(&str, &str),
    pub on_delta: Option<&'a mut dyn FnMut(&str)>,
}

/// Drives the tool-calling loop over an existing conversation. Supplying
/// `on_delta` selects streaming completions and streams assistant content.
pub fn run_harness_messages(
    client: &dyn LlmClient,
    context: &mut ToolCtx,
    mut messages: Vec<ChatMessage>,
    tools: Vec<Tool>,
    max_turns: i64,
    callbacks: HarnessCallbacks<'_>,
    opts: HarnessOptions,
) -> Result<String, String> {
    let mut handlers: Vec<(String, Tool)> = Vec::with_capacity(tools.len());
    let mut defs: Vec<ToolDef> = Vec::with_capacity(tools.len());
    for tool in tools {
        let def = tool.def.clone();
        handlers.push((def.function.name.clone(), tool));
        defs.push(def);
    }
    let trace = callbacks.on_trace;
    let mut on_delta = callbacks.on_delta;

    for turn in 0..max_turns.max(0) {
        if let Some(deadline) = opts.deadline
            && Instant::now() >= deadline
        {
            return Err("context deadline exceeded".into());
        }
        let compacted = compact_messages(
            client,
            &messages,
            CONTEXT_TOKEN_LIMIT,
            COMPACT_KEEP_TURNS,
            trace,
        )?;
        messages = compacted;

        let request = ChatRequest {
            model: opts.model.clone(),
            messages: messages.clone(),
            tools: defs.clone(),
            reasoning: opts.reasoning.clone(),
            provider: None,
            stream: false,
        };
        let response: ChatResponse = if let Some(callback) = on_delta.as_mut() {
            client.complete_stream(request, &mut **callback)?
        } else {
            client.complete(request)?
        };

        let Some(choice) = response.choices.into_iter().next() else {
            return Err("model returned no choices".into());
        };
        let msg = choice.message;
        messages.push(msg.clone());

        let text = msg.content.trim();
        if !text.is_empty() {
            trace(TRACE_REASONING, text);
        }
        if msg.tool_calls.is_empty() {
            return Ok(msg.content);
        }

        for call in &msg.tool_calls {
            let found = handlers
                .iter()
                .find(|(name, _)| *name == call.function.name);
            let Some((_, tool)) = found else {
                trace(TRACE_ERROR, &format!("unknown tool {}", call.function.name));
                let data = with_turn_budget(
                    json!({"error": format!("unknown tool {}", call.function.name)}),
                    turn,
                    max_turns,
                );
                messages.push(ChatMessage::tool(
                    call.id.clone(),
                    tool_result_content(&data),
                ));
                continue;
            };
            let mut args = call.function.arguments.clone();
            if args.is_empty() {
                args = "{}".into();
            }
            trace(
                TRACE_CALL,
                &format!("{} {}", call.function.name, truncate_trace(&args, 500)),
            );
            match (tool.run)(context, &args) {
                Ok(result) => {
                    let encoded = result.to_string();
                    trace(
                        TRACE_RESULT,
                        &format!("{}: {}", call.function.name, truncate_trace(&encoded, 800)),
                    );
                    let data = with_turn_budget(result, turn, max_turns);
                    messages.push(ChatMessage::tool(
                        call.id.clone(),
                        tool_result_content(&data),
                    ));
                }
                Err(error) => {
                    trace(TRACE_ERROR, &format!("{}: {}", call.function.name, error));
                    let data = with_turn_budget(json!({"error": error}), turn, max_turns);
                    messages.push(ChatMessage::tool(
                        call.id.clone(),
                        tool_result_content(&data),
                    ));
                }
            }
        }
    }
    Err(format!("reached the {max_turns} turn limit"))
}

/// Annotates every tool result with the run's total turn budget and how many
/// turns remain, so the model can pace itself.
pub fn with_turn_budget(data: Value, turn: i64, max_turns: i64) -> Value {
    let mut payload: Map<String, Value> = match data {
        Value::Object(map) => map,
        other => {
            let mut map = Map::new();
            map.insert("result".into(), other);
            map
        }
    };
    let used = turn + 1;
    let remaining = (max_turns - used).max(0);
    payload.insert("turn".into(), json!(used));
    payload.insert("turn_budget".into(), json!(max_turns));
    payload.insert("turns_remaining".into(), json!(remaining));
    Value::Object(payload)
}

fn truncate_trace(value: &str, limit: usize) -> String {
    if value.len() <= limit {
        return value.to_string();
    }
    let truncated: String = value.chars().take(limit).collect();
    format!("{truncated}…")
}

// ---------------------------------------------------------------------------
// Context compaction
// ---------------------------------------------------------------------------

/// Approximates the token count of a conversation as len/4 over roles, content,
/// tool arguments and tool call metadata.
pub fn estimate_context_tokens(messages: &[ChatMessage]) -> usize {
    let mut total = 0usize;
    for message in messages {
        total += message.role.len() + message.content.len() + message.tool_call_id.len();
        for call in &message.tool_calls {
            total += call.id.len()
                + call.kind.len()
                + call.function.name.len()
                + call.function.arguments.len();
        }
    }
    total / COMPACT_CHARS_PER_TOKEN
}

/// Returns the index at which the most recent `keep_turns` assistant turns
/// begin, so compaction never splits an assistant call from its tool results.
pub fn compaction_cut(messages: &[ChatMessage], keep_turns: usize) -> usize {
    let mut seen = 0usize;
    for i in (0..messages.len()).rev() {
        if messages[i].role != "assistant" {
            continue;
        }
        seen += 1;
        if seen == keep_turns {
            return i;
        }
    }
    0
}

/// Keeps a conversation within the model's context window. Once the estimated
/// token count reaches `limit`, older turns are summarized into a single
/// message and the most recent turns are kept verbatim. The system prompt and
/// original task are always preserved.
pub fn compact_messages(
    client: &dyn LlmClient,
    messages: &[ChatMessage],
    limit: usize,
    keep_turns: usize,
    trace: &mut dyn FnMut(&str, &str),
) -> Result<Vec<ChatMessage>, String> {
    let tokens = estimate_context_tokens(messages);
    if limit == 0 || tokens < limit {
        return Ok(messages.to_vec());
    }
    let cut = compaction_cut(messages, keep_turns);
    if cut <= 2 {
        return Ok(messages.to_vec());
    }
    let old = &messages[2..cut];
    trace(
        TRACE_COMPACT,
        &format!(
            "context ~{tokens} tokens (limit {limit}); summarizing {} earlier messages, keeping the last {keep_turns} turns verbatim",
            old.len()
        ),
    );
    let summary =
        summarize_messages(client, old).map_err(|err| format!("compact context: {err}"))?;
    let mut compacted = Vec::with_capacity(messages.len() - old.len() + 1);
    compacted.push(messages[0].clone());
    compacted.push(messages[1].clone());
    compacted.push(ChatMessage::system(format!(
        "{COMPACTION_SUMMARY_PREFIX}{summary}"
    )));
    compacted.extend_from_slice(&messages[cut..]);
    Ok(compacted)
}

/// Asks the model to condense the given messages into a single summary. The
/// transcript is flattened to text so the request cannot fail on tool
/// call/result pairing.
fn summarize_messages(client: &dyn LlmClient, messages: &[ChatMessage]) -> Result<String, String> {
    let prompt = format!("{COMPACTION_INSTRUCTION}\n\n{}", transcript(messages));
    let response = client.complete(ChatRequest {
        model: String::new(),
        messages: vec![
            ChatMessage::system(COMPACTION_SYSTEM_PROMPT),
            ChatMessage::user(prompt),
        ],
        tools: Vec::new(),
        reasoning: None,
        provider: None,
        stream: false,
    })?;
    let Some(choice) = response.choices.into_iter().next() else {
        return Err("model returned no choices".into());
    };
    let summary = choice.message.content.trim().to_string();
    if summary.is_empty() {
        return Err("model returned an empty summary".into());
    }
    Ok(summary)
}

fn transcript(messages: &[ChatMessage]) -> String {
    let mut out = String::new();
    for message in messages {
        let text = message.content.trim();
        if !text.is_empty() {
            out.push_str(&format!("{}: {}\n", message.role.to_uppercase(), text));
        }
        for call in &message.tool_calls {
            out.push_str(&format!(
                "TOOL CALL {}({})\n",
                call.function.name, call.function.arguments
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::ai::protocol::{ChatChoice, ToolCall, ToolCallFunction, ToolDef, ToolSchema};
    use crate::ai::tools::{Tool, ToolCtx};

    fn echo_handler(_ctx: &mut ToolCtx, _args: &str) -> Result<Value, String> {
        Ok(json!({"ok": true}))
    }

    fn echo_tool() -> Tool {
        Tool {
            def: ToolDef {
                kind: "function".into(),
                function: ToolSchema {
                    name: "echo".into(),
                    description: "Echo args".into(),
                    parameters: json!({"type": "object", "properties": {}}),
                },
            },
            run: echo_handler,
        }
    }

    struct MockClient {
        responses: Mutex<Vec<ChatResponse>>,
        requests: Mutex<Vec<ChatRequest>>,
    }

    impl MockClient {
        fn new(responses: Vec<ChatResponse>) -> Self {
            Self {
                responses: Mutex::new(responses),
                requests: Mutex::new(Vec::new()),
            }
        }
    }

    impl LlmClient for MockClient {
        fn complete(&self, req: ChatRequest) -> Result<ChatResponse, String> {
            self.requests.lock().unwrap().push(req);
            let mut responses = self.responses.lock().unwrap();
            if responses.is_empty() {
                return Err("no scripted response".into());
            }
            Ok(responses.remove(0))
        }

        fn complete_stream(
            &self,
            req: ChatRequest,
            on_delta: &mut dyn FnMut(&str),
        ) -> Result<ChatResponse, String> {
            let response = self.complete(req)?;
            if let Some(choice) = response.choices.first()
                && !choice.message.content.is_empty()
            {
                on_delta(&choice.message.content);
            }
            Ok(response)
        }
    }

    fn text_response(text: &str) -> ChatResponse {
        ChatResponse {
            choices: vec![ChatChoice {
                message: ChatMessage::assistant(text, Vec::new()),
                finish_reason: String::new(),
            }],
            error: None,
        }
    }

    fn tool_response(id: &str, name: &str, args: &str) -> ChatResponse {
        ChatResponse {
            choices: vec![ChatChoice {
                message: ChatMessage::assistant(
                    "",
                    vec![ToolCall {
                        id: id.into(),
                        kind: "function".into(),
                        function: ToolCallFunction {
                            name: name.into(),
                            arguments: args.into(),
                        },
                    }],
                ),
                finish_reason: "tool_calls".into(),
            }],
            error: None,
        }
    }

    #[test]
    fn estimate_uses_quarter_length() {
        let messages = vec![
            ChatMessage::system("a".repeat(40)),
            ChatMessage::user("b".repeat(40)),
        ];
        let want = ("system".len() + 40 + "user".len() + 40) / 4;
        assert_eq!(estimate_context_tokens(&messages), want);
    }

    #[test]
    fn compact_summarizes_old_turns() {
        let client = MockClient::new(vec![text_response("summary of earlier work")]);
        let mut messages = vec![ChatMessage::system("sys"), ChatMessage::user("task")];
        for i in 1..=4 {
            let id = i.to_string();
            messages.push(ChatMessage::assistant(
                "",
                vec![ToolCall {
                    id: id.clone(),
                    kind: "function".into(),
                    function: ToolCallFunction {
                        name: "story_overview".into(),
                        arguments: "{}".into(),
                    },
                }],
            ));
            messages.push(ChatMessage::tool(id, format!("result {i}")));
        }
        let mut kinds = Vec::new();
        let compacted = compact_messages(&client, &messages, 1, 3, &mut |kind, _| {
            kinds.push(kind.to_string());
        })
        .unwrap();
        assert_eq!(kinds, vec![TRACE_COMPACT]);
        assert_eq!(compacted.len(), 9);
        assert_eq!(compacted[0].content, "sys");
        assert_eq!(compacted[1].content, "task");
        assert_eq!(compacted[2].role, "system");
        assert!(compacted[2].content.contains("summary of earlier work"));
        assert_eq!(compacted[3].tool_calls[0].id, "2");
        assert_eq!(compacted[4].tool_call_id, "2");
        assert_eq!(compacted[8].tool_call_id, "4");
        let requests = client.requests.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert!(requests[0].messages[1].content.contains("result 1"));
    }

    #[test]
    fn below_limit_is_noop() {
        let client = MockClient::new(Vec::new());
        let messages = vec![ChatMessage::system("sys"), ChatMessage::user("task")];
        let got = compact_messages(&client, &messages, 1_000_000, 3, &mut |_, _| {}).unwrap();
        assert_eq!(got.len(), messages.len());
        assert_eq!(client.requests.lock().unwrap().len(), 0);
    }

    #[test]
    fn harness_annotates_tool_results_with_turn_budget() {
        let client = MockClient::new(vec![tool_response("1", "echo", "{}"), text_response("ok")]);
        let mut ctx = ToolCtx::test_ctx();
        let tools = vec![echo_tool()];
        let mut summary = String::new();
        let text = run_harness(
            &client,
            &mut ctx,
            "sys",
            "task",
            tools,
            5,
            &mut |kind, text| {
                if kind == TRACE_RESULT {
                    summary = text.to_string();
                }
            },
        )
        .unwrap();
        assert_eq!(text, "ok");
        assert!(summary.contains("echo"));
        let requests = client.requests.lock().unwrap();
        assert!(requests.len() >= 2);
        let tool_message = requests[1]
            .messages
            .iter()
            .find(|message| message.role == "tool")
            .expect("tool result");
        let value: Value = serde_json::from_str(&tool_message.content).unwrap();
        assert_eq!(value["turn"], 1);
        assert_eq!(value["turn_budget"], 5);
        assert_eq!(value["turns_remaining"], 4);
    }
}
