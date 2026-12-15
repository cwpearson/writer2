use rusqlite::{Connection, OptionalExtension};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Tool, ToolCtx, decode_args, load_active_scene, make_tool, schema};
use crate::db;
use crate::delta::scene_label;
use crate::models::{Scene, SceneSummary};
use crate::status::scene_summary_status;
use crate::store::scenes::active_scenes;

fn summary_for(
    conn: &Connection,
    story_id: i64,
    scene_id: i64,
) -> Result<Option<SceneSummary>, String> {
    conn.query_row(
        "SELECT id, story_id, scene_id, summary, scene_version, created_at, updated_at
         FROM scene_summaries WHERE story_id=?1 AND scene_id=?2 LIMIT 1",
        (story_id, scene_id),
        |row| {
            Ok(SceneSummary {
                id: row.get(0)?,
                story_id: row.get(1)?,
                scene_id: row.get(2)?,
                summary: row.get(3)?,
                scene_version: row.get(4)?,
                created_at: row.get(5)?,
                updated_at: row.get(6)?,
            })
        },
    )
    .optional()
    .map_err(|err| err.to_string())
}

fn summary_view(scene: &Scene, index: i64, summary: Option<&SceneSummary>) -> Value {
    let mut view = serde_json::Map::new();
    view.insert("scene_id".into(), json!(scene.id));
    view.insert("index".into(), json!(index));
    view.insert("label".into(), json!(scene_label(scene)));
    view.insert("version".into(), json!(scene.version));
    view.insert("status".into(), json!(scene_summary_status(scene, summary)));
    if let Some(row) = summary
        && !row.summary.is_empty()
    {
        view.insert("summary".into(), json!(row.summary));
    }
    Value::Object(view)
}

fn summary_views(conn: &Connection, story_id: i64, limit: i64) -> Result<Vec<Value>, String> {
    let scenes = active_scenes(conn, story_id).map_err(|err| err.to_string())?;
    let mut out = Vec::with_capacity(scenes.len());
    for (index, scene) in scenes.iter().enumerate() {
        let summary = summary_for(conn, story_id, scene.id)?;
        out.push(summary_view(scene, index as i64 + 1, summary.as_ref()));
        if limit > 0 && out.len() as i64 >= limit {
            break;
        }
    }
    Ok(out)
}

#[derive(Deserialize)]
struct LimitArgs {
    #[serde(default)]
    limit: i64,
}

fn list_plot_summaries(ctx: &mut ToolCtx, raw: &str) -> Result<Value, String> {
    let mut args: LimitArgs = decode_args(raw)?;
    if args.limit <= 0 || args.limit > 500 {
        args.limit = 500;
    }
    let conn = ctx.lock();
    Ok(json!({"scenes": summary_views(&conn, ctx.story_id, args.limit)?}))
}

#[derive(Deserialize)]
struct SceneArgs {
    #[serde(default)]
    scene_id: i64,
}

fn read_plot_summary(ctx: &mut ToolCtx, raw: &str) -> Result<Value, String> {
    read_plot_summary_inner(ctx, raw)
}

fn read_plot_summary_inner(ctx: &mut ToolCtx, raw: &str) -> Result<Value, String> {
    let args: SceneArgs = decode_args(raw)?;
    let conn = ctx.lock();
    let scene = load_active_scene(&conn, ctx.story_id, args.scene_id)?;
    let summary = summary_for(&conn, ctx.story_id, scene.id)?;
    Ok(json!({"scene": summary_view(&scene, 0, summary.as_ref())}))
}

#[derive(Deserialize)]
struct SaveSummaryArgs {
    #[serde(default)]
    scene_id: i64,
    #[serde(default)]
    summary: String,
}

fn save_scene_summary(ctx: &mut ToolCtx, raw: &str) -> Result<Value, String> {
    let args: SaveSummaryArgs = decode_args(raw)?;
    let summary = args.summary.trim().to_string();
    if summary.is_empty() {
        return Err("summary is required".into());
    }
    {
        let mut conn = ctx.lock();
        let scene = load_active_scene(&conn, ctx.story_id, args.scene_id)?;
        let tx = conn.transaction().map_err(|err| err.to_string())?;
        let existing: Option<i64> = tx
            .query_row(
                "SELECT id FROM scene_summaries WHERE story_id=?1 AND scene_id=?2 LIMIT 1",
                (ctx.story_id, scene.id),
                |row| row.get(0),
            )
            .optional()
            .map_err(|err| err.to_string())?;
        let now = db::now();
        if let Some(id) = existing {
            tx.execute(
                "UPDATE scene_summaries SET summary=?1, scene_version=?2, updated_at=?3 WHERE id=?4",
                rusqlite::params![summary, scene.version, now, id],
            )
            .map_err(|err| err.to_string())?;
        } else {
            tx.execute(
                "INSERT INTO scene_summaries
                 (story_id, scene_id, summary, scene_version, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
                rusqlite::params![ctx.story_id, scene.id, summary, scene.version, now],
            )
            .map_err(|err| err.to_string())?;
        }
        tx.commit().map_err(|err| err.to_string())?;
    }
    read_plot_summary_inner(
        ctx,
        &serde_json::to_string(&json!({"scene_id": args.scene_id}))
            .map_err(|err| err.to_string())?,
    )
}

pub fn plot_read_tools() -> Vec<Tool> {
    vec![
        make_tool(
            "list_plot_summaries",
            "List active scenes in story order with their version, summary status and summary.",
            schema(json!({"limit": {"type": "integer"}}), &[]),
            list_plot_summaries,
        ),
        make_tool(
            "read_plot_summary",
            "Read one active scene's summary and its status.",
            schema(json!({"scene_id": {"type": "integer"}}), &["scene_id"]),
            read_plot_summary,
        ),
    ]
}

pub fn plot_write_tools() -> Vec<Tool> {
    vec![make_tool(
        "save_scene_summary",
        "Create or replace the summary of one active scene, stamping it with the scene's current version.",
        schema(
            json!({
                "scene_id": {"type": "integer"},
                "summary": {"type": "string"},
            }),
            &["scene_id", "summary"],
        ),
        save_scene_summary,
    )]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::tools::ToolCtx;
    use crate::db;
    use crate::models::EMPTY_DELTA;

    fn seed_scene(ctx: &ToolCtx) -> i64 {
        let conn = ctx.lock();
        let now = db::now();
        conn.execute(
            "INSERT INTO stories (id, title, trashed, created_at, updated_at) VALUES (1, 'Story', 0, ?1, ?1)",
            [&now],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO scenes (id, story_id, summary, position, body_delta, notes_delta, version, trashed, created_at, updated_at)
             VALUES (1, 1, 'Arrival', 1, ?1, ?2, 1, 0, ?3, ?3)",
            rusqlite::params![r#"{"ops":[{"insert":"Alice arrives.\n"}]}"#, EMPTY_DELTA, now],
        )
        .unwrap();
        1
    }

    #[test]
    fn summary_upserts_and_stamps_version() {
        let mut ctx = ToolCtx::test_ctx();
        let scene_id = seed_scene(&ctx);
        let first = save_scene_summary(
            &mut ctx,
            &json!({"scene_id": scene_id, "summary": "Alice arrives."}).to_string(),
        )
        .unwrap();
        let second = save_scene_summary(
            &mut ctx,
            &json!({"scene_id": scene_id, "summary": "Alice reaches the city."}).to_string(),
        )
        .unwrap();
        assert_eq!(first["scene"]["scene_id"], second["scene"]["scene_id"]);
        assert_eq!(second["scene"]["summary"], "Alice reaches the city.");
        assert_eq!(second["scene"]["status"], "ok");
        let conn = ctx.lock();
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM scene_summaries", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 1);
    }
}
