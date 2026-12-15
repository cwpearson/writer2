use rusqlite::{Connection, OptionalExtension, params};

use crate::models::{EMPTY_DELTA, Scene};

pub const SCENE_COLUMNS: &str = "id, story_id, summary, position, body_delta, notes_delta, version, trashed, created_at, updated_at";

pub fn row_to_scene(row: &rusqlite::Row<'_>) -> rusqlite::Result<Scene> {
    Ok(Scene {
        id: row.get(0)?,
        story_id: row.get(1)?,
        summary: row.get(2)?,
        position: row.get(3)?,
        body_delta: row.get(4)?,
        notes_delta: row.get(5)?,
        version: row.get(6)?,
        trashed: row.get::<_, i64>(7)? != 0,
        created_at: row.get(8)?,
        updated_at: row.get(9)?,
    })
}

pub fn load_scene(conn: &Connection, scene_id: i64) -> rusqlite::Result<Option<Scene>> {
    conn.query_row(
        &format!("SELECT {SCENE_COLUMNS} FROM scenes WHERE id=?1"),
        [scene_id],
        row_to_scene,
    )
    .optional()
}

pub fn active_scenes(conn: &Connection, story_id: i64) -> rusqlite::Result<Vec<Scene>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {SCENE_COLUMNS} FROM scenes WHERE story_id=?1 AND trashed=0 ORDER BY position, id"
    ))?;
    let rows = stmt.query_map([story_id], row_to_scene)?;
    Ok(rows.filter_map(Result::ok).collect())
}

pub fn trashed_scenes(conn: &Connection, story_id: i64) -> rusqlite::Result<Vec<Scene>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {SCENE_COLUMNS} FROM scenes WHERE story_id=?1 AND trashed=1 ORDER BY updated_at DESC, id DESC"
    ))?;
    let rows = stmt.query_map([story_id], row_to_scene)?;
    Ok(rows.filter_map(Result::ok).collect())
}

pub fn insert_scene(conn: &Connection, story_id: i64, position: i64) -> rusqlite::Result<Scene> {
    let now = crate::db::now();
    conn.execute(
        "INSERT INTO scenes (story_id, summary, position, body_delta, notes_delta, version, trashed, created_at, updated_at)
         VALUES (?1, '', ?2, ?3, ?4, 1, 0, ?5, ?5)",
        params![story_id, position, EMPTY_DELTA, EMPTY_DELTA, now],
    )?;
    load_scene(conn, conn.last_insert_rowid())?.ok_or(rusqlite::Error::QueryReturnedNoRows)
}
