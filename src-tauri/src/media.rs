use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::Connection;

use crate::store;

pub fn media_path(media_dir: &Path, filename: &str) -> PathBuf {
    media_dir.join(filename)
}

/// Extracts the bare filename used for snapshot copies.
pub fn file_name(filename: &str) -> PathBuf {
    Path::new(filename)
        .file_name()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(filename))
}

pub fn snapshot_dir(media_dir: &Path, snapshot_id: i64) -> PathBuf {
    media_dir.join("snapshots").join(snapshot_id.to_string())
}

pub fn remove_files(media_dir: &Path, filenames: &[String]) {
    for filename in filenames {
        let _ = fs::remove_file(media_path(media_dir, filename));
    }
}

pub fn remove_snapshot_dir(media_dir: &Path, snapshot_id: i64) {
    let _ = fs::remove_dir_all(snapshot_dir(media_dir, snapshot_id));
}

pub fn remove_snapshot_dirs(media_dir: &Path, snapshot_ids: &[i64]) {
    for &id in snapshot_ids {
        remove_snapshot_dir(media_dir, id);
    }
}

fn filenames_for_query(conn: &Connection, select_prefix: &str, ids: &[i64]) -> Vec<String> {
    if ids.is_empty() {
        return Vec::new();
    }
    let placeholders = store::placeholders(ids.len());
    let sql = format!("{select_prefix} IN ({placeholders})");
    store::query_ids(conn, &sql, ids, |row| row.get(0)).unwrap_or_default()
}

pub fn filenames_for_scenes(conn: &Connection, scene_ids: &[i64]) -> Vec<String> {
    filenames_for_query(conn, "SELECT filename FROM media WHERE scene_id", scene_ids)
}

pub fn filenames_for_stories(conn: &Connection, story_ids: &[i64]) -> Vec<String> {
    filenames_for_query(
        conn,
        "SELECT m.filename FROM media m JOIN scenes s ON s.id=m.scene_id WHERE s.story_id",
        story_ids,
    )
}

pub fn snapshot_ids_for_stories(conn: &Connection, story_ids: &[i64]) -> Vec<i64> {
    if story_ids.is_empty() {
        return Vec::new();
    }
    let placeholders = store::placeholders(story_ids.len());
    let sql = format!("SELECT id FROM snapshots WHERE story_id IN ({placeholders})");
    store::query_ids(conn, &sql, story_ids, |row| row.get(0)).unwrap_or_default()
}

pub fn delete_scene_files(conn: &Connection, media_dir: &Path, scene_ids: &[i64]) {
    let filenames = filenames_for_scenes(conn, scene_ids);
    remove_files(media_dir, &filenames);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;

    #[test]
    fn collects_filenames_and_snapshot_ids_for_stories() {
        let conn = Connection::open_in_memory().unwrap();
        db::migrate(&conn).unwrap();
        let now = db::now();
        conn.execute(
            "INSERT INTO stories (id, title, trashed, created_at, updated_at) VALUES (1, 'S', 0, ?1, ?1)",
            [&now],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO scenes (id, story_id, summary, position, body_delta, notes_delta, version, trashed, created_at, updated_at)
             VALUES (1, 1, '', 1, ?1, ?1, 1, 0, ?2, ?2)",
            rusqlite::params![crate::models::EMPTY_DELTA, now],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO media (scene_id, filename, content_type, created_at) VALUES (1, 'a.png', 'image/png', ?1)",
            [&now],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO snapshots (story_id, note, data, created_at) VALUES (1, '', '{}', ?1)",
            [&now],
        )
        .unwrap();

        assert_eq!(filenames_for_stories(&conn, &[1]), vec!["a.png"]);
        assert_eq!(filenames_for_stories(&conn, &[]), Vec::<String>::new());
        assert_eq!(snapshot_ids_for_stories(&conn, &[1]), vec![1]);
        assert_eq!(snapshot_ids_for_stories(&conn, &[99]), Vec::<i64>::new());
    }
}
