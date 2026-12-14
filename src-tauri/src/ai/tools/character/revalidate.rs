use serde_json::{Value, json};

use super::super::{ToolCtx, decode_args};
use super::{CharacterIdArgs, ClaimIdArgs};
use crate::characters::{
    claim_json, evaluate_claim, load_character_record, load_claim_for_story, revalidate_sources,
    revalidation_json,
};
use crate::status::StatusResolver;

pub(super) fn revalidate_claim(ctx: &mut ToolCtx, raw: &str) -> Result<Value, String> {
    let args: ClaimIdArgs = decode_args(raw)?;
    let conn = ctx.lock();
    let record = load_claim_for_story(&conn, ctx.story_id, args.claim_id)?;
    let results = revalidate_sources(&conn, ctx.story_id, record.claim.id, &record.sources)?;
    let record = load_claim_for_story(&conn, ctx.story_id, record.claim.id)?;
    let mut resolver = StatusResolver::new(&conn, ctx.story_id);
    let evaluation = evaluate_claim(&mut resolver, &record);
    Ok(json!({
        "sources": revalidation_json(&results),
        "claim": claim_json(&evaluation),
    }))
}

pub(super) fn revalidate_character(ctx: &mut ToolCtx, raw: &str) -> Result<Value, String> {
    let args: CharacterIdArgs = decode_args(raw)?;
    let conn = ctx.lock();
    let record = load_character_record(&conn, ctx.story_id, args.character_id)?;
    let mut results = Vec::new();
    for claim in &record.claims {
        let source_results =
            revalidate_sources(&conn, ctx.story_id, claim.claim.id, &claim.sources)?;
        results.extend(source_results);
    }
    Ok(json!({"results": revalidation_json(&results)}))
}
