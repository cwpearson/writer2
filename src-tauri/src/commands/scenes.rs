use std::collections::HashSet;
use std::fs;

use rusqlite::params;
use serde::{Deserialize, Serialize};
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

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SceneSaveInput {
    pub scene_id: i64,
    pub delta: String,
    pub notes_delta: String,
}

#[derive(Debug, Serialize)]
pub struct SavedScene {
    pub scene_id: i64,
    pub version: i64,
    pub updated_at: String,
    pub word_count: i64,
    pub summary: String,
}

#[derive(Debug, Serialize)]
pub struct SaveScenesResponse {
    pub scenes: Vec<SavedScene>,
}

/// Writes the given scene drafts in one transaction.
///
/// Callers only send scenes the editor considers dirty. Identical content is
/// skipped, and `version` only increments when the scene's text changes, so
/// notes-only and formatting-only saves do not invalidate AI summaries or
/// claim sources.
pub fn save_scenes_in(
    conn: &mut rusqlite::Connection,
    story_id: i64,
    scenes: Vec<SceneSaveInput>,
) -> Result<Vec<SavedScene>, String> {
    require_active_story(conn, story_id)?;
    let mut seen = HashSet::new();
    for input in &scenes {
        if !seen.insert(input.scene_id) {
            return Err("Duplicate scene in save request".into());
        }
        if !valid_delta(&input.delta) || !plain_delta(&input.notes_delta) {
            return Err("Invalid editor content".into());
        }
    }
    if scenes.is_empty() {
        return Ok(Vec::new());
    }

    let tx = conn.transaction().map_err(|err| err.to_string())?;
    let mut saved = Vec::with_capacity(scenes.len());
    let mut touched = false;
    for input in scenes {
        let Some(scene) = load_scene(&tx, input.scene_id).map_err(|err| err.to_string())? else {
            return Err("not found".into());
        };
        if scene.story_id != story_id || scene.trashed {
            return Err("not found".into());
        }

        let text = delta_text(&input.delta);
        let summary = first_n(&text, 120);
        if input.delta != scene.body_delta || input.notes_delta != scene.notes_delta {
            let now = db::now();
            if text != delta_text(&scene.body_delta) {
                tx.execute(
                    "UPDATE scenes SET body_delta=?1, notes_delta=?2, summary=?3, version=version+1, updated_at=?4
                     WHERE id=?5",
                    params![input.delta, input.notes_delta, summary, now, input.scene_id],
                )
                .map_err(|err| err.to_string())?;
            } else {
                tx.execute(
                    "UPDATE scenes SET body_delta=?1, notes_delta=?2, summary=?3, updated_at=?4
                     WHERE id=?5",
                    params![input.delta, input.notes_delta, summary, now, input.scene_id],
                )
                .map_err(|err| err.to_string())?;
            }
            touched = true;
        }

        let updated = load_scene(&tx, input.scene_id)
            .map_err(|err| err.to_string())?
            .ok_or_else(|| "not found".to_string())?;
        saved.push(SavedScene {
            scene_id: updated.id,
            version: updated.version,
            updated_at: updated.updated_at,
            word_count: word_count(&text),
            summary: updated.summary,
        });
    }
    if touched {
        touch_story(&tx, story_id).map_err(|err| err.to_string())?;
    }
    tx.commit().map_err(|err| err.to_string())?;
    Ok(saved)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::EMPTY_DELTA;

    fn test_db() -> rusqlite::Connection {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        db::migrate(&conn).unwrap();
        conn
    }

    fn seed_story(conn: &rusqlite::Connection) -> i64 {
        let now = db::now();
        conn.execute(
            "INSERT INTO stories (id, title, trashed, created_at, updated_at) VALUES (1, 'Story', 0, ?1, ?1)",
            [&now],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO scenes (id, story_id, summary, position, body_delta, notes_delta, version, trashed, created_at, updated_at)
             VALUES (1, 1, '', 1, ?1, ?2, 1, 0, ?3, ?3)",
            params![EMPTY_DELTA, EMPTY_DELTA, now],
        )
        .unwrap();
        1
    }

    fn delta(text: &str) -> String {
        serde_json::json!({"ops": [{"insert": format!("{text}\n")}]}).to_string()
    }

    #[test]
    fn batch_save_writes_and_bumps_changed_text() {
        let mut conn = test_db();
        let story_id = seed_story(&conn);
        let saved = save_scenes_in(
            &mut conn,
            story_id,
            vec![SceneSaveInput {
                scene_id: 1,
                delta: delta("hello world"),
                notes_delta: r#"{"ops":[{"insert":"note\n"}]}"#.into(),
            }],
        )
        .unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].version, 2);
        assert_eq!(saved[0].word_count, 2);
        let version: i64 = conn
            .query_row("SELECT version FROM scenes WHERE id=1", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(version, 2);
    }

    #[test]
    fn notes_only_save_keeps_version() {
        let mut conn = test_db();
        let story_id = seed_story(&conn);
        let body = r#"{"ops":[{"insert":"same\n"}]}"#.to_string();
        save_scenes_in(
            &mut conn,
            story_id,
            vec![SceneSaveInput {
                scene_id: 1,
                delta: body.clone(),
                notes_delta: r#"{"ops":[{"insert":"first\n"}]}"#.into(),
            }],
        )
        .unwrap();
        let saved = save_scenes_in(
            &mut conn,
            story_id,
            vec![SceneSaveInput {
                scene_id: 1,
                delta: body,
                notes_delta: r#"{"ops":[{"insert":"second\n"}]}"#.into(),
            }],
        )
        .unwrap();
        assert_eq!(saved[0].version, 2);
    }

    #[test]
    fn identical_save_is_a_noop() {
        let mut conn = test_db();
        let story_id = seed_story(&conn);
        let before: String = conn
            .query_row("SELECT updated_at FROM scenes WHERE id=1", [], |row| {
                row.get(0)
            })
            .unwrap();
        let saved = save_scenes_in(
            &mut conn,
            story_id,
            vec![SceneSaveInput {
                scene_id: 1,
                delta: EMPTY_DELTA.into(),
                notes_delta: EMPTY_DELTA.into(),
            }],
        )
        .unwrap();
        let after: String = conn
            .query_row("SELECT updated_at FROM scenes WHERE id=1", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(saved[0].version, 1);
        assert_eq!(before, after);
    }

    #[test]
    fn rejects_scene_from_another_story() {
        let mut conn = test_db();
        seed_story(&conn);
        let err = save_scenes_in(
            &mut conn,
            999,
            vec![SceneSaveInput {
                scene_id: 1,
                delta: delta("x"),
                notes_delta: EMPTY_DELTA.into(),
            }],
        )
        .unwrap_err();
        assert_eq!(err, "not found");
    }
}
