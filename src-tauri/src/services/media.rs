use std::collections::HashSet;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::Connection;

use crate::delta;
use crate::media;
use crate::services::snapshots::SnapshotData;

fn live_media_ids(conn: &Connection) -> Result<HashSet<i64>, String> {
    let mut stmt = conn
        .prepare("SELECT body_delta, notes_delta FROM scenes")
        .map_err(|err| err.to_string())?;
    let mut rows = stmt.query([]).map_err(|err| err.to_string())?;
    let mut ids = HashSet::new();
    while let Some(row) = rows.next().map_err(|err| err.to_string())? {
        for column in 0..2 {
            let raw: String = row.get(column).map_err(|err| err.to_string())?;
            let found =
                delta::local_media_ids(&raw).ok_or_else(|| "invalid scene delta".to_string())?;
            ids.extend(found);
        }
    }
    Ok(ids)
}

/// Root filenames a snapshot would need because its own copy is missing.
fn snapshot_fallback_filenames(
    conn: &Connection,
    media_dir: &Path,
) -> Result<HashSet<OsString>, String> {
    let mut stmt = conn
        .prepare("SELECT id, data FROM snapshots")
        .map_err(|err| err.to_string())?;
    let mut rows = stmt.query([]).map_err(|err| err.to_string())?;
    let mut fallback = HashSet::new();
    while let Some(row) = rows.next().map_err(|err| err.to_string())? {
        let id: i64 = row.get(0).map_err(|err| err.to_string())?;
        let raw: String = row.get(1).map_err(|err| err.to_string())?;
        let data: SnapshotData = serde_json::from_str(&raw).map_err(|err| err.to_string())?;
        let dir = media::snapshot_dir(media_dir, id);
        for item in &data.media {
            let name = media::file_name(&item.filename);
            if !dir.join(&name).is_file() {
                fallback.insert(name.into_os_string());
            }
        }
    }
    Ok(fallback)
}

fn delete_row(tx: &Connection, id: i64) -> Result<(), String> {
    tx.execute("DELETE FROM media WHERE id=?1", [id])
        .map_err(|err| err.to_string())?;
    Ok(())
}

/// Removes media rows and files that no scene references. Intended to run once
/// at startup so editor Undo history and pending uploads cannot be affected.
pub fn collect_garbage(conn: &mut Connection, media_dir: &Path) -> Result<(), String> {
    let referenced_ids = live_media_ids(conn)?;
    let snapshot_fallbacks = snapshot_fallback_filenames(conn, media_dir)?;

    let mut media_rows = Vec::new();
    {
        let mut stmt = conn
            .prepare("SELECT id, filename FROM media")
            .map_err(|err| err.to_string())?;
        let mut rows = stmt.query([]).map_err(|err| err.to_string())?;
        while let Some(row) = rows.next().map_err(|err| err.to_string())? {
            let id: i64 = row.get(0).map_err(|err| err.to_string())?;
            let filename: String = row.get(1).map_err(|err| err.to_string())?;
            media_rows.push((id, filename));
        }
    }

    let mut retained_filenames: HashSet<PathBuf> = HashSet::new();
    let mut orphan_rows = Vec::new();
    let mut orphan_filenames: HashSet<PathBuf> = HashSet::new();
    for (id, filename) in media_rows {
        let name = media::file_name(&filename);
        if referenced_ids.contains(&id) {
            retained_filenames.insert(name);
        } else {
            orphan_rows.push(id);
            orphan_filenames.insert(name);
        }
    }

    let mut files_to_remove: HashSet<PathBuf> = HashSet::new();
    for name in &orphan_filenames {
        let os = name.clone().into_os_string();
        if !retained_filenames.contains(name) && !snapshot_fallbacks.contains(&os) {
            files_to_remove.insert(name.clone());
        }
    }

    match fs::read_dir(media_dir) {
        Ok(entries) => {
            for entry in entries.filter_map(Result::ok) {
                let Ok(file_type) = entry.file_type() else {
                    continue;
                };
                if !file_type.is_file() {
                    continue;
                }
                let name = PathBuf::from(entry.file_name());
                if retained_filenames.contains(&name) || orphan_filenames.contains(&name) {
                    continue;
                }
                if snapshot_fallbacks.contains(&name.clone().into_os_string()) {
                    continue;
                }
                files_to_remove.insert(name);
            }
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => return Err(err.to_string()),
    }

    let tx = conn.transaction().map_err(|err| err.to_string())?;
    for id in orphan_rows {
        delete_row(&tx, id)?;
    }
    tx.commit().map_err(|err| err.to_string())?;

    for name in files_to_remove {
        let _ = fs::remove_file(media_dir.join(name));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;
    use crate::models::{EMPTY_DELTA, Media, Scene, Story};

    fn test_db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        db::migrate(&conn).unwrap();
        conn
    }

    fn image_delta(id: i64) -> String {
        serde_json::json!({
            "ops": [
                { "insert": { "image": format!("writer-media://localhost/{id}") } },
                { "insert": "\n" }
            ]
        })
        .to_string()
    }

    fn seed_scene(conn: &Connection, id: i64, story_id: i64, body: &str, trashed: bool) {
        let now = db::now();
        conn.execute(
            "INSERT INTO stories (id, title, trashed, created_at, updated_at) VALUES (?1, 'S', 0, ?2, ?2)",
            rusqlite::params![story_id, now],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO scenes (id, story_id, summary, position, body_delta, notes_delta, version, trashed, created_at, updated_at)
             VALUES (?1, ?2, '', 1, ?3, ?4, 1, ?5, ?6, ?6)",
            rusqlite::params![id, story_id, body, EMPTY_DELTA, if trashed { 1 } else { 0 }, now],
        )
        .unwrap();
    }

    fn seed_media(conn: &Connection, scene_id: i64, filename: &str) -> i64 {
        conn.execute(
            "INSERT INTO media (scene_id, filename, content_type, created_at) VALUES (?1, ?2, 'image/png', ?3)",
            rusqlite::params![scene_id, filename, db::now()],
        )
        .unwrap();
        conn.last_insert_rowid()
    }

    #[test]
    fn removes_unreferenced_rows_and_files_but_keeps_live_media() {
        let dir = tempfile::tempdir().unwrap();
        let media_dir = dir.path().join("media");
        fs::create_dir_all(&media_dir).unwrap();
        let mut conn = test_db();
        seed_scene(&conn, 1, 1, &image_delta(1), false);
        seed_scene(&conn, 2, 2, &image_delta(2), true);

        let live_active = seed_media(&conn, 1, "active.png");
        let live_trashed = seed_media(&conn, 2, "trashed.png");
        let orphan = seed_media(&conn, 1, "orphan.png");
        assert_eq!((live_active, live_trashed, orphan), (1, 2, 3));
        for name in ["active.png", "trashed.png", "orphan.png", "stray.png"] {
            fs::write(media_dir.join(name), b"bytes").unwrap();
        }
        let snapshot_dir = media::snapshot_dir(&media_dir, 99);
        fs::create_dir_all(&snapshot_dir).unwrap();
        fs::write(snapshot_dir.join("old.png"), b"keep").unwrap();

        collect_garbage(&mut conn, &media_dir).unwrap();

        assert!(media_dir.join("active.png").exists());
        assert!(media_dir.join("trashed.png").exists());
        assert!(!media_dir.join("orphan.png").exists());
        assert!(!media_dir.join("stray.png").exists());
        assert!(snapshot_dir.join("old.png").exists());
        let ids: Vec<i64> = conn
            .prepare("SELECT id FROM media ORDER BY id")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(ids, vec![1, 2]);
    }

    #[test]
    fn keeps_root_file_when_snapshot_copy_is_missing() {
        let dir = tempfile::tempdir().unwrap();
        let media_dir = dir.path().join("media");
        fs::create_dir_all(&media_dir).unwrap();
        let mut conn = test_db();
        seed_scene(&conn, 1, 1, EMPTY_DELTA, false);

        let kept = seed_media(&conn, 1, "kept.png");
        let copied = seed_media(&conn, 1, "copied.png");
        fs::write(media_dir.join("kept.png"), b"kept").unwrap();
        fs::write(media_dir.join("copied.png"), b"copied").unwrap();

        let now = db::now();
        let story = Story {
            id: 1,
            title: "S".into(),
            trashed: false,
            created_at: now.clone(),
            updated_at: now.clone(),
        };
        let scene = Scene {
            id: 1,
            story_id: 1,
            summary: String::new(),
            position: 1,
            body_delta: EMPTY_DELTA.into(),
            notes_delta: EMPTY_DELTA.into(),
            version: 1,
            trashed: false,
            created_at: now.clone(),
            updated_at: now.clone(),
        };
        let data = SnapshotData {
            story,
            scenes: vec![scene],
            media: vec![
                Media {
                    id: kept,
                    scene_id: 1,
                    filename: "kept.png".into(),
                    content_type: "image/png".into(),
                    created_at: now.clone(),
                },
                Media {
                    id: copied,
                    scene_id: 1,
                    filename: "copied.png".into(),
                    content_type: "image/png".into(),
                    created_at: now.clone(),
                },
            ],
        };
        conn.execute(
            "INSERT INTO snapshots (id, story_id, note, data, created_at) VALUES (1, 1, '', ?1, ?2)",
            rusqlite::params![serde_json::to_string(&data).unwrap(), now],
        )
        .unwrap();
        let snapshot_dir = media::snapshot_dir(&media_dir, 1);
        fs::create_dir_all(&snapshot_dir).unwrap();
        fs::write(snapshot_dir.join("copied.png"), b"copied").unwrap();

        collect_garbage(&mut conn, &media_dir).unwrap();
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM media", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 0);
        assert!(media_dir.join("kept.png").exists());
        assert!(!media_dir.join("copied.png").exists());
        assert!(snapshot_dir.join("copied.png").exists());

        // Once the snapshot is gone the fallback-protected file is ordinary garbage.
        conn.execute("DELETE FROM snapshots", []).unwrap();
        collect_garbage(&mut conn, &media_dir).unwrap();
        assert!(!media_dir.join("kept.png").exists());
    }

    #[test]
    fn malformed_scene_delta_aborts_cleanup() {
        let dir = tempfile::tempdir().unwrap();
        let media_dir = dir.path().join("media");
        fs::create_dir_all(&media_dir).unwrap();
        let mut conn = test_db();
        seed_scene(&conn, 1, 1, "{broken", false);
        seed_media(&conn, 1, "a.png");
        fs::write(media_dir.join("a.png"), b"bytes").unwrap();

        assert!(collect_garbage(&mut conn, &media_dir).is_err());
        assert!(media_dir.join("a.png").exists());
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM media", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 1);
    }
}
