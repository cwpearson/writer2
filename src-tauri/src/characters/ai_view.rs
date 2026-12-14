use rusqlite::Connection;
use serde_json::{Value, json};

use super::domain::{
    CharacterEvaluation, ClaimEvaluation, SourceEvaluation, SourceRevalidation, evaluate_character,
    evaluate_claim,
};
use super::store::{load_character_record, load_claim_for_story};
use crate::models::{STATUS_OK, STATUS_UNAVAILABLE};
use crate::status::StatusResolver;

pub fn character_json(evaluation: &CharacterEvaluation) -> Value {
    let mut aliases = evaluation.aliases.clone();
    aliases.sort();
    let field_coverage: Vec<String> = evaluation
        .fields
        .iter()
        .map(|field| field.field.clone())
        .collect();
    json!({
        "id": evaluation.character.id,
        "name": evaluation.character.name,
        "aliases": aliases,
        "field_coverage": field_coverage,
        "claim_count": evaluation.claim_count,
        "stale_count": evaluation.stale_count,
        "worst_status": evaluation.worst_status,
    })
}

pub fn claim_json(evaluation: &ClaimEvaluation) -> Value {
    json!({
        "id": evaluation.claim.id,
        "field": evaluation.claim.field,
        "kind": evaluation.claim.kind,
        "text": evaluation.claim.text,
        "position": evaluation.claim.position,
        "status": evaluation.status,
        "sources": source_views(&evaluation.sources),
    })
}

fn source_views(sources: &[SourceEvaluation]) -> Vec<Value> {
    let mut views = Vec::with_capacity(sources.len());
    for evaluated in sources {
        if evaluated.status == STATUS_UNAVAILABLE {
            views.push(json!({"status": evaluated.status}));
            continue;
        }
        let mut view = serde_json::Map::new();
        view.insert("scene_id".into(), json!(evaluated.source.scene_id));
        view.insert("status".into(), json!(evaluated.status));
        view.insert("quote".into(), json!(evaluated.source.quote));
        if let Some(scene) = &evaluated.scene {
            view.insert("current_scene_version".into(), json!(scene.version));
        }
        views.push(Value::Object(view));
    }
    views
}

pub fn revalidation_json(results: &[SourceRevalidation]) -> Vec<Value> {
    results
        .iter()
        .map(|result| match result.scene_id {
            Some(scene_id) => json!({
                "claim_id": result.claim_id,
                "scene_id": scene_id,
                "status": result.status,
            }),
            None => json!({
                "claim_id": result.claim_id,
                "status": result.status,
            }),
        })
        .collect()
}

pub fn character_state(
    conn: &Connection,
    story_id: i64,
    character_id: i64,
) -> Result<Value, String> {
    let record = load_character_record(conn, story_id, character_id)?;
    let mut resolver = StatusResolver::new(conn, story_id);
    let evaluation = evaluate_character(&mut resolver, &record);
    Ok(json!({"character": character_json(&evaluation)}))
}

pub fn read_character_value(
    conn: &Connection,
    story_id: i64,
    character_id: i64,
    include_ok: bool,
) -> Result<Value, String> {
    let record = load_character_record(conn, story_id, character_id)?;
    let mut resolver = StatusResolver::new(conn, story_id);
    let evaluation = evaluate_character(&mut resolver, &record);
    let claims: Vec<Value> = evaluation
        .claims
        .iter()
        .filter(|claim| include_ok || claim.status != STATUS_OK)
        .map(claim_json)
        .collect();
    Ok(json!({
        "character": character_json(&evaluation),
        "claims": claims,
    }))
}

pub fn claim_response(conn: &Connection, story_id: i64, claim_id: i64) -> Result<Value, String> {
    let record = load_claim_for_story(conn, story_id, claim_id)?;
    let mut resolver = StatusResolver::new(conn, story_id);
    let evaluation = evaluate_claim(&mut resolver, &record);
    Ok(json!({"claim": claim_json(&evaluation)}))
}
