use rusqlite::{Connection, OptionalExtension, params};

use crate::db;
use crate::delta::first_n;
use crate::models::{Chat, ChatMessage};

fn row_to_chat(row: &rusqlite::Row<'_>) -> rusqlite::Result<Chat> {
    Ok(Chat {
        id: row.get(0)?,
        story_id: row.get(1)?,
        title: row.get(2)?,
        created_at: row.get(3)?,
        updated_at: row.get(4)?,
    })
}

fn row_to_chat_message(row: &rusqlite::Row<'_>) -> rusqlite::Result<ChatMessage> {
    Ok(ChatMessage {
        id: row.get(0)?,
        chat_id: row.get(1)?,
        position: row.get(2)?,
        role: row.get(3)?,
        content: row.get(4)?,
        trace: row.get(5)?,
        created_at: row.get(6)?,
    })
}

pub fn list_chats(conn: &Connection, story_id: i64) -> Result<Vec<Chat>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, story_id, title, created_at, updated_at FROM chats
             WHERE story_id=?1 ORDER BY updated_at DESC, id DESC",
        )
        .map_err(|err| err.to_string())?;
    let rows = stmt
        .query_map([story_id], row_to_chat)
        .map_err(|err| err.to_string())?;
    Ok(rows.filter_map(Result::ok).collect())
}

pub fn find_chat(conn: &Connection, chat_id: i64) -> Result<Option<Chat>, String> {
    conn.query_row(
        "SELECT id, story_id, title, created_at, updated_at FROM chats WHERE id=?1",
        [chat_id],
        row_to_chat,
    )
    .optional()
    .map_err(|err| err.to_string())
}

pub fn load_chat(conn: &Connection, story_id: i64, chat_id: i64) -> Result<Chat, String> {
    conn.query_row(
        "SELECT id, story_id, title, created_at, updated_at FROM chats WHERE id=?1 AND story_id=?2",
        params![chat_id, story_id],
        row_to_chat,
    )
    .optional()
    .map_err(|err| err.to_string())?
    .ok_or_else(|| "not found".to_string())
}

pub fn chat_messages(conn: &Connection, chat_id: i64) -> Result<Vec<ChatMessage>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, chat_id, position, role, content, trace, created_at
             FROM chat_messages WHERE chat_id=?1 ORDER BY position, id",
        )
        .map_err(|err| err.to_string())?;
    let rows = stmt
        .query_map([chat_id], row_to_chat_message)
        .map_err(|err| err.to_string())?;
    Ok(rows.filter_map(Result::ok).collect())
}

pub fn create_chat(conn: &Connection, story_id: i64) -> Result<i64, String> {
    let now = db::now();
    conn.execute(
        "INSERT INTO chats (story_id, title, created_at, updated_at) VALUES (?1, '', ?2, ?2)",
        params![story_id, now],
    )
    .map_err(|err| err.to_string())?;
    Ok(conn.last_insert_rowid())
}

pub fn delete_chat(conn: &Connection, story_id: i64, chat_id: i64) -> Result<(), String> {
    let changed = conn
        .execute(
            "DELETE FROM chats WHERE id=?1 AND story_id=?2",
            params![chat_id, story_id],
        )
        .map_err(|err| err.to_string())?;
    if changed == 0 {
        return Err("not found".into());
    }
    Ok(())
}

pub fn append_user_message(conn: &Connection, chat: &Chat, content: &str) -> Result<(), String> {
    let tx = conn
        .unchecked_transaction()
        .map_err(|err| err.to_string())?;
    let position = db::next_chat_position(&tx, chat.id).map_err(|err| err.to_string())?;
    tx.execute(
        "INSERT INTO chat_messages (chat_id, position, role, content, trace, created_at)
         VALUES (?1, ?2, 'user', ?3, '', ?4)",
        params![chat.id, position, content, db::now()],
    )
    .map_err(|err| err.to_string())?;
    let now = db::now();
    if chat.title.trim().is_empty() {
        tx.execute(
            "UPDATE chats SET title=?1, updated_at=?2 WHERE id=?3",
            params![first_n(content, 60), now, chat.id],
        )
        .map_err(|err| err.to_string())?;
    } else {
        tx.execute(
            "UPDATE chats SET updated_at=?1 WHERE id=?2",
            params![now, chat.id],
        )
        .map_err(|err| err.to_string())?;
    }
    tx.commit().map_err(|err| err.to_string())?;
    Ok(())
}

pub fn message_position(conn: &Connection, chat_id: i64, message_id: i64) -> Result<i64, String> {
    conn.query_row(
        "SELECT position FROM chat_messages WHERE id=?1 AND chat_id=?2 AND role='user'",
        params![message_id, chat_id],
        |row| row.get(0),
    )
    .optional()
    .map_err(|err| err.to_string())?
    .ok_or_else(|| "not found".to_string())
}

pub fn edit_user_message(
    conn: &Connection,
    chat_id: i64,
    message_id: i64,
    position: i64,
    content: &str,
) -> Result<(), String> {
    let tx = conn
        .unchecked_transaction()
        .map_err(|err| err.to_string())?;
    tx.execute(
        "DELETE FROM chat_messages WHERE chat_id=?1 AND position>?2",
        params![chat_id, position],
    )
    .map_err(|err| err.to_string())?;
    tx.execute(
        "UPDATE chat_messages SET content=?1 WHERE id=?2",
        params![content, message_id],
    )
    .map_err(|err| err.to_string())?;
    tx.execute(
        "UPDATE chats SET updated_at=?1 WHERE id=?2",
        params![db::now(), chat_id],
    )
    .map_err(|err| err.to_string())?;
    tx.commit().map_err(|err| err.to_string())?;
    Ok(())
}

pub fn append_message(
    conn: &Connection,
    chat_id: i64,
    role: &str,
    content: &str,
    trace: &str,
) -> Result<(), String> {
    let tx = conn
        .unchecked_transaction()
        .map_err(|err| err.to_string())?;
    let position = db::next_chat_position(&tx, chat_id).map_err(|err| err.to_string())?;
    tx.execute(
        "INSERT INTO chat_messages (chat_id, position, role, content, trace, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![chat_id, position, role, content, trace, db::now()],
    )
    .map_err(|err| err.to_string())?;
    tx.execute(
        "UPDATE chats SET updated_at=?1 WHERE id=?2",
        params![db::now(), chat_id],
    )
    .map_err(|err| err.to_string())?;
    tx.commit().map_err(|err| err.to_string())?;
    Ok(())
}
