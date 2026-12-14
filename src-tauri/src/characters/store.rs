use std::collections::HashSet;

use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};

use super::domain::{CharacterRecord, ClaimRecord, PreparedClaim, ResolvedSource};
use crate::db;
use crate::models::{Character, CharacterAlias, CharacterClaim, ClaimSource};

fn row_to_character(row: &Row<'_>) -> rusqlite::Result<Character> {
    Ok(Character {
        id: row.get(0)?,
        story_id: row.get(1)?,
        name: row.get(2)?,
        created_at: row.get(3)?,
        updated_at: row.get(4)?,
    })
}

fn row_to_alias(row: &Row<'_>) -> rusqlite::Result<CharacterAlias> {
    Ok(CharacterAlias {
        id: row.get(0)?,
        character_id: row.get(1)?,
        alias: row.get(2)?,
        created_at: row.get(3)?,
    })
}

fn row_to_claim(row: &Row<'_>) -> rusqlite::Result<CharacterClaim> {
    Ok(CharacterClaim {
        id: row.get(0)?,
        character_id: row.get(1)?,
        field: row.get(2)?,
        kind: row.get(3)?,
        text: row.get(4)?,
        position: row.get(5)?,
        created_at: row.get(6)?,
        updated_at: row.get(7)?,
    })
}

fn row_to_source(row: &Row<'_>) -> rusqlite::Result<ClaimSource> {
    Ok(ClaimSource {
        id: row.get(0)?,
        claim_id: row.get(1)?,
        scene_id: row.get(2)?,
        scene_version: row.get(3)?,
        quote: row.get(4)?,
        start_offset: row.get(5)?,
        end_offset: row.get(6)?,
        created_at: row.get(7)?,
    })
}

fn load_sources(conn: &Connection, claim_id: i64) -> Result<Vec<ClaimSource>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, claim_id, scene_id, scene_version, quote, start_offset, end_offset, created_at
             FROM claim_sources WHERE claim_id=?1 ORDER BY id",
        )
        .map_err(|err| err.to_string())?;
    let rows = stmt
        .query_map([claim_id], row_to_source)
        .map_err(|err| err.to_string())?;
    Ok(rows.filter_map(Result::ok).collect())
}

fn load_claim_record(conn: &Connection, claim_id: i64) -> Result<ClaimRecord, String> {
    let claim = conn
        .query_row(
            "SELECT id, character_id, field, kind, text, position, created_at, updated_at
             FROM character_claims WHERE id=?1",
            [claim_id],
            row_to_claim,
        )
        .optional()
        .map_err(|err| err.to_string())?
        .ok_or_else(|| format!("claim {claim_id} not found"))?;
    let sources = load_sources(conn, claim.id)?;
    Ok(ClaimRecord { claim, sources })
}

/// Loads a claim and verifies it belongs to the story.
pub fn load_claim_for_story(
    conn: &Connection,
    story_id: i64,
    claim_id: i64,
) -> Result<ClaimRecord, String> {
    let record = load_claim_record(conn, claim_id)?;
    let owned: Option<i64> = conn
        .query_row(
            "SELECT 1 FROM characters WHERE id=?1 AND story_id=?2",
            (record.claim.character_id, story_id),
            |row| row.get(0),
        )
        .optional()
        .map_err(|err| err.to_string())?;
    if owned.is_none() {
        return Err(format!("claim {claim_id} not found"));
    }
    Ok(record)
}

pub fn load_character_record(
    conn: &Connection,
    story_id: i64,
    character_id: i64,
) -> Result<CharacterRecord, String> {
    let character = conn
        .query_row(
            "SELECT id, story_id, name, created_at, updated_at FROM characters
             WHERE id=?1 AND story_id=?2 LIMIT 1",
            (character_id, story_id),
            row_to_character,
        )
        .optional()
        .map_err(|err| err.to_string())?
        .ok_or_else(|| format!("character {character_id} not found"))?;

    let mut alias_stmt = conn
        .prepare(
            "SELECT id, character_id, alias, created_at FROM character_aliases
             WHERE character_id=?1 ORDER BY id",
        )
        .map_err(|err| err.to_string())?;
    let aliases: Vec<CharacterAlias> = alias_stmt
        .query_map([character.id], row_to_alias)
        .map_err(|err| err.to_string())?
        .filter_map(Result::ok)
        .collect();
    drop(alias_stmt);

    let mut claim_stmt = conn
        .prepare(
            "SELECT id, character_id, field, kind, text, position, created_at, updated_at
             FROM character_claims WHERE character_id=?1 ORDER BY field, position, id",
        )
        .map_err(|err| err.to_string())?;
    let claims: Vec<CharacterClaim> = claim_stmt
        .query_map([character.id], row_to_claim)
        .map_err(|err| err.to_string())?
        .filter_map(Result::ok)
        .collect();
    drop(claim_stmt);

    let mut records = Vec::with_capacity(claims.len());
    for claim in claims {
        let sources = load_sources(conn, claim.id)?;
        records.push(ClaimRecord { claim, sources });
    }
    Ok(CharacterRecord {
        character,
        aliases,
        claims: records,
    })
}

pub fn all_characters(conn: &Connection, story_id: i64) -> Result<Vec<CharacterRecord>, String> {
    let mut stmt = conn
        .prepare("SELECT id FROM characters WHERE story_id=?1 ORDER BY name, id")
        .map_err(|err| err.to_string())?;
    let ids: Vec<i64> = stmt
        .query_map([story_id], |row| row.get(0))
        .map_err(|err| err.to_string())?
        .filter_map(Result::ok)
        .collect();
    drop(stmt);
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        out.push(load_character_record(conn, story_id, id)?);
    }
    Ok(out)
}

pub fn all_claims(conn: &Connection, story_id: i64) -> Result<Vec<ClaimRecord>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT c.id, c.character_id, c.field, c.kind, c.text, c.position, c.created_at, c.updated_at
             FROM character_claims c
             JOIN characters ch ON ch.id = c.character_id
             WHERE ch.story_id=?1
             ORDER BY c.character_id, c.field, c.position",
        )
        .map_err(|err| err.to_string())?;
    let claims: Vec<CharacterClaim> = stmt
        .query_map([story_id], row_to_claim)
        .map_err(|err| err.to_string())?
        .filter_map(Result::ok)
        .collect();
    drop(stmt);
    let mut out = Vec::with_capacity(claims.len());
    for claim in claims {
        let sources = load_sources(conn, claim.id)?;
        out.push(ClaimRecord { claim, sources });
    }
    Ok(out)
}

pub fn find_character_id_by_name(
    conn: &Connection,
    story_id: i64,
    name: &str,
) -> Result<Option<i64>, String> {
    conn.query_row(
        "SELECT id FROM characters WHERE story_id=?1 AND lower(name)=lower(?2) LIMIT 1",
        (story_id, name),
        |row| row.get(0),
    )
    .optional()
    .map_err(|err| err.to_string())
}

pub fn insert_character(conn: &Connection, story_id: i64, name: &str) -> Result<i64, String> {
    let now = db::now();
    conn.execute(
        "INSERT INTO characters (story_id, name, created_at, updated_at) VALUES (?1, ?2, ?3, ?3)",
        params![story_id, name, now],
    )
    .map_err(|err| err.to_string())?;
    Ok(conn.last_insert_rowid())
}

pub fn count_other_character_named(
    conn: &Connection,
    story_id: i64,
    name: &str,
    exclude_id: i64,
) -> Result<i64, String> {
    conn.query_row(
        "SELECT COUNT(*) FROM characters
         WHERE story_id=?1 AND lower(name)=lower(?2) AND id<>?3",
        (story_id, name, exclude_id),
        |row| row.get(0),
    )
    .map_err(|err| err.to_string())
}

pub fn update_character_name(
    conn: &Connection,
    character_id: i64,
    name: &str,
) -> Result<(), String> {
    conn.execute(
        "UPDATE characters SET name=?1, updated_at=?2 WHERE id=?3",
        params![name, db::now(), character_id],
    )
    .map_err(|err| err.to_string())?;
    Ok(())
}

pub fn delete_character_cascade(conn: &mut Connection, character_id: i64) -> Result<(), String> {
    let tx = conn.transaction().map_err(|err| err.to_string())?;
    tx.execute(
        "DELETE FROM claim_sources WHERE claim_id IN
         (SELECT id FROM character_claims WHERE character_id=?1)",
        [character_id],
    )
    .map_err(|err| err.to_string())?;
    tx.execute(
        "DELETE FROM character_claims WHERE character_id=?1",
        [character_id],
    )
    .map_err(|err| err.to_string())?;
    tx.execute(
        "DELETE FROM character_aliases WHERE character_id=?1",
        [character_id],
    )
    .map_err(|err| err.to_string())?;
    tx.execute("DELETE FROM characters WHERE id=?1", [character_id])
        .map_err(|err| err.to_string())?;
    tx.commit().map_err(|err| err.to_string())
}

pub fn merge_characters(
    conn: &mut Connection,
    from: &CharacterRecord,
    into: &CharacterRecord,
) -> Result<(), String> {
    let tx = conn.transaction().map_err(|err| err.to_string())?;
    let mut existing_aliases: HashSet<String> = HashSet::new();
    existing_aliases.insert(into.character.name.to_lowercase());
    for alias in &into.aliases {
        existing_aliases.insert(alias.alias.to_lowercase());
    }
    let now = db::now();
    let mut add_alias = |alias: &str| -> Result<(), String> {
        let key = alias.to_lowercase();
        if alias.is_empty() || existing_aliases.contains(&key) {
            return Ok(());
        }
        existing_aliases.insert(key);
        tx.execute(
            "INSERT INTO character_aliases (character_id, alias, created_at) VALUES (?1, ?2, ?3)",
            params![into.character.id, alias, now],
        )
        .map_err(|err| err.to_string())?;
        Ok(())
    };
    add_alias(&from.character.name)?;
    for alias in &from.aliases {
        add_alias(&alias.alias)?;
    }
    drop(add_alias);

    let mut seen: HashSet<(String, String, String)> = HashSet::new();
    for claim in &into.claims {
        seen.insert((
            claim.claim.field.clone(),
            claim.claim.kind.clone(),
            claim.claim.text.clone(),
        ));
    }
    for claim in &from.claims {
        let signature = (
            claim.claim.field.clone(),
            claim.claim.kind.clone(),
            claim.claim.text.clone(),
        );
        if seen.contains(&signature) {
            tx.execute(
                "DELETE FROM claim_sources WHERE claim_id=?1",
                [claim.claim.id],
            )
            .map_err(|err| err.to_string())?;
            tx.execute("DELETE FROM character_claims WHERE id=?1", [claim.claim.id])
                .map_err(|err| err.to_string())?;
            continue;
        }
        tx.execute(
            "UPDATE character_claims SET character_id=?1, updated_at=?2 WHERE id=?3",
            params![into.character.id, now, claim.claim.id],
        )
        .map_err(|err| err.to_string())?;
    }
    tx.execute(
        "DELETE FROM character_aliases WHERE character_id=?1",
        [from.character.id],
    )
    .map_err(|err| err.to_string())?;
    tx.execute("DELETE FROM characters WHERE id=?1", [from.character.id])
        .map_err(|err| err.to_string())?;
    tx.commit().map_err(|err| err.to_string())
}

pub fn alias_exists(conn: &Connection, character_id: i64, alias: &str) -> Result<bool, String> {
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM character_aliases
             WHERE character_id=?1 AND lower(alias)=lower(?2)",
            (character_id, alias),
            |row| row.get(0),
        )
        .map_err(|err| err.to_string())?;
    Ok(count > 0)
}

pub fn insert_alias(conn: &Connection, character_id: i64, alias: &str) -> Result<(), String> {
    conn.execute(
        "INSERT INTO character_aliases (character_id, alias, created_at) VALUES (?1, ?2, ?3)",
        params![character_id, alias, db::now()],
    )
    .map_err(|err| err.to_string())?;
    Ok(())
}

pub fn delete_alias(conn: &Connection, character_id: i64, alias: &str) -> Result<(), String> {
    conn.execute(
        "DELETE FROM character_aliases WHERE character_id=?1 AND lower(alias)=lower(?2)",
        (character_id, alias),
    )
    .map_err(|err| err.to_string())?;
    Ok(())
}

pub fn next_claim_position(
    conn: &Connection,
    character_id: i64,
    field: &str,
) -> Result<i64, String> {
    conn.query_row(
        "SELECT COALESCE(MAX(position), 0) + 1 FROM character_claims
         WHERE character_id=?1 AND field=?2",
        (character_id, field),
        |row| row.get(0),
    )
    .map_err(|err| err.to_string())
}

fn insert_sources(
    tx: &Transaction<'_>,
    claim_id: i64,
    sources: &[ResolvedSource],
) -> Result<(), String> {
    let now = db::now();
    for source in sources {
        tx.execute(
            "INSERT INTO claim_sources
             (claim_id, scene_id, scene_version, quote, start_offset, end_offset, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                claim_id,
                source.scene_id,
                source.scene_version,
                source.quote,
                source.start_offset,
                source.end_offset,
                now
            ],
        )
        .map_err(|err| err.to_string())?;
    }
    Ok(())
}

pub struct PendingClaim<'a> {
    pub character_id: i64,
    pub field: &'a str,
    pub kind: &'a str,
    pub text: &'a str,
    pub requested_position: i64,
    pub position: i64,
    pub sources: &'a [ResolvedSource],
}

pub fn add_claim(conn: &mut Connection, claim: &PendingClaim<'_>) -> Result<i64, String> {
    let now = db::now();
    let tx = conn.transaction().map_err(|err| err.to_string())?;
    if claim.requested_position > 0 {
        tx.execute(
            "UPDATE character_claims SET position = position + 1, updated_at=?4
             WHERE character_id=?1 AND field=?2 AND position>=?3",
            params![
                claim.character_id,
                claim.field,
                claim.requested_position,
                now
            ],
        )
        .map_err(|err| err.to_string())?;
    }
    tx.execute(
        "INSERT INTO character_claims
         (character_id, field, kind, text, position, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
        params![
            claim.character_id,
            claim.field,
            claim.kind,
            claim.text,
            claim.position,
            now
        ],
    )
    .map_err(|err| err.to_string())?;
    let claim_id = tx.last_insert_rowid();
    insert_sources(&tx, claim_id, claim.sources)?;
    tx.commit().map_err(|err| err.to_string())?;
    Ok(claim_id)
}

pub fn edit_claim(
    conn: &mut Connection,
    claim_id: i64,
    text: Option<&str>,
    kind: Option<&str>,
    sources: Option<&[ResolvedSource]>,
) -> Result<(), String> {
    let tx = conn.transaction().map_err(|err| err.to_string())?;
    if text.is_some() || kind.is_some() {
        let now = db::now();
        tx.execute(
            "UPDATE character_claims SET text=COALESCE(?1, text), kind=COALESCE(?2, kind), updated_at=?3
             WHERE id=?4",
            params![text, kind, now, claim_id],
        )
        .map_err(|err| err.to_string())?;
    }
    if let Some(sources) = sources {
        tx.execute("DELETE FROM claim_sources WHERE claim_id=?1", [claim_id])
            .map_err(|err| err.to_string())?;
        insert_sources(&tx, claim_id, sources)?;
    }
    tx.commit().map_err(|err| err.to_string())
}

pub fn delete_claim(conn: &mut Connection, claim_id: i64) -> Result<(), String> {
    let tx = conn.transaction().map_err(|err| err.to_string())?;
    tx.execute("DELETE FROM claim_sources WHERE claim_id=?1", [claim_id])
        .map_err(|err| err.to_string())?;
    tx.execute("DELETE FROM character_claims WHERE id=?1", [claim_id])
        .map_err(|err| err.to_string())?;
    tx.commit().map_err(|err| err.to_string())
}

pub fn set_character_field(
    conn: &mut Connection,
    character_id: i64,
    field: &str,
    prepared: &[PreparedClaim],
) -> Result<(), String> {
    let tx = conn.transaction().map_err(|err| err.to_string())?;
    let existing: Vec<i64> = {
        let mut stmt = tx
            .prepare("SELECT id FROM character_claims WHERE character_id=?1 AND field=?2")
            .map_err(|err| err.to_string())?;
        stmt.query_map((character_id, field), |row| row.get::<_, i64>(0))
            .map_err(|err| err.to_string())?
            .filter_map(Result::ok)
            .collect()
    };
    for id in &existing {
        tx.execute("DELETE FROM claim_sources WHERE claim_id=?1", [id])
            .map_err(|err| err.to_string())?;
        tx.execute("DELETE FROM character_claims WHERE id=?1", [id])
            .map_err(|err| err.to_string())?;
    }
    for item in prepared {
        let now = db::now();
        tx.execute(
            "INSERT INTO character_claims
             (character_id, field, kind, text, position, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
            params![
                character_id,
                field,
                item.kind,
                item.text,
                item.position,
                now
            ],
        )
        .map_err(|err| err.to_string())?;
        let claim_id = tx.last_insert_rowid();
        insert_sources(&tx, claim_id, &item.sources)?;
    }
    tx.commit().map_err(|err| err.to_string())
}

pub fn update_source_span(
    conn: &Connection,
    source_id: i64,
    scene_version: i64,
    start_offset: i64,
    end_offset: i64,
) -> Result<(), String> {
    conn.execute(
        "UPDATE claim_sources
         SET scene_version=?1, start_offset=?2, end_offset=?3
         WHERE id=?4",
        params![scene_version, start_offset, end_offset, source_id],
    )
    .map_err(|err| err.to_string())?;
    Ok(())
}
