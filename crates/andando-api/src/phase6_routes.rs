//! Phase 6 HTTP handlers for Persistent Chat Sessions, Second Brain RAG Archiving,
//! and Bidirectional Telegram ChatOps command execution.

use axum::extract::{Path, State};
use axum::Json;
use serde::{Deserialize, Serialize};

use andando_core::{
    ChatSession, ChatSessionRepositoryPort, ChatSessionSummary, CoreError, MemoryCategory,
    MemoryEntry,
};

use crate::envelope::{ApiEnvelope, ApiError, ApiResult};
use crate::routes::DeletedFlagDto;
use crate::state::SharedState;
use crate::telegram_bot::handle_telegram_command;

/// Lists all saved conversations newest-first (`GET /api/v1/chat/sessions`).
pub async fn list_chat_sessions(
    State(state): State<SharedState>,
) -> ApiResult<Vec<ChatSessionSummary>> {
    Ok(ApiEnvelope::ok(state.store.list_chat_sessions()?))
}

/// Fetches a full saved conversation by ID (`GET /api/v1/chat/sessions/:id`).
pub async fn get_chat_session(
    State(state): State<SharedState>,
    Path(id): Path<String>,
) -> ApiResult<ChatSession> {
    let session = state.store.get_chat_session(&id)?.ok_or_else(|| {
        ApiError(CoreError::NotFound(format!(
            "chat session '{id}' not found"
        )))
    })?;
    Ok(ApiEnvelope::ok(session))
}

/// Permanently deletes a saved conversation (`DELETE /api/v1/chat/sessions/:id`).
pub async fn delete_chat_session(
    State(state): State<SharedState>,
    Path(id): Path<String>,
) -> ApiResult<DeletedFlagDto> {
    Ok(ApiEnvelope::ok(DeletedFlagDto {
        deleted: state.store.delete_chat_session(&id)?,
    }))
}

/// Compacts a saved conversation transcript into Second Brain RAG memory (`POST /api/v1/chat/sessions/:id/archive-to-memory`).
pub async fn archive_session_to_memory(
    State(state): State<SharedState>,
    Path(id): Path<String>,
) -> ApiResult<MemoryEntry> {
    let session = state.store.get_chat_session(&id)?.ok_or_else(|| {
        ApiError(CoreError::NotFound(format!(
            "chat session '{id}' not found"
        )))
    })?;

    let transcript: String = session
        .messages
        .iter()
        .map(|m| format!("{}: {}", m.role.to_uppercase(), m.content.trim()))
        .collect::<Vec<_>>()
        .join("\n\n")
        .chars()
        .take(4_000)
        .collect();

    if transcript.trim().is_empty() {
        return Err(ApiError(CoreError::Validation(
            "cannot archive an empty chat session".into(),
        )));
    }

    let entry = state
        .memory
        .remember(
            MemoryCategory::GeneralNote,
            format!("Chat Archive: {}", session.title),
            transcript,
            vec!["chat-archive".into(), session.agent_slug],
        )
        .await?;

    Ok(ApiEnvelope::ok(entry))
}

/// Request payload for `POST /api/v1/telegram/command`.
#[derive(Debug, Deserialize)]
pub struct TelegramCommandDto {
    /// Raw slash command or free-text prompt (e.g. `/status`, `/approvals`, `/ask ...`).
    pub command: String,
}

/// Response payload for `POST /api/v1/telegram/command`.
#[derive(Debug, Serialize)]
pub struct TelegramCommandReplyDto {
    /// Text response produced by Andando's ChatOps dispatcher.
    pub reply: String,
}

/// Dispatches a Telegram ChatOps command synchronously (`POST /api/v1/telegram/command`).
pub async fn execute_telegram_command(
    State(state): State<SharedState>,
    Json(input): Json<TelegramCommandDto>,
) -> ApiResult<TelegramCommandReplyDto> {
    let reply = handle_telegram_command(&state, &input.command).await;
    Ok(ApiEnvelope::ok(TelegramCommandReplyDto { reply }))
}
