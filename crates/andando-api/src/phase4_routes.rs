//! Phase 4 HTTP handlers for the Hybrid BM25 + Vector Second Brain (`andando-memory`)
//! and live local repository context inspection.

use std::path::Path;

use axum::extract::{Path as AxumPath, Query, State};
use axum::Json;
use serde::{Deserialize, Serialize};

use andando_core::{MemoryCategory, MemoryEntry, MemorySearchHit};

use crate::envelope::{ApiEnvelope, ApiResult};
use crate::state::SharedState;

/// Request payload for `POST /api/v1/memory`.
#[derive(Debug, Deserialize)]
pub struct CreateMemoryDto {
    /// Semantic Second Brain category (`profile_cv`, `brand_voice`, `architecture_decision`, etc.).
    pub category: MemoryCategory,
    /// Concise memory title.
    pub title: String,
    /// Detailed knowledge content indexed for BM25 + vector retrieval.
    pub content: String,
    /// Optional metadata tags boosting lexical retrieval.
    #[serde(default)]
    pub tags: Vec<String>,
}

/// Query parameters for `GET /api/v1/memory/search?q=...&limit=...`.
#[derive(Debug, Deserialize)]
pub struct SearchMemoryQueryDto {
    /// Natural-language or keyword search query.
    #[serde(default)]
    pub q: String,
    /// Maximum number of ranked hits to return (defaults to `10`).
    #[serde(default = "default_search_limit")]
    pub limit: usize,
}

const fn default_search_limit() -> usize {
    10
}

/// Request payload for `POST /api/v1/memory/ingest`.
#[derive(Debug, Deserialize)]
pub struct IngestDirectoryDto {
    /// Local directory containing `.md` or `.txt` files to chunk and index.
    pub directory_path: String,
}

/// Response payload for `POST /api/v1/memory/ingest`.
#[derive(Debug, Serialize)]
pub struct IngestDirectoryResponseDto {
    /// Total number of Markdown/text chunks indexed into SQLite.
    pub chunks_indexed: usize,
}

/// Response payload for `DELETE /api/v1/memory/:id`.
#[derive(Debug, Serialize)]
pub struct DeletedMemoryDto {
    /// `true` if a matching memory entry existed and was removed.
    pub deleted: bool,
}

/// Lists all stored Second Brain [`MemoryEntry`] records newest-first (`GET /api/v1/memory`).
pub async fn list_memories(State(state): State<SharedState>) -> ApiResult<Vec<MemoryEntry>> {
    Ok(ApiEnvelope::ok(state.memory.list()?))
}

/// Embeds and persists a new Second Brain [`MemoryEntry`] (`POST /api/v1/memory`).
pub async fn create_memory(
    State(state): State<SharedState>,
    Json(input): Json<CreateMemoryDto>,
) -> ApiResult<MemoryEntry> {
    let saved = state
        .memory
        .remember(input.category, input.title, input.content, input.tags)
        .await?;
    Ok(ApiEnvelope::ok(saved))
}

/// Deletes a Second Brain memory by identifier (`DELETE /api/v1/memory/:id`).
pub async fn delete_memory(
    State(state): State<SharedState>,
    AxumPath(id): AxumPath<String>,
) -> ApiResult<DeletedMemoryDto> {
    Ok(ApiEnvelope::ok(DeletedMemoryDto {
        deleted: state.memory.forget(&id)?,
    }))
}

/// Runs hybrid `0.65 * BM25 + 0.35 * cosine` semantic search (`GET /api/v1/memory/search`).
pub async fn search_memories(
    State(state): State<SharedState>,
    Query(query): Query<SearchMemoryQueryDto>,
) -> ApiResult<Vec<MemorySearchHit>> {
    let hits = state
        .memory
        .search(&query.q, query.limit.clamp(1, 50))
        .await?;
    Ok(ApiEnvelope::ok(hits))
}

/// Chunks and indexes `.md`/`.txt` files from a local folder (`POST /api/v1/memory/ingest`).
pub async fn ingest_directory(
    State(state): State<SharedState>,
    Json(input): Json<IngestDirectoryDto>,
) -> ApiResult<IngestDirectoryResponseDto> {
    let chunks_indexed = state
        .memory
        .ingest_directory(Path::new(input.directory_path.trim()))
        .await?;
    Ok(ApiEnvelope::ok(IngestDirectoryResponseDto {
        chunks_indexed,
    }))
}

/// Inspects an existing local workspace directory so the LLM sees the real project layout and manifest.
#[must_use]
pub fn inspect_existing_workspace_context(dir: &Path) -> Option<String> {
    if !dir.is_dir() {
        return None;
    }

    let read_dir = std::fs::read_dir(dir).ok()?;
    let mut entries = Vec::new();
    for item in read_dir.flatten() {
        let name = item.file_name().to_string_lossy().to_string();
        if matches!(
            name.as_str(),
            ".git" | "node_modules" | "target" | "dist" | ".next" | "vendor"
        ) {
            continue;
        }
        let kind = if item.path().is_dir() { "dir" } else { "file" };
        entries.push(format!("[{kind}] {name}"));
    }

    if entries.is_empty() {
        return None;
    }
    entries.sort();
    entries.truncate(25);

    let mut block = format!(
        "\n\n[LOCAL WORKSPACE REPOSITORY SNAPSHOT]\nTop-level entries: {}\n",
        entries.join(", ")
    );

    for manifest in ["Cargo.toml", "package.json", "composer.json", "pom.xml"] {
        let candidate = dir.join(manifest);
        if candidate.is_file() {
            if let Ok(raw) = std::fs::read_to_string(&candidate) {
                let snippet: String = raw.chars().take(1_200).collect();
                block.push_str(&format!(
                    "Manifest `{manifest}` excerpt:\n```\n{snippet}\n```\n"
                ));
                break;
            }
        }
    }

    Some(block)
}
