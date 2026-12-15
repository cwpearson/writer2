use rusqlite::Connection;
use tauri::State;

use crate::models::{RestoreSnapshotResponse, Scene, Snapshot, SnapshotsPage};
use crate::services::snapshots as snapshot_service;
use crate::state::AppState;
use crate::status::load_scene;

#[tauri::command]
pub fn list_snapshots(state: State<'_, AppState>, story_id: i64) -> Result<SnapshotsPage, String> {
    let conn = state.db.lock().unwrap();
    snapshot_service::list_snapshots(&conn, story_id)
}

#[tauri::command]
pub fn create_snapshot(
    state: State<'_, AppState>,
    story_id: i64,
    note: String,
) -> Result<Snapshot, String> {
    let mut conn = state.db.lock().unwrap();
    snapshot_service::create_snapshot(&mut conn, &state.paths.media_dir, story_id, &note)
}

#[tauri::command]
pub fn restore_snapshot(
    state: State<'_, AppState>,
    story_id: i64,
    snapshot_id: i64,
) -> Result<RestoreSnapshotResponse, String> {
    let mut conn = state.db.lock().unwrap();
    let scene_id = snapshot_service::restore_snapshot(
        &mut conn,
        &state.paths.media_dir,
        story_id,
        snapshot_id,
    )?;
    Ok(RestoreSnapshotResponse { ok: true, scene_id })
}

#[tauri::command]
pub fn delete_snapshot(
    state: State<'_, AppState>,
    story_id: i64,
    snapshot_id: i64,
) -> Result<(), String> {
    let conn = state.db.lock().unwrap();
    snapshot_service::delete_snapshot(&conn, &state.paths.media_dir, story_id, snapshot_id)
}

// Keep load_scene referenced for symmetry with other modules.
#[allow(dead_code)]
fn _keep(conn: &Connection, id: i64) -> rusqlite::Result<Option<Scene>> {
    load_scene(conn, id)
}
