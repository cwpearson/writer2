use serde::Deserialize;
use serde_json::{Value, json};

use super::super::{ToolCtx, decode_args};
use super::ClaimIdArgs;
use crate::characters::{
    all_characters, all_claims, character_json, claim_json, evaluate_character, evaluate_claim,
    load_claim_for_story, read_character_value,
};
use crate::status::StatusResolver;

pub(super) fn list_characters(ctx: &mut ToolCtx, _raw: &str) -> Result<Value, String> {
    let conn = ctx.lock();
    let records = all_characters(&conn, ctx.story_id)?;
    let mut resolver = StatusResolver::new(&conn, ctx.story_id);
    let characters: Vec<Value> = records
        .iter()
        .map(|record| character_json(&evaluate_character(&mut resolver, record)))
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

pub(super) fn read_character(ctx: &mut ToolCtx, raw: &str) -> Result<Value, String> {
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

pub(super) fn list_claims(ctx: &mut ToolCtx, raw: &str) -> Result<Value, String> {
    let mut args: ListClaimsArgs = decode_args(raw)?;
    if args.limit <= 0 || args.limit > 500 {
        args.limit = 200;
    }
    let conn = ctx.lock();
    let claims = all_claims(&conn, ctx.story_id)?;
    let mut resolver = StatusResolver::new(&conn, ctx.story_id);
    let mut out = Vec::new();
    for record in &claims {
        if let Some(character_id) = args.character_id
            && record.claim.character_id != character_id
        {
            continue;
        }
        if !args.field.is_empty() && record.claim.field != args.field {
            continue;
        }
        let evaluation = evaluate_claim(&mut resolver, record);
        if !args.status.is_empty() && evaluation.status != args.status {
            continue;
        }
        out.push(claim_json(&evaluation));
        if out.len() as i64 >= args.limit {
            break;
        }
    }
    Ok(json!({"claims": out}))
}

pub(super) fn read_claim(ctx: &mut ToolCtx, raw: &str) -> Result<Value, String> {
    let args: ClaimIdArgs = decode_args(raw)?;
    let conn = ctx.lock();
    let record = load_claim_for_story(&conn, ctx.story_id, args.claim_id)?;
    let mut resolver = StatusResolver::new(&conn, ctx.story_id);
    let evaluation = evaluate_claim(&mut resolver, &record);
    Ok(json!({
        "claim": claim_json(&evaluation),
        "character_id": evaluation.claim.character_id,
    }))
}
