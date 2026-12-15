use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, params};
use tauri::State;

use crate::commands::require_active_story;
use crate::db;
use crate::media;
use crate::models::{Media, UploadResponse};
use crate::state::AppState;
use crate::store::scenes::load_scene;

const MAX_UPLOAD_BYTES: u64 = 10 * 1024 * 1024;

fn content_type_for(path: &Path) -> Option<&'static str> {
    let ext = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match ext.as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        "svg" => Some("image/svg+xml"),
        "bmp" => Some("image/bmp"),
        "avif" => Some("image/avif"),
        _ => None,
    }
}

pub fn load_media(conn: &Connection, media_id: i64) -> rusqlite::Result<Option<Media>> {
    conn.query_row(
        "SELECT id, scene_id, filename, content_type, created_at FROM media WHERE id=?1",
        [media_id],
        |row| {
            Ok(Media {
                id: row.get(0)?,
                scene_id: row.get(1)?,
                filename: row.get(2)?,
                content_type: row.get(3)?,
                created_at: row.get(4)?,
            })
        },
    )
    .optional()
}

#[tauri::command]
pub fn upload_scene_image(
    state: State<'_, AppState>,
    story_id: i64,
    scene_id: i64,
    source_path: String,
) -> Result<UploadResponse, String> {
    let source = Path::new(&source_path);
    let metadata = fs::metadata(source).map_err(|_| "Image is required".to_string())?;
    if !metadata.is_file() {
        return Err("Image is required".into());
    }
    if metadata.len() > MAX_UPLOAD_BYTES {
        return Err("Image is too large".into());
    }
    let content_type =
        content_type_for(source).ok_or_else(|| "Only image uploads are supported".to_string())?;
    let ext = source
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("png")
        .to_ascii_lowercase();

    let conn = state.db.lock().unwrap();
    require_active_story(&conn, story_id)?;
    let scene = load_scene(&conn, scene_id)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| "not found".to_string())?;
    if scene.story_id != story_id {
        return Err("not found".into());
    }

    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let filename = format!("{stamp}-{scene_id}.{ext}");
    let destination = media::media_path(&state.paths.media_dir, &filename);
    fs::copy(source, &destination).map_err(|_| "Could not store image".to_string())?;
    let inserted = conn.execute(
        "INSERT INTO media (scene_id, filename, content_type, created_at) VALUES (?1, ?2, ?3, ?4)",
        params![scene_id, filename, content_type, db::now()],
    );
    if let Err(err) = inserted {
        let _ = fs::remove_file(&destination);
        return Err(format!("Could not record image: {err}"));
    }
    let id = conn.last_insert_rowid();
    Ok(UploadResponse {
        id,
        url: format!("writer-media://localhost/{id}"),
    })
}
