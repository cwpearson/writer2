use std::collections::HashSet;

use rusqlite::{Connection, OptionalExtension};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Tool, ToolCtx, decode_args, load_active_scene, make_tool, schema};
use crate::db;
use crate::delta::{delta_text, locate_quote};
use crate::models::{
    CLAIM_FIELDS, Character, CharacterAlias, CharacterClaim, ClaimSource, STATUS_OK, STATUS_STALE,
    STATUS_UNAVAILABLE, STATUS_UNSOURCED,
};
use crate::status::{StatusResolver, worst_status};

// ---------------------------------------------------------------------------
// Records and views
// ---------------------------------------------------------------------------

pub struct ClaimRecord {
    pub claim: CharacterClaim,
    pub sources: Vec<ClaimSource>,
}

pub struct CharacterRecord {
    pub character: Character,
    pub aliases: Vec<CharacterAlias>,
    pub claims: Vec<ClaimRecord>,
}

fn load_sources(conn: &Connection, claim_id: i64) -> Result<Vec<ClaimSource>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, claim_id, scene_id, scene_version, quote, start_offset, end_offset, created_at
             FROM claim_sources WHERE claim_id=?1 ORDER BY id",
        )
        .map_err(|err| err.to_string())?;
    let rows = stmt
        .query_map([claim_id], |row| {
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
        })
        .map_err(|err| err.to_string())?;
    Ok(rows.filter_map(Result::ok).collect())
}

fn load_claim_record(conn: &Connection, claim_id: i64) -> Result<ClaimRecord, String> {
    let claim = conn
        .query_row(
            "SELECT id, character_id, field, kind, text, position, created_at, updated_at
             FROM character_claims WHERE id=?1",
            [claim_id],
            |row| {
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
            },
        )
        .optional()
        .map_err(|err| err.to_string())?
        .ok_or_else(|| format!("claim {claim_id} not found"))?;
    let sources = load_sources(conn, claim.id)?;
    Ok(ClaimRecord { claim, sources })
}

/// Loads a claim and verifies it belongs to the story.
fn load_claim_for_story(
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

fn load_character_record(
    conn: &Connection,
    story_id: i64,
    character_id: i64,
) -> Result<CharacterRecord, String> {
    let character = conn
        .query_row(
            "SELECT id, story_id, name, created_at, updated_at FROM characters
             WHERE id=?1 AND story_id=?2 LIMIT 1",
            (character_id, story_id),
            |row| {
                Ok(Character {
                    id: row.get(0)?,
                    story_id: row.get(1)?,
                    name: row.get(2)?,
                    created_at: row.get(3)?,
                    updated_at: row.get(4)?,
                })
            },
        )
        .optional()
        .map_err(|err| err.to_string())?
        .ok_or_else(|| format!("character {character_id} not found"))?;

    let mut alias_stmt = conn
        .prepare("SELECT id, character_id, alias, created_at FROM character_aliases WHERE character_id=?1 ORDER BY id")
        .map_err(|err| err.to_string())?;
    let aliases: Vec<CharacterAlias> = alias_stmt
        .query_map([character.id], |row| {
            Ok(CharacterAlias {
                id: row.get(0)?,
                character_id: row.get(1)?,
                alias: row.get(2)?,
                created_at: row.get(3)?,
            })
        })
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
        .query_map([character.id], |row| {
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
        })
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

fn all_characters(conn: &Connection, story_id: i64) -> Result<Vec<CharacterRecord>, String> {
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
        .query_map([story_id], |row| {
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
        })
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

fn source_views(resolver: &mut StatusResolver<'_>, record: &ClaimRecord) -> Vec<Value> {
    let mut views = Vec::with_capacity(record.sources.len());
    for source in &record.sources {
        let status = resolver.source_status(source);
        if status == STATUS_UNAVAILABLE {
            views.push(json!({"status": status}));
            continue;
        }
        let mut view = serde_json::Map::new();
        view.insert("scene_id".into(), json!(source.scene_id));
        view.insert("status".into(), json!(status));
        view.insert("quote".into(), json!(source.quote));
        if let Some(scene) = resolver.scene(source.scene_id) {
            view.insert("current_scene_version".into(), json!(scene.version));
        }
        views.push(Value::Object(view));
    }
    views
}

fn claim_view(resolver: &mut StatusResolver<'_>, record: &ClaimRecord) -> Value {
    let status = resolver.claim_status(&record.sources);
    json!({
        "id": record.claim.id,
        "field": record.claim.field,
        "kind": record.claim.kind,
        "text": record.claim.text,
        "position": record.claim.position,
        "status": status,
        "sources": source_views(resolver, record),
    })
}

fn character_view(resolver: &mut StatusResolver<'_>, record: &CharacterRecord) -> Value {
    let mut aliases: Vec<String> = record
        .aliases
        .iter()
        .map(|alias| alias.alias.clone())
        .collect();
    aliases.sort();
    let mut covered: HashSet<String> = HashSet::new();
    let mut statuses = Vec::new();
    let mut stale_count = 0i64;
    for claim in &record.claims {
        covered.insert(claim.claim.field.clone());
        let status = resolver.claim_status(&claim.sources);
        if status == STATUS_STALE {
            stale_count += 1;
        }
        statuses.push(status);
    }
    let field_coverage: Vec<String> = CLAIM_FIELDS
        .iter()
        .filter(|field| covered.contains(**field))
        .map(|field| (*field).to_string())
        .collect();
    let worst = if statuses.is_empty() {
        STATUS_UNSOURCED.to_string()
    } else {
        worst_status(&statuses)
    };
    json!({
        "id": record.character.id,
        "name": record.character.name,
        "aliases": aliases,
        "field_coverage": field_coverage,
        "claim_count": record.claims.len(),
        "stale_count": stale_count,
        "worst_status": worst,
    })
}

fn character_state(conn: &Connection, story_id: i64, character_id: i64) -> Result<Value, String> {
    let record = load_character_record(conn, story_id, character_id)?;
    let mut resolver = StatusResolver::new(conn, story_id);
    Ok(json!({"character": character_view(&mut resolver, &record)}))
}

fn read_character_value(
    conn: &Connection,
    story_id: i64,
    character_id: i64,
    include_ok: bool,
) -> Result<Value, String> {
    let record = load_character_record(conn, story_id, character_id)?;
    let mut resolver = StatusResolver::new(conn, story_id);
    let mut claims = Vec::with_capacity(record.claims.len());
    for claim in &record.claims {
        let view = claim_view(&mut resolver, claim);
        if !include_ok && view["status"].as_str() == Some(STATUS_OK) {
            continue;
        }
        claims.push(view);
    }
    Ok(json!({
        "character": character_view(&mut resolver, &record),
        "claims": claims,
    }))
}

// ---------------------------------------------------------------------------
// Source resolution
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize)]
struct SourceInput {
    #[serde(default)]
    scene_id: i64,
    #[serde(default)]
    quote: String,
    #[serde(default)]
    occurrence: Option<i64>,
}

struct ResolvedSource {
    scene_id: i64,
    scene_version: i64,
    quote: String,
    start_offset: i64,
    end_offset: i64,
}

fn resolve_sources(
    conn: &Connection,
    story_id: i64,
    inputs: &[SourceInput],
) -> Result<Vec<ResolvedSource>, String> {
    if inputs.is_empty() {
        return Err("at least one source quote is required".into());
    }
    let mut out = Vec::with_capacity(inputs.len());
    for input in inputs {
        if input.quote.trim().is_empty() {
            return Err("source quotes cannot be empty".into());
        }
        let scene = load_active_scene(conn, story_id, input.scene_id)?;
        let span = locate_quote(
            &delta_text(&scene.body_delta),
            &input.quote,
            input.occurrence,
        )
        .ok_or_else(|| {
            format!(
                "quote not found in scene {}: {:?}",
                input.scene_id, input.quote
            )
        })?;
        out.push(ResolvedSource {
            scene_id: scene.id,
            scene_version: scene.version,
            quote: input.quote.clone(),
            start_offset: span.start as i64,
            end_offset: span.end as i64,
        });
    }
    Ok(out)
}

fn insert_sources(
    tx: &rusqlite::Transaction<'_>,
    claim_id: i64,
    sources: &[ResolvedSource],
) -> Result<(), String> {
    let now = db::now();
    for source in sources {
        tx.execute(
            "INSERT INTO claim_sources
             (claim_id, scene_id, scene_version, quote, start_offset, end_offset, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            rusqlite::params![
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

fn next_claim_position(conn: &Connection, character_id: i64, field: &str) -> Result<i64, String> {
    conn.query_row(
        "SELECT COALESCE(MAX(position), 0) + 1 FROM character_claims
         WHERE character_id=?1 AND field=?2",
        (character_id, field),
        |row| row.get(0),
    )
    .map_err(|err| err.to_string())
}

fn valid_claim_field(field: &str) -> bool {
    CLAIM_FIELDS.contains(&field)
}

fn normalize_kind(kind: &str) -> Result<String, String> {
    if kind.is_empty() {
        return Ok("stated".into());
    }
    if kind == "stated" || kind == "inferred" {
        return Ok(kind.to_string());
    }
    Err("kind must be stated or inferred".into())
}

// ---------------------------------------------------------------------------
// Reads
// ---------------------------------------------------------------------------

fn list_characters(ctx: &mut ToolCtx, _raw: &str) -> Result<Value, String> {
    let conn = ctx.lock();
    let records = all_characters(&conn, ctx.story_id)?;
    let mut resolver = StatusResolver::new(&conn, ctx.story_id);
    let characters: Vec<Value> = records
        .iter()
        .map(|record| character_view(&mut resolver, record))
        .collect();
    Ok(json!({"characters": characters}))
}

#[derive(Deserialize)]
struct ReadCharacterArgs {
    #[serde(default)]
    character_id: i64,
    #[serde(default)]
    include_ok: bool,
}

fn read_character(ctx: &mut ToolCtx, raw: &str) -> Result<Value, String> {
    let args: ReadCharacterArgs = decode_args(raw)?;
    let conn = ctx.lock();
    read_character_value(&conn, ctx.story_id, args.character_id, args.include_ok)
}

#[derive(Deserialize)]
struct ListClaimsArgs {
    #[serde(default)]
    character_id: Option<i64>,
    #[serde(default)]
    field: String,
    #[serde(default)]
    status: String,
    #[serde(default)]
    limit: i64,
}

fn list_claims(ctx: &mut ToolCtx, raw: &str) -> Result<Value, String> {
    let mut args: ListClaimsArgs = decode_args(raw)?;
    if args.limit <= 0 || args.limit > 500 {
        args.limit = 200;
    }
    let conn = ctx.lock();
    let claims = all_claims(&conn, ctx.story_id)?;
    let mut resolver = StatusResolver::new(&conn, ctx.story_id);
    let mut out = Vec::new();
    for record in &claims {
        if let Some(character_id) = args.character_id {
            if record.claim.character_id != character_id {
                continue;
            }
        }
        if !args.field.is_empty() && record.claim.field != args.field {
            continue;
        }
        let view = claim_view(&mut resolver, record);
        if !args.status.is_empty() && view["status"].as_str() != Some(args.status.as_str()) {
            continue;
        }
        out.push(view);
        if out.len() as i64 >= args.limit {
            break;
        }
    }
    Ok(json!({"claims": out}))
}

#[derive(Deserialize)]
struct ClaimIdArgs {
    #[serde(default)]
    claim_id: i64,
}

fn read_claim(ctx: &mut ToolCtx, raw: &str) -> Result<Value, String> {
    let args: ClaimIdArgs = decode_args(raw)?;
    let conn = ctx.lock();
    let record = load_claim_for_story(&conn, ctx.story_id, args.claim_id)?;
    let mut resolver = StatusResolver::new(&conn, ctx.story_id);
    Ok(json!({
        "claim": claim_view(&mut resolver, &record),
        "character_id": record.claim.character_id,
    }))
}

// ---------------------------------------------------------------------------
// Character lifecycle
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct NameArgs {
    #[serde(default)]
    name: String,
}

fn create_character(ctx: &mut ToolCtx, raw: &str) -> Result<Value, String> {
    let args: NameArgs = decode_args(raw)?;
    let name = args.name.trim().to_string();
    if name.is_empty() {
        return Err("name is required".into());
    }
    let conn = ctx.lock();
    let existing: Option<i64> = conn
        .query_row(
            "SELECT id FROM characters WHERE story_id=?1 AND lower(name)=lower(?2) LIMIT 1",
            (ctx.story_id, &name),
            |row| row.get(0),
        )
        .optional()
        .map_err(|err| err.to_string())?;
    if let Some(id) = existing {
        return character_state(&conn, ctx.story_id, id);
    }
    let now = db::now();
    conn.execute(
        "INSERT INTO characters (story_id, name, created_at, updated_at) VALUES (?1, ?2, ?3, ?3)",
        rusqlite::params![ctx.story_id, name, now],
    )
    .map_err(|err| err.to_string())?;
    let id = conn.last_insert_rowid();
    character_state(&conn, ctx.story_id, id)
}

#[derive(Deserialize)]
struct RenameArgs {
    #[serde(default)]
    character_id: i64,
    #[serde(default)]
    name: String,
}

fn rename_character(ctx: &mut ToolCtx, raw: &str) -> Result<Value, String> {
    let args: RenameArgs = decode_args(raw)?;
    let name = args.name.trim().to_string();
    if name.is_empty() {
        return Err("name is required".into());
    }
    let conn = ctx.lock();
    let record = load_character_record(&conn, ctx.story_id, args.character_id)?;
    let clash: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM characters
             WHERE story_id=?1 AND lower(name)=lower(?2) AND id<>?3",
            (ctx.story_id, &name, record.character.id),
            |row| row.get(0),
        )
        .map_err(|err| err.to_string())?;
    if clash > 0 {
        return Err(format!("another character is already named {name:?}"));
    }
    conn.execute(
        "UPDATE characters SET name=?1, updated_at=?2 WHERE id=?3",
        rusqlite::params![name, db::now(), record.character.id],
    )
    .map_err(|err| err.to_string())?;
    character_state(&conn, ctx.story_id, record.character.id)
}

#[derive(Deserialize)]
struct CharacterIdArgs {
    #[serde(default)]
    character_id: i64,
}

fn remove_character(ctx: &mut ToolCtx, raw: &str) -> Result<Value, String> {
    let args: CharacterIdArgs = decode_args(raw)?;
    let mut conn = ctx.lock();
    let record = load_character_record(&conn, ctx.story_id, args.character_id)?;
    let tx = conn.transaction().map_err(|err| err.to_string())?;
    tx.execute(
        "DELETE FROM claim_sources WHERE claim_id IN
         (SELECT id FROM character_claims WHERE character_id=?1)",
        [record.character.id],
    )
    .map_err(|err| err.to_string())?;
    tx.execute(
        "DELETE FROM character_claims WHERE character_id=?1",
        [record.character.id],
    )
    .map_err(|err| err.to_string())?;
    tx.execute(
        "DELETE FROM character_aliases WHERE character_id=?1",
        [record.character.id],
    )
    .map_err(|err| err.to_string())?;
    tx.execute("DELETE FROM characters WHERE id=?1", [record.character.id])
        .map_err(|err| err.to_string())?;
    tx.commit().map_err(|err| err.to_string())?;
    Ok(json!({"removed_character_id": record.character.id}))
}

#[derive(Deserialize)]
struct MergeArgs {
    #[serde(default)]
    from_character_id: i64,
    #[serde(default)]
    into_character_id: i64,
}

fn merge_characters(ctx: &mut ToolCtx, raw: &str) -> Result<Value, String> {
    let args: MergeArgs = decode_args(raw)?;
    if args.from_character_id == args.into_character_id {
        return Err("cannot merge a character into itself".into());
    }
    let mut conn = ctx.lock();
    let from = load_character_record(&conn, ctx.story_id, args.from_character_id)?;
    let into = load_character_record(&conn, ctx.story_id, args.into_character_id)?;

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
            rusqlite::params![into.character.id, alias, now],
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
            rusqlite::params![into.character.id, now, claim.claim.id],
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
    tx.commit().map_err(|err| err.to_string())?;

    character_state(&conn, ctx.story_id, into.character.id)
}

#[derive(Deserialize)]
struct AliasArgs {
    #[serde(default)]
    character_id: i64,
    #[serde(default)]
    alias: String,
}

fn add_character_alias(ctx: &mut ToolCtx, raw: &str) -> Result<Value, String> {
    let args: AliasArgs = decode_args(raw)?;
    let alias = args.alias.trim().to_string();
    if alias.is_empty() {
        return Err("alias is required".into());
    }
    let conn = ctx.lock();
    let record = load_character_record(&conn, ctx.story_id, args.character_id)?;
    if alias.to_lowercase() == record.character.name.to_lowercase() {
        return character_state(&conn, ctx.story_id, record.character.id);
    }
    let existing: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM character_aliases
             WHERE character_id=?1 AND lower(alias)=lower(?2)",
            (record.character.id, &alias),
            |row| row.get(0),
        )
        .map_err(|err| err.to_string())?;
    if existing == 0 {
        conn.execute(
            "INSERT INTO character_aliases (character_id, alias, created_at) VALUES (?1, ?2, ?3)",
            rusqlite::params![record.character.id, alias, db::now()],
        )
        .map_err(|err| err.to_string())?;
    }
    character_state(&conn, ctx.story_id, record.character.id)
}

fn remove_character_alias(ctx: &mut ToolCtx, raw: &str) -> Result<Value, String> {
    let args: AliasArgs = decode_args(raw)?;
    let conn = ctx.lock();
    let record = load_character_record(&conn, ctx.story_id, args.character_id)?;
    conn.execute(
        "DELETE FROM character_aliases WHERE character_id=?1 AND lower(alias)=lower(?2)",
        (record.character.id, args.alias.trim()),
    )
    .map_err(|err| err.to_string())?;
    character_state(&conn, ctx.story_id, record.character.id)
}

// ---------------------------------------------------------------------------
// Claim lifecycle
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct AddClaimArgs {
    #[serde(default)]
    character_id: i64,
    #[serde(default)]
    field: String,
    #[serde(default)]
    text: String,
    #[serde(default)]
    kind: String,
    #[serde(default)]
    position: Option<i64>,
    #[serde(default)]
    sources: Vec<SourceInput>,
}

fn add_character_claim(ctx: &mut ToolCtx, raw: &str) -> Result<Value, String> {
    let args: AddClaimArgs = decode_args(raw)?;
    let mut conn = ctx.lock();
    load_character_record(&conn, ctx.story_id, args.character_id)?;
    if !valid_claim_field(&args.field) {
        return Err(format!(
            "field {:?} is not a valid character field",
            args.field
        ));
    }
    let text = args.text.trim().to_string();
    if text.is_empty() {
        return Err("text is required".into());
    }
    let kind = normalize_kind(&args.kind)?;
    let sources = resolve_sources(&conn, ctx.story_id, &args.sources)?;

    let requested = args.position.unwrap_or(0);
    let mut position = requested;
    if position <= 0 {
        position = next_claim_position(&conn, args.character_id, &args.field)?;
    }
    let now = db::now();
    let tx = conn.transaction().map_err(|err| err.to_string())?;
    if requested > 0 {
        tx.execute(
            "UPDATE character_claims SET position = position + 1, updated_at=?4
             WHERE character_id=?1 AND field=?2 AND position>=?3",
            rusqlite::params![args.character_id, args.field, requested, now],
        )
        .map_err(|err| err.to_string())?;
    }
    tx.execute(
        "INSERT INTO character_claims
         (character_id, field, kind, text, position, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
        rusqlite::params![args.character_id, args.field, kind, text, position, now],
    )
    .map_err(|err| err.to_string())?;
    let claim_id = tx.last_insert_rowid();
    insert_sources(&tx, claim_id, &sources)?;
    tx.commit().map_err(|err| err.to_string())?;

    let record = load_claim_for_story(&conn, ctx.story_id, claim_id)?;
    let mut resolver = StatusResolver::new(&conn, ctx.story_id);
    Ok(json!({"claim": claim_view(&mut resolver, &record)}))
}

#[derive(Deserialize)]
struct EditClaimArgs {
    #[serde(default)]
    claim_id: i64,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    sources: Option<Vec<SourceInput>>,
}

fn edit_character_claim(ctx: &mut ToolCtx, raw: &str) -> Result<Value, String> {
    let args: EditClaimArgs = decode_args(raw)?;
    let mut conn = ctx.lock();
    let record = load_claim_for_story(&conn, ctx.story_id, args.claim_id)?;

    let mut next_text: Option<String> = None;
    if let Some(text) = &args.text {
        let trimmed = text.trim().to_string();
        if trimmed.is_empty() {
            return Err("text cannot be empty".into());
        }
        next_text = Some(trimmed);
    }
    let mut next_kind: Option<String> = None;
    if let Some(kind) = &args.kind {
        next_kind = Some(normalize_kind(kind)?);
    }
    let mut sources: Option<Vec<ResolvedSource>> = None;
    if let Some(inputs) = &args.sources {
        sources = Some(resolve_sources(&conn, ctx.story_id, inputs)?);
    }

    let tx = conn.transaction().map_err(|err| err.to_string())?;
    if next_text.is_some() || next_kind.is_some() {
        let now = db::now();
        tx.execute(
            "UPDATE character_claims SET text=COALESCE(?1, text), kind=COALESCE(?2, kind), updated_at=?3
             WHERE id=?4",
            rusqlite::params![next_text, next_kind, now, record.claim.id],
        )
        .map_err(|err| err.to_string())?;
    }
    if let Some(sources) = &sources {
        tx.execute(
            "DELETE FROM claim_sources WHERE claim_id=?1",
            [record.claim.id],
        )
        .map_err(|err| err.to_string())?;
        insert_sources(&tx, record.claim.id, sources)?;
    }
    tx.commit().map_err(|err| err.to_string())?;

    let record = load_claim_for_story(&conn, ctx.story_id, record.claim.id)?;
    let mut resolver = StatusResolver::new(&conn, ctx.story_id);
    Ok(json!({"claim": claim_view(&mut resolver, &record)}))
}

fn remove_character_claim(ctx: &mut ToolCtx, raw: &str) -> Result<Value, String> {
    let args: ClaimIdArgs = decode_args(raw)?;
    let mut conn = ctx.lock();
    let record = load_claim_for_story(&conn, ctx.story_id, args.claim_id)?;
    let tx = conn.transaction().map_err(|err| err.to_string())?;
    tx.execute(
        "DELETE FROM claim_sources WHERE claim_id=?1",
        [record.claim.id],
    )
    .map_err(|err| err.to_string())?;
    tx.execute(
        "DELETE FROM character_claims WHERE id=?1",
        [record.claim.id],
    )
    .map_err(|err| err.to_string())?;
    tx.commit().map_err(|err| err.to_string())?;
    Ok(json!({"removed_claim_id": record.claim.id}))
}

#[derive(Deserialize)]
struct ClaimInput {
    #[serde(default)]
    text: String,
    #[serde(default)]
    kind: String,
    #[serde(default)]
    position: Option<i64>,
    #[serde(default)]
    sources: Vec<SourceInput>,
}

#[derive(Deserialize)]
struct SetFieldArgs {
    #[serde(default)]
    character_id: i64,
    #[serde(default)]
    field: String,
    #[serde(default)]
    claims: Vec<ClaimInput>,
}

fn set_character_field(ctx: &mut ToolCtx, raw: &str) -> Result<Value, String> {
    let args: SetFieldArgs = decode_args(raw)?;
    let mut conn = ctx.lock();
    load_character_record(&conn, ctx.story_id, args.character_id)?;
    if !valid_claim_field(&args.field) {
        return Err(format!(
            "field {:?} is not a valid character field",
            args.field
        ));
    }
    struct Prepared {
        kind: String,
        text: String,
        position: i64,
        sources: Vec<ResolvedSource>,
    }
    let mut prepared = Vec::with_capacity(args.claims.len());
    for (index, input) in args.claims.iter().enumerate() {
        let text = input.text.trim().to_string();
        if text.is_empty() {
            return Err(format!("claim {index} has empty text"));
        }
        let kind = normalize_kind(&input.kind)?;
        let sources = resolve_sources(&conn, ctx.story_id, &input.sources)?;
        let mut position = index as i64 + 1;
        if let Some(requested) = input.position {
            if requested > 0 {
                position = requested;
            }
        }
        prepared.push(Prepared {
            kind,
            text,
            position,
            sources,
        });
    }

    let tx = conn.transaction().map_err(|err| err.to_string())?;
    let existing: Vec<i64> = {
        let mut stmt = tx
            .prepare("SELECT id FROM character_claims WHERE character_id=?1 AND field=?2")
            .map_err(|err| err.to_string())?;
        stmt.query_map((args.character_id, &args.field), |row| row.get::<_, i64>(0))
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
    for item in &prepared {
        let now = db::now();
        tx.execute(
            "INSERT INTO character_claims
             (character_id, field, kind, text, position, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
            rusqlite::params![
                args.character_id,
                args.field,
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
    tx.commit().map_err(|err| err.to_string())?;

    read_character_value(&conn, ctx.story_id, args.character_id, false)
}

// ---------------------------------------------------------------------------
// Staleness maintenance
// ---------------------------------------------------------------------------

fn revalidate_sources(
    conn: &Connection,
    story_id: i64,
    claim_id: i64,
    sources: &[ClaimSource],
) -> Result<Vec<Value>, String> {
    let mut resolver = StatusResolver::new(conn, story_id);
    let mut results = Vec::new();
    for source in sources {
        let Some(scene) = resolver.scene(source.scene_id) else {
            results.push(json!({"claim_id": claim_id, "status": STATUS_UNAVAILABLE}));
            continue;
        };
        let spans = crate::delta::locate_quote_spans(&delta_text(&scene.body_delta), &source.quote);
        if spans.is_empty() {
            results.push(json!({
                "claim_id": claim_id,
                "scene_id": source.scene_id,
                "status": crate::models::STATUS_MISSING,
            }));
            continue;
        }
        let mut best = spans[0];
        let mut best_distance = (best.start as i64 - source.start_offset).abs();
        for span in &spans[1..] {
            let distance = (span.start as i64 - source.start_offset).abs();
            if distance < best_distance {
                best = *span;
                best_distance = distance;
            }
        }
        conn.execute(
            "UPDATE claim_sources
             SET scene_version=?1, start_offset=?2, end_offset=?3
             WHERE id=?4",
            rusqlite::params![scene.version, best.start as i64, best.end as i64, source.id],
        )
        .map_err(|err| err.to_string())?;
        results.push(json!({
            "claim_id": claim_id,
            "scene_id": source.scene_id,
            "status": STATUS_OK,
        }));
    }
    Ok(results)
}

fn revalidate_claim(ctx: &mut ToolCtx, raw: &str) -> Result<Value, String> {
    let args: ClaimIdArgs = decode_args(raw)?;
    let conn = ctx.lock();
    let record = load_claim_for_story(&conn, ctx.story_id, args.claim_id)?;
    let results = revalidate_sources(&conn, ctx.story_id, record.claim.id, &record.sources)?;
    let record = load_claim_for_story(&conn, ctx.story_id, record.claim.id)?;
    let mut resolver = StatusResolver::new(&conn, ctx.story_id);
    Ok(json!({
        "sources": results,
        "claim": claim_view(&mut resolver, &record),
    }))
}

fn revalidate_character(ctx: &mut ToolCtx, raw: &str) -> Result<Value, String> {
    let args: CharacterIdArgs = decode_args(raw)?;
    let conn = ctx.lock();
    let record = load_character_record(&conn, ctx.story_id, args.character_id)?;
    let mut results = Vec::new();
    for claim in &record.claims {
        let source_results =
            revalidate_sources(&conn, ctx.story_id, claim.claim.id, &claim.sources)?;
        results.extend(source_results);
    }
    Ok(json!({"results": results}))
}

// ---------------------------------------------------------------------------
// Schemas
// ---------------------------------------------------------------------------

fn source_array_prop() -> Value {
    json!({
        "type": "array",
        "description": "One or more exact quotes from active scenes. Each quote must appear verbatim in the referenced scene.",
        "items": {
            "type": "object",
            "properties": {
                "scene_id": {"type": "integer"},
                "quote": {"type": "string"},
                "occurrence": {"type": "integer", "description": "0-based index when the quote appears more than once (optional)"},
            },
            "required": ["scene_id", "quote"],
        },
    })
}

fn field_enum() -> Value {
    json!({"type": "string", "enum": CLAIM_FIELDS})
}

pub fn character_read_tools() -> Vec<Tool> {
    vec![
        make_tool(
            "list_characters",
            "List characters with aliases, field coverage and worst claim status.",
            schema(json!({}), &[]),
            list_characters,
        ),
        make_tool(
            "read_character",
            "Read a character's claims and grounded sources. By default only claims needing attention are returned; pass include_ok=true to also return healthy claims.",
            schema(
                json!({
                    "character_id": {"type": "integer"},
                    "include_ok": {"type": "boolean"},
                }),
                &["character_id"],
            ),
            read_character,
        ),
        make_tool(
            "list_claims",
            "Work queue of claims, optionally filtered by character, field or status.",
            schema(
                json!({
                    "character_id": {"type": "integer"},
                    "field": field_enum(),
                    "status": {"type": "string", "enum": [STATUS_OK, STATUS_STALE, crate::models::STATUS_MISSING, STATUS_UNAVAILABLE, STATUS_UNSOURCED]},
                    "limit": {"type": "integer"},
                }),
                &[],
            ),
            list_claims,
        ),
        make_tool(
            "read_claim",
            "Read one claim with its grounded sources.",
            schema(json!({"claim_id": {"type": "integer"}}), &["claim_id"]),
            read_claim,
        ),
    ]
}

pub fn character_write_tools() -> Vec<Tool> {
    vec![
        make_tool(
            "create_character",
            "Create a character, or return the existing one with the same name (case-insensitive).",
            schema(json!({"name": {"type": "string"}}), &["name"]),
            create_character,
        ),
        make_tool(
            "rename_character",
            "Rename a character.",
            schema(
                json!({"character_id": {"type": "integer"}, "name": {"type": "string"}}),
                &["character_id", "name"],
            ),
            rename_character,
        ),
        make_tool(
            "remove_character",
            "Delete a character and all of its claims.",
            schema(
                json!({"character_id": {"type": "integer"}}),
                &["character_id"],
            ),
            remove_character,
        ),
        make_tool(
            "merge_characters",
            "Merge one character into another, reparenting claims and aliases and dropping exact duplicates.",
            schema(
                json!({
                    "from_character_id": {"type": "integer"},
                    "into_character_id": {"type": "integer"},
                }),
                &["from_character_id", "into_character_id"],
            ),
            merge_characters,
        ),
        make_tool(
            "add_character_alias",
            "Add an alias to a character.",
            schema(
                json!({"character_id": {"type": "integer"}, "alias": {"type": "string"}}),
                &["character_id", "alias"],
            ),
            add_character_alias,
        ),
        make_tool(
            "remove_character_alias",
            "Remove an alias from a character.",
            schema(
                json!({"character_id": {"type": "integer"}, "alias": {"type": "string"}}),
                &["character_id", "alias"],
            ),
            remove_character_alias,
        ),
        make_tool(
            "add_character_claim",
            "Add one atomic claim about a character, grounded in exact quotes.",
            schema(
                json!({
                    "character_id": {"type": "integer"},
                    "field": field_enum(),
                    "text": {"type": "string"},
                    "kind": {"type": "string", "enum": ["stated", "inferred"]},
                    "position": {"type": "integer"},
                    "sources": source_array_prop(),
                }),
                &["character_id", "field", "text", "sources"],
            ),
            add_character_claim,
        ),
        make_tool(
            "edit_character_claim",
            "Patch a claim's text or kind, and/or replace its sources wholesale.",
            schema(
                json!({
                    "claim_id": {"type": "integer"},
                    "text": {"type": "string"},
                    "kind": {"type": "string", "enum": ["stated", "inferred"]},
                    "sources": source_array_prop(),
                }),
                &["claim_id"],
            ),
            edit_character_claim,
        ),
        make_tool(
            "remove_character_claim",
            "Delete a claim.",
            schema(json!({"claim_id": {"type": "integer"}}), &["claim_id"]),
            remove_character_claim,
        ),
        make_tool(
            "set_character_field",
            "Replace every claim in one character field wholesale.",
            schema(
                json!({
                    "character_id": {"type": "integer"},
                    "field": field_enum(),
                    "claims": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "text": {"type": "string"},
                                "kind": {"type": "string", "enum": ["stated", "inferred"]},
                                "position": {"type": "integer"},
                                "sources": source_array_prop()["items"].clone(),
                            },
                            "required": ["text", "sources"],
                        },
                    },
                }),
                &["character_id", "field", "claims"],
            ),
            set_character_field,
        ),
        make_tool(
            "revalidate_claim",
            "Re-resolve a claim's sources against active scenes, clearing stale version markers.",
            schema(json!({"claim_id": {"type": "integer"}}), &["claim_id"]),
            revalidate_claim,
        ),
        make_tool(
            "revalidate_character",
            "Re-resolve every source on a character.",
            schema(
                json!({"character_id": {"type": "integer"}}),
                &["character_id"],
            ),
            revalidate_character,
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::EMPTY_DELTA;

    fn seeded() -> (ToolCtx, i64, i64) {
        let ctx = ToolCtx::test_ctx();
        let scene_id;
        {
            let conn = ctx.lock();
            let now = db::now();
            conn.execute(
                "INSERT INTO stories (id, title, trashed, created_at, updated_at) VALUES (1, 'Story', 0, ?1, ?1)",
                [&now],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO scenes (id, story_id, summary, position, body_delta, notes_delta, version, trashed, created_at, updated_at)
                 VALUES (1, 1, '', 1, ?1, ?2, 1, 0, ?3, ?3)",
                rusqlite::params![
                    r#"{"ops":[{"insert":"Nothing yet.\n"}]}"#,
                    EMPTY_DELTA,
                    now
                ],
            )
            .unwrap();
            scene_id = 1i64;
        }
        (ctx, scene_id, 0)
    }

    #[test]
    fn claim_quote_resolution_and_status() {
        let (mut ctx, scene_id, _) = seeded();
        {
            let conn = ctx.lock();
            conn.execute(
                "UPDATE scenes SET body_delta=?1 WHERE id=1",
                [r#"{"ops":[{"insert":"Sometimes Alice is a blacksmith.\n"}]}"#],
            )
            .unwrap();
        }
        let character = create_character(&mut ctx, &json!({"name": "Alice"}).to_string()).unwrap();
        let character_id = character["character"]["id"].as_i64().unwrap();
        let result = add_character_claim(
            &mut ctx,
            &json!({
                "character_id": character_id,
                "field": "role",
                "text": "blacksmith",
                "sources": [{"scene_id": scene_id, "quote": "Alice is a blacksmith"}],
            })
            .to_string(),
        )
        .unwrap();
        assert_eq!(result["claim"]["status"], STATUS_OK);
        assert_eq!(result["claim"]["sources"][0]["scene_id"], scene_id);
        assert_eq!(
            result["claim"]["sources"][0]["quote"],
            "Alice is a blacksmith"
        );

        let error = add_character_claim(
            &mut ctx,
            &json!({
                "character_id": character_id,
                "field": "role",
                "text": "wizard",
                "sources": [{"scene_id": scene_id, "quote": "Alice is a wizard"}],
            })
            .to_string(),
        )
        .unwrap_err();
        assert!(error.contains("quote not found"));
    }

    #[test]
    fn unavailable_sources_hide_quote_and_scene() {
        let (mut ctx, scene_id, _) = seeded();
        {
            let conn = ctx.lock();
            conn.execute(
                "UPDATE scenes SET body_delta=?1 WHERE id=1",
                [r#"{"ops":[{"insert":"Alice is a blacksmith.\n"}]}"#],
            )
            .unwrap();
        }
        let character = create_character(&mut ctx, &json!({"name": "Alice"}).to_string()).unwrap();
        let character_id = character["character"]["id"].as_i64().unwrap();
        let added = add_character_claim(
            &mut ctx,
            &json!({
                "character_id": character_id,
                "field": "role",
                "text": "blacksmith",
                "sources": [{"scene_id": scene_id, "quote": "Alice is a blacksmith"}],
            })
            .to_string(),
        )
        .unwrap();
        assert_eq!(added["claim"]["status"], STATUS_OK);
        {
            let conn = ctx.lock();
            conn.execute("UPDATE scenes SET trashed=1 WHERE id=1", [])
                .unwrap();
        }
        let read = read_character(
            &mut ctx,
            &json!({"character_id": character_id, "include_ok": true}).to_string(),
        )
        .unwrap();
        let encoded = read.to_string();
        assert!(!encoded.contains("Alice is a blacksmith"));
        assert!(!encoded.contains("scene_id"));
        assert_eq!(read["claims"][0]["status"], STATUS_UNAVAILABLE);
    }

    #[test]
    fn create_character_is_idempotent_by_name() {
        let (mut ctx, _, _) = seeded();
        let first = create_character(&mut ctx, &json!({"name": "Alice"}).to_string()).unwrap();
        let second = create_character(&mut ctx, &json!({"name": "alice"}).to_string()).unwrap();
        assert_eq!(first["character"]["id"], second["character"]["id"]);
    }

    #[test]
    fn staleness_degrades_and_revalidates() {
        let (mut ctx, scene_id, _) = seeded();
        {
            let conn = ctx.lock();
            conn.execute(
                "UPDATE scenes SET body_delta=?1 WHERE id=1",
                [r#"{"ops":[{"insert":"Alice is a blacksmith.\n"}]}"#],
            )
            .unwrap();
        }
        let character = create_character(&mut ctx, &json!({"name": "Alice"}).to_string()).unwrap();
        let character_id = character["character"]["id"].as_i64().unwrap();
        let added = add_character_claim(
            &mut ctx,
            &json!({
                "character_id": character_id,
                "field": "role",
                "text": "blacksmith",
                "sources": [{"scene_id": scene_id, "quote": "Alice is a blacksmith"}],
            })
            .to_string(),
        )
        .unwrap();
        let claim_id = added["claim"]["id"].as_i64().unwrap();

        {
            let conn = ctx.lock();
            conn.execute(
                "UPDATE scenes SET body_delta=?1, version=2 WHERE id=1",
                [r#"{"ops":[{"insert":"Alice is a blacksmith. She forges swords.\n"}]}"#],
            )
            .unwrap();
        }
        let read = read_claim(&mut ctx, &json!({"claim_id": claim_id}).to_string()).unwrap();
        assert_eq!(read["claim"]["status"], STATUS_STALE);

        revalidate_claim(&mut ctx, &json!({"claim_id": claim_id}).to_string()).unwrap();
        let read = read_claim(&mut ctx, &json!({"claim_id": claim_id}).to_string()).unwrap();
        assert_eq!(read["claim"]["status"], STATUS_OK);

        {
            let conn = ctx.lock();
            conn.execute(
                "UPDATE scenes SET body_delta=?1, version=3 WHERE id=1",
                [r#"{"ops":[{"insert":"Alice left town.\n"}]}"#],
            )
            .unwrap();
        }
        let read = read_claim(&mut ctx, &json!({"claim_id": claim_id}).to_string()).unwrap();
        assert_eq!(read["claim"]["status"], crate::models::STATUS_MISSING);
    }
}
