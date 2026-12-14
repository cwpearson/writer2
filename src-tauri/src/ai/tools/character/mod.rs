mod character_ops;
mod claim_ops;
mod read;
mod revalidate;
mod schemas;
#[cfg(test)]
mod tests;

use serde::Deserialize;
use serde_json::json;

use self::character_ops::{
    add_character_alias, create_character, merge_characters, remove_character,
    remove_character_alias, rename_character,
};
use self::claim_ops::{
    add_character_claim, edit_character_claim, remove_character_claim, set_character_field,
};
use self::read::{list_characters, list_claims, read_character, read_claim};
use self::revalidate::{revalidate_character, revalidate_claim};
use self::schemas::{field_enum, source_array_prop};
use super::{Tool, make_tool, schema};
use crate::models::{
    STATUS_MISSING, STATUS_OK, STATUS_STALE, STATUS_UNAVAILABLE, STATUS_UNSOURCED,
};

#[derive(Deserialize)]
pub(super) struct ClaimIdArgs {
    #[serde(default)]
    pub(super) claim_id: i64,
}

#[derive(Deserialize)]
pub(super) struct CharacterIdArgs {
    #[serde(default)]
    pub(super) character_id: i64,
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
                    "status": {"type": "string", "enum": [STATUS_OK, STATUS_STALE, STATUS_MISSING, STATUS_UNAVAILABLE, STATUS_UNSOURCED]},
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
