pub const EMPTY_DELTA: &str = r#"{"ops":[{"insert":"\n"}]}"#;

pub const DEFAULT_OPENROUTER_MODEL: &str = "deepseek/deepseek-v4.1-flash";
pub const DEFAULT_WHATS_NEXT_MODEL: &str = "z-ai/glm-5.2";
pub const DEFAULT_CHAT_MODEL: &str = "z-ai/glm-5.2";
pub const DEFAULT_REASONING_EFFORT: &str = "low";
pub const DEFAULT_DATA_COLLECTION: &str = "deny";

pub const STATUS_OK: &str = "ok";
pub const STATUS_STALE: &str = "stale";
pub const STATUS_MISSING: &str = "missing";
pub const STATUS_UNAVAILABLE: &str = "unavailable";
pub const STATUS_UNSOURCED: &str = "unsourced";

pub const CLAIM_FIELDS: [&str; 9] = [
    "role",
    "goal",
    "physical_description",
    "personality",
    "occupation",
    "habits",
    "background",
    "internal_conflict",
    "external_conflict",
];
