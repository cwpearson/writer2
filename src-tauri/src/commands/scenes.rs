use std::fs;

use rusqlite::params;
use tauri::State;

use crate::commands::{insert_scene, require_active_story, touch_story};
use crate::db;
use crate::delta::{delta_text, first_n, plain_delta, valid_delta, word_count};
use crate::models::{CreateSceneResponse, SaveSceneResponse, StoryEditorPage, TrashSceneResponse};
use crate::state::AppState;
use crate::status::{active_scenes, load_scene, trashed_scenes};

fn editor_page(
    conn: &rusqlite::Connection,
    ai_enabled: bool,
    story_id: i64,
    scene_id: Option<i64>,
) -> Result<StoryEditorPage, String> {
    let story = require_active_story(conn, story_id)?;
    let scenes = active_scenes(conn, story_id).map_err(|err| err.to_string())?;
    let trashed = trashed_scenes(conn, story_id).map_err(|err| err.to_string())?;
    let requested = scene_id.and_then(|id| scenes.iter().find(|scene| scene.id == id).cloned());
    let scene = requested
        .or_else(|| scenes.first().cloned())
        .ok_or_else(|| "not found".to_string())?;
    Ok(StoryEditorPage {
        story,
        scene,
        scenes,
        trashed_scenes: trashed,
        ai_enabled,
        max_upload_mb: 10,
    })
}

#[tauri::command]
pub fn get_story_editor(
    state: State<'_, AppState>,
    story_id: i64,
    scene_id: Option<i64>,
) -> Result<StoryEditorPage, String> {
    let conn = state.db.lock().unwrap();
    editor_page(&conn, state.ai_enabled(), story_id, scene_id)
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
    require_active_story(&conn, story_id)?;
    let pos = db::next_position(&conn, story_id).map_err(|err| err.to_string())?;
    let scene = insert_scene(&conn, story_id, pos).map_err(|err| err.to_string())?;
    touch_story(&conn, story_id).map_err(|err| err.to_string())?;
    Ok(CreateSceneResponse { id: scene.id })
}

#[tauri::command]
pub fn reorder_scenes(
    state: State<'_, AppState>,
    story_id: i64,
    scene_ids: Vec<i64>,
) -> Result<(), String> {
    let mut conn = state.db.lock().unwrap();
    let scenes = active_scenes(&conn, story_id).map_err(|err| err.to_string())?;
    if scenes.len() != scene_ids.len() {
        return Err("Invalid scene order".into());
    }
    let existing: std::collections::HashSet<i64> = scenes.iter().map(|scene| scene.id).collect();
    let incoming: std::collections::HashSet<i64> = scene_ids.iter().copied().collect();
    if existing != incoming {
        return Err("Invalid scene order".into());
    }
    let tx = conn.transaction().map_err(|err| err.to_string())?;
    for (index, id) in scene_ids.iter().enumerate() {
        tx.execute(
            "UPDATE scenes SET position=?1 WHERE id=?2 AND story_id=?3",
            params![index as i64 + 1, id, story_id],
        )
        .map_err(|err| err.to_string())?;
    }
    touch_story(&tx, story_id).map_err(|err| err.to_string())?;
    tx.commit().map_err(|err| err.to_string())?;
    Ok(())
}

#[tauri::command]
pub fn save_scene(
    state: State<'_, AppState>,
    story_id: i64,
    scene_id: i64,
    delta: String,
    notes_delta: String,
) -> Result<SaveSceneResponse, String> {
    if !valid_delta(&delta) || !plain_delta(&notes_delta) {
        return Err("Invalid editor content".into());
    }
    let conn = state.db.lock().unwrap();
    let Some(scene) = load_scene(&conn, scene_id).map_err(|err| err.to_string())? else {
        return Err("not found".into());
    };
    if scene.story_id != story_id {
        return Err("not found".into());
    }
    let summary = first_n(&delta_text(&delta), 120);
    let now = db::now();
    let changed = conn
        .execute(
            "UPDATE scenes SET body_delta=?1, notes_delta=?2, summary=?3, version=version+1, updated_at=?4
             WHERE id=?5",
            params![delta, notes_delta, summary, now, scene_id],
        )
        .map_err(|err| err.to_string())?;
    if changed == 0 {
        return Err("not found".into());
    }
    touch_story(&conn, story_id).map_err(|err| err.to_string())?;
    let updated = load_scene(&conn, scene_id)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| "not found".to_string())?;
    Ok(SaveSceneResponse {
        version: updated.version,
        updated_at: updated.updated_at,
        word_count: word_count(&delta_text(&delta)),
    })
}

#[tauri::command]
pub fn trash_scene(
    state: State<'_, AppState>,
    story_id: i64,
    scene_id: i64,
) -> Result<TrashSceneResponse, String> {
    let mut conn = state.db.lock().unwrap();
    let tx = conn.transaction().map_err(|err| err.to_string())?;
    let changed = tx
        .execute(
            "UPDATE scenes SET trashed=1, updated_at=?1 WHERE id=?2 AND story_id=?3 AND trashed=0",
            params![db::now(), scene_id, story_id],
        )
        .map_err(|err| err.to_string())?;
    if changed == 0 {
        return Err("not found".into());
    }
    let active: i64 = tx
        .query_row(
            "SELECT COUNT(*) FROM scenes WHERE story_id=?1 AND trashed=0",
            [story_id],
            |row| row.get(0),
        )
        .map_err(|err| err.to_string())?;
    let mut replacement_id = 0;
    if active == 0 {
        replacement_id = insert_scene(&tx, story_id, 1)
            .map_err(|err| err.to_string())?
            .id;
    }
    touch_story(&tx, story_id).map_err(|err| err.to_string())?;
    tx.commit().map_err(|err| err.to_string())?;
    Ok(TrashSceneResponse { replacement_id })
}

#[tauri::command]
pub fn restore_scene(
    state: State<'_, AppState>,
    story_id: i64,
    scene_id: i64,
) -> Result<(), String> {
    let mut conn = state.db.lock().unwrap();
    let tx = conn.transaction().map_err(|err| err.to_string())?;
    let position = db::next_position(&tx, story_id).map_err(|err| err.to_string())?;
    let changed = tx
        .execute(
            "UPDATE scenes SET trashed=0, position=?1, updated_at=?2
             WHERE id=?3 AND story_id=?4 AND trashed=1",
            params![position, db::now(), scene_id, story_id],
        )
        .map_err(|err| err.to_string())?;
    if changed == 0 {
        return Err("not found".into());
    }
    touch_story(&tx, story_id).map_err(|err| err.to_string())?;
    tx.commit().map_err(|err| err.to_string())?;
    Ok(())
}

fn delete_media_files(conn: &rusqlite::Connection, media_dir: &std::path::Path, scene_ids: &[i64]) {
    if scene_ids.is_empty() {
        return;
    }
    let placeholders = std::iter::repeat_n("?", scene_ids.len())
        .collect::<Vec<_>>()
        .join(",");
    let sql = format!("SELECT filename FROM media WHERE scene_id IN ({placeholders})");
    let Ok(mut stmt) = conn.prepare(&sql) else {
        return;
    };
    let params: Vec<&dyn rusqlite::ToSql> = scene_ids
        .iter()
        .map(|id| id as &dyn rusqlite::ToSql)
        .collect();
    if let Ok(rows) = stmt.query_map(params.as_slice(), |row| row.get::<_, String>(0)) {
        for filename in rows.filter_map(Result::ok) {
            let _ = fs::remove_file(media_dir.join(filename));
        }
    }
}

#[tauri::command]
pub fn delete_scene_forever(
    state: State<'_, AppState>,
    story_id: i64,
    scene_id: i64,
) -> Result<(), String> {
    let conn = state.db.lock().unwrap();
    let trashed: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM scenes WHERE id=?1 AND story_id=?2 AND trashed=1",
            params![scene_id, story_id],
            |row| row.get(0),
        )
        .map_err(|err| err.to_string())?;
    if trashed == 0 {
        return Err("not found".into());
    }
    delete_media_files(&conn, &state.paths.media_dir, &[scene_id]);
    conn.execute("DELETE FROM scenes WHERE id=?1", [scene_id])
        .map_err(|err| err.to_string())?;
    touch_story(&conn, story_id).map_err(|err| err.to_string())?;
    Ok(())
}

#[tauri::command]
pub fn empty_trash(state: State<'_, AppState>, story_id: i64) -> Result<(), String> {
    let conn = state.db.lock().unwrap();
    let mut stmt = conn
        .prepare("SELECT id FROM scenes WHERE story_id=?1 AND trashed=1")
        .map_err(|err| err.to_string())?;
    let ids: Vec<i64> = stmt
        .query_map([story_id], |row| row.get(0))
        .map_err(|err| err.to_string())?
        .filter_map(Result::ok)
        .collect();
    drop(stmt);
    if ids.is_empty() {
        return Ok(());
    }
    delete_media_files(&conn, &state.paths.media_dir, &ids);
    let placeholders = std::iter::repeat_n("?", ids.len())
        .collect::<Vec<_>>()
        .join(",");
    let sql = format!("DELETE FROM scenes WHERE id IN ({placeholders})");
    let params: Vec<&dyn rusqlite::ToSql> =
        ids.iter().map(|id| id as &dyn rusqlite::ToSql).collect();
    conn.execute(&sql, params.as_slice())
        .map_err(|err| err.to_string())?;
    touch_story(&conn, story_id).map_err(|err| err.to_string())?;
    Ok(())
}
