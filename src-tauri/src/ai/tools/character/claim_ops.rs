use serde::Deserialize;
use serde_json::{Value, json};

use super::super::{ToolCtx, decode_args};
use super::ClaimIdArgs;
use crate::characters::{self, ClaimInput, SourceInput};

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

pub(super) fn add_character_claim(ctx: &mut ToolCtx, raw: &str) -> Result<Value, String> {
    let args: AddClaimArgs = decode_args(raw)?;
    let mut conn = ctx.lock();
    let claim_id = characters::add_character_claim(
        &mut conn,
        ctx.story_id,
        &characters::NewClaim {
            character_id: args.character_id,
            field: &args.field,
            text: &args.text,
            kind: &args.kind,
            position: args.position,
            sources: &args.sources,
        },
    )?;
    characters::claim_response(&conn, ctx.story_id, claim_id)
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

pub(super) fn edit_character_claim(ctx: &mut ToolCtx, raw: &str) -> Result<Value, String> {
    let args: EditClaimArgs = decode_args(raw)?;
    let mut conn = ctx.lock();
    characters::edit_character_claim(
        &mut conn,
        ctx.story_id,
        args.claim_id,
        args.text.as_deref(),
        args.kind.as_deref(),
        args.sources.as_deref(),
    )?;
    characters::claim_response(&conn, ctx.story_id, args.claim_id)
}

pub(super) fn remove_character_claim(ctx: &mut ToolCtx, raw: &str) -> Result<Value, String> {
    let args: ClaimIdArgs = decode_args(raw)?;
    let mut conn = ctx.lock();
    let id = characters::remove_character_claim(&mut conn, ctx.story_id, args.claim_id)?;
    Ok(json!({"removed_claim_id": id}))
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

pub(super) fn set_character_field(ctx: &mut ToolCtx, raw: &str) -> Result<Value, String> {
    let args: SetFieldArgs = decode_args(raw)?;
    let mut conn = ctx.lock();
    characters::set_character_field(
        &mut conn,
        ctx.story_id,
        args.character_id,
        &args.field,
        &args.claims,
    )?;
    characters::read_character_value(&conn, ctx.story_id, args.character_id, false)
}
