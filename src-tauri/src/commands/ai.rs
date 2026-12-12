use rusqlite::{Connection, OptionalExtension, params};
use tauri::State;

use crate::db;
use crate::delta::{delta_text, first_n, scene_label};
use crate::models::*;
use crate::runs::{RunRegistry, WORKFLOW_CHARACTERS, WORKFLOW_PLOT, WORKFLOW_WHATS_NEXT};
use crate::state::AppState;
use crate::status::{StatusResolver, active_scenes, load_story, scene_summary_status};

fn require_ai(state: &AppState) -> Result<(), String> {
    if state.ai_enabled() {
        Ok(())
    } else {
        Err("not found".into())
    }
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

fn load_aliases(conn: &Connection, character_id: i64) -> rusqlite::Result<Vec<String>> {
    let mut stmt =
        conn.prepare("SELECT alias FROM character_aliases WHERE character_id=?1 ORDER BY id")?;
    let rows = stmt.query_map([character_id], |row| row.get::<_, String>(0))?;
    Ok(rows.filter_map(Result::ok).collect())
}

fn load_claims(conn: &Connection, character_id: i64) -> rusqlite::Result<Vec<CharacterClaim>> {
    let mut stmt = conn.prepare(
        "SELECT id, character_id, field, kind, text, position, created_at, updated_at
         FROM character_claims WHERE character_id=?1 ORDER BY field, position, id",
    )?;
    let rows = stmt.query_map([character_id], |row| {
        Ok(CharacterClaim {
            id: row.get(0)?,
            character_id: row.get(1)?,
            field: row.get(2)?,
            kind: row.get(3)?,
            text: row.get(4)?,
            position: row.get(5)?,
            created_at: row.get(6)?,
            updated_at: row.get(7)?,
        })
    })?;
    Ok(rows.filter_map(Result::ok).collect())
}

fn load_sources(conn: &Connection, claim_id: i64) -> rusqlite::Result<Vec<ClaimSource>> {
    let mut stmt = conn.prepare(
        "SELECT id, claim_id, scene_id, scene_version, quote, start_offset, end_offset, created_at
         FROM claim_sources WHERE claim_id=?1 ORDER BY id",
    )?;
    let rows = stmt.query_map([claim_id], |row| {
        Ok(ClaimSource {
            id: row.get(0)?,
            claim_id: row.get(1)?,
            scene_id: row.get(2)?,
            scene_version: row.get(3)?,
            quote: row.get(4)?,
            start_offset: row.get(5)?,
            end_offset: row.get(6)?,
            created_at: row.get(7)?,
        })
    })?;
    Ok(rows.filter_map(Result::ok).collect())
}

fn characters_view(
    conn: &Connection,
    story_id: i64,
) -> Result<(Vec<CharacterPageView>, i64), String> {
    let first_scene_id = active_scenes(conn, story_id)
        .map_err(|err| err.to_string())?
        .into_iter()
        .next()
        .map(|scene| scene.id)
        .unwrap_or(0);
    let mut stmt = conn
        .prepare(
            "SELECT id, story_id, name, created_at, updated_at FROM characters
             WHERE story_id=?1 ORDER BY name, id",
        )
        .map_err(|err| err.to_string())?;
    let characters: Vec<Character> = stmt
        .query_map([story_id], |row| {
            Ok(Character {
                id: row.get(0)?,
                story_id: row.get(1)?,
                name: row.get(2)?,
                created_at: row.get(3)?,
                updated_at: row.get(4)?,
            })
        })
        .map_err(|err| err.to_string())?
        .filter_map(Result::ok)
        .collect();
    drop(stmt);

    let mut views = Vec::new();
    for character in characters {
        let aliases = load_aliases(conn, character.id).map_err(|err| err.to_string())?;
        let claims = load_claims(conn, character.id).map_err(|err| err.to_string())?;
        let mut resolver = StatusResolver::new(conn, story_id);
        let mut by_field: Vec<(String, Vec<ClaimPageView>)> = Vec::new();
        let mut stale_count = 0;
        for claim in claims {
            let sources = load_sources(conn, claim.id).map_err(|err| err.to_string())?;
            let status = resolver.claim_status(&sources);
            if status == STATUS_STALE {
                stale_count += 1;
            }
            let mut source_views = Vec::new();
            for source in &sources {
                let source_status = resolver.source_status(source);
                if let Some(scene) = resolver.scene(source.scene_id) {
                    source_views.push(ClaimSourcePageView {
                        status: source_status,
                        quote: source.quote.clone(),
                        scene_id: scene.id,
                        scene_label: scene_label(&scene),
                        scene_url: format!("#/stories/{}/scene/{}", story_id, scene.id),
                        unavailable: false,
                    });
                } else {
                    source_views.push(ClaimSourcePageView {
                        status: source_status,
                        quote: source.quote.clone(),
                        scene_id: 0,
                        scene_label: "Source removed".into(),
                        scene_url: String::new(),
                        unavailable: true,
                    });
                }
            }
            let view = ClaimPageView {
                id: claim.id,
                kind: claim.kind,
                text: claim.text,
                status,
                sources: source_views,
            };
            if let Some((_, list)) = by_field.iter_mut().find(|(field, _)| *field == claim.field) {
                list.push(view);
            } else {
                by_field.push((claim.field.clone(), vec![view]));
            }
        }
        let mut fields = Vec::new();
        for field in CLAIM_FIELDS {
            if let Some((_, claims)) = by_field.iter().find(|(name, _)| name == field) {
                if !claims.is_empty() {
                    fields.push(CharacterFieldView {
                        field: field.to_string(),
                        label: field_label(field),
                        claims: claims.clone(),
                    });
                }
            }
        }
        let statuses: Vec<String> = fields
            .iter()
            .flat_map(|field| field.claims.iter().map(|claim| claim.status.clone()))
            .collect();
        let worst_status = if statuses.is_empty() {
            STATUS_UNSOURCED.to_string()
        } else {
            crate::status::worst_status(&statuses)
        };
        views.push(CharacterPageView {
            id: character.id,
            name: character.name,
            aliases,
            fields,
            worst_status,
            stale_count,
        });
    }
    Ok((views, first_scene_id))
}

#[tauri::command]
pub fn get_characters_page(
    state: State<'_, AppState>,
    story_id: i64,
) -> Result<CharactersPage, String> {
    require_ai(&state)?;
    let conn = state.db.lock().unwrap();
    let story = load_story(&conn, story_id)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| "not found".to_string())?;
    if story.trashed {
        return Err("not found".into());
    }
    let (characters, first_scene_id) = characters_view(&conn, story_id)?;
    let last_run = state.runs.latest(story_id, WORKFLOW_CHARACTERS);
    Ok(CharactersPage {
        story,
        first_scene_id,
        characters,
        last_run,
    })
}

#[tauri::command]
pub fn get_plot_page(state: State<'_, AppState>, story_id: i64) -> Result<PlotPage, String> {
    require_ai(&state)?;
    let conn = state.db.lock().unwrap();
    let story = load_story(&conn, story_id)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| "not found".to_string())?;
    if story.trashed {
        return Err("not found".into());
    }
    let scenes = active_scenes(&conn, story_id).map_err(|err| err.to_string())?;
    let mut summaries = std::collections::HashMap::new();
    {
        let mut stmt = conn
            .prepare(
                "SELECT id, story_id, scene_id, summary, scene_version, created_at, updated_at
                 FROM scene_summaries WHERE story_id=?1",
            )
            .map_err(|err| err.to_string())?;
        let rows = stmt
            .query_map([story_id], |row| {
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
    let first_scene_id = scenes.first().map(|scene| scene.id).unwrap_or(0);
    let mut views = Vec::new();
    for (index, scene) in scenes.iter().enumerate() {
        let summary = summaries.get(&scene.id);
        views.push(PlotSceneView {
            index: index as i64 + 1,
            scene_id: scene.id,
            label: scene_label(scene),
            url: format!("#/stories/{}/scene/{}", story_id, scene.id),
            status: scene_summary_status(scene, summary),
            summary: summary.map(|row| row.summary.clone()).unwrap_or_default(),
        });
    }
    let last_run = state.runs.latest(story_id, WORKFLOW_PLOT);
    Ok(PlotPage {
        story,
        first_scene_id,
        scenes: views,
        last_run,
    })
}

#[tauri::command]
pub fn get_whatsnext_page(
    state: State<'_, AppState>,
    story_id: i64,
) -> Result<WhatsNextPage, String> {
    require_ai(&state)?;
    let conn = state.db.lock().unwrap();
    let story = load_story(&conn, story_id)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| "not found".to_string())?;
    if story.trashed {
        return Err("not found".into());
    }
    let first_scene_id = active_scenes(&conn, story_id)
        .map_err(|err| err.to_string())?
        .into_iter()
        .next()
        .map(|scene| scene.id)
        .unwrap_or(0);
    let (prompt, response) = conn
        .query_row(
            "SELECT prompt, response FROM whats_next_states WHERE story_id=?1",
            [story_id],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
        )
        .optional()
        .map_err(|err| err.to_string())?
        .unwrap_or_default();
    Ok(WhatsNextPage {
        story,
        first_scene_id,
        prompt,
        response,
    })
}

#[tauri::command]
pub fn get_run(state: State<'_, AppState>, story_id: i64, run_id: String) -> Result<Run, String> {
    state
        .runs
        .get(&run_id)
        .filter(|run| run.story_id == story_id)
        .ok_or_else(|| "not found".into())
}

#[tauri::command]
pub fn start_characters_run(
    state: State<'_, AppState>,
    story_id: i64,
) -> Result<StartRunResponse, String> {
    require_ai(&state)?;
    {
        let conn = state.db.lock().unwrap();
        let story = load_story(&conn, story_id)
            .map_err(|err| err.to_string())?
            .ok_or_else(|| "not found".to_string())?;
        if story.trashed {
            return Err("not found".into());
        }
    }
    let run = crate::ai::launch_characters(state.inner(), story_id);
    Ok(StartRunResponse { run_id: run.id })
}

#[tauri::command]
pub fn start_plot_run(
    state: State<'_, AppState>,
    story_id: i64,
) -> Result<StartRunResponse, String> {
    require_ai(&state)?;
    {
        let conn = state.db.lock().unwrap();
        let story = load_story(&conn, story_id)
            .map_err(|err| err.to_string())?
            .ok_or_else(|| "not found".to_string())?;
        if story.trashed {
            return Err("not found".into());
        }
    }
    let run = crate::ai::launch_plot(state.inner(), story_id);
    Ok(StartRunResponse { run_id: run.id })
}

#[tauri::command]
pub fn start_whatsnext_run(
    state: State<'_, AppState>,
    story_id: i64,
) -> Result<StartRunResponse, String> {
    require_ai(&state)?;
    {
        let conn = state.db.lock().unwrap();
        let story = load_story(&conn, story_id)
            .map_err(|err| err.to_string())?
            .ok_or_else(|| "not found".to_string())?;
        if story.trashed {
            return Err("not found".into());
        }
    }
    let run = crate::ai::launch_whatsnext(state.inner(), story_id);
    Ok(StartRunResponse { run_id: run.id })
}

// Re-export helpers used by the AI module.
pub(crate) use self::internal::{chat_messages, load_chat};

mod internal {
    use super::*;

    pub fn load_chat(conn: &Connection, story_id: i64, chat_id: i64) -> Result<Chat, String> {
        conn.query_row(
            "SELECT id, story_id, title, created_at, updated_at FROM chats WHERE id=?1 AND story_id=?2",
            params![chat_id, story_id],
            |row| {
                Ok(Chat {
                    id: row.get(0)?,
                    story_id: row.get(1)?,
                    title: row.get(2)?,
                    created_at: row.get(3)?,
                    updated_at: row.get(4)?,
                })
            },
        )
        .optional()
        .map_err(|err| err.to_string())?
        .ok_or_else(|| "not found".to_string())
    }

    pub fn chat_messages(conn: &Connection, chat_id: i64) -> Result<Vec<ChatMessage>, String> {
        let mut stmt = conn
            .prepare(
                "SELECT id, chat_id, position, role, content, trace, created_at
                 FROM chat_messages WHERE chat_id=?1 ORDER BY position, id",
            )
            .map_err(|err| err.to_string())?;
        let rows = stmt
            .query_map([chat_id], |row| {
                Ok(ChatMessage {
                    id: row.get(0)?,
                    chat_id: row.get(1)?,
                    position: row.get(2)?,
                    role: row.get(3)?,
                    content: row.get(4)?,
                    trace: row.get(5)?,
                    created_at: row.get(6)?,
                })
            })
            .map_err(|err| err.to_string())?;
        Ok(rows.filter_map(Result::ok).collect())
    }
}

pub(crate) fn trace_for_message(row: &ChatMessage) -> Vec<TraceEntry> {
    if row.trace.trim().is_empty() {
        return Vec::new();
    }
    serde_json::from_str(&row.trace).unwrap_or_default()
}

pub(crate) fn chat_message_view(row: ChatMessage) -> ChatMessageView {
    let trace = trace_for_message(&row);
    ChatMessageView {
        id: row.id,
        role: row.role,
        content: row.content,
        trace,
    }
}

// Keep the unused imports that are part of the public module surface.
#[allow(dead_code)]
fn _keep(conn: &Connection, story: &Story, story_id: i64) {
    let _ = db::now();
    let _: Option<Chat> = None;
    let _ = first_n(&story.title, 10) + &delta_text(&story.title);
    let _: Option<RunRegistry> = None;
    let _ = WORKFLOW_WHATS_NEXT;
    let _ = Run {
        id: String::new(),
        story_id,
        chat_id: None,
        workflow: String::new(),
        status: String::new(),
        log: Vec::new(),
        content: String::new(),
        summary: String::new(),
        error: String::new(),
        started_at: String::new(),
        finished_at: None,
    };
    let _ = load_story(conn, story_id);
}
