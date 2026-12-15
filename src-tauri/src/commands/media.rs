use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use image::RgbImage;
use rusqlite::{Connection, OptionalExtension, params};
use tauri::State;
use tauri::ipc::{InvokeBody, Request};

use crate::commands::require_active_story;
use crate::db;
use crate::media;
use crate::models::{Media, UploadResponse};
use crate::state::AppState;
use crate::store::scenes::load_scene;

const MAX_UPLOAD_BYTES: u64 = 10 * 1024 * 1024;
const MAX_JPEG_BYTES: u64 = 20 * 1024 * 1024;
/// Pasted images (especially HEIC/TIFF from the macOS pasteboard) can be much
/// larger than the final stored image because they are converted first.
const MAX_SOURCE_IMAGE_BYTES: u64 = 64 * 1024 * 1024;

fn too_large(limit: u64) -> String {
    format!("Image is too large (maximum {} MB)", limit / (1024 * 1024))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Conversion {
    None,
    Tiff,
    Heif,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ImageFormat {
    ext: &'static str,
    content_type: &'static str,
    conversion: Conversion,
}

const PNG: ImageFormat = ImageFormat {
    ext: "png",
    content_type: "image/png",
    conversion: Conversion::None,
};
const JPEG: ImageFormat = ImageFormat {
    ext: "jpg",
    content_type: "image/jpeg",
    conversion: Conversion::None,
};
const GIF: ImageFormat = ImageFormat {
    ext: "gif",
    content_type: "image/gif",
    conversion: Conversion::None,
};
const WEBP: ImageFormat = ImageFormat {
    ext: "webp",
    content_type: "image/webp",
    conversion: Conversion::None,
};
const BMP: ImageFormat = ImageFormat {
    ext: "bmp",
    content_type: "image/bmp",
    conversion: Conversion::None,
};
const AVIF: ImageFormat = ImageFormat {
    ext: "avif",
    content_type: "image/avif",
    conversion: Conversion::None,
};
const SVG: ImageFormat = ImageFormat {
    ext: "svg",
    content_type: "image/svg+xml",
    conversion: Conversion::None,
};
const TIFF: ImageFormat = ImageFormat {
    ext: "tiff",
    content_type: "image/tiff",
    conversion: Conversion::Tiff,
};
const HEIF: ImageFormat = ImageFormat {
    ext: "heic",
    content_type: "image/heic",
    conversion: Conversion::Heif,
};

fn iso_brand(bytes: &[u8]) -> Option<&[u8]> {
    if bytes.len() >= 12 && &bytes[4..8] == b"ftyp" {
        Some(&bytes[8..12])
    } else {
        None
    }
}

fn looks_like_svg(bytes: &[u8], hint: &str) -> bool {
    if hint.contains("svg") {
        return true;
    }
    let Ok(text) = std::str::from_utf8(bytes) else {
        return false;
    };
    let trimmed = text.trim_start();
    trimmed.starts_with("<svg") || (trimmed.starts_with("<?xml") && text.contains("<svg"))
}

/// Detects the image format from its bytes so clipboard files with an empty or
/// misleading MIME type are still handled correctly.
fn sniff_image(bytes: &[u8], hint: &str) -> Option<ImageFormat> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some(PNG);
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some(JPEG);
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Some(GIF);
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some(WEBP);
    }
    if bytes.starts_with(b"BM") {
        return Some(BMP);
    }
    if bytes.len() >= 4
        && ((bytes[0..4] == [b'I', b'I', 0x2A, 0x00]) || (bytes[0..4] == [b'M', b'M', 0x00, 0x2A]))
    {
        return Some(TIFF);
    }
    if let Some(brand) = iso_brand(bytes) {
        if brand == b"avif" || brand == b"avis" {
            return Some(AVIF);
        }
        if matches!(
            brand,
            b"heic" | b"heix" | b"hevc" | b"hevx" | b"heim" | b"heis" | b"hevm" | b"hevs" | b"heif"
        ) {
            return Some(HEIF);
        }
        if matches!(brand, b"mif1" | b"msf1" | b"miaf") {
            return if hint.contains("avif") {
                Some(AVIF)
            } else {
                Some(HEIF)
            };
        }
    }
    if looks_like_svg(bytes, hint) {
        return Some(SVG);
    }
    None
}

fn encode_jpeg(image: &RgbImage) -> Result<Vec<u8>, String> {
    let mut output = Vec::new();
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut output, 90);
    encoder
        .encode_image(image)
        .map_err(|_| "Could not convert image".to_string())?;
    Ok(output)
}

fn convert_tiff_to_jpeg(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let decoded = image::load_from_memory_with_format(bytes, image::ImageFormat::Tiff)
        .map_err(|_| "Could not convert image".to_string())?;
    encode_jpeg(&decoded.to_rgb8())
}

fn convert_heif_to_jpeg(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let options = heifer::Options::new().with_max_pixels(50_000_000);
    let decoded = heifer::decode_srgb_rgba8(bytes, &options)
        .map_err(|_| "Could not convert image".to_string())?;
    let (width, height) = (decoded.width, decoded.height);
    let rgb = RgbImage::from_raw(width, height, decoded.into_rgb8())
        .ok_or_else(|| "Could not convert image".to_string())?;
    encode_jpeg(&rgb)
}

fn prepare_image(bytes: &[u8], format: ImageFormat) -> Result<(Vec<u8>, ImageFormat), String> {
    match format.conversion {
        Conversion::None => {
            let limit = if format == JPEG {
                MAX_JPEG_BYTES
            } else {
                MAX_UPLOAD_BYTES
            };
            if bytes.len() as u64 > limit {
                return Err(too_large(limit));
            }
            Ok((bytes.to_vec(), format))
        }
        Conversion::Tiff | Conversion::Heif => {
            let converted = if format.conversion == Conversion::Tiff {
                convert_tiff_to_jpeg(bytes)?
            } else {
                convert_heif_to_jpeg(bytes)?
            };
            if converted.len() as u64 > MAX_JPEG_BYTES {
                return Err(too_large(MAX_JPEG_BYTES));
            }
            Ok((converted, JPEG))
        }
    }
}

fn store_scene_image(
    state: &AppState,
    story_id: i64,
    scene_id: i64,
    bytes: &[u8],
    format: ImageFormat,
) -> Result<UploadResponse, String> {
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
    let filename = format!("{stamp}-{scene_id}.{}", format.ext);
    let destination = media::media_path(&state.paths.media_dir, &filename);
    fs::write(&destination, bytes).map_err(|_| "Could not store image".to_string())?;
    let inserted = conn.execute(
        "INSERT INTO media (scene_id, filename, content_type, created_at) VALUES (?1, ?2, ?3, ?4)",
        params![scene_id, filename, format.content_type, db::now()],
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

fn header_i64(request: &Request<'_>, name: &str) -> Result<i64, String> {
    request
        .headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<i64>().ok())
        .ok_or_else(|| "not found".to_string())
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
    if metadata.len() > MAX_SOURCE_IMAGE_BYTES {
        return Err(too_large(MAX_SOURCE_IMAGE_BYTES));
    }
    let bytes = fs::read(source).map_err(|_| "Could not read image".to_string())?;
    let hint = source
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let format =
        sniff_image(&bytes, &hint).ok_or_else(|| "Only image uploads are supported".to_string())?;
    let (prepared, format) = prepare_image(&bytes, format)?;
    store_scene_image(&state, story_id, scene_id, &prepared, format)
}

#[tauri::command]
pub fn upload_scene_image_data(
    state: State<'_, AppState>,
    request: Request<'_>,
) -> Result<UploadResponse, String> {
    let story_id = header_i64(&request, "x-story-id")?;
    let scene_id = header_i64(&request, "x-scene-id")?;
    let hint = request
        .headers()
        .get("x-content-type")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let InvokeBody::Raw(bytes) = request.body() else {
        return Err("Image is required".into());
    };
    if bytes.is_empty() {
        return Err("Image is required".into());
    }
    if bytes.len() as u64 > MAX_SOURCE_IMAGE_BYTES {
        return Err(too_large(MAX_SOURCE_IMAGE_BYTES));
    }
    let format =
        sniff_image(bytes, &hint).ok_or_else(|| "Only image uploads are supported".to_string())?;
    let (prepared, format) = prepare_image(bytes, format)?;
    store_scene_image(&state, story_id, scene_id, &prepared, format)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sniffs_supported_image_headers() {
        assert_eq!(sniff_image(b"\x89PNG\r\n\x1a\nrest", ""), Some(PNG));
        assert_eq!(sniff_image(&[0xFF, 0xD8, 0xFF, 0xE0], ""), Some(JPEG));
        assert_eq!(sniff_image(b"GIF89a...", ""), Some(GIF));
        assert_eq!(sniff_image(b"RIFF\0\0\0\0WEBPVP8 ", ""), Some(WEBP));
        assert_eq!(sniff_image(b"BM\0\0", ""), Some(BMP));
        assert_eq!(sniff_image(b"II*\0\0\0", ""), Some(TIFF));
        assert_eq!(sniff_image(b"MM\0*\0\0", ""), Some(TIFF));
        assert_eq!(sniff_image(b"\0\0\0\x18ftypheicrest", ""), Some(HEIF));
        assert_eq!(sniff_image(b"\0\0\0\x18ftypavifrest", ""), Some(AVIF));
        assert_eq!(sniff_image(b"<svg></svg>", ""), Some(SVG));
    }

    #[test]
    fn rejects_non_images() {
        assert_eq!(sniff_image(b"hello world", "text/plain"), None);
        assert_eq!(sniff_image(&[], ""), None);
    }

    #[test]
    fn rejects_oversized_direct_images() {
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        png.resize((MAX_UPLOAD_BYTES + 1) as usize, 0);
        assert_eq!(sniff_image(&png, ""), Some(PNG));
        assert_eq!(
            prepare_image(&png, PNG).unwrap_err(),
            "Image is too large (maximum 10 MB)"
        );
    }

    #[test]
    fn allows_jpegs_up_to_20_mib() {
        let mut jpeg = vec![0xFF, 0xD8, 0xFF];
        jpeg.resize(15 * 1024 * 1024, 0);
        assert_eq!(sniff_image(&jpeg, ""), Some(JPEG));
        let (prepared, format) = prepare_image(&jpeg, JPEG).unwrap();
        assert_eq!(format, JPEG);
        assert_eq!(prepared.len(), jpeg.len());
        jpeg.resize((MAX_JPEG_BYTES + 1) as usize, 0);
        assert_eq!(
            prepare_image(&jpeg, JPEG).unwrap_err(),
            "Image is too large (maximum 20 MB)"
        );
    }

    #[test]
    fn converts_tiff_to_jpeg() {
        use image::ImageEncoder;

        let source = RgbImage::from_pixel(2, 2, image::Rgb([200, 100, 50]));
        let mut tiff = Vec::new();
        let encoder = image::codecs::tiff::TiffEncoder::new(std::io::Cursor::new(&mut tiff));
        encoder
            .write_image(source.as_raw(), 2, 2, image::ExtendedColorType::Rgb8)
            .unwrap();
        assert_eq!(sniff_image(&tiff, ""), Some(TIFF));
        let (converted, format) = prepare_image(&tiff, TIFF).unwrap();
        assert_eq!(format, JPEG);
        assert!(converted.starts_with(&[0xFF, 0xD8, 0xFF]));
        let decoded =
            image::load_from_memory_with_format(&converted, image::ImageFormat::Jpeg).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (2, 2));
    }
}
