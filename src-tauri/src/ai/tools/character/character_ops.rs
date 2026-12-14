use serde::Deserialize;
use serde_json::{Value, json};

use super::super::{ToolCtx, decode_args};
use crate::characters;

#[derive(Deserialize)]
struct NameArgs {
    #[serde(default)]
    name: String,
}

pub(super) fn create_character(ctx: &mut ToolCtx, raw: &str) -> Result<Value, String> {
    let args: NameArgs = decode_args(raw)?;
    let conn = ctx.lock();
    let id = characters::create_character(&conn, ctx.story_id, &args.name)?;
    characters::character_state(&conn, ctx.story_id, id)
}

#[derive(Deserialize)]
struct RenameArgs {
    #[serde(default)]
    character_id: i64,
    #[serde(default)]
    name: String,
}

pub(super) fn rename_character(ctx: &mut ToolCtx, raw: &str) -> Result<Value, String> {
    let args: RenameArgs = decode_args(raw)?;
    let conn = ctx.lock();
    characters::rename_character(&conn, ctx.story_id, args.character_id, &args.name)?;
    characters::character_state(&conn, ctx.story_id, args.character_id)
}

pub(super) fn remove_character(ctx: &mut ToolCtx, raw: &str) -> Result<Value, String> {
    let args: super::CharacterIdArgs = decode_args(raw)?;
    let mut conn = ctx.lock();
    let id = characters::remove_character(&mut conn, ctx.story_id, args.character_id)?;
    Ok(json!({"removed_character_id": id}))
}

#[derive(Deserialize)]
struct MergeArgs {
    #[serde(default)]
    from_character_id: i64,
    #[serde(default)]
    into_character_id: i64,
}

pub(super) fn merge_characters(ctx: &mut ToolCtx, raw: &str) -> Result<Value, String> {
    let args: MergeArgs = decode_args(raw)?;
    let mut conn = ctx.lock();
    let into_id = characters::merge_characters(
        &mut conn,
        ctx.story_id,
        args.from_character_id,
        args.into_character_id,
    )?;
    characters::character_state(&conn, ctx.story_id, into_id)
}

#[derive(Deserialize)]
struct AliasArgs {
    #[serde(default)]
    character_id: i64,
    #[serde(default)]
    alias: String,
}

pub(super) fn add_character_alias(ctx: &mut ToolCtx, raw: &str) -> Result<Value, String> {
    let args: AliasArgs = decode_args(raw)?;
    let conn = ctx.lock();
    characters::add_character_alias(&conn, ctx.story_id, args.character_id, &args.alias)?;
    characters::character_state(&conn, ctx.story_id, args.character_id)
}

pub(super) fn remove_character_alias(ctx: &mut ToolCtx, raw: &str) -> Result<Value, String> {
    let args: AliasArgs = decode_args(raw)?;
    let conn = ctx.lock();
    characters::remove_character_alias(&conn, ctx.story_id, args.character_id, &args.alias)?;
    characters::character_state(&conn, ctx.story_id, args.character_id)
}
