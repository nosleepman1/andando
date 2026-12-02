//! Sandboxed workspace file materializer and shell-free build/test command runner.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use tokio::process::Command;

use andando_core::{CoreError, CoreResult};

use crate::models::{GeneratedArtifact, VerificationReport};
use crate::stack::FrameworkStack;

const MAX_OUTPUT_CHARS: usize = 4_000;

/// Executes curated framework verification suites inside a canonicalized local directory.
///
/// ## Security Guarantees
/// - **Zero Shell Interpolation**: Commands execute via `tokio::process::Command::new(program).args(args)`
///   using compile-time constants from [`FrameworkStack::verify_command`].
/// - **Path Containment**: [`WorkspaceVerifier::materialize_artifacts`] verifies that every
///   validated [`GeneratedArtifact`] resolves strictly inside the canonical workspace root.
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

    /// Safely writes validated [`GeneratedArtifact`] files under `workspace_dir`.
    ///
    /// # Errors
    /// Returns [`CoreError::Validation`] if `workspace_dir` does not exist or if any resolved path
    /// escapes the canonical workspace directory.
    pub fn materialize_artifacts(
        &self,
        workspace_dir: impl AsRef<Path>,
        artifacts: &[GeneratedArtifact],
    ) -> CoreResult<Vec<PathBuf>> {
        let canonical_root = workspace_root_canonical(workspace_dir.as_ref())?;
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
    ///
    /// # Errors
    /// Returns [`CoreError::Validation`] if `workspace_dir` is invalid, or
    /// [`CoreError::StorageFailure`] if the toolchain binary is not installed or times out.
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
