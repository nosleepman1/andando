//! Hybrid BM25 + Vector Semantic Second Brain engine (`HybridMemoryEngine`).

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use chrono::Utc;
use reqwest::Client;
use serde_json::{json, Value};
use uuid::Uuid;

use andando_core::{
    CoreError, CoreResult, MemoryCategory, MemoryEntry, MemoryRepositoryPort, MemorySearchHit,
    RagContextProviderPort,
};

use crate::ingestor::{chunk_markdown_document, collect_local_documents};
use crate::scoring::{compute_lexical_score, cosine_similarity, deterministic_hash_embedding};

/// Persistent Second Brain combining BM25 lexical ranking with Ollama or deterministic embeddings.
pub struct HybridMemoryEngine {
    repo: Arc<dyn MemoryRepositoryPort>,
    ollama_base_url: String,
    embed_model: String,
    client: Client,
}

impl HybridMemoryEngine {
    /// Constructs a new [`HybridMemoryEngine`].
    pub fn new(
        repo: Arc<dyn MemoryRepositoryPort>,
        ollama_base_url: impl Into<String>,
        embed_model: impl Into<String>,
    ) -> CoreResult<Self> {
        let client = Client::builder()
            .timeout(Duration::from_millis(800))
            .build()
            .map_err(|e| CoreError::ProviderFailure {
                provider: "memory-embedder".into(),
                reason: e.to_string(),
            })?;

        Ok(Self {
            repo,
            ollama_base_url: ollama_base_url.into().trim_end_matches('/').to_string(),
            embed_model: embed_model.into(),
            client,
        })
    }

    /// Computes an embedding vector (trying local Ollama first, falling back to deterministic 128-d hash)
    /// and saves the new [`MemoryEntry`] in SQLite.
    pub async fn remember(
        &self,
        category: MemoryCategory,
        title: impl Into<String>,
        content: impl Into<String>,
        tags: Vec<String>,
    ) -> CoreResult<MemoryEntry> {
        let title = title.into().trim().to_string();
        let content = content.into().trim().to_string();
        if title.is_empty() || content.is_empty() {
            return Err(CoreError::Validation(
                "memory title and content cannot be empty".into(),
            ));
        }

        let combined = format!("{title}\n{content}");
        let embedding = self.embed_text(&combined).await;

        let entry = MemoryEntry {
            id: Uuid::new_v4().to_string(),
            category,
            title,
            content,
            tags,
            embedding,
            created_at: Utc::now(),
        };
        self.repo.save_memory(&entry)?;
        Ok(entry)
    }

    /// Lists all stored memories ordered newest-first.
    pub fn list(&self) -> CoreResult<Vec<MemoryEntry>> {
        self.repo.list_memories()
    }

    /// Deletes a memory entry by ID.
    pub fn forget(&self, id: &str) -> CoreResult<bool> {
        self.repo.delete_memory(id)
    }

    /// Executes hybrid search (`0.65 * BM25_lexical + 0.35 * vector_cosine`) over stored memories.
    pub async fn search(&self, query: &str, limit: usize) -> CoreResult<Vec<MemorySearchHit>> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Ok(Vec::new());
        }

        let all = self.repo.list_memories()?;
        if all.is_empty() {
            return Ok(Vec::new());
        }

        let query_vec = self.embed_text(trimmed).await;
        let mut hits: Vec<MemorySearchHit> = all
            .into_iter()
            .filter_map(|entry| {
                let lex = compute_lexical_score(trimmed, &entry.title, &entry.content, &entry.tags);
                let sem = cosine_similarity(&query_vec, &entry.embedding).max(0.0);
                let score = 0.65 * lex + 0.35 * sem;
                if score >= 0.08 {
                    Some(MemorySearchHit { entry, score })
                } else {
                    None
                }
            })
            .collect();

        hits.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        hits.truncate(limit.max(1));
        Ok(hits)
    }

    /// Formats the top relevant memories as a concise `[LONG-TERM MEMORY CONTEXT]` prompt block.
    pub async fn build_rag_context(&self, query: &str, limit: usize) -> CoreResult<Option<String>> {
        let hits = self.search(query, limit).await?;
        if hits.is_empty() {
            return Ok(None);
        }

        let mut block = String::from("\n\n[LONG-TERM SECOND BRAIN MEMORY]\n");
        for hit in hits {
            block.push_str(&format!(
                "- **{}** ({:?}, relevance {:.2}): {}\n",
                hit.entry.title, hit.entry.category, hit.score, hit.entry.content
            ));
        }
        Ok(Some(block))
    }

    /// Chunks and indexes `.md`/`.txt` documents from a local folder into persistent RAG storage.
    pub async fn ingest_directory(&self, dir: &Path) -> CoreResult<usize> {
        let docs = collect_local_documents(dir)?;
        let mut count = 0_usize;

        for (rel_path, raw_text) in docs {
            for (chunk_title, chunk_body) in chunk_markdown_document(&rel_path, &raw_text, 900) {
                self.remember(
                    MemoryCategory::DocumentChunk,
                    chunk_title,
                    chunk_body,
                    vec!["ingested".into(), rel_path.clone()],
                )
                .await?;
                count += 1;
            }
        }
        Ok(count)
    }

    async fn embed_text(&self, text: &str) -> Vec<f32> {
        if let Some(ollama_vec) = self.try_ollama_embedding(text).await {
            return ollama_vec;
        }
        deterministic_hash_embedding(text)
    }

    async fn try_ollama_embedding(&self, text: &str) -> Option<Vec<f32>> {
        let resp = self
            .client
            .post(format!("{}/api/embeddings", self.ollama_base_url))
            .json(&json!({
                "model": self.embed_model,
                "prompt": text
            }))
            .send()
            .await
            .ok()?;

        if !resp.status().is_success() {
            return None;
        }
        let val: Value = resp.json().await.ok()?;
        let arr = val["embedding"].as_array()?;
        if arr.is_empty() {
            return None;
        }
        let vec: Vec<f32> = arr
            .iter()
            .filter_map(|v| v.as_f64().map(|f| f as f32))
            .collect();
        if vec.is_empty() {
            None
        } else {
            Some(vec)
        }
    }
}

#[async_trait]
impl RagContextProviderPort for HybridMemoryEngine {
    async fn retrieve_context(&self, query: &str, limit: usize) -> CoreResult<Option<String>> {
        self.build_rag_context(query, limit).await
    }
}
