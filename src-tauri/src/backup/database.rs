use std::path::Path;
use std::time::Duration;

use rusqlite::backup::Backup;
use rusqlite::{Connection, OpenFlags};

use crate::db;

pub fn backup_database(conn: &Connection, destination: &Path) -> Result<(), String> {
    let destination = destination
        .to_str()
        .ok_or_else(|| "Invalid temporary database path".to_string())?;
    conn.execute("VACUUM INTO ?1", [destination])
        .map_err(|err| format!("Could not back up database: {err}"))?;
    Ok(())
}

pub fn restore_database(source: &Path, conn: &mut Connection) -> Result<(), String> {
    let source_conn = Connection::open_with_flags(source, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|err| format!("Could not open exported database: {err}"))?;
    let backup = Backup::new(&source_conn, conn)
        .map_err(|err| format!("Could not restore database: {err}"))?;
    backup
        .run_to_completion(100, Duration::from_millis(0), None)
        .map_err(|err| format!("Could not restore database: {err}"))?;
    Ok(())
}

pub fn validate_database(path: &Path) -> Result<(), String> {
    let conn = Connection::open(path)
        .map_err(|_| "The exported database is not a valid SQLite database".to_string())?;
    let integrity: String = conn
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .map_err(|_| "The exported database is not a valid SQLite database".to_string())?;
    if integrity != "ok" {
        return Err("The exported database is corrupt".into());
    }
    for table in ["stories", "scenes", "media", "snapshots"] {
        let exists: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?1",
                [table],
                |row| row.get(0),
            )
            .map_err(|err| format!("Could not inspect exported database: {err}"))?;
        if exists == 0 {
            return Err("The exported database is not a Writer database".into());
        }
    }
    db::migrate(&conn).map_err(|err| format!("Could not prepare exported database: {err}"))?;
    Ok(())
}
