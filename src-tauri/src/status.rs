use std::collections::HashMap;

use rusqlite::{Connection, OptionalExtension};

use crate::delta::{delta_text, locate_quote_spans};
use crate::models::*;

pub fn worst_status(statuses: &[String]) -> String {
    fn rank(status: &str) -> i32 {
        match status {
            STATUS_OK => 0,
            STATUS_UNSOURCED => 1,
            STATUS_STALE => 2,
            STATUS_MISSING => 3,
            STATUS_UNAVAILABLE => 4,
            _ => -1,
        }
    }
    let mut worst = STATUS_OK.to_string();
    let mut worst_rank = -1;
    for status in statuses {
        let r = rank(status);
        if r > worst_rank {
            worst_rank = r;
            worst = status.clone();
        }
    }
    worst
}

pub fn scene_summary_status(scene: &Scene, summary: Option<&SceneSummary>) -> String {
    match summary {
        None => STATUS_UNSOURCED.into(),
        Some(summary) if summary.scene_version != scene.version => STATUS_STALE.into(),
        Some(_) => STATUS_OK.into(),
    }
}

pub struct StatusResolver<'a> {
    conn: &'a Connection,
    story_id: i64,
    scenes: HashMap<i64, Option<Scene>>,
}

impl<'a> StatusResolver<'a> {
    pub fn new(conn: &'a Connection, story_id: i64) -> Self {
        Self {
            conn,
            story_id,
            scenes: HashMap::new(),
        }
    }

    pub fn scene(&mut self, scene_id: i64) -> Option<Scene> {
        if let Some(cached) = self.scenes.get(&scene_id) {
            return cached.clone();
        }
        let scene = self
            .conn
            .query_row(
                "SELECT id, story_id, summary, position, body_delta, notes_delta, version, trashed, created_at, updated_at
                 FROM scenes WHERE id=?1 AND story_id=?2 AND trashed=0 LIMIT 1",
                (scene_id, self.story_id),
                row_to_scene,
            )
            .optional()
            .ok()
            .flatten();
        self.scenes.insert(scene_id, scene.clone());
        scene
    }

    pub fn source_status(&mut self, source: &ClaimSource) -> String {
        let Some(scene) = self.scene(source.scene_id) else {
            return STATUS_UNAVAILABLE.into();
        };
        if scene.version == source.scene_version {
            return STATUS_OK.into();
        }
        if locate_quote_spans(&delta_text(&scene.body_delta), &source.quote).is_empty() {
            STATUS_MISSING.into()
        } else {
            STATUS_STALE.into()
        }
    }

    pub fn claim_status(&mut self, sources: &[ClaimSource]) -> String {
        if sources.is_empty() {
            return STATUS_UNSOURCED.into();
        }
        let statuses: Vec<String> = sources
            .iter()
            .map(|source| self.source_status(source))
            .collect();
        worst_status(&statuses)
    }
}

pub fn row_to_story(row: &rusqlite::Row<'_>) -> rusqlite::Result<Story> {
    Ok(Story {
        id: row.get(0)?,
        title: row.get(1)?,
        trashed: row.get::<_, i64>(2)? != 0,
        created_at: row.get(3)?,
        updated_at: row.get(4)?,
    })
}

pub fn row_to_scene(row: &rusqlite::Row<'_>) -> rusqlite::Result<Scene> {
    Ok(Scene {
        id: row.get(0)?,
        story_id: row.get(1)?,
        summary: row.get(2)?,
        position: row.get(3)?,
        body_delta: row.get(4)?,
        notes_delta: row.get(5)?,
        version: row.get(6)?,
        trashed: row.get::<_, i64>(7)? != 0,
        created_at: row.get(8)?,
        updated_at: row.get(9)?,
    })
}

pub const SCENE_COLUMNS: &str = "id, story_id, summary, position, body_delta, notes_delta, version, trashed, created_at, updated_at";

pub fn load_story(conn: &Connection, story_id: i64) -> rusqlite::Result<Option<Story>> {
    conn.query_row(
        "SELECT id, title, trashed, created_at, updated_at FROM stories WHERE id=?1",
        [story_id],
        row_to_story,
    )
    .optional()
}

pub fn require_active_story(conn: &Connection, story_id: i64) -> Result<Story, String> {
    match load_story(conn, story_id) {
        Ok(Some(story)) if !story.trashed => Ok(story),
        Ok(_) => Err("not found".into()),
        Err(err) => Err(err.to_string()),
    }
}

pub fn load_scene(conn: &Connection, scene_id: i64) -> rusqlite::Result<Option<Scene>> {
    conn.query_row(
        &format!("SELECT {SCENE_COLUMNS} FROM scenes WHERE id=?1"),
        [scene_id],
        row_to_scene,
    )
    .optional()
}

pub fn active_scenes(conn: &Connection, story_id: i64) -> rusqlite::Result<Vec<Scene>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {SCENE_COLUMNS} FROM scenes WHERE story_id=?1 AND trashed=0 ORDER BY position, id"
    ))?;
    let rows = stmt.query_map([story_id], row_to_scene)?;
    Ok(rows.filter_map(Result::ok).collect())
}

pub fn trashed_scenes(conn: &Connection, story_id: i64) -> rusqlite::Result<Vec<Scene>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {SCENE_COLUMNS} FROM scenes WHERE story_id=?1 AND trashed=1 ORDER BY updated_at DESC, id DESC"
    ))?;
    let rows = stmt.query_map([story_id], row_to_scene)?;
    Ok(rows.filter_map(Result::ok).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{Scene, SceneSummary};

    #[test]
    fn worst_status_orders_severity() {
        let statuses = vec![STATUS_OK.into(), STATUS_STALE.into(), STATUS_MISSING.into()];
        assert_eq!(worst_status(&statuses), STATUS_MISSING);
        assert_eq!(
            worst_status(&[STATUS_OK.into(), STATUS_UNSOURCED.into()]),
            STATUS_UNSOURCED
        );
    }

    #[test]
    fn summary_status_tracks_versions() {
        let scene = Scene {
            id: 1,
            story_id: 1,
            summary: String::new(),
            position: 1,
            body_delta: crate::models::EMPTY_DELTA.into(),
            notes_delta: crate::models::EMPTY_DELTA.into(),
            version: 2,
            trashed: false,
            created_at: String::new(),
            updated_at: String::new(),
        };
        assert_eq!(scene_summary_status(&scene, None), STATUS_UNSOURCED);
        let stale = SceneSummary {
            id: 1,
            story_id: 1,
            scene_id: 1,
            summary: "x".into(),
            scene_version: 1,
            created_at: String::new(),
            updated_at: String::new(),
        };
        assert_eq!(scene_summary_status(&scene, Some(&stale)), STATUS_STALE);
        let current = SceneSummary {
            scene_version: 2,
            ..stale
        };
        assert_eq!(scene_summary_status(&scene, Some(&current)), STATUS_OK);
    }
}
