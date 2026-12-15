use std::collections::HashMap;
use std::path::Path;

use chrono::{DateTime, Datelike, Duration, Local, Utc};
use rusqlite::{Connection, params};
use tauri::State;

use crate::db;
use crate::media;
use crate::models::{CreateStoryResponse, HomePage, Story, StoryGroup};
use crate::state::AppState;
use crate::store;
use crate::store::scenes::insert_scene;
use crate::store::stories::row_to_story;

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
            ("today".to_string(), "Today".to_string())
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

fn delete_stories_tx(conn: &mut Connection, media_dir: &Path, ids: &[i64]) -> Result<(), String> {
    if ids.is_empty() {
        return Ok(());
    }
    let tx = conn.transaction().map_err(|err| err.to_string())?;
    let filenames = media::filenames_for_stories(&tx, ids);
    let snapshots = media::snapshot_ids_for_stories(&tx, ids);
    let placeholders = store::placeholders(ids.len());
    for table in [
        "characters",
        "scene_summaries",
        "ai_story_states",
        "ai_plot_states",
        "whats_next_states",
    ] {
        let sql = format!("DELETE FROM {table} WHERE story_id IN ({placeholders})");
        store::execute_ids(&tx, &sql, ids).map_err(|err| err.to_string())?;
    }
    let sql = format!("DELETE FROM stories WHERE id IN ({placeholders})");
    store::execute_ids(&tx, &sql, ids).map_err(|err| err.to_string())?;
    tx.commit().map_err(|err| err.to_string())?;
    media::remove_files(media_dir, &filenames);
    media::remove_snapshot_dirs(media_dir, &snapshots);
    Ok(())
}

#[tauri::command]
pub fn delete_story_forever(state: State<'_, AppState>, story_id: i64) -> Result<(), String> {
    let mut conn = state.db.lock().unwrap();
    let exists = conn
        .query_row(
            "SELECT COUNT(*) FROM stories WHERE id=?1 AND trashed=1",
            [story_id],
            |row| row.get::<_, i64>(0),
        )
        .map_err(|err| err.to_string())?;
    if exists == 0 {
        return Ok(());
    }
    delete_stories_tx(&mut conn, &state.paths.media_dir, &[story_id])
}

#[tauri::command]
pub fn empty_story_trash(state: State<'_, AppState>) -> Result<(), String> {
    let mut conn = state.db.lock().unwrap();
    let ids: Vec<i64> = {
        let mut stmt = conn
            .prepare("SELECT id FROM stories WHERE trashed=1")
            .map_err(|err| err.to_string())?;
        let rows = stmt
            .query_map([], |row| row.get(0))
            .map_err(|err| err.to_string())?;
        rows.filter_map(Result::ok).collect()
    };
    delete_stories_tx(&mut conn, &state.paths.media_dir, &ids)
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
        assert_eq!(groups[0].label, "Today");
        assert_eq!(groups[0].stories[0].id, 1);
        assert_eq!(groups[1].label, "Last 30 days");
        assert_eq!(groups[1].stories[0].id, 2);
        assert_eq!(groups.len(), 3);
        assert_eq!(groups[2].stories[0].id, 3);
    }
}
