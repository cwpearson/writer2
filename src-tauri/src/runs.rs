use std::collections::HashMap;
use std::sync::Mutex;

use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::db;
use crate::models::{Run, TraceEntry};

pub const RUN_QUEUED: &str = "queued";
pub const RUN_RUNNING: &str = "running";
pub const RUN_SUCCEEDED: &str = "succeeded";
pub const RUN_FAILED: &str = "failed";

pub const TRACE_REASONING: &str = "reasoning";
pub const TRACE_CALL: &str = "call";
pub const TRACE_RESULT: &str = "result";
pub const TRACE_ERROR: &str = "error";
pub const TRACE_STATUS: &str = "status";
pub const TRACE_COMPACT: &str = "compact";

pub const WORKFLOW_CHARACTERS: &str = "characters";
pub const WORKFLOW_PLOT: &str = "plot";
pub const WORKFLOW_WHATS_NEXT: &str = "whats_next";
pub const WORKFLOW_CHAT: &str = "chat";

const MAX_RUN_LOG_LINES: usize = 1000;

#[derive(Debug, Clone, Serialize)]
pub struct RunEvent {
    pub run_id: String,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run: Option<Run>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entry: Option<TraceEntry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

struct Inner {
    runs: HashMap<String, Run>,
    order: Vec<String>,
}

pub struct RunRegistry {
    app: AppHandle,
    inner: Mutex<Inner>,
}

impl RunRegistry {
    pub fn new(app: AppHandle) -> Self {
        Self {
            app,
            inner: Mutex::new(Inner {
                runs: HashMap::new(),
                order: Vec::new(),
            }),
        }
    }

    fn emit(&self, event: RunEvent) {
        let _ = self.app.emit("ai-run", event);
    }

    pub fn create(&self, story_id: i64, workflow: &str) -> Run {
        let run = Run {
            id: uuid::Uuid::new_v4().simple().to_string(),
            story_id,
            chat_id: None,
            workflow: workflow.to_string(),
            status: RUN_QUEUED.into(),
            log: Vec::new(),
            content: String::new(),
            summary: String::new(),
            error: String::new(),
            started_at: db::now(),
            finished_at: None,
        };
        let mut inner = self.inner.lock().unwrap();
        inner.runs.insert(run.id.clone(), run.clone());
        inner.order.push(run.id.clone());
        while inner.order.len() > 50 {
            let oldest = inner.order.remove(0);
            inner.runs.remove(&oldest);
        }
        run
    }

    pub fn create_chat(&self, story_id: i64, chat_id: i64, workflow: &str) -> Run {
        let mut run = self.create(story_id, workflow);
        run.chat_id = Some(chat_id);
        let mut inner = self.inner.lock().unwrap();
        if let Some(stored) = inner.runs.get_mut(&run.id) {
            stored.chat_id = Some(chat_id);
        }
        run
    }

    pub fn get(&self, id: &str) -> Option<Run> {
        self.inner.lock().unwrap().runs.get(id).cloned()
    }

    pub fn latest(&self, story_id: i64, workflow: &str) -> Option<Run> {
        let inner = self.inner.lock().unwrap();
        inner
            .order
            .iter()
            .rev()
            .filter_map(|id| inner.runs.get(id))
            .find(|run| run.story_id == story_id && run.workflow == workflow)
            .cloned()
    }

    pub fn latest_for_chat(&self, chat_id: i64) -> Option<Run> {
        let inner = self.inner.lock().unwrap();
        inner
            .order
            .iter()
            .rev()
            .filter_map(|id| inner.runs.get(id))
            .find(|run| run.chat_id == Some(chat_id))
            .cloned()
    }

    pub fn has_active(&self) -> bool {
        let inner = self.inner.lock().unwrap();
        inner
            .runs
            .values()
            .any(|run| run.status == RUN_QUEUED || run.status == RUN_RUNNING)
    }

    pub fn clear(&self) {
        let mut inner = self.inner.lock().unwrap();
        inner.runs.clear();
        inner.order.clear();
    }

    pub fn active_for_chat(&self, chat_id: i64) -> bool {
        let inner = self.inner.lock().unwrap();
        inner.runs.values().any(|run| {
            run.chat_id == Some(chat_id) && (run.status == RUN_QUEUED || run.status == RUN_RUNNING)
        })
    }

    pub fn set_status(&self, id: &str, status: &str) {
        let mut inner = self.inner.lock().unwrap();
        if let Some(run) = inner.runs.get_mut(id) {
            run.status = status.to_string();
        }
    }

    pub fn append(&self, id: &str, kind: &str, text: &str) {
        let mut inner = self.inner.lock().unwrap();
        let Some(run) = inner.runs.get_mut(id) else {
            return;
        };
        let entry = TraceEntry {
            kind: kind.to_string(),
            text: text.to_string(),
        };
        run.log.push(entry.clone());
        if run.log.len() > MAX_RUN_LOG_LINES {
            let excess = run.log.len() - MAX_RUN_LOG_LINES;
            run.log.drain(0..excess);
        }
        drop(inner);
        self.emit(RunEvent {
            run_id: id.to_string(),
            kind: "trace".into(),
            run: None,
            entry: Some(entry),
            text: None,
        });
    }

    pub fn append_content(&self, id: &str, text: &str) {
        let mut inner = self.inner.lock().unwrap();
        let Some(run) = inner.runs.get_mut(id) else {
            return;
        };
        run.content.push_str(text);
        drop(inner);
        self.emit(RunEvent {
            run_id: id.to_string(),
            kind: "delta".into(),
            run: None,
            entry: None,
            text: Some(text.to_string()),
        });
    }

    pub fn finish(&self, id: &str, status: &str, summary: &str, error: &str) {
        let finished_run;
        {
            let mut inner = self.inner.lock().unwrap();
            let Some(run) = inner.runs.get_mut(id) else {
                return;
            };
            run.status = status.to_string();
            run.summary = summary.to_string();
            run.error = error.to_string();
            run.finished_at = Some(db::now());
            if !error.is_empty() {
                run.log.push(TraceEntry {
                    kind: TRACE_ERROR.into(),
                    text: error.to_string(),
                });
            }
            finished_run = run.clone();
        }
        self.emit(RunEvent {
            run_id: id.to_string(),
            kind: "done".into(),
            run: Some(finished_run),
            entry: None,
            text: None,
        });
    }
}
