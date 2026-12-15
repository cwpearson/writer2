use std::time::Instant;

use chrono::{DateTime, Utc};
use rusqlite::OptionalExtension;

use super::client::{LlmClient, OpenRouterClient, reasoning_config};
use super::harness::{HarnessOptions, HarnessPrompt, run_harness_with_options};
use super::prompts::{
    CHARACTER_SKETCH_SYSTEM_PROMPT, PLOT_SYSTEM_PROMPT, WHATS_NEXT_SYSTEM_PROMPT,
    build_whats_next_prompt, character_task, count_whats_next_headings, plot_task,
};
use super::protocol::{ChatMessage, ChatRequest};
use super::runtime::{RunLifecycle, model_or_default, run_budget, spawn_ai_run};
use super::tools::{ToolCtx, character_harness_tools, plot_harness_tools};
use crate::db;
use crate::models::{DEFAULT_WHATS_NEXT_MODEL, Run, Settings};
use crate::runs::{TRACE_STATUS, WORKFLOW_CHARACTERS, WORKFLOW_PLOT, WORKFLOW_WHATS_NEXT};
use crate::state::AppState;

const MAX_TURNS_CEILING: i64 = 500;
const DEFAULT_TURNS_PER_SCENE: i64 = 20;

// ---------------------------------------------------------------------------
// Launching
// ---------------------------------------------------------------------------

pub fn launch_characters(state: &AppState, story_id: i64) -> Run {
    spawn_ai_run(
        state,
        story_id,
        WORKFLOW_CHARACTERS,
        "ai-characters",
        None,
        move |state, run_id| execute_character_run(state, story_id, run_id),
    )
}

pub fn launch_plot(state: &AppState, story_id: i64) -> Run {
    spawn_ai_run(
        state,
        story_id,
        WORKFLOW_PLOT,
        "ai-plot",
        None,
        move |state, run_id| execute_plot_run(state, story_id, run_id),
    )
}

pub fn launch_whatsnext(state: &AppState, story_id: i64) -> Run {
    spawn_ai_run(
        state,
        story_id,
        WORKFLOW_WHATS_NEXT,
        "ai-whatsnext",
        None,
        move |state, run_id| execute_whats_next_run(state, story_id, run_id),
    )
}

// ---------------------------------------------------------------------------
// Characters and plot (shared harness lifecycle)
// ---------------------------------------------------------------------------

fn execute_character_run(state: &AppState, story_id: i64, run_id: &str) {
    let since = read_watermark(state, "ai_story_states", story_id);
    let max_turns = harness_max_turns(state, story_id);
    execute_harness_run(
        state,
        run_id,
        HarnessWorkflow {
            story_id,
            workflow: WORKFLOW_CHARACTERS,
            since,
            max_turns,
            system: CHARACTER_SKETCH_SYSTEM_PROMPT,
            task: character_task(since),
            tools: character_harness_tools(),
            save_watermark: save_character_watermark,
        },
    );
}

fn execute_plot_run(state: &AppState, story_id: i64, run_id: &str) {
    let since = read_watermark(state, "ai_plot_states", story_id);
    let max_turns = harness_max_turns(state, story_id);
    execute_harness_run(
        state,
        run_id,
        HarnessWorkflow {
            story_id,
            workflow: WORKFLOW_PLOT,
            since,
            max_turns,
            system: PLOT_SYSTEM_PROMPT,
            task: plot_task(since),
            tools: plot_harness_tools(),
            save_watermark: save_plot_watermark,
        },
    );
}

struct HarnessWorkflow<'a> {
    story_id: i64,
    workflow: &'a str,
    since: Option<DateTime<Utc>>,
    max_turns: i64,
    system: &'a str,
    task: String,
    tools: Vec<super::tools::Tool>,
    save_watermark: fn(&AppState, i64) -> Result<(), String>,
}

fn execute_harness_run(state: &AppState, run_id: &str, workflow: HarnessWorkflow<'_>) {
    let lifecycle = RunLifecycle::start(state, run_id);
    let result = run_harness_workflow(state, run_id, workflow);
    lifecycle.finish(result);
}

fn run_harness_workflow(
    state: &AppState,
    run_id: &str,
    workflow: HarnessWorkflow<'_>,
) -> Result<String, String> {
    let HarnessWorkflow {
        story_id,
        workflow,
        since,
        max_turns,
        system,
        task,
        tools,
        save_watermark,
    } = workflow;
    let mut trace = |kind: &str, text: &str| state.runs.append(run_id, kind, text);
    trace(
        TRACE_STATUS,
        &format!("starting {workflow} run with a {max_turns} turn budget"),
    );

    let settings = state.settings();
    let budget = run_budget(&settings, max_turns);
    let deadline = Instant::now() + budget;

    let client = OpenRouterClient::new(state.http.clone(), &settings);
    let mut ctx = ToolCtx::from_state(state, story_id, since);
    let summary = run_harness_with_options(
        &client,
        &mut ctx,
        HarnessPrompt {
            system,
            task: &task,
        },
        tools,
        max_turns,
        &mut trace,
        HarnessOptions {
            deadline: Some(deadline),
            ..HarnessOptions::default()
        },
    )?;
    save_watermark(state, story_id)?;
    Ok(summary)
}

/// Scales the turn budget with story size: more scenes get proportionally more
/// turns, floored at the configured minimum and capped so a run cannot run away.
fn harness_max_turns(state: &AppState, story_id: i64) -> i64 {
    let settings = state.settings();
    let scenes: i64 = {
        let conn = state.db.lock().unwrap();
        conn.query_row(
            "SELECT COUNT(*) FROM scenes WHERE story_id=?1 AND trashed=0",
            [story_id],
            |row| row.get(0),
        )
        .unwrap_or(0)
    };
    let per_scene = if settings.turns_per_scene <= 0 {
        DEFAULT_TURNS_PER_SCENE
    } else {
        settings.turns_per_scene
    };
    let mut turns = scenes.saturating_mul(per_scene);
    if turns < settings.max_turns {
        turns = settings.max_turns;
    }
    if turns < 1 {
        turns = 1;
    }
    turns.min(MAX_TURNS_CEILING)
}

// ---------------------------------------------------------------------------
// Watermarks
// ---------------------------------------------------------------------------

fn read_watermark(state: &AppState, table: &str, story_id: i64) -> Option<DateTime<Utc>> {
    let conn = state.db.lock().unwrap();
    let raw: Option<String> = conn
        .query_row(
            &format!("SELECT last_successful_run_at FROM {table} WHERE story_id=?1"),
            [story_id],
            |row| row.get(0),
        )
        .optional()
        .ok()
        .flatten();
    raw.as_deref().and_then(super::tools::parse_time)
}

fn save_watermark(state: &AppState, table: &str, story_id: i64) -> Result<(), String> {
    let conn = state.db.lock().unwrap();
    conn.execute(
        &format!(
            "INSERT INTO {table} (story_id, last_successful_run_at) VALUES (?1, ?2)
             ON CONFLICT(story_id) DO UPDATE SET last_successful_run_at=excluded.last_successful_run_at"
        ),
        rusqlite::params![story_id, db::now()],
    )
    .map_err(|err| err.to_string())?;
    Ok(())
}

fn save_character_watermark(state: &AppState, story_id: i64) -> Result<(), String> {
    save_watermark(state, "ai_story_states", story_id)
}

fn save_plot_watermark(state: &AppState, story_id: i64) -> Result<(), String> {
    save_watermark(state, "ai_plot_states", story_id)
}

// ---------------------------------------------------------------------------
// Writer's block
// ---------------------------------------------------------------------------

fn execute_whats_next_run(state: &AppState, story_id: i64, run_id: &str) {
    let lifecycle = RunLifecycle::start(state, run_id);
    let settings = state.settings();
    let deadline = Instant::now() + run_budget(&settings, 1);
    let result = run_whats_next(state, story_id, &settings, deadline);
    lifecycle.finish(result);
}

fn run_whats_next(
    state: &AppState,
    story_id: i64,
    settings: &Settings,
    deadline: Instant,
) -> Result<String, String> {
    if Instant::now() >= deadline {
        return Err("context deadline exceeded".into());
    }
    let prompt = {
        let conn = state.db.lock().unwrap();
        build_whats_next_prompt(&conn, story_id)?
    };
    let client = OpenRouterClient::new(state.http.clone(), settings);
    let request = ChatRequest {
        model: model_or_default(&settings.whats_next_model, DEFAULT_WHATS_NEXT_MODEL),
        messages: vec![
            ChatMessage::system(WHATS_NEXT_SYSTEM_PROMPT),
            ChatMessage::user(prompt.clone()),
        ],
        tools: Vec::new(),
        reasoning: reasoning_config("low"),
        provider: None,
        stream: false,
    };
    let response = client.complete(request)?;
    let Some(choice) = response.choices.into_iter().next() else {
        return Err("model returned no choices".into());
    };
    let content = choice.message.content.trim().to_string();
    if content.is_empty() {
        return Err("model returned an empty response".into());
    }
    save_whats_next(state, story_id, &prompt, &content)?;
    Ok(format!(
        "Generated {} suggestions.",
        count_whats_next_headings(&content)
    ))
}

fn save_whats_next(
    state: &AppState,
    story_id: i64,
    prompt: &str,
    response: &str,
) -> Result<(), String> {
    let conn = state.db.lock().unwrap();
    conn.execute(
        "INSERT INTO whats_next_states
         (story_id, prompt, response, last_successful_run_at)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(story_id) DO UPDATE SET
             prompt=excluded.prompt,
             response=excluded.response,
             last_successful_run_at=excluded.last_successful_run_at",
        rusqlite::params![story_id, prompt, response, db::now()],
    )
    .map_err(|err| err.to_string())?;
    Ok(())
}
