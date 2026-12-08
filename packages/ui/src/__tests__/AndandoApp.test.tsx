import "@testing-library/jest-dom/vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { AndandoApp } from "../AndandoApp";
import { QrMatrix } from "../components/QrMatrix";

describe("@andando/ui shared cockpit", () => {
  beforeEach(() => {
    vi.restoreAllMocks();
    globalThis.fetch = vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input);
      let data: unknown = [];
      if (url.endsWith("/api/v1/health")) {
        data = {
          app: "andando",
          version: "1.4.0",
          mode: "local",
          providers: [
            {
              provider: "deep_seek",
              configured: true,
              reachable: true,
              detail: "API key configured (R1 + V3 ready)",
            },
          ],
          usage: {
            today_cost_usd: 0.0125,
            daily_limit_usd: 2.5,
            total_requests_today: 4,
            total_tokens_today: 6400,
          },
          pending_approvals: 1,
          active_crons: 2,
        };
      }
      return new Response(
        JSON.stringify({
          success: true,
          data,
          error: null,
          meta: { timestamp: "2026-12-02T19:00:00Z" },
        }),
        { status: 200, headers: { "Content-Type": "application/json" } }
      );
    }) as typeof fetch;
  });

  it("renders Cockpit metrics, switches Local/VPS target, and navigates tabs", async () => {
    render(<AndandoApp />);

    await waitFor(() => {
      expect(screen.getByText("Andando Command Cockpit")).toBeInTheDocument();
      expect(screen.getByText("DeepSeek (R1 + V3)")).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole("button", { name: "24/7 VPS" }));
    expect(screen.getByLabelText("Remote VPS API URL")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Vault & QR" }));
    expect(
      screen.getByText("AES-256-GCM Encrypted Secret Vault")
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", {
        name: "Test Push Alerts (Telegram / Webhook / SMTP)",
      })
    ).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Crons" }));
    expect(
      screen.getByRole("button", { name: "Install 4 Autonomous Starter Crons" })
    ).toBeInTheDocument();
    expect(
      screen.getByText("Recent Cron Execution History")
    ).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Polyglot Coder" }));
    expect(
      screen.getByText("3-Stage Clean Architecture Engineering Pipeline")
    ).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "DevOps (VPS & GitHub)" }));
    expect(
      screen.getByText("Guarded VPS SSH Operator (Pure-Rust russh)")
    ).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Agent Studio" }));
    expect(screen.getByLabelText("Saved Conversations")).toBeInTheDocument();
    expect(screen.getByLabelText("Reply to Andando")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Growth & Leads" }));
    expect(
      screen.getByText("Client Website Redesign Scanner")
    ).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Content & LinkedIn" }));
    expect(
      screen.getByText(/Technical Blog Article & LinkedIn Studio/i)
    ).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Memory & RAG" }));
    expect(
      screen.getByText("Second Brain Memory (Hybrid BM25 + Vector RAG)")
    ).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "MCP Hub" }));
    expect(
      screen.getByText("Andando MCP Server (IDE Integration)")
    ).toBeInTheDocument();
    expect(
      screen.getByText("External MCP Servers & Tool Runner")
    ).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Workflows" }));
    expect(
      screen.getByText("Multi-Agent DAG Workflow Pipelines")
    ).toBeInTheDocument();
    expect(
      screen.getByText("Standalone ReAct Tool-Calling Runner")
    ).toBeInTheDocument();
  });

  it("renders accessible deterministic QR pairing SVG", () => {
    render(<QrMatrix payload="andando://pair?code=ABC123" />);
    expect(
      screen.getByRole("img", { name: /Pairing QR code/i })
    ).toBeInTheDocument();
  });
});
