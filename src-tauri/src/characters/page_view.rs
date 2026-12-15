use rusqlite::Connection;

use super::domain::{
    CharacterEvaluation, ClaimEvaluation, SourceEvaluation, evaluate_character, field_label,
};
use super::store::all_characters;
use crate::delta::scene_label;
use crate::models::{CharacterFieldView, CharacterPageView, ClaimPageView, ClaimSourcePageView};
use crate::status::StatusResolver;
use crate::store::scenes::active_scenes;

pub fn characters_page_view(
    conn: &Connection,
    story_id: i64,
) -> Result<(Vec<CharacterPageView>, i64), String> {
    let first_scene_id = active_scenes(conn, story_id)
        .map_err(|err| err.to_string())?
        .into_iter()
        .next()
        .map(|scene| scene.id)
        .unwrap_or(0);
    let records = all_characters(conn, story_id)?;
    let mut resolver = StatusResolver::new(conn, story_id);
    let views = records
        .iter()
        .map(|record| {
            let evaluation = evaluate_character(&mut resolver, record);
            character_page_view(story_id, &evaluation)
        })
        .collect();
    Ok((views, first_scene_id))
}

fn character_page_view(story_id: i64, evaluation: &CharacterEvaluation) -> CharacterPageView {
    CharacterPageView {
        id: evaluation.character.id,
        name: evaluation.character.name.clone(),
        aliases: evaluation.aliases.clone(),
        fields: evaluation
            .fields
            .iter()
            .map(|field| CharacterFieldView {
                field: field.field.clone(),
                label: field_label(&field.field),
                claims: field
                    .claims
                    .iter()
                    .map(|claim| claim_page_view(story_id, claim))
                    .collect(),
            })
            .collect(),
        worst_status: evaluation.worst_status.clone(),
        stale_count: evaluation.stale_count,
    }
}

fn claim_page_view(story_id: i64, claim: &ClaimEvaluation) -> ClaimPageView {
    ClaimPageView {
        id: claim.claim.id,
        kind: claim.claim.kind.clone(),
        text: claim.claim.text.clone(),
        status: claim.status.clone(),
        sources: claim
            .sources
            .iter()
            .map(|source| source_page_view(story_id, source))
            .collect(),
    }
}

fn source_page_view(story_id: i64, source: &SourceEvaluation) -> ClaimSourcePageView {
    match &source.scene {
        Some(scene) => ClaimSourcePageView {
            status: source.status.clone(),
            quote: source.source.quote.clone(),
            scene_id: scene.id,
            scene_label: scene_label(scene),
            scene_url: format!("#/stories/{story_id}/scene/{}", scene.id),
            unavailable: false,
        },
        None => ClaimSourcePageView {
            status: source.status.clone(),
            quote: source.source.quote.clone(),
            scene_id: 0,
            scene_label: "Source removed".into(),
            scene_url: String::new(),
            unavailable: true,
        },
    }
}
