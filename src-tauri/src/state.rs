use std::sync::{Arc, Mutex};

use rusqlite::Connection;

use crate::config::{Paths, save_settings};
use crate::models::Settings;
use crate::runs::RunRegistry;

#[derive(Clone)]
pub struct AppState {
    pub db: Arc<Mutex<Connection>>,
    pub settings: Arc<Mutex<Settings>>,
    pub paths: Arc<Paths>,
    pub runs: Arc<RunRegistry>,
    pub http: reqwest::Client,
}

impl AppState {
    pub fn new(db: Connection, settings: Settings, paths: Paths, runs: RunRegistry) -> Self {
        let timeout =
            std::time::Duration::from_secs(settings.request_timeout_seconds.max(1) as u64);
        let http = reqwest::Client::builder()
            .timeout(timeout)
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            db: Arc::new(Mutex::new(db)),
            settings: Arc::new(Mutex::new(settings)),
            paths: Arc::new(paths),
            runs: Arc::new(runs),
            http,
        }
    }

    pub fn settings(&self) -> Settings {
        self.settings.lock().unwrap().clone()
    }

    pub fn ai_enabled(&self) -> bool {
        self.settings.lock().unwrap().ai_enabled()
    }

    pub fn save_settings(&self, next: Settings) -> Result<(), String> {
        save_settings(&self.paths.config_path, &next).map_err(|err| err.to_string())?;
        *self.settings.lock().unwrap() = next;
        Ok(())
    }
}
