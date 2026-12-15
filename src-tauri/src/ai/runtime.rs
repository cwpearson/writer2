use std::time::Duration;

use crate::models::{Run, Settings};
use crate::runs::{RUN_FAILED, RUN_RUNNING, RUN_SUCCEEDED};
use crate::state::AppState;

pub const MAX_RUN_DURATION: Duration = Duration::from_secs(4 * 60 * 60);

/// Creates a run and starts its worker thread. A spawn failure is recorded on
/// the run with the same message for every workflow.
pub fn spawn_ai_run<F>(
    state: &AppState,
    story_id: i64,
    workflow: &str,
    thread_name: &str,
    chat_id: Option<i64>,
    execute: F,
) -> Run
where
    F: FnOnce(&AppState, &str) + Send + 'static,
{
    let run = match chat_id {
        Some(chat_id) => state.runs.create_chat(story_id, chat_id, workflow),
        None => state.runs.create(story_id, workflow),
    };
    let worker_state = state.clone();
    let run_id = run.id.clone();
    if let Err(err) = std::thread::Builder::new()
        .name(thread_name.into())
        .spawn(move || execute(&worker_state, &run_id))
    {
        state.runs.finish(
            &run.id,
            RUN_FAILED,
            "",
            &format!("could not start AI worker: {err}"),
        );
    }
    run
}

/// Sets a run to running on construction and records its final success or
/// failure when finished.
pub struct RunLifecycle<'a> {
    state: &'a AppState,
    run_id: &'a str,
}

impl<'a> RunLifecycle<'a> {
    pub fn start(state: &'a AppState, run_id: &'a str) -> Self {
        state.runs.set_status(run_id, RUN_RUNNING);
        Self { state, run_id }
    }

    pub fn finish(self, result: Result<String, String>) {
        match result {
            Ok(summary) => self
                .state
                .runs
                .finish(self.run_id, RUN_SUCCEEDED, &summary, ""),
            Err(error) => self.state.runs.finish(self.run_id, RUN_FAILED, "", &error),
        }
    }
}

pub fn run_budget(settings: &Settings, turns: i64) -> Duration {
    let seconds =
        (settings.request_timeout_seconds.max(1) as u64).saturating_mul(turns.max(1) as u64);
    Duration::from_secs(seconds).min(MAX_RUN_DURATION)
}

pub fn model_or_default(configured: &str, default: &str) -> String {
    if configured.trim().is_empty() {
        default.to_string()
    } else {
        configured.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{DEFAULT_CHAT_MODEL, DEFAULT_WHATS_NEXT_MODEL};

    #[test]
    fn budget_is_capped_at_four_hours() {
        let settings = Settings {
            request_timeout_seconds: 3600,
            ..Settings::default()
        };
        assert_eq!(run_budget(&settings, 2), Duration::from_secs(7200));
        assert_eq!(run_budget(&settings, 99), MAX_RUN_DURATION);
        assert_eq!(
            run_budget(&settings, 1),
            Duration::from_secs(3600).min(MAX_RUN_DURATION)
        );
    }

    #[test]
    fn model_falls_back_to_default_when_blank() {
        assert_eq!(
            model_or_default("  ", DEFAULT_WHATS_NEXT_MODEL),
            DEFAULT_WHATS_NEXT_MODEL
        );
        assert_eq!(model_or_default("", DEFAULT_CHAT_MODEL), DEFAULT_CHAT_MODEL);
        assert_eq!(
            model_or_default("custom/model", DEFAULT_WHATS_NEXT_MODEL),
            "custom/model"
        );
    }
}
