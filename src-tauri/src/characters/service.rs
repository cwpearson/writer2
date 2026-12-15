use rusqlite::{Connection, OptionalExtension};

use super::domain::{
    ClaimInput, PreparedClaim, ResolvedSource, SourceInput, SourceRevalidation, normalize_kind,
    valid_claim_field,
};
use super::store;
use crate::delta::{delta_text, locate_quote, locate_quote_spans};
use crate::models::{STATUS_MISSING, STATUS_OK, STATUS_UNAVAILABLE};
use crate::status::StatusResolver;
use crate::store::scenes::{SCENE_COLUMNS, row_to_scene};

fn load_active_scene(
    conn: &Connection,
    story_id: i64,
    scene_id: i64,
) -> Result<crate::models::Scene, String> {
    conn.query_row(
        &format!(
            "SELECT {SCENE_COLUMNS} FROM scenes WHERE id=?1 AND story_id=?2 AND trashed=0 LIMIT 1"
        ),
        (scene_id, story_id),
        row_to_scene,
    )
    .optional()
    .map_err(|err| err.to_string())?
    .ok_or_else(|| format!("scene {scene_id} is not available"))
}

pub fn resolve_sources(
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

pub fn create_character(conn: &Connection, story_id: i64, raw_name: &str) -> Result<i64, String> {
    let name = raw_name.trim().to_string();
    if name.is_empty() {
        return Err("name is required".into());
    }
    if let Some(id) = store::find_character_id_by_name(conn, story_id, &name)? {
        return Ok(id);
    }
    store::insert_character(conn, story_id, &name)
}

pub fn rename_character(
    conn: &Connection,
    story_id: i64,
    character_id: i64,
    raw_name: &str,
) -> Result<(), String> {
    let name = raw_name.trim().to_string();
    if name.is_empty() {
        return Err("name is required".into());
    }
    let record = store::load_character_record(conn, story_id, character_id)?;
    let clash = store::count_other_character_named(conn, story_id, &name, record.character.id)?;
    if clash > 0 {
        return Err(format!("another character is already named {name:?}"));
    }
    store::update_character_name(conn, record.character.id, &name)
}

pub fn remove_character(
    conn: &mut Connection,
    story_id: i64,
    character_id: i64,
) -> Result<i64, String> {
    let record = store::load_character_record(conn, story_id, character_id)?;
    store::delete_character_cascade(conn, record.character.id)?;
    Ok(record.character.id)
}

pub fn merge_characters(
    conn: &mut Connection,
    story_id: i64,
    from_character_id: i64,
    into_character_id: i64,
) -> Result<i64, String> {
    if from_character_id == into_character_id {
        return Err("cannot merge a character into itself".into());
    }
    let from = store::load_character_record(conn, story_id, from_character_id)?;
    let into = store::load_character_record(conn, story_id, into_character_id)?;
    store::merge_characters(conn, &from, &into)?;
    Ok(into.character.id)
}

pub fn add_character_alias(
    conn: &Connection,
    story_id: i64,
    character_id: i64,
    raw_alias: &str,
) -> Result<(), String> {
    let alias = raw_alias.trim().to_string();
    if alias.is_empty() {
        return Err("alias is required".into());
    }
    let record = store::load_character_record(conn, story_id, character_id)?;
    if alias.to_lowercase() == record.character.name.to_lowercase() {
        return Ok(());
    }
    if !store::alias_exists(conn, record.character.id, &alias)? {
        store::insert_alias(conn, record.character.id, &alias)?;
    }
    Ok(())
}

pub fn remove_character_alias(
    conn: &Connection,
    story_id: i64,
    character_id: i64,
    alias: &str,
) -> Result<(), String> {
    let record = store::load_character_record(conn, story_id, character_id)?;
    store::delete_alias(conn, record.character.id, alias.trim())
}

pub struct NewClaim<'a> {
    pub character_id: i64,
    pub field: &'a str,
    pub text: &'a str,
    pub kind: &'a str,
    pub position: Option<i64>,
    pub sources: &'a [SourceInput],
}

pub fn add_character_claim(
    conn: &mut Connection,
    story_id: i64,
    claim: &NewClaim<'_>,
) -> Result<i64, String> {
    store::load_character_record(conn, story_id, claim.character_id)?;
    if !valid_claim_field(claim.field) {
        return Err(format!(
            "field {:?} is not a valid character field",
            claim.field
        ));
    }
    let text = claim.text.trim().to_string();
    if text.is_empty() {
        return Err("text is required".into());
    }
    let kind = normalize_kind(claim.kind)?;
    let resolved = resolve_sources(conn, story_id, claim.sources)?;

    let requested = claim.position.unwrap_or(0);
    let mut position = requested;
    if position <= 0 {
        position = store::next_claim_position(conn, claim.character_id, claim.field)?;
    }
    store::add_claim(
        conn,
        &store::PendingClaim {
            character_id: claim.character_id,
            field: claim.field,
            kind: &kind,
            text: &text,
            requested_position: requested,
            position,
            sources: &resolved,
        },
    )
}

pub fn edit_character_claim(
    conn: &mut Connection,
    story_id: i64,
    claim_id: i64,
    raw_text: Option<&str>,
    raw_kind: Option<&str>,
    source_inputs: Option<&[SourceInput]>,
) -> Result<(), String> {
    let record = store::load_claim_for_story(conn, story_id, claim_id)?;

    let next_text = match raw_text {
        Some(text) => {
            let trimmed = text.trim().to_string();
            if trimmed.is_empty() {
                return Err("text cannot be empty".into());
            }
            Some(trimmed)
        }
        None => None,
    };
    let next_kind = match raw_kind {
        Some(kind) => Some(normalize_kind(kind)?),
        None => None,
    };
    let sources = match source_inputs {
        Some(inputs) => Some(resolve_sources(conn, story_id, inputs)?),
        None => None,
    };
    store::edit_claim(
        conn,
        record.claim.id,
        next_text.as_deref(),
        next_kind.as_deref(),
        sources.as_deref(),
    )
}

pub fn remove_character_claim(
    conn: &mut Connection,
    story_id: i64,
    claim_id: i64,
) -> Result<i64, String> {
    let record = store::load_claim_for_story(conn, story_id, claim_id)?;
    store::delete_claim(conn, record.claim.id)?;
    Ok(record.claim.id)
}

pub fn set_character_field(
    conn: &mut Connection,
    story_id: i64,
    character_id: i64,
    field: &str,
    claims: &[ClaimInput],
) -> Result<(), String> {
    store::load_character_record(conn, story_id, character_id)?;
    if !valid_claim_field(field) {
        return Err(format!("field {field:?} is not a valid character field"));
    }
    let mut prepared = Vec::with_capacity(claims.len());
    for (index, input) in claims.iter().enumerate() {
        let text = input.text.trim().to_string();
        if text.is_empty() {
            return Err(format!("claim {index} has empty text"));
        }
        let kind = normalize_kind(&input.kind)?;
        let sources = resolve_sources(conn, story_id, &input.sources)?;
        let mut position = index as i64 + 1;
        if let Some(requested) = input.position
            && requested > 0
        {
            position = requested;
        }
        prepared.push(PreparedClaim {
            kind,
            text,
            position,
            sources,
        });
    }
    store::set_character_field(conn, character_id, field, &prepared)
}

pub fn revalidate_sources(
    conn: &Connection,
    story_id: i64,
    claim_id: i64,
    sources: &[crate::models::ClaimSource],
) -> Result<Vec<SourceRevalidation>, String> {
    let mut resolver = StatusResolver::new(conn, story_id);
    let mut results = Vec::new();
    for source in sources {
        let Some(scene) = resolver.scene(source.scene_id) else {
            results.push(SourceRevalidation {
                claim_id,
                scene_id: None,
                status: STATUS_UNAVAILABLE.into(),
            });
            continue;
        };
        let spans = locate_quote_spans(&delta_text(&scene.body_delta), &source.quote);
        if spans.is_empty() {
            results.push(SourceRevalidation {
                claim_id,
                scene_id: Some(source.scene_id),
                status: STATUS_MISSING.into(),
            });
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
        store::update_source_span(
            conn,
            source.id,
            scene.version,
            best.start as i64,
            best.end as i64,
        )?;
        results.push(SourceRevalidation {
            claim_id,
            scene_id: Some(source.scene_id),
            status: STATUS_OK.into(),
        });
    }
    Ok(results)
}
