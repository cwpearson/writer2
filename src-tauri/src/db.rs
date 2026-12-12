use std::path::Path;

use chrono::{SecondsFormat, Utc};
use rusqlite::Connection;

pub fn now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

pub fn open(path: &Path, media_dir: &Path) -> rusqlite::Result<Connection> {
    std::fs::create_dir_all(media_dir).ok();
    let conn = Connection::open(path)?;
    conn.pragma_update(None, "busy_timeout", 5000)?;
    conn.pragma_update(None, "foreign_keys", true)?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    migrate(&conn)?;
    Ok(conn)
}

pub fn migrate(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS stories (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            title TEXT NOT NULL,
            trashed INTEGER NOT NULL DEFAULT 0,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_stories_trashed ON stories(trashed);

        CREATE TABLE IF NOT EXISTS scenes (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            story_id INTEGER NOT NULL REFERENCES stories(id) ON DELETE CASCADE,
            summary TEXT NOT NULL DEFAULT '',
            position INTEGER NOT NULL,
            body_delta TEXT NOT NULL,
            notes_delta TEXT NOT NULL,
            version INTEGER NOT NULL DEFAULT 1,
            trashed INTEGER NOT NULL DEFAULT 0,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_scenes_story ON scenes(story_id);
        CREATE INDEX IF NOT EXISTS idx_scenes_trashed ON scenes(trashed);

        CREATE TABLE IF NOT EXISTS media (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            scene_id INTEGER NOT NULL REFERENCES scenes(id) ON DELETE CASCADE,
            filename TEXT NOT NULL,
            content_type TEXT NOT NULL,
            created_at TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_media_scene ON media(scene_id);

        CREATE TABLE IF NOT EXISTS snapshots (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            story_id INTEGER NOT NULL REFERENCES stories(id) ON DELETE CASCADE,
            note TEXT NOT NULL DEFAULT '',
            data TEXT NOT NULL,
            created_at TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_snapshots_story ON snapshots(story_id);

        CREATE TABLE IF NOT EXISTS characters (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            story_id INTEGER NOT NULL,
            name TEXT NOT NULL,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_characters_story ON characters(story_id);

        CREATE TABLE IF NOT EXISTS character_aliases (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            character_id INTEGER NOT NULL REFERENCES characters(id) ON DELETE CASCADE,
            alias TEXT NOT NULL,
            created_at TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_character_aliases_character ON character_aliases(character_id);

        CREATE TABLE IF NOT EXISTS character_claims (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            character_id INTEGER NOT NULL REFERENCES characters(id) ON DELETE CASCADE,
            field TEXT NOT NULL,
            kind TEXT NOT NULL DEFAULT 'stated',
            text TEXT NOT NULL,
            position INTEGER NOT NULL,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_character_claims_character ON character_claims(character_id);
        CREATE INDEX IF NOT EXISTS idx_character_claims_field ON character_claims(field);

        CREATE TABLE IF NOT EXISTS claim_sources (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            claim_id INTEGER NOT NULL REFERENCES character_claims(id) ON DELETE CASCADE,
            scene_id INTEGER NOT NULL,
            scene_version INTEGER NOT NULL,
            quote TEXT NOT NULL,
            start_offset INTEGER NOT NULL DEFAULT 0,
            end_offset INTEGER NOT NULL DEFAULT 0,
            created_at TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_claim_sources_claim ON claim_sources(claim_id);
        CREATE INDEX IF NOT EXISTS idx_claim_sources_scene ON claim_sources(scene_id);

        CREATE TABLE IF NOT EXISTS ai_story_states (
            story_id INTEGER PRIMARY KEY,
            last_successful_run_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS ai_plot_states (
            story_id INTEGER PRIMARY KEY,
            last_successful_run_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS scene_summaries (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            story_id INTEGER NOT NULL,
            scene_id INTEGER NOT NULL,
            summary TEXT NOT NULL,
            scene_version INTEGER NOT NULL,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            UNIQUE(story_id, scene_id)
        );
        CREATE INDEX IF NOT EXISTS idx_scene_summaries_story ON scene_summaries(story_id);

        CREATE TABLE IF NOT EXISTS whats_next_states (
            story_id INTEGER PRIMARY KEY,
            prompt TEXT NOT NULL DEFAULT '',
            response TEXT NOT NULL DEFAULT '',
            last_successful_run_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS chats (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            story_id INTEGER NOT NULL REFERENCES stories(id) ON DELETE CASCADE,
            title TEXT NOT NULL DEFAULT '',
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_chats_story ON chats(story_id);

        CREATE TABLE IF NOT EXISTS chat_messages (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            chat_id INTEGER NOT NULL REFERENCES chats(id) ON DELETE CASCADE,
            position INTEGER NOT NULL,
            role TEXT NOT NULL,
            content TEXT NOT NULL,
            trace TEXT NOT NULL DEFAULT '',
            created_at TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_chat_messages_chat ON chat_messages(chat_id);
        "#,
    )
}

pub fn next_position(conn: &Connection, story_id: i64) -> rusqlite::Result<i64> {
    conn.query_row(
        "SELECT COALESCE(MAX(position), 0) + 1 FROM scenes WHERE story_id=?1 AND trashed=0",
        [story_id],
        |row| row.get(0),
    )
}

pub fn next_chat_position(conn: &Connection, chat_id: i64) -> rusqlite::Result<i64> {
    conn.query_row(
        "SELECT COALESCE(MAX(position), 0) + 1 FROM chat_messages WHERE chat_id=?1",
        [chat_id],
        |row| row.get(0),
    )
}
