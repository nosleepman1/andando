//! Sandboxed workspace file materializer, Markdown file extractor, and shell-free build runner.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use tokio::process::Command;

use andando_core::{CoreError, CoreResult};

use crate::models::{ArchitectureLayer, GeneratedArtifact, VerificationReport};
use crate::stack::FrameworkStack;

const MAX_OUTPUT_CHARS: usize = 4_000;

/// Extracts validated [`GeneratedArtifact`] files from fenced Markdown blocks tagged with a path.
///
/// Supported fence header conventions emitted by LLMs:
/// - ```` ```filepath:src/main.ts ````
/// - ```` ```yaml filepath:.github/workflows/deploy-aws.yml ````
/// - ```` ```ts title="src/app.module.ts" ````
///
/// Invalid or unsafe relative paths (such as `../`) are silently rejected via [`GeneratedArtifact::new`].
///
/// # Example
///
/// ```rust
/// use andando_coder::extract_markdown_file_artifacts;
///
/// let md = "Here is your workflow:\n```yaml filepath:.github/workflows/aws.yml\nname: AWS\n```\n";
/// let files = extract_markdown_file_artifacts(md);
/// assert_eq!(files.len(), 1);
/// assert_eq!(files[0].relative_path, ".github/workflows/aws.yml");
/// ```
#[must_use]
pub fn extract_markdown_file_artifacts(markdown: &str) -> Vec<GeneratedArtifact> {
    let mut artifacts = Vec::new();
    let mut lines = markdown.lines().peekable();

    while let Some(line) = lines.next() {
        let trimmed = line.trim();
        let Some(fence_header) = trimmed.strip_prefix("```") else {
            continue;
        };

        let header = fence_header.trim();
        let maybe_path_and_lang = parse_fence_file_header(header);

        let mut content_lines = Vec::new();
        for body_line in lines.by_ref() {
            if body_line.trim() == "```" {
                break;
            }
            content_lines.push(body_line);
        }

        if let Some((lang, rel_path)) = maybe_path_and_lang {
            let content = content_lines.join("\n");
            let inferred_layer = infer_layer_from_path(&rel_path);
            if let Ok(validated) = GeneratedArtifact::new(rel_path, inferred_layer, lang, content) {
                artifacts.push(validated);
            }
        }
    }

    artifacts
}

fn parse_fence_file_header(header: &str) -> Option<(String, String)> {
    if header.is_empty() {
        return None;
    }
    if let Some(rest) = header.strip_prefix("filepath:") {
        let path = rest.split_whitespace().next()?.trim_matches('"');
        let ext = path.rsplit('.').next().unwrap_or("text");
        return Some((ext.to_string(), path.to_string()));
    }

    let mut lang = "text".to_string();
    for (idx, token) in header.split_whitespace().enumerate() {
        if idx == 0 && !token.contains(':') && !token.contains('=') && !token.contains('/') {
            lang = token.to_string();
            continue;
        }
        if let Some(p) = token.strip_prefix("filepath:") {
            return Some((lang, p.trim_matches('"').trim_matches('\'').to_string()));
        }
        if let Some(p) = token.strip_prefix("title=") {
            return Some((lang, p.trim_matches('"').trim_matches('\'').to_string()));
        }
        if (token.contains('/') || token.starts_with('.')) && !token.starts_with("http") {
            return Some((lang, token.trim_matches('"').trim_matches('\'').to_string()));
        }
    }
    None
}

fn infer_layer_from_path(path: &str) -> ArchitectureLayer {
    let lower = path.to_lowercase();
    if lower.contains("test") || lower.contains("spec") {
        ArchitectureLayer::Tests
    } else if lower.contains("domain") || lower.contains("entities") {
        ArchitectureLayer::Domain
    } else if lower.contains("application") || lower.contains("usecase") || lower.contains("action")
    {
        ArchitectureLayer::Application
    } else {
        ArchitectureLayer::Infrastructure
    }
}

/// Executes curated framework verification suites inside a canonicalized local directory.
///
/// ## Security Guarantees
/// - **Zero Shell Interpolation**: Commands execute via `tokio::process::Command::new(program).args(args)`
///   using compile-time constants from [`FrameworkStack::verify_command`].
/// - **Path Containment**: [`WorkspaceVerifier::materialize_artifacts`] creates `workspace_dir` if
///   needed and verifies that every [`GeneratedArtifact`] resolves strictly inside the canonical root.
/// - **Bounded Runtime**: Child processes are configured with `kill_on_drop(true)` and bounded by
///   an explicit timeout.
pub struct WorkspaceVerifier {
    timeout: Duration,
}

impl Default for WorkspaceVerifier {
    fn default() -> Self {
        Self::new(Duration::from_secs(120))
    }
}

impl WorkspaceVerifier {
    /// Creates a [`WorkspaceVerifier`] with a custom maximum execution duration.
    #[must_use]
    pub const fn new(timeout: Duration) -> Self {
        Self { timeout }
    }

    /// Creates `workspace_dir` if absent and safely writes validated [`GeneratedArtifact`] files.
    ///
    /// # Errors
    /// Returns [`CoreError`] if directory creation fails or if any resolved path escapes the
    /// canonical workspace boundary.
    pub fn materialize_artifacts(
        &self,
        workspace_dir: impl AsRef<Path>,
        artifacts: &[GeneratedArtifact],
    ) -> CoreResult<Vec<PathBuf>> {
        let dir_ref = workspace_dir.as_ref();
        std::fs::create_dir_all(dir_ref).map_err(|e| {
            CoreError::StorageFailure(format!(
                "failed creating output directory '{}': {e}",
                dir_ref.display()
            ))
        })?;
        let canonical_root = workspace_root_canonical(dir_ref)?;
        let mut written = Vec::with_capacity(artifacts.len());

        for artifact in artifacts {
            let validated = GeneratedArtifact::new(
                &artifact.relative_path,
                artifact.layer,
                &artifact.language,
                &artifact.content,
            )?;
            let target = canonical_root.join(&validated.relative_path);
            if !target.starts_with(&canonical_root) {
                return Err(CoreError::Forbidden(format!(
                    "artifact path '{}' escaped workspace boundary",
                    validated.relative_path
                )));
            }
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent).map_err(|e| {
                    CoreError::StorageFailure(format!("failed creating parent dir {parent:?}: {e}"))
                })?;
            }
            std::fs::write(&target, &validated.content).map_err(|e| {
                CoreError::StorageFailure(format!("failed writing artifact {target:?}: {e}"))
            })?;
            written.push(target);
        }

        Ok(written)
    }

    /// Runs the stack's canonical test/build command inside `workspace_dir`.
    pub async fn verify_stack(
        &self,
        workspace_dir: impl AsRef<Path>,
        stack: FrameworkStack,
    ) -> CoreResult<VerificationReport> {
        let canonical_root = workspace_root_canonical(workspace_dir.as_ref())?;
        let (program, args) = stack.verify_command();
        let started = Instant::now();

        let mut cmd = Command::new(program);
        cmd.args(args)
            .current_dir(&canonical_root)
            .kill_on_drop(true);

        let output = tokio::time::timeout(self.timeout, cmd.output())
            .await
            .map_err(|_| {
                CoreError::StorageFailure(format!(
                    "verification timed out after {}s running `{program}`",
                    self.timeout.as_secs()
                ))
            })?
            .map_err(|e| {
                CoreError::StorageFailure(format!(
                    "failed spawning `{program}` (ensure toolchain is installed): {e}"
                ))
            })?;

        let exit_code = output.status.code().unwrap_or(-1);
        let stdout_full = String::from_utf8_lossy(&output.stdout);
        let stderr_full = String::from_utf8_lossy(&output.stderr);

        Ok(VerificationReport {
            executed_program: program.to_string(),
            args: args.iter().map(|s| (*s).to_string()).collect(),
            exit_code,
            passed: output.status.success(),
            stdout_tail: tail_chars(&stdout_full, MAX_OUTPUT_CHARS),
            stderr_tail: tail_chars(&stderr_full, MAX_OUTPUT_CHARS),
            duration_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(0),
        })
    }
}

fn workspace_root_canonical(path: &Path) -> CoreResult<PathBuf> {
    if !path.is_dir() {
        return Err(CoreError::Validation(format!(
            "target workspace directory does not exist: '{}'",
            path.display()
        )));
    }
    path.canonicalize().map_err(|e| {
        CoreError::Validation(format!(
            "failed to canonicalize workspace directory '{}': {e}",
            path.display()
        ))
    })
}

fn tail_chars(input: &str, max_chars: usize) -> String {
    let total = input.chars().count();
    if total <= max_chars {
        return input.to_string();
    }
    input.chars().skip(total - max_chars).collect()
}
