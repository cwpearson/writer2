use std::path::PathBuf;

use tauri::State;

use crate::backup::service;
use crate::models::ExportDataResponse;
use crate::state::AppState;

#[tauri::command]
pub async fn export_data(
    state: State<'_, AppState>,
    destination: String,
) -> Result<ExportDataResponse, String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let destination = PathBuf::from(destination);
        if destination.as_os_str().is_empty() {
            return Err("Choose a file to save the export to".into());
        }
        let conn = state.db.lock().unwrap();
        service::create_export(&conn, &state.paths, &destination)
    })
    .await
    .map_err(|err| err.to_string())?
}

#[tauri::command]
pub async fn import_data(state: State<'_, AppState>, source: String) -> Result<(), String> {
    if state.runs.has_active() {
        return Err("Wait for AI runs to finish before importing".into());
    }
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let source = PathBuf::from(source);
        if source.as_os_str().is_empty() {
            return Err("Choose an export file to import".into());
        }
        let mut conn = state.db.lock().unwrap();
        service::import_archive(&mut conn, &state.paths, &state.settings, &source)?;
        state.runs.clear();
        Ok(())
    })
    .await
    .map_err(|err| err.to_string())?
}
