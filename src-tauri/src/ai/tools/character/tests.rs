use serde_json::json;

use super::character_ops::create_character;
use super::claim_ops::{add_character_claim, remove_character_claim};
use super::read::{read_character, read_claim};
use super::revalidate::revalidate_claim;
use crate::ai::tools::ToolCtx;
use crate::db;
use crate::models::{EMPTY_DELTA, STATUS_MISSING, STATUS_OK, STATUS_STALE, STATUS_UNAVAILABLE};

fn seeded() -> (ToolCtx, i64, i64) {
    let ctx = ToolCtx::test_ctx();
    let scene_id;
    {
        let conn = ctx.lock();
        let now = db::now();
        conn.execute(
            "INSERT INTO stories (id, title, trashed, created_at, updated_at) VALUES (1, 'Story', 0, ?1, ?1)",
            [&now],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO scenes (id, story_id, summary, position, body_delta, notes_delta, version, trashed, created_at, updated_at)
             VALUES (1, 1, '', 1, ?1, ?2, 1, 0, ?3, ?3)",
            rusqlite::params![
                r#"{"ops":[{"insert":"Nothing yet.\n"}]}"#,
                EMPTY_DELTA,
                now
            ],
        )
        .unwrap();
        scene_id = 1i64;
    }
    (ctx, scene_id, 0)
}

#[test]
fn claim_quote_resolution_and_status() {
    let (mut ctx, scene_id, _) = seeded();
    {
        let conn = ctx.lock();
        conn.execute(
            "UPDATE scenes SET body_delta=?1 WHERE id=1",
            [r#"{"ops":[{"insert":"Sometimes Alice is a blacksmith.\n"}]}"#],
        )
        .unwrap();
    }
    let character = create_character(&mut ctx, &json!({"name": "Alice"}).to_string()).unwrap();
    let character_id = character["character"]["id"].as_i64().unwrap();
    let result = add_character_claim(
        &mut ctx,
        &json!({
            "character_id": character_id,
            "field": "role",
            "text": "blacksmith",
            "sources": [{"scene_id": scene_id, "quote": "Alice is a blacksmith"}],
        })
        .to_string(),
    )
    .unwrap();
    assert_eq!(result["claim"]["status"], STATUS_OK);
    assert_eq!(result["claim"]["sources"][0]["scene_id"], scene_id);
    assert_eq!(
        result["claim"]["sources"][0]["quote"],
        "Alice is a blacksmith"
    );

    let error = add_character_claim(
        &mut ctx,
        &json!({
            "character_id": character_id,
            "field": "role",
            "text": "wizard",
            "sources": [{"scene_id": scene_id, "quote": "Alice is a wizard"}],
        })
        .to_string(),
    )
    .unwrap_err();
    assert!(error.contains("quote not found"));
}

#[test]
fn unavailable_sources_hide_quote_and_scene() {
    let (mut ctx, scene_id, _) = seeded();
    {
        let conn = ctx.lock();
        conn.execute(
            "UPDATE scenes SET body_delta=?1 WHERE id=1",
            [r#"{"ops":[{"insert":"Alice is a blacksmith.\n"}]}"#],
        )
        .unwrap();
    }
    let character = create_character(&mut ctx, &json!({"name": "Alice"}).to_string()).unwrap();
    let character_id = character["character"]["id"].as_i64().unwrap();
    let added = add_character_claim(
        &mut ctx,
        &json!({
            "character_id": character_id,
            "field": "role",
            "text": "blacksmith",
            "sources": [{"scene_id": scene_id, "quote": "Alice is a blacksmith"}],
        })
        .to_string(),
    )
    .unwrap();
    assert_eq!(added["claim"]["status"], STATUS_OK);
    {
        let conn = ctx.lock();
        conn.execute("UPDATE scenes SET trashed=1 WHERE id=1", [])
            .unwrap();
    }
    let read = read_character(
        &mut ctx,
        &json!({"character_id": character_id, "include_ok": true}).to_string(),
    )
    .unwrap();
    let encoded = read.to_string();
    assert!(!encoded.contains("Alice is a blacksmith"));
    assert!(!encoded.contains("scene_id"));
    assert_eq!(read["claims"][0]["status"], STATUS_UNAVAILABLE);
}

#[test]
fn create_character_is_idempotent_by_name() {
    let (mut ctx, _, _) = seeded();
    let first = create_character(&mut ctx, &json!({"name": "Alice"}).to_string()).unwrap();
    let second = create_character(&mut ctx, &json!({"name": "alice"}).to_string()).unwrap();
    assert_eq!(first["character"]["id"], second["character"]["id"]);
}

#[test]
fn staleness_degrades_and_revalidates() {
    let (mut ctx, scene_id, _) = seeded();
    {
        let conn = ctx.lock();
        conn.execute(
            "UPDATE scenes SET body_delta=?1 WHERE id=1",
            [r#"{"ops":[{"insert":"Alice is a blacksmith.\n"}]}"#],
        )
        .unwrap();
    }
    let character = create_character(&mut ctx, &json!({"name": "Alice"}).to_string()).unwrap();
    let character_id = character["character"]["id"].as_i64().unwrap();
    let added = add_character_claim(
        &mut ctx,
        &json!({
            "character_id": character_id,
            "field": "role",
            "text": "blacksmith",
            "sources": [{"scene_id": scene_id, "quote": "Alice is a blacksmith"}],
        })
        .to_string(),
    )
    .unwrap();
    let claim_id = added["claim"]["id"].as_i64().unwrap();

    {
        let conn = ctx.lock();
        conn.execute(
            "UPDATE scenes SET body_delta=?1, version=2 WHERE id=1",
            [r#"{"ops":[{"insert":"Alice is a blacksmith. She forges swords.\n"}]}"#],
        )
        .unwrap();
    }
    let read = read_claim(&mut ctx, &json!({"claim_id": claim_id}).to_string()).unwrap();
    assert_eq!(read["claim"]["status"], STATUS_STALE);

    revalidate_claim(&mut ctx, &json!({"claim_id": claim_id}).to_string()).unwrap();
    let read = read_claim(&mut ctx, &json!({"claim_id": claim_id}).to_string()).unwrap();
    assert_eq!(read["claim"]["status"], STATUS_OK);

    {
        let conn = ctx.lock();
        conn.execute(
            "UPDATE scenes SET body_delta=?1, version=3 WHERE id=1",
            [r#"{"ops":[{"insert":"Alice left town.\n"}]}"#],
        )
        .unwrap();
    }
    let read = read_claim(&mut ctx, &json!({"claim_id": claim_id}).to_string()).unwrap();
    assert_eq!(read["claim"]["status"], STATUS_MISSING);
}

#[test]
fn remove_claim_reports_id() {
    let (mut ctx, scene_id, _) = seeded();
    {
        let conn = ctx.lock();
        conn.execute(
            "UPDATE scenes SET body_delta=?1 WHERE id=1",
            [r#"{"ops":[{"insert":"Alice is a blacksmith.\n"}]}"#],
        )
        .unwrap();
    }
    let character = create_character(&mut ctx, &json!({"name": "Alice"}).to_string()).unwrap();
    let character_id = character["character"]["id"].as_i64().unwrap();
    let added = add_character_claim(
        &mut ctx,
        &json!({
            "character_id": character_id,
            "field": "role",
            "text": "blacksmith",
            "sources": [{"scene_id": scene_id, "quote": "Alice is a blacksmith"}],
        })
        .to_string(),
    )
    .unwrap();
    let claim_id = added["claim"]["id"].as_i64().unwrap();
    let removed =
        remove_character_claim(&mut ctx, &json!({"claim_id": claim_id}).to_string()).unwrap();
    assert_eq!(removed["removed_claim_id"], claim_id);
}
