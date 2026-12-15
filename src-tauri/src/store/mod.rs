use rusqlite::{Connection, Row};

pub mod chat;
pub mod scenes;
pub mod stories;

/// Returns a comma-separated `?` placeholder list for a dynamic `IN (...)` clause.
pub fn placeholders(count: usize) -> String {
    std::iter::repeat_n("?", count)
        .collect::<Vec<_>>()
        .join(",")
}

/// Runs a query that binds `ids` as positional `?` parameters.
pub fn query_ids<T, F>(
    conn: &Connection,
    sql: &str,
    ids: &[i64],
    map: F,
) -> rusqlite::Result<Vec<T>>
where
    F: FnMut(&Row<'_>) -> rusqlite::Result<T>,
{
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map(rusqlite::params_from_iter(ids.iter()), map)?;
    rows.collect()
}

/// Runs a statement that binds `ids` as positional `?` parameters.
pub fn execute_ids(conn: &Connection, sql: &str, ids: &[i64]) -> rusqlite::Result<usize> {
    if ids.is_empty() {
        return Ok(0);
    }
    conn.execute(sql, rusqlite::params_from_iter(ids.iter()))
}
