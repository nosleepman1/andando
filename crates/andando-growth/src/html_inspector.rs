//! Deterministic HTML SEO, mobile viewport, and legacy stack analyzer for website redesign scoring.

use crate::models::WebsiteTechnicalSignals;

/// Inspects raw HTML markup and HTTP telemetry to build [`WebsiteTechnicalSignals`].
///
/// # Example
///
/// ```rust
/// use andando_growth::{analyze_html_signals, score_redesign_opportunity};
///
/// let legacy_html = "<html><body><table><tr><td>Welcome</td></tr></table></body></html>";
/// let signals = analyze_html_signals("http://old-shop.example.com", 200, 2600, legacy_html);
/// let (score, findings) = score_redesign_opportunity(&signals);
/// assert!(score >= 70);
/// assert!(!findings.is_empty());
/// ```
#[must_use]
pub fn analyze_html_signals(
    url: &str,
    http_status: u16,
    response_time_ms: u64,
    html: &str,
) -> WebsiteTechnicalSignals {
    let lower = html.to_lowercase();
    let uses_https = url.trim_start().to_lowercase().starts_with("https://");
    let has_mobile_viewport =
        lower.contains("name=\"viewport\"") || lower.contains("name='viewport'");
    let title = extract_tag_text(html, &lower, "title");
    let has_meta_description =
        lower.contains("name=\"description\"") || lower.contains("name='description'");
    let has_h1 = lower.contains("<h1");
    let has_open_graph = lower.contains("property=\"og:") || lower.contains("property='og:");

    let mut legacy_markers = Vec::new();
    if !lower.contains("<!doctype html") {
        legacy_markers.push("Missing modern HTML5 <!DOCTYPE html>".to_string());
    }
    if lower.matches("<table").count() >= 2 && !lower.contains("<main") {
        legacy_markers.push("Table-based layout without semantic <main> landmark".to_string());
    }
    if lower.contains("jquery-1.") || lower.contains("jquery/1.") {
        legacy_markers.push("Outdated jQuery 1.x dependency detected".to_string());
    }
    if lower.contains("wp-content") && lower.contains("ver=4.") {
        legacy_markers.push("Legacy WordPress 4.x asset signature detected".to_string());
    }
    if lower.contains("<font ") || lower.contains("<center>") || lower.contains("<marquee") {
        legacy_markers.push("Deprecated HTML4 presentation tags (<font>/<center>)".to_string());
    }

    WebsiteTechnicalSignals {
        url: url.to_string(),
        uses_https,
        http_status,
        response_time_ms,
        has_mobile_viewport,
        title,
        has_meta_description,
        has_h1,
        has_open_graph,
        legacy_markers,
    }
}

/// Computes a bounded `0..=100` redesign opportunity score and actionable business findings.
#[must_use]
pub fn score_redesign_opportunity(signals: &WebsiteTechnicalSignals) -> (u8, Vec<String>) {
    let mut score: u16 = 0;
    let mut findings = Vec::new();

    if !signals.uses_https {
        score += 25;
        findings.push(
            "Site served over insecure HTTP (browser 'Not Secure' warning hurts trust)".into(),
        );
    }
    if signals.http_status >= 400 {
        score += 25;
        findings.push(format!(
            "HTTP error status {} returned on landing page",
            signals.http_status
        ));
    }
    if signals.response_time_ms > 2_000 {
        score += 20;
        findings.push(format!(
            "Slow initial response ({} ms > 2000 ms mobile threshold)",
            signals.response_time_ms
        ));
    } else if signals.response_time_ms > 1_000 {
        score += 10;
        findings.push(format!(
            "Moderate response latency ({} ms; target < 500 ms)",
            signals.response_time_ms
        ));
    }
    if !signals.has_mobile_viewport {
        score += 25;
        findings.push("Missing mobile responsive viewport tag (broken smartphone layout)".into());
    }
    if signals
        .title
        .as_deref()
        .map(str::trim)
        .unwrap_or("")
        .is_empty()
    {
        score += 10;
        findings.push("Missing <title> tag crippling Google search visibility".into());
    }
    if !signals.has_meta_description {
        score += 10;
        findings.push("Missing SEO <meta name=\"description\"> snippet".into());
    }
    if !signals.has_h1 {
        score += 8;
        findings.push("Missing primary <h1> heading hierarchy".into());
    }
    if !signals.has_open_graph {
        score += 7;
        findings.push("Missing OpenGraph preview tags for LinkedIn/WhatsApp link sharing".into());
    }
    for marker in &signals.legacy_markers {
        score += 8;
        findings.push(marker.clone());
    }

    let capped = score.min(100) as u8;
    (capped, findings)
}

fn extract_tag_text(original: &str, lower: &str, tag: &str) -> Option<String> {
    let open_pat = format!("<{tag}");
    let close_pat = format!("</{tag}>");
    let start_tag = lower.find(&open_pat)?;
    let gt_offset = lower[start_tag..].find('>')?;
    let content_start = start_tag + gt_offset + 1;
    let close_offset = lower[content_start..].find(&close_pat)?;
    let raw = &original[content_start..content_start + close_offset];
    let collapsed = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        None
    } else {
        Some(collapsed)
    }
}
