import React, { useState } from "react";
import type {
  EngineeringRunReport,
  FrameworkStack,
  VerificationReport,
} from "../types";

interface CoderPipelineViewProps {
  readonly onRunPipeline: (input: {
    stack: FrameworkStack;
    feature_spec: string;
    output_dir?: string;
  }) => Promise<EngineeringRunReport>;
  readonly onVerifyWorkspace: (input: {
    workspace_dir: string;
    stack: FrameworkStack;
  }) => Promise<VerificationReport>;
}

const STACK_OPTIONS: ReadonlyArray<{
  readonly value: FrameworkStack;
  readonly label: string;
}> = [
  { value: "laravel", label: "Laravel 11/12 (Actions, DTOs, Pest)" },
  { value: "nest_js", label: "NestJS (Hexagonal Modules, Jest)" },
  { value: "adonis_js", label: "AdonisJS v6 (VineJS, IoC, Japa)" },
  { value: "spring_boot", label: "Spring Boot 3 (Java 21 Records, JUnit 5)" },
  { value: "rust_axum", label: "Rust Axum (Ports/Adapters, Cargo Test)" },
];

export function CoderPipelineView({
  onRunPipeline,
  onVerifyWorkspace,
}: CoderPipelineViewProps): React.ReactElement {
  const [stack, setStack] = useState<FrameworkStack>("nest_js");
  const [featureSpec, setFeatureSpec] = useState<string>("");
  const [outputDir, setOutputDir] = useState<string>("./generated-projects/nestjs-aws");
  const [running, setRunning] = useState<boolean>(false);
  const [report, setReport] = useState<EngineeringRunReport | null>(null);
  const [activeFileIdx, setActiveFileIdx] = useState<number>(0);

  const [workspaceDir, setWorkspaceDir] = useState<string>("");
  const [verifying, setVerifying] = useState<boolean>(false);
  const [verifyReport, setVerifyReport] = useState<VerificationReport | null>(null);
  const [error, setError] = useState<string | null>(null);

  const handleGenerate = async (e: React.FormEvent): Promise<void> => {
    e.preventDefault();
    if (!featureSpec.trim()) return;
    setRunning(true);
    setError(null);
    try {
      const res = await onRunPipeline({
        stack,
        feature_spec: featureSpec.trim(),
        output_dir: outputDir.trim() || undefined,
      });
      setReport(res);
      if (res.output_dir) {
        setWorkspaceDir(res.output_dir);
      }
      setActiveFileIdx(0);
    } catch (err) {
      setError(err instanceof Error ? err.message : "Pipeline execution failed");
    } finally {
      setRunning(false);
    }
  };

  const handleVerify = async (e: React.FormEvent): Promise<void> => {
    e.preventDefault();
    if (!workspaceDir.trim()) return;
    setVerifying(true);
    setError(null);
    try {
      const res = await onVerifyWorkspace({
        workspace_dir: workspaceDir.trim(),
        stack,
      });
      setVerifyReport(res);
    } catch (err) {
      setError(err instanceof Error ? err.message : "Verification failed");
    } finally {
      setVerifying(false);
    }
  };

  const selectedArtifact = report?.artifacts[activeFileIdx] ?? null;

  return (
    <div className="andando-stack">
      <form className="andando-card andando-stack" onSubmit={handleGenerate}>
        <div>
          <h3>3-Stage Clean Architecture Engineering Pipeline</h3>
          <p className="andando-subtle">
            Stage 1: Architect Blueprint (DeepSeek R1) → Stage 2: TDD Implementation
            (DeepSeek V3) → Stage 3: OWASP &amp; Clean Code Audit (with automatic
            self-healing).
          </p>
        </div>

        <div className="andando-grid-2">
          <label className="andando-field">
            <span>Target Framework Stack</span>
            <select
              value={stack}
              onChange={(e) => setStack(e.target.value as FrameworkStack)}
            >
              {STACK_OPTIONS.map((opt) => (
                <option key={opt.value} value={opt.value}>
                  {opt.label}
                </option>
              ))}
            </select>
          </label>

          <label className="andando-field">
            <span>Output Project Folder on Disk</span>
            <input
              value={outputDir}
              onChange={(e) => setOutputDir(e.target.value)}
              placeholder="e.g. ./generated-projects/nestjs-aws"
            />
          </label>
        </div>

        <label className="andando-field">
          <span>Feature &amp; Domain Specification</span>
          <textarea
            rows={4}
            placeholder="Ex: Multi-tenant invoice creation with immutable line items, idempotency key validation, repository interface, and integration tests..."
            value={featureSpec}
            onChange={(e) => setFeatureSpec(e.target.value)}
            required
          />
        </label>

        <div className="andando-row-between">
          <span className="andando-subtle">
            Path-traversal protected • Strict JSON Guardrail active
          </span>
          <button
            type="submit"
            disabled={running || !featureSpec.trim()}
            className="andando-btn andando-btn-primary"
          >
            {running ? "Running 3-Stage Pipeline..." : "Generate & Audit Clean Code"}
          </button>
        </div>
      </form>

      {error && (
        <div role="alert" className="andando-alert andando-alert-red">
          {error}
        </div>
      )}

      {report && (
        <section className="andando-card andando-stack">
          <div className="andando-row-between">
            <div>
              <strong>{report.blueprint.summary}</strong>
              <div className="andando-subtle">
                Bounded Context: <code>{report.blueprint.bounded_context}</code> •{" "}
                {report.total_tokens} tokens (${report.total_cost_usd.toFixed(5)})
              </div>
            </div>
            <div className="andando-row-gap">
              {report.self_healed && (
                <span className="andando-badge andando-badge-orange">
                  Auto-Remediated
                </span>
              )}
              <span
                className={`andando-badge ${
                  report.review.passed
                    ? "andando-badge-green"
                    : "andando-badge-red"
                }`}
              >
                Review Score: {report.review.score}/100
              </span>
            </div>
          </div>

          <div className="andando-chip-group">
            {report.artifacts.map((art, idx) => (
              <button
                key={art.relative_path}
                type="button"
                onClick={() => setActiveFileIdx(idx)}
                className={`andando-chip ${
                  idx === activeFileIdx ? "andando-chip-active" : ""
                }`}
              >
                [{art.layer}] {art.relative_path}
              </button>
            ))}
          </div>

          {report.written_files && report.written_files.length > 0 && (
            <div className="andando-files-created">
              <strong>
                ✓ {report.written_files.length} file(s) written on disk in{" "}
                <code>{report.output_dir}</code>
              </strong>
            </div>
          )}

          {selectedArtifact && (
            <pre className="andando-output">{selectedArtifact.content}</pre>
          )}
        </section>
      )}

      <form className="andando-card andando-stack" onSubmit={handleVerify}>
        <h4>Sandboxed Local Toolchain Verifier</h4>
        <div className="andando-grid-2">
          <input
            placeholder="Local repository path to verify (e.g. E:/projects/my-api)"
            value={workspaceDir}
            onChange={(e) => setWorkspaceDir(e.target.value)}
          />
          <button
            type="submit"
            disabled={verifying || !workspaceDir.trim()}
            className="andando-btn"
          >
            {verifying ? "Running Toolchain..." : "Run Native Stack Check"}
          </button>
        </div>

        {verifyReport && (
          <div className="andando-stack">
            <div className="andando-row-between">
              <code>
                {verifyReport.executed_program} {verifyReport.args.join(" ")}
              </code>
              <span
                className={`andando-badge ${
                  verifyReport.passed
                    ? "andando-badge-green"
                    : "andando-badge-red"
                }`}
              >
                Exit {verifyReport.exit_code} ({verifyReport.duration_ms} ms)
              </span>
            </div>
            <pre className="andando-output">
              {verifyReport.stdout_tail || verifyReport.stderr_tail || "Completed."}
            </pre>
          </div>
        )}
      </form>
    </div>
  );
}
