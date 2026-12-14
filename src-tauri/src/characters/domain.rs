use serde::Deserialize;

use crate::models::*;
use crate::status::{StatusResolver, worst_status};

pub struct ClaimRecord {
    pub claim: CharacterClaim,
    pub sources: Vec<ClaimSource>,
}

pub struct CharacterRecord {
    pub character: Character,
    pub aliases: Vec<CharacterAlias>,
    pub claims: Vec<ClaimRecord>,
}

pub struct CharacterEvaluation {
    pub character: Character,
    pub aliases: Vec<String>,
    pub claims: Vec<ClaimEvaluation>,
    pub fields: Vec<FieldEvaluation>,
    pub claim_count: usize,
    pub stale_count: i64,
    pub worst_status: String,
}

pub struct FieldEvaluation {
    pub field: String,
    pub claims: Vec<ClaimEvaluation>,
}

#[derive(Clone)]
pub struct ClaimEvaluation {
    pub claim: CharacterClaim,
    pub status: String,
    pub sources: Vec<SourceEvaluation>,
}

#[derive(Clone)]
pub struct SourceEvaluation {
    pub source: ClaimSource,
    pub status: String,
    pub scene: Option<Scene>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SourceInput {
    #[serde(default)]
    pub scene_id: i64,
    #[serde(default)]
    pub quote: String,
    #[serde(default)]
    pub occurrence: Option<i64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ClaimInput {
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub position: Option<i64>,
    #[serde(default)]
    pub sources: Vec<SourceInput>,
}

pub struct ResolvedSource {
    pub scene_id: i64,
    pub scene_version: i64,
    pub quote: String,
    pub start_offset: i64,
    pub end_offset: i64,
}

pub struct PreparedClaim {
    pub kind: String,
    pub text: String,
    pub position: i64,
    pub sources: Vec<ResolvedSource>,
}

pub struct SourceRevalidation {
    pub claim_id: i64,
    pub scene_id: Option<i64>,
    pub status: String,
}

pub fn field_label(field: &str) -> String {
    field
        .split('_')
        .filter(|word| !word.is_empty())
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                None => String::new(),
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn valid_claim_field(field: &str) -> bool {
    CLAIM_FIELDS.contains(&field)
}

pub fn normalize_kind(kind: &str) -> Result<String, String> {
    if kind.is_empty() {
        return Ok("stated".into());
    }
    if kind == "stated" || kind == "inferred" {
        return Ok(kind.to_string());
    }
    Err("kind must be stated or inferred".into())
}

pub fn evaluate_claim(resolver: &mut StatusResolver<'_>, record: &ClaimRecord) -> ClaimEvaluation {
    let sources = record
        .sources
        .iter()
        .map(|source| {
            let status = resolver.source_status(source);
            let scene = resolver.scene(source.scene_id);
            SourceEvaluation {
                source: source.clone(),
                status,
                scene,
            }
        })
        .collect();
    let status = resolver.claim_status(&record.sources);
    ClaimEvaluation {
        claim: record.claim.clone(),
        status,
        sources,
    }
}

pub fn evaluate_character(
    resolver: &mut StatusResolver<'_>,
    record: &CharacterRecord,
) -> CharacterEvaluation {
    let claims: Vec<ClaimEvaluation> = record
        .claims
        .iter()
        .map(|claim| evaluate_claim(resolver, claim))
        .collect();
    let statuses: Vec<String> = claims.iter().map(|claim| claim.status.clone()).collect();
    let stale_count = statuses
        .iter()
        .filter(|status| *status == STATUS_STALE)
        .count() as i64;
    let worst_status = if statuses.is_empty() {
        STATUS_UNSOURCED.to_string()
    } else {
        worst_status(&statuses)
    };
    let fields = CLAIM_FIELDS
        .iter()
        .filter_map(|field| {
            let field_claims: Vec<ClaimEvaluation> = claims
                .iter()
                .filter(|claim| claim.claim.field == *field)
                .cloned()
                .collect();
            if field_claims.is_empty() {
                None
            } else {
                Some(FieldEvaluation {
                    field: (*field).to_string(),
                    claims: field_claims,
                })
            }
        })
        .collect();
    CharacterEvaluation {
        character: record.character.clone(),
        aliases: record
            .aliases
            .iter()
            .map(|alias| alias.alias.clone())
            .collect(),
        claim_count: claims.len(),
        claims,
        fields,
        stale_count,
        worst_status,
    }
}
