pub mod ai;
pub mod chat;
pub mod data;
pub mod media;
pub mod scenes;
pub mod settings;
pub mod snapshots;
pub mod stories;

use rusqlite::Connection;

use crate::models::{EMPTY_DELTA, Scene};
use crate::status::load_story;

pub fn require_active_story(
    conn: &Connection,
    story_id: i64,
) -> Result<crate::models::Story, String> {
    match load_story(conn, story_id) {
        Ok(Some(story)) if !story.trashed => Ok(story),
        Ok(_) => Err("not found".into()),
        Err(err) => Err(err.to_string()),
    }
}

pub fn insert_scene(conn: &Connection, story_id: i64, position: i64) -> rusqlite::Result<Scene> {
    let now = crate::db::now();
    conn.execute(
        "INSERT INTO scenes (story_id, summary, position, body_delta, notes_delta, version, trashed, created_at, updated_at)
         VALUES (?1, '', ?2, ?3, ?4, 1, 0, ?5, ?5)",
        rusqlite::params![story_id, position, EMPTY_DELTA, EMPTY_DELTA, now],
    )?;
    crate::status::load_scene(conn, conn.last_insert_rowid())?
        .ok_or(rusqlite::Error::QueryReturnedNoRows)
}

pub fn touch_story(conn: &Connection, story_id: i64) -> rusqlite::Result<()> {
    let now = crate::db::now();
    conn.execute(
        "UPDATE stories SET updated_at=?1 WHERE id=?2",
        rusqlite::params![now, story_id],
    )?;
    Ok(())
}
