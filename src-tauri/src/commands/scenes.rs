use serde::Serialize;
use tauri::State;

use crate::models::{CreateSceneResponse, SaveSceneResponse, StoryEditorPage, TrashSceneResponse};
use crate::services::scenes::{
    SavedScene, SceneSaveInput, create_scene_in, delete_scene_forever_in, empty_trash_in,
    load_editor_page, reorder_scenes_in, restore_scene_in, save_scenes_in, trash_scene_in,
};
use crate::state::AppState;

#[derive(Debug, Serialize)]
pub struct SaveScenesResponse {
    pub scenes: Vec<SavedScene>,
}

#[tauri::command]
pub fn get_story_editor(
    state: State<'_, AppState>,
    story_id: i64,
    scene_id: Option<i64>,
) -> Result<StoryEditorPage, String> {
    let conn = state.db.lock().unwrap();
    load_editor_page(&conn, state.ai_enabled(), story_id, scene_id)
}

#[tauri::command]
pub fn get_scene(
    state: State<'_, AppState>,
    story_id: i64,
    scene_id: Option<i64>,
) -> Result<StoryEditorPage, String> {
    get_story_editor(state, story_id, scene_id)
}

#[tauri::command]
pub fn create_scene(
    state: State<'_, AppState>,
    story_id: i64,
) -> Result<CreateSceneResponse, String> {
    let conn = state.db.lock().unwrap();
    let id = create_scene_in(&conn, story_id)?;
    Ok(CreateSceneResponse { id })
}

#[tauri::command]
pub fn reorder_scenes(
    state: State<'_, AppState>,
    story_id: i64,
    scene_ids: Vec<i64>,
) -> Result<(), String> {
    let mut conn = state.db.lock().unwrap();
    reorder_scenes_in(&mut conn, story_id, &scene_ids)
}

#[tauri::command]
pub fn save_scenes(
    state: State<'_, AppState>,
    story_id: i64,
    scenes: Vec<SceneSaveInput>,
) -> Result<SaveScenesResponse, String> {
    let mut conn = state.db.lock().unwrap();
    let saved = save_scenes_in(&mut conn, story_id, scenes)?;
    Ok(SaveScenesResponse { scenes: saved })
}

#[tauri::command]
pub fn save_scene(
    state: State<'_, AppState>,
    story_id: i64,
    scene_id: i64,
    delta: String,
    notes_delta: String,
) -> Result<SaveSceneResponse, String> {
    let mut conn = state.db.lock().unwrap();
    let saved = save_scenes_in(
        &mut conn,
        story_id,
        vec![SceneSaveInput {
            scene_id,
            delta,
            notes_delta,
        }],
    )?;
    let scene = saved
        .into_iter()
        .next()
        .ok_or_else(|| "not found".to_string())?;
    Ok(SaveSceneResponse {
        version: scene.version,
        updated_at: scene.updated_at,
        word_count: scene.word_count,
    })
}

#[tauri::command]
pub fn trash_scene(
    state: State<'_, AppState>,
    story_id: i64,
    scene_id: i64,
) -> Result<TrashSceneResponse, String> {
    let mut conn = state.db.lock().unwrap();
    let replacement_id = trash_scene_in(&mut conn, story_id, scene_id)?;
    Ok(TrashSceneResponse { replacement_id })
}

#[tauri::command]
pub fn restore_scene(
    state: State<'_, AppState>,
    story_id: i64,
    scene_id: i64,
) -> Result<(), String> {
    let mut conn = state.db.lock().unwrap();
    restore_scene_in(&mut conn, story_id, scene_id)
}

#[tauri::command]
pub fn delete_scene_forever(
    state: State<'_, AppState>,
    story_id: i64,
    scene_id: i64,
) -> Result<(), String> {
    let conn = state.db.lock().unwrap();
    delete_scene_forever_in(&conn, &state.paths.media_dir, story_id, scene_id)
}

#[tauri::command]
pub fn empty_trash(state: State<'_, AppState>, story_id: i64) -> Result<(), String> {
    let conn = state.db.lock().unwrap();
    empty_trash_in(&conn, &state.paths.media_dir, story_id)
}
