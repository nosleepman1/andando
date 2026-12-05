//! Markdown section chunker and safe local directory document reader for RAG ingestion.

use std::path::Path;

use andando_core::{CoreError, CoreResult};

/// Splits a Markdown document along `## ` / `### ` headings into coherent `(chunk_title, body)` pairs.
///
/// # Example
///
/// ```rust
/// use andando_memory::chunk_markdown_document;
///
/// let doc = "# Guide\nIntro.\n## Architecture\nHexagonal ports.\n## Testing\n80%+ TDD.";
/// let chunks = chunk_markdown_document("Guide", doc, 800);
/// assert_eq!(chunks.len(), 3);
/// ```
#[must_use]
pub fn chunk_markdown_document(
    doc_title: &str,
    markdown: &str,
    max_chars: usize,
) -> Vec<(String, String)> {
    let cap = max_chars.max(120);
    let mut sections: Vec<(String, String)> = Vec::new();
    let mut current_heading = doc_title.to_string();
    let mut current_buf = String::new();

    for line in markdown.lines() {
        let trimmed = line.trim();
        let is_section = trimmed.starts_with("## ") || trimmed.starts_with("### ");
        if is_section && !current_buf.trim().is_empty() {
            sections.push((current_heading.clone(), current_buf.trim().to_string()));
            current_buf.clear();
            let clean_h = trimmed.trim_start_matches('#').trim();
            current_heading = format!("{doc_title} — {clean_h}");
        }
        if current_buf.len() + line.len() > cap && !current_buf.trim().is_empty() {
            sections.push((current_heading.clone(), current_buf.trim().to_string()));
            current_buf.clear();
        }
        current_buf.push_str(line);
        current_buf.push('\n');
    }

    if !current_buf.trim().is_empty() {
        sections.push((current_heading, current_buf.trim().to_string()));
    }
    sections
}

/// Reads top-level and nested `.md` / `.txt` files inside a canonicalized local directory.
pub fn collect_local_documents(dir: &Path) -> CoreResult<Vec<(String, String)>> {
    if !dir.is_dir() {
        return Err(CoreError::Validation(format!(
            "knowledge directory does not exist: '{}'",
            dir.display()
        )));
    }
    let canonical = dir.canonicalize().map_err(|e| {
        CoreError::Validation(format!("failed canonicalizing '{}': {e}", dir.display()))
    })?;

    let mut docs = Vec::new();
    visit_dir_bounded(&canonical, &canonical, 0, &mut docs)?;
    Ok(docs)
}

fn visit_dir_bounded(
    root: &Path,
    current: &Path,
    depth: u8,
    out: &mut Vec<(String, String)>,
) -> CoreResult<()> {
    if depth > 4 || out.len() >= 100 {
        return Ok(());
    }
    let entries = std::fs::read_dir(current)
        .map_err(|e| CoreError::StorageFailure(format!("failed reading {current:?}: {e}")))?;

    for entry in entries {
        let entry = entry.map_err(|e| CoreError::StorageFailure(format!("dir entry: {e}")))?;
        let path = entry.path();
        if !path.starts_with(root) {
            continue;
        }
        if let Some(name) = path.file_name().and_then(|s| s.to_str()) {
            if name.starts_with('.') || name == "node_modules" || name == "target" {
                continue;
            }
        }
        if path.is_dir() {
            visit_dir_bounded(root, &path, depth + 1, out)?;
        } else if matches!(
            path.extension().and_then(|e| e.to_str()),
            Some("md" | "txt")
        ) {
            if let Ok(raw) = std::fs::read_to_string(&path) {
                if !raw.trim().is_empty() {
                    let rel = path
                        .strip_prefix(root)
                        .unwrap_or(&path)
                        .display()
                        .to_string();
                    out.push((rel, raw));
                }
            }
        }
    }
    Ok(())
}
