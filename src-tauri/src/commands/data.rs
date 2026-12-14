use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use rusqlite::backup::Backup;
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use tauri::State;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::config::{self, Paths};
use crate::db;
use crate::models::{ExportDataResponse, Settings};
use crate::state::AppState;

const ARCHIVE_FORMAT: &str = "writer2-backup";
const ARCHIVE_VERSION: u32 = 1;

#[derive(Debug, Serialize, Deserialize)]
struct Manifest {
    format: String,
    version: u32,
    created_at: String,
    app_version: String,
}

#[tauri::command]
pub async fn export_data(
    state: State<'_, AppState>,
    destination: String,
) -> Result<ExportDataResponse, String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let destination = PathBuf::from(destination);
        if destination.as_os_str().is_empty() {
            return Err("Choose a file to save the export to".into());
        }
        let conn = state.db.lock().unwrap();
        create_export(&conn, &state.paths, &destination)
    })
    .await
    .map_err(|err| err.to_string())?
}

#[tauri::command]
pub async fn import_data(state: State<'_, AppState>, source: String) -> Result<(), String> {
    if state.runs.has_active() {
        return Err("Wait for AI runs to finish before importing".into());
    }
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let source = PathBuf::from(source);
        if source.as_os_str().is_empty() {
            return Err("Choose an export file to import".into());
        }
        let mut conn = state.db.lock().unwrap();
        import_archive(&mut conn, &state.paths, &state.settings, &source)?;
        state.runs.clear();
        Ok(())
    })
    .await
    .map_err(|err| err.to_string())?
}

pub fn create_export(
    conn: &Connection,
    paths: &Paths,
    destination: &Path,
) -> Result<ExportDataResponse, String> {
    if destination.is_dir() {
        return Err("Choose a file to save the export to".into());
    }
    let parent = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    if !parent.is_dir() {
        return Err("The destination folder does not exist".into());
    }
    let file_name = destination
        .file_name()
        .ok_or_else(|| "Choose a file to save the export to".to_string())?
        .to_string_lossy()
        .to_string();
    let temp_id = uuid::Uuid::new_v4();
    let temp_dir = std::env::temp_dir().join(format!("writer2-export-{temp_id}"));
    let partial_zip = parent.join(format!(".{file_name}.{temp_id}.tmp"));
    fs::create_dir_all(&temp_dir).map_err(|err| format!("Could not create export: {err}"))?;

    let result = (|| -> Result<u64, String> {
        let db_backup = temp_dir.join("writer.db");
        backup_database(conn, &db_backup)?;

        let manifest = Manifest {
            format: ARCHIVE_FORMAT.into(),
            version: ARCHIVE_VERSION,
            created_at: db::now(),
            app_version: crate::version::VERSION.into(),
        };
        let manifest_bytes = serde_json::to_vec_pretty(&manifest)
            .map_err(|err| format!("Could not create export: {err}"))?;

        let file =
            File::create(&partial_zip).map_err(|err| format!("Could not create export: {err}"))?;
        let mut zip = ZipWriter::new(file);
        let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);

        zip.start_file("manifest.json", deflated)
            .map_err(|err| format!("Could not add manifest: {err}"))?;
        zip.write_all(&manifest_bytes)
            .map_err(|err| format!("Could not add manifest: {err}"))?;
        add_file(&mut zip, "writer.db", &db_backup, deflated)?;
        if paths.config_path.is_file() {
            add_file(&mut zip, "config.json", &paths.config_path, deflated)?;
        }
        if paths.media_dir.is_dir() {
            add_dir(&mut zip, &paths.media_dir, "media", stored)?;
        }
        let file = zip
            .finish()
            .map_err(|err| format!("Could not finish export: {err}"))?;
        file.sync_all()
            .map_err(|err| format!("Could not write export: {err}"))?;
        drop(file);

        let bytes = fs::metadata(&partial_zip)
            .map_err(|err| format!("Could not write export: {err}"))?
            .len();
        #[cfg(windows)]
        if destination.exists() {
            fs::remove_file(destination)
                .map_err(|err| format!("Could not replace existing export: {err}"))?;
        }
        fs::rename(&partial_zip, destination)
            .map_err(|err| format!("Could not save export: {err}"))?;
        Ok(bytes)
    })();

    let _ = fs::remove_dir_all(&temp_dir);
    match result {
        Ok(bytes) => Ok(ExportDataResponse {
            path: destination.to_string_lossy().to_string(),
            bytes,
        }),
        Err(err) => {
            let _ = fs::remove_file(&partial_zip);
            Err(err)
        }
    }
}

pub fn import_archive(
    conn: &mut Connection,
    paths: &Paths,
    settings_state: &Mutex<Settings>,
    source: &Path,
) -> Result<(), String> {
    if !source.is_file() {
        return Err("Export file not found".into());
    }

    let staging = tempfile::Builder::new()
        .prefix(".import-")
        .tempdir_in(&paths.data_dir)
        .map_err(|err| format!("Could not prepare import: {err}"))?;
    let staging_path = staging.path();
    extract_archive(source, staging_path)?;
    validate_manifest(staging_path)?;

    let imported_db = staging_path.join("writer.db");
    if !imported_db.is_file() {
        return Err("The export is missing writer.db".into());
    }
    validate_database(&imported_db)?;
    let imported_config = read_import_config(staging_path)?;

    let staged_media = staging_path.join("media");
    if !staged_media.is_dir() {
        fs::create_dir_all(&staged_media)
            .map_err(|err| format!("Could not prepare imported media: {err}"))?;
    }

    // Keep a rollback copy of the current state before touching live files.
    let previous_db = staging_path.join("previous.db");
    backup_database(conn, &previous_db)?;
    let previous_config = match fs::read(&paths.config_path) {
        Ok(bytes) => Some(bytes),
        Err(err) if err.kind() == io::ErrorKind::NotFound => None,
        Err(err) => return Err(format!("Could not read current settings: {err}")),
    };
    let old_media = paths
        .data_dir
        .join(format!(".media-old-{}", uuid::Uuid::new_v4()));

    let apply_result = (|| -> Result<(), String> {
        restore_database(&imported_db, conn)?;
        db::migrate(conn).map_err(|err| format!("Could not migrate imported database: {err}"))?;

        if paths.media_dir.exists() {
            fs::rename(&paths.media_dir, &old_media)
                .map_err(|err| format!("Could not replace media: {err}"))?;
        }
        if let Err(err) = fs::rename(&staged_media, &paths.media_dir) {
            if old_media.exists() {
                let _ = fs::rename(&old_media, &paths.media_dir);
            }
            return Err(format!("Could not replace media: {err}"));
        }

        if let Some(imported) = &imported_config {
            config::save_settings(&paths.config_path, imported)
                .map_err(|err| format!("Could not save imported settings: {err}"))?;
        } else {
            match fs::remove_file(&paths.config_path) {
                Ok(()) => {}
                Err(err) if err.kind() == io::ErrorKind::NotFound => {}
                Err(err) => return Err(format!("Could not replace settings: {err}")),
            }
        }
        *settings_state.lock().unwrap() = config::load_settings(&paths.config_path);
        Ok(())
    })();

    if let Err(err) = apply_result {
        let _ = restore_database(&previous_db, conn);
        if old_media.exists() {
            let _ = fs::remove_dir_all(&paths.media_dir);
            let _ = fs::rename(&old_media, &paths.media_dir);
        }
        match previous_config {
            Some(bytes) => {
                let _ = config::write_private(&paths.config_path, &bytes);
            }
            None => {
                let _ = fs::remove_file(&paths.config_path);
            }
        }
        *settings_state.lock().unwrap() = config::load_settings(&paths.config_path);
        return Err(err);
    }

    let _ = fs::remove_dir_all(&old_media);
    Ok(())
}

fn backup_database(conn: &Connection, destination: &Path) -> Result<(), String> {
    let destination = destination
        .to_str()
        .ok_or_else(|| "Invalid temporary database path".to_string())?;
    conn.execute("VACUUM INTO ?1", [destination])
        .map_err(|err| format!("Could not back up database: {err}"))?;
    Ok(())
}

fn restore_database(source: &Path, conn: &mut Connection) -> Result<(), String> {
    let source_conn = Connection::open_with_flags(source, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|err| format!("Could not open exported database: {err}"))?;
    let backup = Backup::new(&source_conn, conn)
        .map_err(|err| format!("Could not restore database: {err}"))?;
    backup
        .run_to_completion(100, Duration::from_millis(0), None)
        .map_err(|err| format!("Could not restore database: {err}"))?;
    Ok(())
}

fn extract_archive(source: &Path, staging: &Path) -> Result<(), String> {
    let file = File::open(source).map_err(|err| format!("Could not open export: {err}"))?;
    let mut archive =
        ZipArchive::new(file).map_err(|_| "Not a valid Writer export archive".to_string())?;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|err| format!("Could not read export: {err}"))?;
        let enclosed = entry
            .enclosed_name()
            .ok_or_else(|| "The export contains an unsafe path".to_string())?;
        let mut parts: Vec<OsString> = Vec::new();
        for component in enclosed.components() {
            match component {
                Component::Normal(part) => parts.push(part.to_os_string()),
                _ => return Err("The export contains an unsafe path".into()),
            }
        }
        if parts.is_empty() {
            continue;
        }
        let is_dir = entry.is_dir();
        let top = parts[0].to_string_lossy();
        match top.as_ref() {
            "writer.db" | "config.json" | "manifest.json" => {
                if parts.len() != 1 || is_dir {
                    return Err(format!("The export contains an unexpected entry: {top}"));
                }
            }
            "media" => {
                if parts.len() == 1 && !is_dir {
                    return Err("The export contains an unexpected file: media".into());
                }
            }
            _ => {
                return Err(format!("The export contains an unexpected entry: {top}"));
            }
        }
        if let Some(mode) = entry.unix_mode()
            && mode & 0o170000 == 0o120000
        {
            return Err("The export contains an unsupported symlink".into());
        }
        let mut out_path = staging.to_path_buf();
        for part in &parts {
            out_path.push(part);
        }
        if is_dir {
            fs::create_dir_all(&out_path)
                .map_err(|err| format!("Could not extract export: {err}"))?;
            continue;
        }
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent).map_err(|err| format!("Could not extract export: {err}"))?;
        }
        let mut out =
            File::create(&out_path).map_err(|err| format!("Could not extract export: {err}"))?;
        io::copy(&mut entry, &mut out).map_err(|err| format!("Could not extract export: {err}"))?;
    }
    Ok(())
}

fn validate_manifest(staging: &Path) -> Result<(), String> {
    let path = staging.join("manifest.json");
    if !path.is_file() {
        // Older exports did not include a manifest; treat them as format v1.
        return Ok(());
    }
    let raw = fs::read_to_string(&path)
        .map_err(|err| format!("Could not read export manifest: {err}"))?;
    let manifest: Manifest =
        serde_json::from_str(&raw).map_err(|_| "The export manifest is invalid".to_string())?;
    if manifest.format != ARCHIVE_FORMAT {
        return Err("Not a valid Writer export archive".into());
    }
    if manifest.version == 0 {
        return Err("The export manifest is invalid".into());
    }
    if manifest.version > ARCHIVE_VERSION {
        return Err("This export was created by a newer version of Writer".into());
    }
    Ok(())
}

fn validate_database(path: &Path) -> Result<(), String> {
    let conn = Connection::open(path)
        .map_err(|_| "The exported database is not a valid SQLite database".to_string())?;
    let integrity: String = conn
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .map_err(|_| "The exported database is not a valid SQLite database".to_string())?;
    if integrity != "ok" {
        return Err("The exported database is corrupt".into());
    }
    for table in ["stories", "scenes", "media", "snapshots"] {
        let exists: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?1",
                [table],
                |row| row.get(0),
            )
            .map_err(|err| format!("Could not inspect exported database: {err}"))?;
        if exists == 0 {
            return Err("The exported database is not a Writer database".into());
        }
    }
    db::migrate(&conn).map_err(|err| format!("Could not prepare exported database: {err}"))?;
    Ok(())
}

fn read_import_config(staging: &Path) -> Result<Option<Settings>, String> {
    let path = staging.join("config.json");
    if !path.is_file() {
        return Ok(None);
    }
    let raw = fs::read_to_string(&path)
        .map_err(|err| format!("Could not read exported settings: {err}"))?;
    let settings: Settings = serde_json::from_str(&raw)
        .map_err(|_| "The exported settings file is invalid".to_string())?;
    Ok(Some(settings))
}

fn add_file<W: Write + io::Seek>(
    zip: &mut ZipWriter<W>,
    name: &str,
    source: &Path,
    options: SimpleFileOptions,
) -> Result<(), String> {
    let mut file = File::open(source).map_err(|err| format!("Could not read {name}: {err}"))?;
    zip.start_file(name, options)
        .map_err(|err| format!("Could not add {name}: {err}"))?;
    io::copy(&mut file, zip).map_err(|err| format!("Could not add {name}: {err}"))?;
    Ok(())
}

fn add_dir<W: Write + io::Seek>(
    zip: &mut ZipWriter<W>,
    dir: &Path,
    prefix: &str,
    options: SimpleFileOptions,
) -> Result<(), String> {
    zip.add_directory(prefix, options)
        .map_err(|err| format!("Could not add {prefix}: {err}"))?;
    let entries = fs::read_dir(dir).map_err(|err| format!("Could not read {prefix}: {err}"))?;
    let mut entries: Vec<_> = entries
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| format!("Could not read {prefix}: {err}"))?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        let entry_name = format!("{prefix}/{name}");
        let file_type = entry
            .file_type()
            .map_err(|err| format!("Could not read {entry_name}: {err}"))?;
        if file_type.is_dir() {
            add_dir(zip, &path, &entry_name, options)?;
        } else if file_type.is_file() {
            add_file(zip, &entry_name, &path, options)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    fn seed_data(
        paths: &Paths,
        title: &str,
        api_key: &str,
        media_files: &[(&str, &[u8])],
    ) -> Connection {
        let conn = crate::db::open(&paths.db_path, &paths.media_dir).unwrap();
        let now = crate::db::now();
        conn.execute(
            "INSERT INTO stories (id, title, trashed, created_at, updated_at) VALUES (1, ?1, 0, ?2, ?2)",
            rusqlite::params![title, now],
        )
        .unwrap();
        let settings = Settings {
            openrouter_api_key: api_key.into(),
            ..Settings::default()
        };
        config::save_settings(&paths.config_path, &settings).unwrap();
        for (name, bytes) in media_files {
            let path = paths.media_dir.join(name);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).unwrap();
            }
            fs::write(path, bytes).unwrap();
        }
        conn
    }

    fn write_test_zip(path: &Path, entries: &[(&str, &[u8])]) {
        let file = File::create(path).unwrap();
        let mut zip = ZipWriter::new(file);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        for (name, bytes) in entries {
            zip.start_file(*name, options).unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap();
    }

    #[test]
    fn export_contains_database_config_media_and_manifest() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::resolve(dir.path().join("data")).unwrap();
        let conn = seed_data(
            &paths,
            "Exported",
            "test-key",
            &[
                ("one.png", b"image-bytes"),
                ("snapshots/1/two.png", b"snapshot-bytes"),
            ],
        );

        let destination = dir.path().join("writer2-2026-12-14-export.zip");
        let response = create_export(&conn, &paths, &destination).unwrap();
        assert_eq!(response.path, destination.to_string_lossy());
        assert_eq!(response.bytes, fs::metadata(&destination).unwrap().len());

        let mut archive = zip::ZipArchive::new(File::open(&destination).unwrap()).unwrap();
        let mut names: Vec<String> = archive
            .file_names()
            .filter_map(Result::ok)
            .map(|name| name.into_owned())
            .collect();
        names.sort();
        assert!(names.contains(&"manifest.json".to_string()));
        assert!(names.contains(&"writer.db".to_string()));
        assert!(names.contains(&"config.json".to_string()));
        assert!(names.contains(&"media/one.png".to_string()));
        assert!(names.contains(&"media/snapshots/1/two.png".to_string()));

        let mut db_bytes = Vec::new();
        archive
            .by_name("writer.db")
            .unwrap()
            .read_to_end(&mut db_bytes)
            .unwrap();
        let restored = tempfile::NamedTempFile::new().unwrap();
        fs::write(restored.path(), db_bytes).unwrap();
        let restored_conn = Connection::open(restored.path()).unwrap();
        let title: String = restored_conn
            .query_row("SELECT title FROM stories WHERE id=1", [], |row| row.get(0))
            .unwrap();
        assert_eq!(title, "Exported");
    }

    #[test]
    fn export_replaces_existing_archive_and_cleans_temp_files() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::resolve(dir.path().join("data")).unwrap();
        let conn = crate::db::open(&paths.db_path, &paths.media_dir).unwrap();
        let destination = dir.path().join("export.zip");
        fs::write(&destination, b"old").unwrap();

        create_export(&conn, &paths, &destination).unwrap();
        assert_eq!(&fs::read(&destination).unwrap()[..2], b"PK");
        let leftovers: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().to_string())
            .filter(|name| name != "export.zip" && name != "data")
            .collect();
        assert!(leftovers.is_empty(), "leftover files: {leftovers:?}");
    }

    #[test]
    fn export_rejects_missing_destination_folder() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::resolve(dir.path().join("data")).unwrap();
        let conn = crate::db::open(&paths.db_path, &paths.media_dir).unwrap();
        let destination = dir.path().join("missing").join("export.zip");
        assert!(create_export(&conn, &paths, &destination).is_err());
        assert!(!destination.exists());
    }

    #[test]
    fn import_replaces_database_media_and_config() {
        let dir = tempfile::tempdir().unwrap();

        let source_paths = Paths::resolve(dir.path().join("source")).unwrap();
        let source_conn = seed_data(
            &source_paths,
            "Imported",
            "imported-key",
            &[
                ("one.png", b"new-image"),
                ("snapshots/1/two.png", b"new-snapshot"),
            ],
        );
        let archive_path = dir.path().join("export.zip");
        create_export(&source_conn, &source_paths, &archive_path).unwrap();

        let live_paths = Paths::resolve(dir.path().join("live")).unwrap();
        let mut live_conn = seed_data(
            &live_paths,
            "Existing",
            "existing-key",
            &[
                ("old.png", b"old-image"),
                ("snapshots/1/old.png", b"old-snapshot"),
            ],
        );
        let settings_state = Mutex::new(config::load_settings(&live_paths.config_path));

        import_archive(&mut live_conn, &live_paths, &settings_state, &archive_path).unwrap();

        let title: String = live_conn
            .query_row("SELECT title FROM stories WHERE id=1", [], |row| row.get(0))
            .unwrap();
        assert_eq!(title, "Imported");
        let count: i64 = live_conn
            .query_row("SELECT COUNT(*) FROM stories", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 1);
        assert!(live_paths.media_dir.join("one.png").exists());
        assert!(live_paths.media_dir.join("snapshots/1/two.png").exists());
        assert!(!live_paths.media_dir.join("old.png").exists());
        assert_eq!(
            config::load_settings(&live_paths.config_path).openrouter_api_key,
            "imported-key"
        );
        assert_eq!(
            settings_state.lock().unwrap().openrouter_api_key,
            "imported-key"
        );
        // The live connection remains usable after the restore.
        live_conn
            .execute(
                "INSERT INTO stories (id, title, trashed, created_at, updated_at) VALUES (2, 'After', 0, 'now', 'now')",
                [],
            )
            .unwrap();

        let leftovers: Vec<_> = fs::read_dir(&live_paths.data_dir)
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().to_string())
            .filter(|name| name.starts_with(".import-") || name.starts_with(".media-old-"))
            .collect();
        assert!(leftovers.is_empty(), "leftover files: {leftovers:?}");
    }

    #[test]
    fn import_rejects_unsafe_and_invalid_archives_without_touching_data() {
        let dir = tempfile::tempdir().unwrap();
        let live_paths = Paths::resolve(dir.path().join("live")).unwrap();
        let mut live_conn = seed_data(
            &live_paths,
            "Existing",
            "existing-key",
            &[("old.png", b"old")],
        );
        let settings_state = Mutex::new(config::load_settings(&live_paths.config_path));

        let unsafe_zip = dir.path().join("unsafe.zip");
        write_test_zip(&unsafe_zip, &[("../escape.txt", b"nope")]);
        assert!(import_archive(&mut live_conn, &live_paths, &settings_state, &unsafe_zip).is_err());
        assert!(!dir.path().join("escape.txt").exists());

        let unexpected_zip = dir.path().join("unexpected.zip");
        write_test_zip(&unexpected_zip, &[("unexpected.txt", b"nope")]);
        assert!(
            import_archive(
                &mut live_conn,
                &live_paths,
                &settings_state,
                &unexpected_zip
            )
            .is_err()
        );

        let corrupt_zip = dir.path().join("corrupt.zip");
        write_test_zip(&corrupt_zip, &[("writer.db", b"not a database")]);
        assert!(
            import_archive(&mut live_conn, &live_paths, &settings_state, &corrupt_zip).is_err()
        );

        let title: String = live_conn
            .query_row("SELECT title FROM stories WHERE id=1", [], |row| row.get(0))
            .unwrap();
        assert_eq!(title, "Existing");
        assert!(live_paths.media_dir.join("old.png").exists());
        assert_eq!(
            config::load_settings(&live_paths.config_path).openrouter_api_key,
            "existing-key"
        );
    }
}
