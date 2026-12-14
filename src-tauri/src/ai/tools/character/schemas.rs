use serde_json::{Value, json};

use crate::models::CLAIM_FIELDS;

pub(super) fn source_array_prop() -> Value {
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

pub(super) fn field_enum() -> Value {
    json!({"type": "string", "enum": CLAIM_FIELDS})
}
