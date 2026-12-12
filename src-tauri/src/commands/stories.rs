use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use chrono::{DateTime, Datelike, Duration, Local, Utc};
use rusqlite::params;
use tauri::State;

use crate::commands::{insert_scene, require_active_story, touch_story};
use crate::db;
use crate::models::{CreateStoryResponse, HomePage, Story, StoryGroup};
use crate::state::AppState;
use crate::status::{load_story, row_to_story};

fn parse_time(raw: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(raw)
        .map(|dt| dt.with_timezone(&Utc))
        .unwrap_or_else(|_| Utc::now())
}

fn group_stories(stories: Vec<Story>) -> Vec<StoryGroup> {
    let now = Local::now();
    let today = now.date_naive();
    let recent_start = now - Duration::days(30);
    let mut groups: Vec<StoryGroup> = Vec::new();
    let mut indexes: HashMap<String, usize> = HashMap::new();

    for story in stories {
        let updated = parse_time(&story.updated_at).with_timezone(&Local);
        let (key, label) = if updated.date_naive() >= today {
            ("today".to_string(), "Edited today".to_string())
        } else if updated >= recent_start {
            ("recent".to_string(), "Last 30 days".to_string())
        } else if updated.year() == now.year() {
            (
                format!("month-{}", updated.format("%Y-%m")),
                updated.format("%B").to_string(),
            )
        } else {
            (
                format!("year-{}", updated.format("%Y")),
                updated.format("%Y").to_string(),
            )
        };
        let index = if let Some(index) = indexes.get(&key) {
            *index
        } else {
            let index = groups.len();
            indexes.insert(key, index);
            groups.push(StoryGroup {
                label,
                stories: Vec::new(),
            });
            index
        };
        groups[index].stories.push(story);
    }
    groups
}

#[tauri::command]
pub fn get_home(state: State<'_, AppState>) -> Result<HomePage, String> {
    let conn = state.db.lock().unwrap();
    let mut active_stmt = conn
        .prepare(
            "SELECT id, title, trashed, created_at, updated_at FROM stories
             WHERE trashed=0 ORDER BY updated_at DESC, id DESC",
        )
        .map_err(|err| err.to_string())?;
    let stories: Vec<Story> = active_stmt
        .query_map([], row_to_story)
        .map_err(|err| err.to_string())?
        .filter_map(Result::ok)
        .collect();
    let mut trashed_stmt = conn
        .prepare(
            "SELECT id, title, trashed, created_at, updated_at FROM stories
             WHERE trashed=1 ORDER BY updated_at DESC, id DESC",
        )
        .map_err(|err| err.to_string())?;
    let trashed: Vec<Story> = trashed_stmt
        .query_map([], row_to_story)
        .map_err(|err| err.to_string())?
        .filter_map(Result::ok)
        .collect();
    Ok(HomePage {
        groups: group_stories(stories),
        trashed,
    })
}

#[tauri::command]
pub fn create_story(
    state: State<'_, AppState>,
    title: String,
) -> Result<CreateStoryResponse, String> {
    let title = title.trim().to_string();
    if title.is_empty() {
        return Err("Title is required".into());
    }
    let mut conn = state.db.lock().unwrap();
    let tx = conn.transaction().map_err(|err| err.to_string())?;
    let now = db::now();
    tx.execute(
        "INSERT INTO stories (title, trashed, created_at, updated_at) VALUES (?1, 0, ?2, ?2)",
        params![title, now],
    )
    .map_err(|err| err.to_string())?;
    let story_id = tx.last_insert_rowid();
    let scene = insert_scene(&tx, story_id, 1).map_err(|err| err.to_string())?;
    tx.commit().map_err(|err| err.to_string())?;
    Ok(CreateStoryResponse {
        id: story_id,
        scene_id: scene.id,
    })
}

#[tauri::command]
pub fn rename_story(
    state: State<'_, AppState>,
    story_id: i64,
    title: String,
) -> Result<(), String> {
    let title = title.trim().to_string();
    if title.is_empty() {
        return Err("Title is required".into());
    }
    let conn = state.db.lock().unwrap();
    let changed = conn
        .execute(
            "UPDATE stories SET title=?1, updated_at=?2 WHERE id=?3",
            params![title, db::now(), story_id],
        )
        .map_err(|err| err.to_string())?;
    if changed == 0 {
        return Err("not found".into());
    }
    Ok(())
}

#[tauri::command]
pub fn trash_story(state: State<'_, AppState>, story_id: i64) -> Result<(), String> {
    let conn = state.db.lock().unwrap();
    let changed = conn
        .execute(
            "UPDATE stories SET trashed=1, updated_at=?1 WHERE id=?2 AND trashed=0",
            params![db::now(), story_id],
        )
        .map_err(|err| err.to_string())?;
    if changed == 0 {
        return Err("not found".into());
    }
    Ok(())
}

#[tauri::command]
pub fn restore_story(state: State<'_, AppState>, story_id: i64) -> Result<(), String> {
    let mut conn = state.db.lock().unwrap();
    let tx = conn.transaction().map_err(|err| err.to_string())?;
    let changed = tx
        .execute(
            "UPDATE stories SET trashed=0, updated_at=?1 WHERE id=?2 AND trashed=1",
            params![db::now(), story_id],
        )
        .map_err(|err| err.to_string())?;
    if changed == 0 {
        return Ok(());
    }
    let active: i64 = tx
        .query_row(
            "SELECT COUNT(*) FROM scenes WHERE story_id=?1 AND trashed=0",
            [story_id],
            |row| row.get(0),
        )
        .map_err(|err| err.to_string())?;
    if active == 0 {
        insert_scene(&tx, story_id, 1).map_err(|err| err.to_string())?;
    }
    tx.commit().map_err(|err| err.to_string())?;
    Ok(())
}

fn media_filenames(conn: &rusqlite::Connection, story_ids: &[i64]) -> Vec<String> {
    if story_ids.is_empty() {
        return Vec::new();
    }
    let placeholders = std::iter::repeat_n("?", story_ids.len())
        .collect::<Vec<_>>()
        .join(",");
    let sql = format!(
        "SELECT m.filename FROM media m JOIN scenes s ON s.id=m.scene_id WHERE s.story_id IN ({placeholders})"
    );
    let Ok(mut stmt) = conn.prepare(&sql) else {
        return Vec::new();
    };
    let params: Vec<&dyn rusqlite::ToSql> = story_ids
        .iter()
        .map(|id| id as &dyn rusqlite::ToSql)
        .collect();
    stmt.query_map(params.as_slice(), |row| row.get::<_, String>(0))
        .map(|rows| rows.filter_map(Result::ok).collect())
        .unwrap_or_default()
}

fn snapshot_ids(conn: &rusqlite::Connection, story_ids: &[i64]) -> Vec<i64> {
    if story_ids.is_empty() {
        return Vec::new();
    }
    let placeholders = std::iter::repeat_n("?", story_ids.len())
        .collect::<Vec<_>>()
        .join(",");
    let sql = format!("SELECT id FROM snapshots WHERE story_id IN ({placeholders})");
    let Ok(mut stmt) = conn.prepare(&sql) else {
        return Vec::new();
    };
    let params: Vec<&dyn rusqlite::ToSql> = story_ids
        .iter()
        .map(|id| id as &dyn rusqlite::ToSql)
        .collect();
    stmt.query_map(params.as_slice(), |row| row.get::<_, i64>(0))
        .map(|rows| rows.filter_map(Result::ok).collect())
        .unwrap_or_default()
}

fn remove_files(media_dir: &PathBuf, filenames: &[String]) {
    for filename in filenames {
        let _ = fs::remove_file(media_dir.join(filename));
    }
}

pub fn remove_snapshot_dirs(media_dir: &PathBuf, ids: &[i64]) {
    for id in ids {
        let _ = fs::remove_dir_all(media_dir.join("snapshots").join(id.to_string()));
    }
}

#[tauri::command]
pub fn delete_story_forever(state: State<'_, AppState>, story_id: i64) -> Result<(), String> {
    let mut conn = state.db.lock().unwrap();
    let tx = conn.transaction().map_err(|err| err.to_string())?;
    let exists = tx
        .query_row(
            "SELECT COUNT(*) FROM stories WHERE id=?1 AND trashed=1",
            [story_id],
            |row| row.get::<_, i64>(0),
        )
        .map_err(|err| err.to_string())?;
    if exists == 0 {
        return Ok(());
    }
    let filenames = media_filenames(&tx, &[story_id]);
    let snaps = snapshot_ids(&tx, &[story_id]);
    tx.execute("DELETE FROM characters WHERE story_id=?1", [story_id])
        .map_err(|err| err.to_string())?;
    tx.execute("DELETE FROM scene_summaries WHERE story_id=?1", [story_id])
        .map_err(|err| err.to_string())?;
    tx.execute("DELETE FROM ai_story_states WHERE story_id=?1", [story_id])
        .map_err(|err| err.to_string())?;
    tx.execute("DELETE FROM ai_plot_states WHERE story_id=?1", [story_id])
        .map_err(|err| err.to_string())?;
    tx.execute(
        "DELETE FROM whats_next_states WHERE story_id=?1",
        [story_id],
    )
    .map_err(|err| err.to_string())?;
    tx.execute("DELETE FROM stories WHERE id=?1", [story_id])
        .map_err(|err| err.to_string())?;
    tx.commit().map_err(|err| err.to_string())?;
    remove_files(&state.paths.media_dir, &filenames);
    remove_snapshot_dirs(&state.paths.media_dir, &snaps);
    Ok(())
}

#[tauri::command]
pub fn empty_story_trash(state: State<'_, AppState>) -> Result<(), String> {
    let mut conn = state.db.lock().unwrap();
    let tx = conn.transaction().map_err(|err| err.to_string())?;
    let mut stmt = tx
        .prepare("SELECT id FROM stories WHERE trashed=1")
        .map_err(|err| err.to_string())?;
    let ids: Vec<i64> = stmt
        .query_map([], |row| row.get(0))
        .map_err(|err| err.to_string())?
        .filter_map(Result::ok)
        .collect();
    drop(stmt);
    if ids.is_empty() {
        return Ok(());
    }
    let filenames = media_filenames(&tx, &ids);
    let snaps = snapshot_ids(&tx, &ids);
    for id in &ids {
        tx.execute("DELETE FROM characters WHERE story_id=?1", [id])
            .map_err(|err| err.to_string())?;
        tx.execute("DELETE FROM scene_summaries WHERE story_id=?1", [id])
            .map_err(|err| err.to_string())?;
        tx.execute("DELETE FROM ai_story_states WHERE story_id=?1", [id])
            .map_err(|err| err.to_string())?;
        tx.execute("DELETE FROM ai_plot_states WHERE story_id=?1", [id])
            .map_err(|err| err.to_string())?;
        tx.execute("DELETE FROM whats_next_states WHERE story_id=?1", [id])
            .map_err(|err| err.to_string())?;
        tx.execute("DELETE FROM stories WHERE id=?1", [id])
            .map_err(|err| err.to_string())?;
    }
    tx.commit().map_err(|err| err.to_string())?;
    remove_files(&state.paths.media_dir, &filenames);
    remove_snapshot_dirs(&state.paths.media_dir, &snaps);
    Ok(())
}

// Silence unused imports that are used only through helper types above.
#[allow(dead_code)]
fn _unused(conn: &rusqlite::Connection) {
    let _ = load_story(conn, 0);
    let _ = require_active_story(conn, 0);
    let _ = touch_story(conn, 0);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn story(id: i64, updated: DateTime<Utc>) -> Story {
        Story {
            id,
            title: format!("Story {id}"),
            trashed: false,
            created_at: updated.to_rfc3339(),
            updated_at: updated.to_rfc3339(),
        }
    }

    #[test]
    fn groups_stories_by_edit_date() {
        let now = Local::now();
        let today = now.with_timezone(&Utc);
        let recent = now.with_timezone(&Utc) - Duration::days(10);
        let older = now.with_timezone(&Utc) - Duration::days(60);
        let groups = group_stories(vec![story(1, today), story(2, recent), story(3, older)]);
        assert_eq!(groups[0].label, "Edited today");
        assert_eq!(groups[0].stories[0].id, 1);
        assert_eq!(groups[1].label, "Last 30 days");
        assert_eq!(groups[1].stories[0].id, 2);
        assert_eq!(groups.len(), 3);
        assert_eq!(groups[2].stories[0].id, 3);
    }
}
