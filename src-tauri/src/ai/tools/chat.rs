use serde::Deserialize;
use serde_json::{Value, json};

use super::{Tool, ToolCtx, decode_args, load_active_scene, make_tool, schema};
use crate::commands::snapshots::save_snapshot;
use crate::db;
use crate::delta::{delta_raw_text, delta_text, first_n, match_rune_offsets, replace_delta_range};
use crate::models::Scene;
use crate::status::row_to_scene;

const AUTO_SNAPSHOT_NOTE: &str = "Auto-snapshot before AI scene edit";

#[derive(Deserialize)]
struct EditSceneArgs {
    #[serde(default)]
    scene_id: i64,
    #[serde(default)]
    query: String,
    #[serde(default)]
    replacement: String,
}

fn edit_scene(ctx: &mut ToolCtx, raw: &str) -> Result<Value, String> {
    let args: EditSceneArgs = decode_args(raw)?;
    if args.query.is_empty() {
        return Err("query is required".into());
    }
    let scene = {
        let conn = ctx.lock();
        load_active_scene(&conn, ctx.story_id, args.scene_id)?
    };
    let text: Vec<char> = delta_raw_text(&scene.body_delta).chars().collect();
    let matches = match_rune_offsets(&text, &args.query);
    if matches.is_empty() {
        return Err(format!(
            "query {:?} was not found in scene {}",
            args.query, scene.id
        ));
    }
    if matches.len() > 1 {
        return Err(format!(
            "query {:?} appears {} times in scene {}; make it unique",
            args.query,
            matches.len(),
            scene.id
        ));
    }
    let start = matches[0];
    let end = start + args.query.chars().count();
    let (new_body, changed) =
        replace_delta_range(&scene.body_delta, start, end, &args.replacement)?;
    if !changed {
        return Err(format!("the replacement did not change scene {}", scene.id));
    }

    if !ctx.snapshotted {
        {
            let mut conn = ctx.lock();
            save_snapshot(
                &mut conn,
                ctx.media_dir.as_path(),
                ctx.story_id,
                AUTO_SNAPSHOT_NOTE,
            )
            .map_err(|err| format!("could not snapshot before editing: {err}"))?;
        }
        ctx.snapshotted = true;
    }

    let summary = first_n(&delta_text(&new_body), 120);
    let now = db::now();
    let updated: Scene = {
        let mut conn = ctx.lock();
        let tx = conn.transaction().map_err(|err| err.to_string())?;
        tx.query_row(
            "SELECT id, story_id, summary, position, body_delta, notes_delta, version, trashed, created_at, updated_at
             FROM scenes WHERE id=?1 AND story_id=?2 AND trashed=0 LIMIT 1",
            (scene.id, ctx.story_id),
            row_to_scene,
        )
        .map_err(|_| format!("scene {} is not available", scene.id))?;
        let changed_rows = tx
            .execute(
                "UPDATE scenes SET body_delta=?1, summary=?2, version=version+1, updated_at=?3
                 WHERE id=?4 AND version=?5",
                rusqlite::params![new_body, summary, now, scene.id, scene.version],
            )
            .map_err(|err| err.to_string())?;
        if changed_rows == 0 {
            return Err(format!(
                "scene {} changed while editing; re-read it and retry",
                scene.id
            ));
        }
        tx.execute(
            "UPDATE stories SET updated_at=?1 WHERE id=?2",
            rusqlite::params![now, ctx.story_id],
        )
        .map_err(|err| err.to_string())?;
        let updated = tx
            .query_row(
                "SELECT id, story_id, summary, position, body_delta, notes_delta, version, trashed, created_at, updated_at
                 FROM scenes WHERE id=?1",
                [scene.id],
                row_to_scene,
            )
            .map_err(|err| err.to_string())?;
        tx.commit().map_err(|err| err.to_string())?;
        updated
    };

    Ok(json!({
        "scene_id": updated.id,
        "version": updated.version,
        "replaced": args.query,
        "with": args.replacement,
        "snippet": first_n(&delta_text(&new_body), 160),
    }))
}

pub fn edit_scene_tool() -> Tool {
    make_tool(
        "edit_scene",
        "Replace the single occurrence of an exact, case-sensitive query string in one scene with replacement text. Fails if the query is not found or appears more than once. An empty replacement deletes the matched text. This edits the live story; a snapshot is taken automatically before the first edit.",
        schema(
            json!({
                "scene_id": {"type": "integer"},
                "query": {"type": "string", "description": "exact, case-sensitive text that must appear exactly once in the scene"},
                "replacement": {"type": "string", "description": "text to substitute in place of the query; empty deletes it"},
            }),
            &["scene_id", "query", "replacement"],
        ),
        edit_scene,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::tools::ToolCtx;
    use crate::models::EMPTY_DELTA;

    fn seeded(body: &str) -> (ToolCtx, i64) {
        let ctx = ToolCtx::test_ctx();
        {
            let conn = ctx.lock();
            let now = db::now();
            conn.execute(
                "INSERT INTO stories (id, title, trashed, created_at, updated_at) VALUES (1, 'Story', 0, ?1, ?1)",
                [&now],
            )
            .unwrap();
            let delta = json!({"ops": [{"insert": body}]}).to_string();
            conn.execute(
                "INSERT INTO scenes (id, story_id, summary, position, body_delta, notes_delta, version, trashed, created_at, updated_at)
                 VALUES (1, 1, '', 1, ?1, ?2, 1, 0, ?3, ?3)",
                rusqlite::params![delta, EMPTY_DELTA, now],
            )
            .unwrap();
        }
        (ctx, 1)
    }

    #[test]
    fn requires_unique_match_and_bumps_version() {
        let (mut ctx, scene_id) = seeded("Alice met Bob. Later Alice left.");
        let missing = edit_scene(
            &mut ctx,
            &json!({"scene_id": scene_id, "query": "Nobody", "replacement": "x"}).to_string(),
        )
        .unwrap_err();
        assert!(missing.contains("was not found"));
        let ambiguous = edit_scene(
            &mut ctx,
            &json!({"scene_id": scene_id, "query": "Alice", "replacement": "x"}).to_string(),
        )
        .unwrap_err();
        assert!(ambiguous.contains("make it unique"));
        let result = edit_scene(
            &mut ctx,
            &json!({"scene_id": scene_id, "query": "Bob", "replacement": "Carol"}).to_string(),
        )
        .unwrap();
        assert_eq!(result["version"], 2);
        let conn = ctx.lock();
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM snapshots", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 1);
    }

    #[test]
    fn snapshots_once_per_run() {
        let (mut ctx, scene_id) = seeded("One two three.");
        for (query, replacement) in [("One", "Uno"), ("two", "dos")] {
            edit_scene(
                &mut ctx,
                &json!({"scene_id": scene_id, "query": query, "replacement": replacement})
                    .to_string(),
            )
            .unwrap();
        }
        let conn = ctx.lock();
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM snapshots", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 1);
    }
}
