use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::db;
use crate::models::{Media, RestoreSnapshotResponse, Scene, Snapshot, SnapshotsPage, Story};
use crate::state::AppState;
use crate::status::{
    SCENE_COLUMNS, active_scenes, load_scene, load_story, row_to_scene, row_to_story,
};

#[derive(Debug, Serialize, Deserialize)]
pub struct SnapshotData {
    pub story: Story,
    pub scenes: Vec<Scene>,
    pub media: Vec<Media>,
}

fn load_media_for_scenes(conn: &Connection, story_id: i64) -> rusqlite::Result<Vec<Media>> {
    let mut stmt = conn.prepare(
        "SELECT m.id, m.scene_id, m.filename, m.content_type, m.created_at
         FROM media m JOIN scenes s ON s.id=m.scene_id WHERE s.story_id=?1 ORDER BY m.id",
    )?;
    let rows = stmt.query_map([story_id], |row| {
        Ok(Media {
            id: row.get(0)?,
            scene_id: row.get(1)?,
            filename: row.get(2)?,
            content_type: row.get(3)?,
            created_at: row.get(4)?,
        })
    })?;
    Ok(rows.filter_map(Result::ok).collect())
}

fn snapshot_dir(media_dir: &Path, snapshot_id: i64) -> PathBuf {
    media_dir.join("snapshots").join(snapshot_id.to_string())
}

fn copy_file(src: &Path, dst: &Path) -> std::io::Result<()> {
    fs::copy(src, dst).map(|_| ())
}

pub fn save_snapshot(
    conn: &mut Connection,
    media_dir: &Path,
    story_id: i64,
    note: &str,
) -> Result<Snapshot, String> {
    let tx = conn.transaction().map_err(|err| err.to_string())?;
    let story = tx
        .query_row(
            "SELECT id, title, trashed, created_at, updated_at FROM stories WHERE id=?1",
            [story_id],
            row_to_story,
        )
        .optional()
        .map_err(|err| err.to_string())?
        .ok_or_else(|| "not found".to_string())?;
    let mut scene_stmt = tx
        .prepare(&format!(
            "SELECT {SCENE_COLUMNS} FROM scenes WHERE story_id=?1 ORDER BY position, id"
        ))
        .map_err(|err| err.to_string())?;
    let scenes: Vec<Scene> = scene_stmt
        .query_map([story_id], row_to_scene)
        .map_err(|err| err.to_string())?
        .filter_map(Result::ok)
        .collect();
    drop(scene_stmt);
    let media = load_media_for_scenes(&tx, story_id).map_err(|err| err.to_string())?;
    let data = SnapshotData {
        story,
        scenes,
        media: media.clone(),
    };
    let encoded = serde_json::to_string(&data).map_err(|err| err.to_string())?;
    let now = db::now();
    tx.execute(
        "INSERT INTO snapshots (story_id, note, data, created_at) VALUES (?1, ?2, ?3, ?4)",
        params![story_id, note.trim(), encoded, now],
    )
    .map_err(|err| err.to_string())?;
    let id = tx.last_insert_rowid();
    tx.commit().map_err(|err| err.to_string())?;

    let dir = snapshot_dir(media_dir, id);
    if !media.is_empty() {
        fs::create_dir_all(&dir).map_err(|err| err.to_string())?;
        for item in &media {
            let name = Path::new(&item.filename)
                .file_name()
                .map(|name| name.to_owned())
                .unwrap_or_else(|| item.filename.clone().into());
            let src = media_dir.join(&name);
            let dst = dir.join(&name);
            match copy_file(&src, &dst) {
                Ok(()) => {}
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(err) => return Err(err.to_string()),
            }
        }
    }
    Ok(Snapshot {
        id,
        story_id,
        note: note.trim().to_string(),
        data: String::new(),
        created_at: now,
    })
}

pub fn delete_snapshot_data(
    conn: &Connection,
    media_dir: &Path,
    snapshot_id: i64,
) -> Result<(), String> {
    let changed = conn
        .execute("DELETE FROM snapshots WHERE id=?1", [snapshot_id])
        .map_err(|err| err.to_string())?;
    if changed == 0 {
        return Err("not found".into());
    }
    let _ = fs::remove_dir_all(snapshot_dir(media_dir, snapshot_id));
    Ok(())
}

pub fn apply_snapshot(
    conn: &mut Connection,
    media_dir: &Path,
    snapshot_id: i64,
) -> Result<i64, String> {
    let (story_id, data_raw) = conn
        .query_row(
            "SELECT story_id, data FROM snapshots WHERE id=?1",
            [snapshot_id],
            |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)),
        )
        .optional()
        .map_err(|err| err.to_string())?
        .ok_or_else(|| "not found".to_string())?;
    let story = load_story(conn, story_id)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| "not found".to_string())?;
    if story.trashed {
        return Err("not found".into());
    }
    let data: SnapshotData = serde_json::from_str(&data_raw).map_err(|err| err.to_string())?;
    save_snapshot(conn, media_dir, story_id, "Auto-snapshot before restore")?;

    let tx = conn.transaction().map_err(|err| err.to_string())?;
    let mut scene_ids_stmt = tx
        .prepare("SELECT id FROM scenes WHERE story_id=?1")
        .map_err(|err| err.to_string())?;
    let scene_ids: Vec<i64> = scene_ids_stmt
        .query_map([story_id], |row| row.get(0))
        .map_err(|err| err.to_string())?
        .filter_map(Result::ok)
        .collect();
    drop(scene_ids_stmt);
    if !scene_ids.is_empty() {
        let placeholders = std::iter::repeat_n("?", scene_ids.len())
            .collect::<Vec<_>>()
            .join(",");
        let params: Vec<&dyn rusqlite::ToSql> = scene_ids
            .iter()
            .map(|id| id as &dyn rusqlite::ToSql)
            .collect();
        tx.execute(
            &format!("DELETE FROM media WHERE scene_id IN ({placeholders})"),
            params.as_slice(),
        )
        .map_err(|err| err.to_string())?;
        tx.execute(
            &format!("DELETE FROM scenes WHERE id IN ({placeholders})"),
            params.as_slice(),
        )
        .map_err(|err| err.to_string())?;
    }
    tx.execute(
        "UPDATE stories SET title=?1, updated_at=?2 WHERE id=?3",
        params![data.story.title, db::now(), story_id],
    )
    .map_err(|err| err.to_string())?;
    for scene in &data.scenes {
        tx.execute(
            &format!(
                "INSERT INTO scenes ({SCENE_COLUMNS}) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)"
            ),
            params![
                scene.id,
                scene.story_id,
                scene.summary,
                scene.position,
                scene.body_delta,
                scene.notes_delta,
                scene.version,
                if scene.trashed { 1 } else { 0 },
                scene.created_at,
                scene.updated_at
            ],
        )
        .map_err(|err| err.to_string())?;
    }
    for item in &data.media {
        tx.execute(
            "INSERT INTO media (id, scene_id, filename, content_type, created_at) VALUES (?1,?2,?3,?4,?5)",
            params![item.id, item.scene_id, item.filename, item.content_type, item.created_at],
        )
        .map_err(|err| err.to_string())?;
    }
    tx.commit().map_err(|err| err.to_string())?;

    let dir = snapshot_dir(media_dir, snapshot_id);
    for item in &data.media {
        let name = Path::new(&item.filename)
            .file_name()
            .map(|name| name.to_owned())
            .unwrap_or_else(|| item.filename.clone().into());
        let dst = media_dir.join(&name);
        if dst.exists() {
            continue;
        }
        let _ = copy_file(&dir.join(&name), &dst);
    }

    let first = active_scenes(conn, story_id)
        .map_err(|err| err.to_string())?
        .into_iter()
        .next()
        .map(|scene| scene.id)
        .unwrap_or(0);
    Ok(first)
}

#[tauri::command]
pub fn list_snapshots(state: State<'_, AppState>, story_id: i64) -> Result<SnapshotsPage, String> {
    let conn = state.db.lock().unwrap();
    let story = load_story(&conn, story_id)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| "not found".to_string())?;
    if story.trashed {
        return Err("not found".into());
    }
    let mut stmt = conn
        .prepare(
            "SELECT id, story_id, note, '' AS data, created_at FROM snapshots
             WHERE story_id=?1 ORDER BY created_at DESC, id DESC",
        )
        .map_err(|err| err.to_string())?;
    let snapshots: Vec<Snapshot> = stmt
        .query_map([story_id], |row| {
            Ok(Snapshot {
                id: row.get(0)?,
                story_id: row.get(1)?,
                note: row.get(2)?,
                data: row.get(3)?,
                created_at: row.get(4)?,
            })
        })
        .map_err(|err| err.to_string())?
        .filter_map(Result::ok)
        .collect();
    let first_scene_id = active_scenes(&conn, story_id)
        .map_err(|err| err.to_string())?
        .into_iter()
        .next()
        .map(|scene| scene.id)
        .unwrap_or(0);
    Ok(SnapshotsPage {
        story,
        snapshots,
        first_scene_id,
    })
}

#[tauri::command]
pub fn create_snapshot(
    state: State<'_, AppState>,
    story_id: i64,
    note: String,
) -> Result<Snapshot, String> {
    let mut conn = state.db.lock().unwrap();
    let story = load_story(&conn, story_id)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| "not found".to_string())?;
    if story.trashed {
        return Err("not found".into());
    }
    save_snapshot(&mut conn, &state.paths.media_dir, story_id, &note)
}

#[tauri::command]
pub fn restore_snapshot(
    state: State<'_, AppState>,
    story_id: i64,
    snapshot_id: i64,
) -> Result<RestoreSnapshotResponse, String> {
    let mut conn = state.db.lock().unwrap();
    let owner: Option<i64> = conn
        .query_row(
            "SELECT story_id FROM snapshots WHERE id=?1",
            [snapshot_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|err| err.to_string())?;
    if owner != Some(story_id) {
        return Err("not found".into());
    }
    let scene_id = apply_snapshot(&mut conn, &state.paths.media_dir, snapshot_id)?;
    Ok(RestoreSnapshotResponse { ok: true, scene_id })
}

#[tauri::command]
pub fn delete_snapshot(
    state: State<'_, AppState>,
    story_id: i64,
    snapshot_id: i64,
) -> Result<(), String> {
    let conn = state.db.lock().unwrap();
    let owner: Option<i64> = conn
        .query_row(
            "SELECT story_id FROM snapshots WHERE id=?1",
            [snapshot_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|err| err.to_string())?;
    if owner != Some(story_id) {
        return Err("not found".into());
    }
    delete_snapshot_data(&conn, &state.paths.media_dir, snapshot_id)
}

// Keep load_scene referenced for symmetry with other modules.
#[allow(dead_code)]
fn _keep(conn: &Connection, id: i64) -> rusqlite::Result<Option<Scene>> {
    load_scene(conn, id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        crate::db::migrate(&conn).unwrap();
        conn
    }

    #[test]
    fn snapshot_round_trip_restores_authored_state() {
        let dir = tempfile::tempdir().unwrap();
        let media_dir = dir.path().join("media");
        fs::create_dir_all(&media_dir).unwrap();
        let mut conn = test_db();
        let now = crate::db::now();
        conn.execute(
            "INSERT INTO stories (id, title, trashed, created_at, updated_at) VALUES (1, 'Original', 0, ?1, ?1)",
            [&now],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO scenes (id, story_id, summary, position, body_delta, notes_delta, version, trashed, created_at, updated_at)
             VALUES (1, 1, 'first', 1, ?1, ?2, 1, 0, ?3, ?3)",
            params![
                r#"{"ops":[{"insert":"hello\n"}]}"#,
                crate::models::EMPTY_DELTA,
                now
            ],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO media (id, scene_id, filename, content_type, created_at) VALUES (1, 1, 'one.png', 'image/png', ?1)",
            [&now],
        )
        .unwrap();
        fs::write(media_dir.join("one.png"), b"bytes").unwrap();

        let snap = save_snapshot(&mut conn, &media_dir, 1, "first").unwrap();
        conn.execute(
            "UPDATE scenes SET summary='changed', body_delta=?1, version=2 WHERE id=1",
            [r#"{"ops":[{"insert":"changed\n"}]}"#],
        )
        .unwrap();
        conn.execute("UPDATE stories SET title='Changed' WHERE id=1", [])
            .unwrap();
        fs::remove_file(media_dir.join("one.png")).unwrap();

        let scene_id = apply_snapshot(&mut conn, &media_dir, snap.id).unwrap();
        assert_eq!(scene_id, 1);
        let title: String = conn
            .query_row("SELECT title FROM stories WHERE id=1", [], |row| row.get(0))
            .unwrap();
        assert_eq!(title, "Original");
        let body: String = conn
            .query_row("SELECT body_delta FROM scenes WHERE id=1", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(body, r#"{"ops":[{"insert":"hello\n"}]}"#);
        assert!(media_dir.join("one.png").exists());
        // Restore took an automatic pre-restore snapshot too.
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM snapshots WHERE story_id=1",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 2);
    }

    #[test]
    fn delete_snapshot_removes_directory() {
        let dir = tempfile::tempdir().unwrap();
        let media_dir = dir.path().join("media");
        fs::create_dir_all(&media_dir).unwrap();
        let mut conn = test_db();
        let now = crate::db::now();
        conn.execute(
            "INSERT INTO stories (id, title, trashed, created_at, updated_at) VALUES (1, 'S', 0, ?1, ?1)",
            [&now],
        )
        .unwrap();
        let snap = save_snapshot(&mut conn, &media_dir, 1, "one").unwrap();
        let snap_dir = snapshot_dir(&media_dir, snap.id);
        fs::create_dir_all(&snap_dir).unwrap();
        delete_snapshot_data(&conn, &media_dir, snap.id).unwrap();
        assert!(!snap_dir.exists());
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM snapshots", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 0);
    }
}
