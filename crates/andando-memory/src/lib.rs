//! # `andando-memory` — Hybrid BM25 + Vector Semantic Second Brain (RAG)
//!
//! Provides persistent long-term memory and local document RAG indexing for Andando agents:
//! - Combines **BM25-style lexical relevance** with **L2-normalized vector cosine similarity**.
//! - Uses local Ollama embeddings (`/api/embeddings`) when online and seamlessly falls back to
//!   128-dimensional signed word/trigram feature hashing (`$0` offline operation).
//! - Automatically injects operator CV, brand voice, ADRs, and ingested documentation into
//!   `Agent Studio` and `Polyglot Coder` prompts.
//!
//! ## Example
//!
//! ```rust
//! use andando_memory::{cosine_similarity, deterministic_hash_embedding};
//!
//! let v1 = deterministic_hash_embedding("NestJS Clean Architecture microservices");
//! let v2 = deterministic_hash_embedding("Clean Architecture in NestJS TypeScript");
//! let v3 = deterministic_hash_embedding("Strawberry chocolate pastry recipe");
//! assert!(cosine_similarity(&v1, &v2) > cosine_similarity(&v1, &v3));
//! ```

pub mod engine;
pub mod ingestor;
pub mod scoring;

pub use engine::HybridMemoryEngine;
pub use ingestor::{chunk_markdown_document, collect_local_documents};
pub use scoring::{compute_lexical_score, cosine_similarity, deterministic_hash_embedding};

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use uuid::Uuid;

    use andando_core::MemoryCategory;
    use andando_db::SqliteStore;

    use super::*;

    #[tokio::test]
    async fn hybrid_memory_engine_remembers_searches_and_ingests_markdown_folders() {
        let store = Arc::new(
            SqliteStore::open_in_memory("memory_test_master_secret_32_bytes!!").expect("db"),
        );
        let engine = HybridMemoryEngine::new(
            store,
            "http://127.0.0.1:9", // offline Ollama -> exercises deterministic 128-d fallback!
            "nomic-embed-text",
        )
        .expect("engine");

        engine
            .remember(
                MemoryCategory::ProfileCv,
                "Operator Stack & Rate",
                "Senior Full-Stack Architect specializing in Laravel, NestJS, AdonisJS, Spring Boot, and Rust Axum.",
                vec!["cv".into(), "stack".into()],
            )
            .await
            .expect("remember cv");

        engine
            .remember(
                MemoryCategory::ProspectLedger,
                "Audited Clinique Dakar",
                "Already sent redesign pitch to clinique-dakar.example on 2026-12-01.",
                vec!["prospect".into()],
            )
            .await
            .expect("remember prospect");

        let hits = engine
            .search("Spring Boot Rust Architect", 3)
            .await
            .expect("search");
        assert!(!hits.is_empty());
        assert_eq!(hits[0].entry.title, "Operator Stack & Rate");

        let rag = engine
            .build_rag_context("clinique-dakar redesign", 2)
            .await
            .expect("rag")
            .expect("some context");
        assert!(rag.contains("Audited Clinique Dakar"));

        // Local directory ingestion test
        let temp_docs = std::env::temp_dir().join(format!("andando-rag-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&temp_docs).expect("temp dir");
        std::fs::write(
            temp_docs.join("adr-001.md"),
            "# ADR 001\n## Decision\nAlways use AES-256-GCM in SQLite.\n## Consequences\nZero plaintext keys.",
        )
        .expect("write doc");

        let chunks_count = engine.ingest_directory(&temp_docs).await.expect("ingest");
        assert!(chunks_count >= 2);

        let adr_hits = engine
            .search("AES-256-GCM SQLite", 2)
            .await
            .expect("search adr");
        assert!(!adr_hits.is_empty());

        let _ = std::fs::remove_dir_all(temp_docs);
    }
}
