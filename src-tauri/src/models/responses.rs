use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct CreateStoryResponse {
    pub id: i64,
    pub scene_id: i64,
}

#[derive(Debug, Serialize)]
pub struct SaveSceneResponse {
    pub version: i64,
    pub updated_at: String,
    pub word_count: i64,
}

#[derive(Debug, Serialize)]
pub struct CreateSceneResponse {
    pub id: i64,
}

#[derive(Debug, Serialize)]
pub struct TrashSceneResponse {
    pub replacement_id: i64,
}

#[derive(Debug, Serialize)]
pub struct UploadResponse {
    pub id: i64,
    pub url: String,
}

#[derive(Debug, Serialize)]
pub struct RestoreSnapshotResponse {
    pub ok: bool,
    pub scene_id: i64,
}

#[derive(Debug, Serialize)]
pub struct StartRunResponse {
    pub run_id: String,
}

#[derive(Debug, Serialize)]
pub struct ExportDataResponse {
    pub path: String,
    pub bytes: u64,
}
