use rusqlite::{Connection, OptionalExtension};

use crate::models::Story;

pub fn row_to_story(row: &rusqlite::Row<'_>) -> rusqlite::Result<Story> {
    Ok(Story {
        id: row.get(0)?,
        title: row.get(1)?,
        trashed: row.get::<_, i64>(2)? != 0,
        created_at: row.get(3)?,
        updated_at: row.get(4)?,
    })
}

pub fn load_story(conn: &Connection, story_id: i64) -> rusqlite::Result<Option<Story>> {
    conn.query_row(
        "SELECT id, title, trashed, created_at, updated_at FROM stories WHERE id=?1",
        [story_id],
        row_to_story,
    )
    .optional()
}

pub fn require_active_story(conn: &Connection, story_id: i64) -> Result<Story, String> {
    match load_story(conn, story_id) {
        Ok(Some(story)) if !story.trashed => Ok(story),
        Ok(_) => Err("not found".into()),
        Err(err) => Err(err.to_string()),
    }
}

pub fn touch_story(conn: &Connection, story_id: i64) -> rusqlite::Result<()> {
    let now = crate::db::now();
    conn.execute(
        "UPDATE stories SET updated_at=?1 WHERE id=?2",
        rusqlite::params![now, story_id],
    )?;
    Ok(())
}
