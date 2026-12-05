import React, { useState } from "react";
import type { MemoryCategory, MemoryEntry, MemorySearchHit } from "../types";

interface MemoryKnowledgeViewProps {
  readonly memories: readonly MemoryEntry[];
  readonly onCreateMemory: (input: {
    category: MemoryCategory;
    title: string;
    content: string;
    tags: string[];
  }) => Promise<MemoryEntry>;
  readonly onDeleteMemory: (id: string) => Promise<void>;
  readonly onSearchMemory: (query: string) => Promise<readonly MemorySearchHit[]>;
  readonly onIngestFolder: (dirPath: string) => Promise<{ readonly chunks_indexed: number }>;
}

const CATEGORIES: ReadonlyArray<{
  readonly value: MemoryCategory;
  readonly label: string;
}> = [
  { value: "profile_cv", label: "Profile / CV & Stack Rates" },
  { value: "brand_voice", label: "Editorial Brand Voice" },
  { value: "architecture_decision", label: "Architecture Decision (ADR)" },
  { value: "prospect_ledger", label: "Prospect / Client Ledger" },
  { value: "general_note", label: "General Note" },
];

export function MemoryKnowledgeView({
  memories,
  onCreateMemory,
  onDeleteMemory,
  onSearchMemory,
  onIngestFolder,
}: MemoryKnowledgeViewProps): React.ReactElement {
  const [category, setCategory] = useState<MemoryCategory>("profile_cv");
  const [title, setTitle] = useState<string>("");
  const [content, setContent] = useState<string>("");
  const [tagsText, setTagsText] = useState<string>("laravel, nestjs, rust");

  const [query, setQuery] = useState<string>("");
  const [hits, setHits] = useState<readonly MemorySearchHit[] | null>(null);

  const [folderPath, setFolderPath] = useState<string>("./docs");
  const [ingestNotice, setIngestNotice] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const handleSave = async (e: React.FormEvent): Promise<void> => {
    e.preventDefault();
    if (!title.trim() || !content.trim()) return;
    setError(null);
    try {
      const tags = tagsText
        .split(",")
        .map((t) => t.trim())
        .filter(Boolean);
      await onCreateMemory({
        category,
        title: title.trim(),
        content: content.trim(),
        tags,
      });
      setTitle("");
      setContent("");
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed saving memory");
    }
  };

  const handleSearch = async (e: React.FormEvent): Promise<void> => {
    e.preventDefault();
    if (!query.trim()) {
      setHits(null);
      return;
    }
    setError(null);
    try {
      setHits(await onSearchMemory(query.trim()));
    } catch (err) {
      setError(err instanceof Error ? err.message : "Memory search failed");
    }
  };

  const handleIngest = async (e: React.FormEvent): Promise<void> => {
    e.preventDefault();
    if (!folderPath.trim()) return;
    setError(null);
    try {
      const res = await onIngestFolder(folderPath.trim());
      setIngestNotice(`Indexed ${res.chunks_indexed} Markdown/text chunks into RAG memory.`);
    } catch (err) {
      setError(err instanceof Error ? err.message : "Folder ingestion failed");
    }
  };

  return (
    <div className="andando-grid-2">
      <section className="andando-card andando-stack">
        <h3>Second Brain Memory (Hybrid BM25 + Vector RAG)</h3>
        <p className="andando-subtle">
          Relevant memories are automatically injected into Agent Studio, Polyglot
          Coder, Prospecting, and LinkedIn runs.
        </p>

        {error && (
          <div role="alert" className="andando-alert andando-alert-red">
            {error}
          </div>
        )}

        <form className="andando-stack" onSubmit={handleSave}>
          <label className="andando-field">
            <span>Memory Category</span>
            <select
              value={category}
              onChange={(e) => setCategory(e.target.value as MemoryCategory)}
            >
              {CATEGORIES.map((c) => (
                <option key={c.value} value={c.value}>
                  {c.label}
                </option>
              ))}
            </select>
          </label>

          <label className="andando-field">
            <span>Title</span>
            <input
              placeholder="e.g. Senior Polyglot Architect Bio & Daily Rate"
              value={title}
              onChange={(e) => setTitle(e.target.value)}
              required
            />
          </label>

          <label className="andando-field">
            <span>Knowledge Content</span>
            <textarea
              rows={4}
              placeholder="Store CV highlights, preferred Clean Architecture patterns, editorial tone, or client notes..."
              value={content}
              onChange={(e) => setContent(e.target.value)}
              required
            />
          </label>

          <label className="andando-field">
            <span>Tags (comma-separated)</span>
            <input value={tagsText} onChange={(e) => setTagsText(e.target.value)} />
          </label>

          <button type="submit" className="andando-btn andando-btn-primary">
            Embed &amp; Store in Second Brain
          </button>
        </form>

        <form className="andando-stack" onSubmit={handleIngest}>
          <h4>Ingest Local Documentation Folder (.md / .txt)</h4>
          <div className="andando-grid-2">
            <input
              value={folderPath}
              onChange={(e) => setFolderPath(e.target.value)}
              placeholder="./docs or path to notes folder"
            />
            <button type="submit" className="andando-btn">
              Index Folder into RAG
            </button>
          </div>
          {ingestNotice && <div className="andando-subtle">{ingestNotice}</div>}
        </form>
      </section>

      <section className="andando-card andando-stack">
        <h3>Semantic &amp; Lexical RAG Search ({memories.length} stored)</h3>

        <form className="andando-row-gap" onSubmit={handleSearch}>
          <input
            style={{ flex: 1 }}
            placeholder="Search memories (e.g. NestJS AWS rate, brand voice)..."
            value={query}
            onChange={(e) => setQuery(e.target.value)}
          />
          <button type="submit" className="andando-btn andando-btn-primary">
            Search
          </button>
          {hits !== null && (
            <button
              type="button"
              className="andando-btn"
              onClick={() => {
                setHits(null);
                setQuery("");
              }}
            >
              Reset
            </button>
          )}
        </form>

        <div className="andando-stack">
          {(hits
            ? hits.map((h) => ({ entry: h.entry, score: h.score }))
            : memories.slice(0, 12).map((entry) => ({ entry, score: null }))
          ).map(({ entry, score }) => (
            <article key={entry.id} className="andando-card andando-stack">
              <div className="andando-row-between">
                <div>
                  <strong>{entry.title}</strong>
                  <div className="andando-subtle">
                    <code>{entry.category}</code>
                    {entry.tags.length > 0 ? ` • ${entry.tags.join(", ")}` : ""}
                  </div>
                </div>
                <div className="andando-row-gap">
                  {score !== null && (
                    <span className="andando-badge andando-badge-green">
                      {Math.round(score * 100)}% match
                    </span>
                  )}
                  <button
                    type="button"
                    className="andando-btn andando-btn-sm andando-btn-danger"
                    onClick={() => void onDeleteMemory(entry.id)}
                  >
                    Forget
                  </button>
                </div>
              </div>
              <pre className="andando-output">{entry.content}</pre>
            </article>
          ))}
        </div>
      </section>
    </div>
  );
}
