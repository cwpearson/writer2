use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Component, Path};

use serde::{Deserialize, Serialize};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::config::Paths;
use crate::db;
use crate::models::Settings;

const ARCHIVE_FORMAT: &str = "writer2-backup";
const ARCHIVE_VERSION: u32 = 1;

#[derive(Debug, Serialize, Deserialize)]
struct Manifest {
    format: String,
    version: u32,
    created_at: String,
    app_version: String,
}

pub fn write_archive(partial_zip: &Path, db_backup: &Path, paths: &Paths) -> Result<(), String> {
    let manifest = Manifest {
        format: ARCHIVE_FORMAT.into(),
        version: ARCHIVE_VERSION,
        created_at: db::now(),
        app_version: crate::version::VERSION.into(),
    };
    let manifest_bytes = serde_json::to_vec_pretty(&manifest)
        .map_err(|err| format!("Could not create export: {err}"))?;

    let file =
        File::create(partial_zip).map_err(|err| format!("Could not create export: {err}"))?;
    let mut zip = ZipWriter::new(file);
    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);

    zip.start_file("manifest.json", deflated)
        .map_err(|err| format!("Could not add manifest: {err}"))?;
    zip.write_all(&manifest_bytes)
        .map_err(|err| format!("Could not add manifest: {err}"))?;
    add_file(&mut zip, "writer.db", db_backup, deflated)?;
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
    Ok(())
}

pub fn extract_archive(source: &Path, staging: &Path) -> Result<(), String> {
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

pub fn validate_manifest(staging: &Path) -> Result<(), String> {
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

pub fn read_import_config(staging: &Path) -> Result<Option<Settings>, String> {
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
