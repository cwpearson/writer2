use rusqlite::{Connection, OptionalExtension};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Tool, ToolCtx, decode_args, load_active_scene, make_tool, schema};
use crate::delta::{delta_text, scene_label, word_count};
use crate::models::{Scene, SceneSummary};
use crate::status::{StatusResolver, scene_summary_status};
use crate::store::scenes::active_scenes;

fn changed_since(updated_at: &str, since: Option<chrono::DateTime<chrono::Utc>>) -> bool {
    let Some(since) = since else {
        return true;
    };
    super::parse_time(updated_at).is_none_or(|value| value > since)
}

fn last_run(conn: &Connection, table: &str, story_id: i64) -> Result<Option<String>, String> {
    conn.query_row(
        &format!("SELECT last_successful_run_at FROM {table} WHERE story_id=?1"),
        [story_id],
        |row| row.get::<_, String>(0),
    )
    .optional()
    .map_err(|err| err.to_string())
}

fn story_overview(ctx: &mut ToolCtx, _raw: &str) -> Result<Value, String> {
    let conn = ctx.lock();
    let scenes = active_scenes(&conn, ctx.story_id).map_err(|err| err.to_string())?;
    let mut words = 0i64;
    for scene in &scenes {
        words += word_count(&delta_text(&scene.body_delta));
    }
    let character_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM characters WHERE story_id=?1",
            [ctx.story_id],
            |row| row.get(0),
        )
        .map_err(|err| err.to_string())?;
    let claims = crate::characters::all_claims(&conn, ctx.story_id)?;
    let mut resolver = StatusResolver::new(&conn, ctx.story_id);
    let mut counts = serde_json::Map::new();
    for status in [
        crate::models::STATUS_OK,
        crate::models::STATUS_STALE,
        crate::models::STATUS_MISSING,
        crate::models::STATUS_UNAVAILABLE,
        crate::models::STATUS_UNSOURCED,
    ] {
        counts.insert(status.to_string(), json!(0));
    }
    for claim in &claims {
        let status = resolver.claim_status(&claim.sources);
        if let Some(value) = counts.get_mut(&status)
            && let Some(number) = value.as_i64()
        {
            *value = json!(number + 1);
        }
    }

    let mut summaries = std::collections::HashMap::new();
    {
        let mut stmt = conn
            .prepare(
                "SELECT id, story_id, scene_id, summary, scene_version, created_at, updated_at
                 FROM scene_summaries WHERE story_id=?1",
            )
            .map_err(|err| err.to_string())?;
        let rows = stmt
            .query_map([ctx.story_id], |row| {
                Ok(SceneSummary {
                    id: row.get(0)?,
                    story_id: row.get(1)?,
                    scene_id: row.get(2)?,
                    summary: row.get(3)?,
                    scene_version: row.get(4)?,
                    created_at: row.get(5)?,
                    updated_at: row.get(6)?,
                })
            })
            .map_err(|err| err.to_string())?;
        for row in rows.filter_map(Result::ok) {
            summaries.insert(row.scene_id, row);
        }
    }
    let summary_count = summaries.len();
    let mut summary_counts = serde_json::Map::new();
    for status in [
        crate::models::STATUS_OK,
        crate::models::STATUS_STALE,
        crate::models::STATUS_UNSOURCED,
    ] {
        summary_counts.insert(status.to_string(), json!(0));
    }
    for scene in &scenes {
        let status = match summaries.get(&scene.id) {
            None => crate::models::STATUS_UNSOURCED.to_string(),
            Some(summary) => scene_summary_status(scene, Some(summary)),
        };
        if let Some(value) = summary_counts.get_mut(&status)
            && let Some(number) = value.as_i64()
        {
            *value = json!(number + 1);
        }
    }

    let mut changed = Vec::new();
    for (index, scene) in scenes.iter().enumerate() {
        if changed_since(&scene.updated_at, ctx.since) {
            changed.push(json!({
                "scene_id": scene.id,
                "index": index + 1,
                "label": scene_label(scene),
            }));
        }
    }

    Ok(json!({
        "story_id": ctx.story_id,
        "scene_count": scenes.len(),
        "word_count": words,
        "character_count": character_count,
        "claim_count": claims.len(),
        "claims_by_status": counts,
        "scene_summary_count": summary_count,
        "summaries_by_status": summary_counts,
        "last_character_run_at": last_run(&conn, "ai_story_states", ctx.story_id)?,
        "last_plot_run_at": last_run(&conn, "ai_plot_states", ctx.story_id)?,
        "changed_scenes": changed,
    }))
}

fn list_scenes(ctx: &mut ToolCtx, _raw: &str) -> Result<Value, String> {
    let conn = ctx.lock();
    let scenes = active_scenes(&conn, ctx.story_id).map_err(|err| err.to_string())?;
    let mut out = Vec::with_capacity(scenes.len());
    for (index, scene) in scenes.iter().enumerate() {
        let text = delta_text(&scene.body_delta);
        out.push(json!({
            "scene_id": scene.id,
            "index": index + 1,
            "label": scene_label(scene),
            "words": word_count(&text),
            "chars": text.chars().count(),
            "version": scene.version,
            "updated_at": scene.updated_at,
            "changed_since_last_run": changed_since(&scene.updated_at, ctx.since),
        }));
    }
    Ok(json!({"scenes": out}))
}

#[derive(Deserialize)]
struct ReadSceneArgs {
    #[serde(default)]
    scene_id: i64,
    #[serde(default)]
    offset: i64,
    #[serde(default)]
    limit: i64,
}

fn read_scene(ctx: &mut ToolCtx, raw: &str) -> Result<Value, String> {
    let args: ReadSceneArgs = decode_args(raw)?;
    let conn = ctx.lock();
    let scene = load_active_scene(&conn, ctx.story_id, args.scene_id)?;
    let text: Vec<char> = delta_text(&scene.body_delta).chars().collect();
    let mut offset = args.offset;
    if offset < 0 {
        offset = 0;
    }
    if offset as usize > text.len() {
        offset = text.len() as i64;
    }
    let mut limit = args.limit;
    if limit <= 0 || limit > 4000 {
        limit = 4000;
    }
    let mut end = offset as usize + limit as usize;
    let next = if end >= text.len() {
        end = text.len();
        Value::Null
    } else {
        json!(end)
    };
    let window: String = text[offset as usize..end].iter().collect();
    Ok(json!({
        "scene_id": scene.id,
        "version": scene.version,
        "text": window,
        "next_offset": next,
    }))
}

#[derive(Deserialize)]
struct SearchArgs {
    #[serde(default)]
    scene_id: i64,
    #[serde(default)]
    query: String,
    #[serde(default)]
    limit: i64,
}

fn search_story(ctx: &mut ToolCtx, raw: &str) -> Result<Value, String> {
    let mut args: SearchArgs = decode_args(raw)?;
    if args.query.trim().is_empty() {
        return Err("query is required".into());
    }
    if args.limit <= 0 {
        args.limit = 20;
    }
    let conn = ctx.lock();
    let scenes: Vec<Scene> = if args.scene_id != 0 {
        vec![load_active_scene(&conn, ctx.story_id, args.scene_id)?]
    } else {
        active_scenes(&conn, ctx.story_id).map_err(|err| err.to_string())?
    };
    let mut matches: Vec<Value> = Vec::new();
    for scene in &scenes {
        let text = delta_text(&scene.body_delta);
        let remaining = args.limit - matches.len() as i64;
        for mut item in search_matches(&text, &args.query, remaining) {
            item["scene_id"] = json!(scene.id);
            matches.push(item);
        }
        if matches.len() as i64 >= args.limit {
            break;
        }
    }
    Ok(json!({"matches": matches}))
}

fn search_matches(text: &str, query: &str, limit: i64) -> Vec<Value> {
    if limit <= 0 {
        return Vec::new();
    }
    let lower_text = text.to_lowercase();
    let lower_query = query.to_lowercase();
    if lower_query.is_empty() {
        return Vec::new();
    }
    let rune_text: Vec<char> = text.chars().collect();
    let query_runes = query.chars().count();
    let mut matches = Vec::new();
    let mut from = 0usize;
    while (matches.len() as i64) < limit {
        let Some(found) = lower_text[from..].find(&lower_query) else {
            break;
        };
        let idx = from + found;
        let rune_index = text
            .char_indices()
            .take_while(|(byte, _)| *byte < idx)
            .count();
        let start = rune_index.saturating_sub(60);
        let end = (rune_index + query_runes + 60).min(rune_text.len());
        let snippet: String = rune_text[start..end].iter().collect();
        matches.push(json!({
            "match_offset": rune_index,
            "snippet": format!("…{snippet}…"),
        }));
        from = idx + lower_query.len();
        if from >= lower_text.len() || !lower_text.is_char_boundary(from) {
            break;
        }
    }
    matches
}

pub fn story_tools() -> Vec<Tool> {
    vec![
        make_tool(
            "story_overview",
            "Counts and status of scenes, words, characters and claims, the last successful run of each workflow, and which scenes changed since this run started.",
            schema(json!({}), &[]),
            story_overview,
        ),
        make_tool(
            "list_scenes",
            "List active scenes with index, label, size, version and whether they changed since the last run.",
            schema(json!({}), &[]),
            list_scenes,
        ),
        make_tool(
            "read_scene",
            "Read a window of one active scene's plain text.",
            schema(
                json!({
                    "scene_id": {"type": "integer"},
                    "offset": {"type": "integer", "description": "rune offset to start at"},
                    "limit": {"type": "integer", "description": "rune count, default 4000"},
                }),
                &["scene_id"],
            ),
            read_scene,
        ),
        make_tool(
            "search_story",
            "Case-insensitive text search across active scenes, optionally within one scene.",
            schema(
                json!({
                    "query": {"type": "string"},
                    "scene_id": {"type": "integer", "description": "restrict the search to this scene"},
                    "limit": {"type": "integer"},
                }),
                &["query"],
            ),
            search_story,
        ),
    ]
}

// Keep the claim field list linked to the shared page definitions.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_snippets_are_case_insensitive() {
        let matches = search_matches("Alice met bob in the hall.", "BOB", 10);
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0]["match_offset"], 10);
        assert!(matches[0]["snippet"].as_str().unwrap().contains("bob"));
    }

    #[test]
    fn changed_since_uses_timestamp() {
        use chrono::{TimeZone, Utc};
        let then = Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap();
        assert!(changed_since("2026-01-02T00:00:00Z", Some(then)));
        assert!(!changed_since("2025-12-31T00:00:00Z", Some(then)));
        assert!(changed_since("2025-12-31T00:00:00Z", None));
    }
}
