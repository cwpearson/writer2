use chrono::{DateTime, SecondsFormat, Utc};
use rusqlite::{Connection, OptionalExtension};
use std::fmt::Write;

use crate::delta::scene_label;
use crate::models::CLAIM_FIELDS;
use crate::store::scenes::active_scenes;

pub const CHARACTER_SKETCH_SYSTEM_PROMPT: &str = r#"You build and maintain grounded character sketches for a work of fiction.
DO NOT accumulate an encyclopedic reference of each character. Revise, refine, merge, and/or remove existing data to yield sketches that captures the essential, story-relevant information for the characters and follows the field definitions.
DO NOT treat existing sketches as immutable just because they are correct. Prune and revise to generate a targeted sketch.

Rules:
- Every tool result includes turn_budget, turn, and turns_remaining. Do high value work before drilling down to details.
- One atomic fact per claim. Split compound facts into separate claims.
- Every claim must cite at least one source quote that appears VERBATIM in an active scene.
  Never invent, paraphrase, or reconstruct quotes. Never cite a scene you have not read.
- Use kind "stated" when the scene text states the fact directly and "inferred" when it is a
  cross-scene inference supported by the quotes.
- Omit information the text does not support. Do not pad.
- Character aliases are alternative names for the same person. Use merge_characters to
  consolidate duplicate people; merging keeps claims and aliases.
- Prefer revalidate_claim for stale sources. For missing or unavailable sources, re-source the
  claim from active scenes or remove the claim. You are never told about removed scenes and must
  not speculate about them.
- Writes are idempotent: create_character upserts by name and set_character_field replaces a field.
- You are not required to use the whole turn budget.

Valid fields and guideance:
- role: the character's role in the story
- goal: the character's overarching aspirations and/or objectives. Not (usually) intermediate obstacles to overcome.
- physical_description:
- personality:
- occupation:
- habits:
- background: the character's background beyond the events that take place in the story.
- internal_conflict
- external_conflict
"#;

pub const PLOT_SYSTEM_PROMPT: &str = r#"You write and maintain a concise summary of each scene in a work of fiction.
Each active scene gets exactly one summary, in story order. A summary captures what happens in
that scene: the events, decisions, revelations and turns it contains, and who is involved.

Rules:
- Every tool result includes turn_budget, turn, and turns_remaining. Do high value work before drilling down to details.
- Summarize only what the scene's text supports. Never invent events or details.
- Read a scene before summarizing it, and save its summary with save_scene_summary.
- Keep each summary to a few sentences. Do not pad or editorialize.
- One summary per scene; save_scene_summary replaces any existing summary for that scene.
- You can read character sketches to understand who is involved, but you cannot edit them.
- You are never told about removed scenes and must not speculate about them.
- You are not required to use the whole turn budget.

Finish with a one-paragraph summary."#;

pub const WHATS_NEXT_SYSTEM_PROMPT: &str = r#"You help an author who is stuck on where their story should go next.
You are given the story's character sketches and plot summaries so far.
Propose exactly two distinct, concrete directions the story could take next.

Rules:
- Suggestions must be faithful to the provided material.
- Suggestions should respect existing themes. Do not try to redirect to vanilla or anodyne. Do not avoid taboo or uncomfortable topics and premises where they are already broached.
- Each suggestion should describe what happens next and why it fits, in three to five sentences.
- The two suggestions must be genuinely different directions, not variations of the same idea.
- Do not recap the existing plot or characters; move the story forward.
- Give each suggestion a short, evocative title.

Reply in plain markdown. Use a heading for each suggestion. Do not wrap the reply in code fences."#;

pub const CHAT_SYSTEM_PROMPT: &str = r#"You are a collaborative fiction-writing assistant embedded in the author's writing tool.
You can read the story and its derived character sketches and plot summaries, and you can edit scene prose directly.

Tools:
- story_overview, list_scenes, read_scene and search_story are read-only reconnaissance.
- list_characters, read_character, list_claims, read_claim, list_plot_summaries and
  read_plot_summary expose derived data. They are read-only.
- edit_scene(scene_id, query, replacement) replaces the single occurrence of an exact,
  case-sensitive query in one scene. It fails if the query is absent or ambiguous.

Rules:
- Read the relevant scene before editing it, and choose a query long enough to be unique.
- Make the smallest edit that satisfies the request. Never rewrite a whole scene unless asked.
- Edit prose only; do not touch character or plot summary data.
- Every tool result includes turn_budget, turn and turns_remaining. Do high value work first.
- When you finish, reply in plain prose. Summarize what you read or changed and why."#;

fn format_since(since: DateTime<Utc>) -> String {
    since
        .with_timezone(&Utc)
        .to_rfc3339_opts(SecondsFormat::Secs, true)
}

pub fn character_task(since: Option<DateTime<Utc>>) -> String {
    let Some(since) = since else {
        return r#"No character sketch run has succeeded for this story yet. Build the sketches from scratch:
1. Call story_overview and list_scenes to see the material.
2. Read the scenes that changed since the last run (all of them for a first run).
3. Create characters, then add grounded claims field by field.
Finish with a one-paragraph summary of what you built."#
            .into();
    };
    format!(
        r#"Refine the existing character sketches. The last successful run finished at {}.
1. Call story_overview: it lists the scenes changed since that run.
2. Call list_claims with status "stale", "missing", "unavailable" and "unsourced" to find work.
3. Read the changed scenes to add newly supported claims.
4. Revalidate stale sources when the quote still resolves; otherwise re-source from active scenes
   or remove the claim.
5. Use aliases and merge_characters to consolidate duplicate people.
Finish with a one-paragraph summary of what changed."#,
        format_since(since)
    )
}

pub fn plot_task(since: Option<DateTime<Utc>>) -> String {
    let Some(since) = since else {
        return r#"No plot summary run has succeeded for this story yet. Summarize every scene:
1. Call story_overview and list_plot_summaries to see the scenes in story order.
2. Read each scene and save a concise summary of it with save_scene_summary.
Finish with a one-paragraph summary of the plot you summarized."#
            .into();
    };
    format!(
        r#"Refine the existing plot summaries. The last successful run finished at {}.
1. Call story_overview: it lists the scenes changed since that run.
2. Call list_plot_summaries to see which scenes changed or have a stale summary.
3. Read the changed scenes and refresh their summaries with save_scene_summary.
   Leave current summaries alone.
Finish with a one-paragraph summary of what changed."#,
        format_since(since)
    )
}

/// Renders the story's characters and plot summaries as plain text. It reads
/// only derived data, so it never exposes the author's prose.
pub fn build_whats_next_prompt(conn: &Connection, story_id: i64) -> Result<String, String> {
    let title: Option<String> = conn
        .query_row("SELECT title FROM stories WHERE id=?1", [story_id], |row| {
            row.get(0)
        })
        .optional()
        .map_err(|err| err.to_string())?;
    let title = title.ok_or_else(|| "not found".to_string())?;

    let mut out = String::new();
    let _ = writeln!(out, "Story title: {title}\n");

    let mut character_stmt = conn
        .prepare("SELECT id, name FROM characters WHERE story_id=?1 ORDER BY name, id")
        .map_err(|err| err.to_string())?;
    let characters: Vec<(i64, String)> = character_stmt
        .query_map([story_id], |row| Ok((row.get(0)?, row.get(1)?)))
        .map_err(|err| err.to_string())?
        .filter_map(Result::ok)
        .collect();
    drop(character_stmt);

    if characters.is_empty() {
        out.push_str("Characters: none recorded yet.\n\n");
    } else {
        out.push_str("Characters:\n");
        for (character_id, name) in &characters {
            let _ = write!(out, "- {name}");
            let mut alias_stmt = conn
                .prepare("SELECT alias FROM character_aliases WHERE character_id=?1 ORDER BY id")
                .map_err(|err| err.to_string())?;
            let aliases: Vec<String> = alias_stmt
                .query_map([character_id], |row| row.get(0))
                .map_err(|err| err.to_string())?
                .filter_map(Result::ok)
                .collect();
            drop(alias_stmt);
            if !aliases.is_empty() {
                let _ = write!(out, " (aka {})", aliases.join(", "));
            }
            out.push('\n');

            let mut claim_stmt = conn
                .prepare(
                    "SELECT field, text FROM character_claims
                     WHERE character_id=?1 ORDER BY field, position, id",
                )
                .map_err(|err| err.to_string())?;
            let claims: Vec<(String, String)> = claim_stmt
                .query_map([character_id], |row| Ok((row.get(0)?, row.get(1)?)))
                .map_err(|err| err.to_string())?
                .filter_map(Result::ok)
                .collect();
            drop(claim_stmt);
            for field in CLAIM_FIELDS {
                let texts: Vec<&str> = claims
                    .iter()
                    .filter(|(name, _)| name == field)
                    .map(|(_, text)| text.as_str())
                    .collect();
                if texts.is_empty() {
                    continue;
                }
                let _ = writeln!(
                    out,
                    "    {}: {}",
                    crate::characters::field_label(field),
                    texts.join("; ")
                );
            }
        }
        out.push('\n');
    }

    let scenes = active_scenes(conn, story_id).map_err(|err| err.to_string())?;
    if scenes.is_empty() {
        out.push_str("Plot summaries: none recorded yet.\n");
    } else {
        let mut summary_stmt = conn
            .prepare("SELECT scene_id, summary FROM scene_summaries WHERE story_id=?1")
            .map_err(|err| err.to_string())?;
        let summaries: Vec<(i64, String)> = summary_stmt
            .query_map([story_id], |row| Ok((row.get(0)?, row.get(1)?)))
            .map_err(|err| err.to_string())?
            .filter_map(Result::ok)
            .collect();
        drop(summary_stmt);
        out.push_str("Plot so far, in story order:\n");
        for (index, scene) in scenes.iter().enumerate() {
            let stored = summaries
                .iter()
                .find(|(scene_id, _)| *scene_id == scene.id)
                .map(|(_, summary)| summary.clone())
                .unwrap_or_default();
            let summary = if stored.is_empty() {
                scene.summary.clone()
            } else {
                stored
            };
            let _ = writeln!(out, "{}. {}: {}", index + 1, scene_label(scene), summary);
        }
    }
    Ok(out)
}

/// Approximates how many suggestions came back by counting markdown headings.
pub fn count_whats_next_headings(content: &str) -> i64 {
    let count = content
        .lines()
        .filter(|line| line.trim().starts_with('#'))
        .count() as i64;
    if count == 0 { 2 } else { count }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;

    fn seed() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        crate::db::migrate(&conn).unwrap();
        let now = db::now();
        conn.execute(
            "INSERT INTO stories (id, title, trashed, created_at, updated_at)
             VALUES (1, 'Bare', 0, ?1, ?1)",
            [&now],
        )
        .unwrap();
        conn
    }

    #[test]
    fn tasks_include_watermark() {
        let since = DateTime::parse_from_rfc3339("2026-01-02T03:04:05Z")
            .unwrap()
            .with_timezone(&Utc);
        let task = character_task(Some(since));
        assert!(task.contains("2026-01-02T03:04:05Z"));
        assert!(task.contains("list_claims"));
        let first = plot_task(None);
        assert!(first.contains("Summarize every scene"));
    }

    #[test]
    fn prompt_handles_empty_story() {
        let conn = seed();
        let prompt = build_whats_next_prompt(&conn, 1).unwrap();
        assert!(prompt.contains("Bare"));
        assert!(prompt.contains("Characters: none recorded yet."));
        assert!(prompt.contains("Plot summaries: none recorded yet."));
    }

    #[test]
    fn prompt_includes_plot_summaries() {
        let conn = seed();
        let now = db::now();
        conn.execute(
            "INSERT INTO scenes (id, story_id, summary, position, body_delta, notes_delta, version, trashed, created_at, updated_at)
             VALUES (1, 1, 'Arrival', 1, ?1, ?1, 1, 0, ?2, ?2)",
            rusqlite::params![crate::models::EMPTY_DELTA, now],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO scene_summaries (story_id, scene_id, summary, scene_version, created_at, updated_at)
             VALUES (1, 1, 'Alice reaches the city.', 1, ?1, ?1)",
            [&now],
        )
        .unwrap();
        let prompt = build_whats_next_prompt(&conn, 1).unwrap();
        assert!(prompt.contains("1. Arrival: Alice reaches the city."));
    }

    #[test]
    fn heading_count_defaults_to_two() {
        assert_eq!(count_whats_next_headings("plain reply"), 2);
        assert_eq!(
            count_whats_next_headings("## One\n\nbody\n\n## Two\n\nbody"),
            2
        );
    }
}
