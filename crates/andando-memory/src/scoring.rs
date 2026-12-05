//! Hybrid BM25-style lexical relevance and L2-normalized vector similarity functions.

const HASH_DIMS: usize = 128;

/// Computes cosine similarity in `[-1.0, 1.0]` between two equal-length vectors (`0.0` if empty or mismatched).
///
/// # Example
///
/// ```rust
/// use andando_memory::cosine_similarity;
///
/// let sim = cosine_similarity(&[1.0, 0.0], &[1.0, 0.0]);
/// assert!((sim - 1.0).abs() < 1e-5);
/// ```
#[must_use]
pub fn cosine_similarity(a: &[f32], b: &[f32]) -> f32 {
    if a.is_empty() || a.len() != b.len() {
        return 0.0;
    }
    let mut dot = 0.0_f32;
    let mut norm_a = 0.0_f32;
    let mut norm_b = 0.0_f32;
    for (x, y) in a.iter().zip(b.iter()) {
        dot += x * y;
        norm_a += x * x;
        norm_b += y * y;
    }
    let denom = norm_a.sqrt() * norm_b.sqrt();
    if denom <= f32::EPSILON {
        0.0
    } else {
        (dot / denom).clamp(-1.0, 1.0)
    }
}

/// Computes a deterministic L2-normalized 128-dim signed feature-hashing vector over words & 3-grams.
///
/// Enables fast offline semantic similarity even when no external or Ollama embedding server is running.
#[must_use]
pub fn deterministic_hash_embedding(text: &str) -> Vec<f32> {
    let mut vec = vec![0.0_f32; HASH_DIMS];
    let lower = text.to_lowercase();

    for token in tokenize(&lower) {
        accumulate_token(&mut vec, &token, 1.5);
        let chars: Vec<char> = token.chars().collect();
        if chars.len() >= 3 {
            for win in chars.windows(3) {
                let trigram: String = win.iter().collect();
                accumulate_token(&mut vec, &trigram, 0.5);
            }
        }
    }

    let norm: f32 = vec.iter().map(|v| v * v).sum::<f32>().sqrt();
    if norm > f32::EPSILON {
        for v in &mut vec {
            *v /= norm;
        }
    }
    vec
}

/// Computes a normalized `[0.0, 1.0]` BM25-inspired lexical score boosting title and tag matches.
#[must_use]
pub fn compute_lexical_score(query: &str, title: &str, content: &str, tags: &[String]) -> f32 {
    let q_tokens = tokenize(&query.to_lowercase());
    if q_tokens.is_empty() {
        return 0.0;
    }

    let title_lower = title.to_lowercase();
    let content_lower = content.to_lowercase();
    let tags_lower: Vec<String> = tags.iter().map(|t| t.to_lowercase()).collect();

    let k1 = 1.2_f32;
    let b = 0.75_f32;
    let doc_len = (content_lower.split_whitespace().count() as f32).max(1.0);
    let avg_len = 80.0_f32;

    let mut matched_weight = 0.0_f32;
    for qt in &q_tokens {
        let tf_body = content_lower.matches(qt.as_str()).count() as f32;
        let bm25_tf = if tf_body > 0.0 {
            (tf_body * (k1 + 1.0)) / (tf_body + k1 * (1.0 - b + b * (doc_len / avg_len)))
        } else {
            0.0
        };
        let title_boost = if title_lower.contains(qt.as_str()) {
            1.4
        } else {
            0.0
        };
        let tag_boost = if tags_lower.iter().any(|t| t.contains(qt.as_str())) {
            1.1
        } else {
            0.0
        };
        matched_weight += (bm25_tf + title_boost + tag_boost).min(3.0);
    }

    let max_possible = (q_tokens.len() as f32) * 2.5;
    (matched_weight / max_possible).clamp(0.0, 1.0)
}

fn tokenize(lower: &str) -> Vec<String> {
    lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| s.len() >= 2)
        .map(ToString::to_string)
        .collect()
}

fn accumulate_token(vec: &mut [f32], token: &str, weight: f32) {
    let mut h: u64 = 14695981039346656037;
    for b in token.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(1099511628211);
    }
    let idx = (h as usize) % vec.len();
    let sign = if (h >> 32) & 1 == 0 { 1.0 } else { -1.0 };
    vec[idx] += sign * weight;
}
