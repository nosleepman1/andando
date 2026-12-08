//! Command-line interface for interacting with a local or remote 24/7 VPS Andando engine.

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use reqwest::Client;
use serde_json::{json, Value};

#[derive(Debug, Parser)]
#[command(name = "andando", version, about = "Andando Personal AI Agent OS CLI")]
struct Cli {
    /// Base URL of the local or VPS Andando HTTP server.
    #[arg(
        long,
        env = "ANDANDO_ENDPOINT",
        default_value = "http://127.0.0.1:4747"
    )]
    endpoint: String,

    /// Optional paired device Bearer JWT (required when `ANDANDO_MODE=remote_vps`).
    #[arg(long, env = "ANDANDO_TOKEN")]
    token: Option<String>,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Inspect server health, provider status, and daily CostGuard summary.
    Status,
    /// List available ECC-powered agents.
    Agents,
    /// List scheduled Cron missions.
    Crons,
    /// Generate a 5-minute smartphone QR pairing code.
    Pair,
    /// Execute a guided prompt with a specialized agent.
    Ask {
        #[arg(short, long, default_value = "fullstack-coder")]
        agent: String,
        #[arg(short, long, default_value = "auto")]
        routing: String,
        prompt: String,
    },
    /// Run the 3-stage Clean Architecture Coder pipeline (`laravel`, `nest_js`, `adonis_js`, `spring_boot`, `rust_axum`).
    Code {
        #[arg(short, long, default_value = "nest_js")]
        stack: String,
        feature_spec: String,
    },
    /// Execute a read-only VPS diagnostic playbook (`system_overview`, `docker_containers`, `nginx_status`, `recent_journal_errors`).
    Vps {
        #[arg(short, long, default_value = "system_overview")]
        playbook: String,
    },
    /// Fetch GitHub repository stats, open PRs, and latest CI runs.
    Github { owner: String, repo: String },
    /// Audit target company websites for redesign opportunities and queue outreach.
    AuditSites {
        #[arg(required = true)]
        urls: Vec<String>,
    },
    /// Scan an RSS/Atom job feed and match against your polyglot stack.
    Jobs {
        feed_url: String,
        #[arg(short, long, default_value_t = 35)]
        min_score: u8,
    },
    /// Generate a Markdown blog article on disk and queue a LinkedIn post from news or a topic.
    Editorial {
        #[arg(short, long, default_value = "")]
        topic: String,
        #[arg(short, long, default_value = "./generated-content/articles")]
        output_dir: String,
        #[arg(long)]
        feeds: Vec<String>,
    },
    /// List all entries stored in Andando's Second Brain (`andando-memory`).
    MemoryList,
    /// Save a new persistent Second Brain memory (`profile_cv`, `brand_voice`, `architecture_decision`, `general_note`, etc.).
    MemoryAdd {
        #[arg(short, long, default_value = "general_note")]
        category: String,
        #[arg(short, long)]
        title: String,
        content: String,
    },
    /// Search Second Brain memories using hybrid BM25 + vector cosine ranking.
    MemorySearch { query: String },
    /// Idempotently install Andando's 4 built-in 24/7 autonomous starter Cron missions.
    CronsInit,
    /// List recent autonomous Cron execution audit records.
    CronRuns {
        #[arg(short, long, default_value_t = 20)]
        limit: usize,
    },
    /// Send a test push alert across Telegram, Webhook, and SMTP channels.
    NotifyTest,
    /// List persistent multi-turn Agent Studio conversations.
    Sessions,
    /// Execute a Telegram ChatOps command (`/status`, `/approvals`, `/approve <id>`, `/vps`, `/ask ...`).
    TelegramCmd { command: String },
    /// Run a local stdio MCP JSON-RPC 2.0 bridge forwarding IDE calls to Andando (`/api/v1/mcp`).
    McpServe,
    /// List registered external MCP servers.
    McpServers,
    /// Discover available tools on a registered external MCP server.
    McpTools { server_id: String },
    /// List curated multi-agent DAG workflow templates.
    Workflows {
        /// Fetch recent workflow execution history instead of templates.
        #[arg(long)]
        runs: bool,
    },
    /// Execute a multi-agent DAG workflow template or custom spec.
    WorkflowRun { workflow_id: String, input: String },
    /// Run a standalone bounded ReAct tool-calling loop with a chosen ECC agent.
    React {
        agent_slug: String,
        prompt: String,
        #[arg(short, long, default_value_t = 4)]
        max_steps: u8,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let base = cli.endpoint.trim_end_matches('/');
    let client = Client::new();

    match cli.command {
        Commands::Status => {
            let data = call_api(
                &client,
                "GET",
                &format!("{base}/api/v1/health"),
                &cli.token,
                None,
            )
            .await?;
            println!("{}", serde_json::to_string_pretty(&data)?);
        }
        Commands::Agents => {
            let data = call_api(
                &client,
                "GET",
                &format!("{base}/api/v1/agents"),
                &cli.token,
                None,
            )
            .await?;
            println!("{}", serde_json::to_string_pretty(&data)?);
        }
        Commands::Crons => {
            let data = call_api(
                &client,
                "GET",
                &format!("{base}/api/v1/crons"),
                &cli.token,
                None,
            )
            .await?;
            println!("{}", serde_json::to_string_pretty(&data)?);
        }
        Commands::Pair => {
            let mut req = client.post(format!("{base}/api/v1/auth/pair/init"));
            if let Some(ref jwt) = cli.token {
                req = req.bearer_auth(jwt);
            } else if let Ok(admin_secret) = std::env::var("ANDANDO_JWT_SECRET") {
                req = req.header("X-Andando-Admin-Key", admin_secret);
            }
            let resp = req
                .send()
                .await
                .with_context(|| format!("failed reaching Andando pairing endpoint at {base}"))?;
            let envelope: Value = resp.json().await.context("invalid API JSON envelope")?;
            if envelope["success"].as_bool() != Some(true) {
                let err = envelope["error"].as_str().unwrap_or("API error");
                bail!("{err}");
            }
            println!("{}", serde_json::to_string_pretty(&envelope["data"])?);
        }
        Commands::Ask {
            agent,
            routing,
            prompt,
        } => {
            let body = json!({
                "agent_slug": agent,
                "extra_skill_slugs": [],
                "routing_mode": routing,
                "expect_json": false,
                "prompt": prompt
            });
            let data = call_api(
                &client,
                "POST",
                &format!("{base}/api/v1/chat/execute"),
                &cli.token,
                Some(body),
            )
            .await?;
            if let Some(text) = data["content"].as_str() {
                println!("{text}");
            } else {
                println!("{}", serde_json::to_string_pretty(&data)?);
            }
        }
        Commands::Code {
            stack,
            feature_spec,
        } => {
            let body = json!({
                "stack": stack,
                "feature_spec": feature_spec
            });
            let data = call_api(
                &client,
                "POST",
                &format!("{base}/api/v1/coder/pipeline"),
                &cli.token,
                Some(body),
            )
            .await?;
            println!("{}", serde_json::to_string_pretty(&data)?);
        }
        Commands::Vps { playbook } => {
            let body = json!({ "playbook": playbook });
            let data = call_api(
                &client,
                "POST",
                &format!("{base}/api/v1/devops/vps/playbook"),
                &cli.token,
                Some(body),
            )
            .await?;
            println!("{}", serde_json::to_string_pretty(&data)?);
        }
        Commands::Github { owner, repo } => {
            let data = call_api(
                &client,
                "GET",
                &format!("{base}/api/v1/devops/github/{owner}/{repo}/summary"),
                &cli.token,
                None,
            )
            .await?;
            println!("{}", serde_json::to_string_pretty(&data)?);
        }
        Commands::AuditSites { urls } => {
            let body = json!({
                "urls": urls,
                "queue_outreach_approvals": true,
                "send_email_digest": false
            });
            let data = call_api(
                &client,
                "POST",
                &format!("{base}/api/v1/growth/websites/audit"),
                &cli.token,
                Some(body),
            )
            .await?;
            println!("{}", serde_json::to_string_pretty(&data)?);
        }
        Commands::Jobs {
            feed_url,
            min_score,
        } => {
            let body = json!({
                "feed_url": feed_url,
                "keywords": [],
                "min_score": min_score,
                "queue_applications": true
            });
            let data = call_api(
                &client,
                "POST",
                &format!("{base}/api/v1/growth/jobs/match"),
                &cli.token,
                Some(body),
            )
            .await?;
            println!("{}", serde_json::to_string_pretty(&data)?);
        }
        Commands::Editorial {
            topic,
            output_dir,
            feeds,
        } => {
            let body = json!({
                "feed_urls": feeds,
                "custom_topic": topic,
                "output_dir": output_dir,
                "send_email_digest": false
            });
            let data = call_api(
                &client,
                "POST",
                &format!("{base}/api/v1/content/editorial/generate"),
                &cli.token,
                Some(body),
            )
            .await?;
            println!("{}", serde_json::to_string_pretty(&data)?);
        }
        Commands::MemoryList => {
            let data = call_api(
                &client,
                "GET",
                &format!("{base}/api/v1/memory"),
                &cli.token,
                None,
            )
            .await?;
            println!("{}", serde_json::to_string_pretty(&data)?);
        }
        Commands::MemoryAdd {
            category,
            title,
            content,
        } => {
            let body = json!({
                "category": category,
                "title": title,
                "content": content,
                "tags": []
            });
            let data = call_api(
                &client,
                "POST",
                &format!("{base}/api/v1/memory"),
                &cli.token,
                Some(body),
            )
            .await?;
            println!("{}", serde_json::to_string_pretty(&data)?);
        }
        Commands::MemorySearch { query } => {
            let mut req = client
                .get(format!("{base}/api/v1/memory/search"))
                .query(&[("q", query.as_str())]);
            if let Some(ref jwt) = cli.token {
                req = req.bearer_auth(jwt);
            }
            let resp = req
                .send()
                .await
                .context("failed reaching Andando memory search endpoint")?;
            let envelope: Value = resp.json().await.context("invalid API JSON envelope")?;
            if envelope["success"].as_bool() != Some(true) {
                let err = envelope["error"].as_str().unwrap_or("API error");
                bail!("{err}");
            }
            println!("{}", serde_json::to_string_pretty(&envelope["data"])?);
        }
        Commands::CronsInit => {
            let data = call_api(
                &client,
                "POST",
                &format!("{base}/api/v1/crons/presets"),
                &cli.token,
                None,
            )
            .await?;
            println!("{}", serde_json::to_string_pretty(&data)?);
        }
        Commands::CronRuns { limit } => {
            let data = call_api(
                &client,
                "GET",
                &format!("{base}/api/v1/crons/runs?limit={limit}"),
                &cli.token,
                None,
            )
            .await?;
            println!("{}", serde_json::to_string_pretty(&data)?);
        }
        Commands::NotifyTest => {
            let data = call_api(
                &client,
                "POST",
                &format!("{base}/api/v1/notifications/test"),
                &cli.token,
                None,
            )
            .await?;
            println!("{}", serde_json::to_string_pretty(&data)?);
        }
        Commands::Sessions => {
            let data = call_api(
                &client,
                "GET",
                &format!("{base}/api/v1/chat/sessions"),
                &cli.token,
                None,
            )
            .await?;
            println!("{}", serde_json::to_string_pretty(&data)?);
        }
        Commands::TelegramCmd { command } => {
            let data = call_api(
                &client,
                "POST",
                &format!("{base}/api/v1/telegram/command"),
                &cli.token,
                Some(json!({ "command": command })),
            )
            .await?;
            if let Some(reply) = data["reply"].as_str() {
                println!("{reply}");
            } else {
                println!("{}", serde_json::to_string_pretty(&data)?);
            }
        }
        Commands::McpServe => {
            use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
            let stdin = BufReader::new(tokio::io::stdin());
            let mut stdout = tokio::io::stdout();
            let mut lines = stdin.lines();
            while let Some(line) = lines.next_line().await? {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let rpc_payload: Value = match serde_json::from_str(trimmed) {
                    Ok(val) => val,
                    Err(e) => {
                        let err_json = json!({
                            "jsonrpc": "2.0",
                            "id": Value::Null,
                            "error": { "code": -32700, "message": format!("parse error: {e}") }
                        });
                        stdout.write_all(err_json.to_string().as_bytes()).await?;
                        stdout.write_all(b"\n").await?;
                        stdout.flush().await?;
                        continue;
                    }
                };
                let is_notif = rpc_payload.get("id").is_none()
                    && rpc_payload["method"]
                        .as_str()
                        .is_some_and(|m| m.starts_with("notifications/"));

                let mut req = client.post(format!("{base}/api/v1/mcp")).json(&rpc_payload);
                if let Some(ref jwt) = cli.token {
                    req = req.bearer_auth(jwt);
                }
                let resp_text = match req.send().await {
                    Ok(resp) => resp.text().await.unwrap_or_else(|_| "{}".into()),
                    Err(e) => json!({
                        "jsonrpc": "2.0",
                        "id": rpc_payload.get("id").cloned().unwrap_or(Value::Null),
                        "error": { "code": -32603, "message": format!("bridge HTTP error: {e}") }
                    })
                    .to_string(),
                };
                if !is_notif {
                    stdout.write_all(resp_text.as_bytes()).await?;
                    stdout.write_all(b"\n").await?;
                    stdout.flush().await?;
                }
            }
        }
        Commands::McpServers => {
            let data = call_api(
                &client,
                "GET",
                &format!("{base}/api/v1/mcp/servers"),
                &cli.token,
                None,
            )
            .await?;
            println!("{}", serde_json::to_string_pretty(&data)?);
        }
        Commands::McpTools { server_id } => {
            let data = call_api(
                &client,
                "GET",
                &format!("{base}/api/v1/mcp/servers/{server_id}/tools"),
                &cli.token,
                None,
            )
            .await?;
            println!("{}", serde_json::to_string_pretty(&data)?);
        }
        Commands::Workflows { runs } => {
            let path = if runs {
                "/api/v1/workflows/runs"
            } else {
                "/api/v1/workflows"
            };
            let data = call_api(&client, "GET", &format!("{base}{path}"), &cli.token, None).await?;
            println!("{}", serde_json::to_string_pretty(&data)?);
        }
        Commands::WorkflowRun { workflow_id, input } => {
            let data = call_api(
                &client,
                "POST",
                &format!("{base}/api/v1/workflows/execute"),
                &cli.token,
                Some(json!({
                    "workflow_id": workflow_id,
                    "user_input": input,
                    "routing_mode": "auto"
                })),
            )
            .await?;
            println!("{}", serde_json::to_string_pretty(&data)?);
        }
        Commands::React {
            agent_slug,
            prompt,
            max_steps,
        } => {
            let data = call_api(
                &client,
                "POST",
                &format!("{base}/api/v1/agents/react"),
                &cli.token,
                Some(json!({
                    "agent_slug": agent_slug,
                    "prompt": prompt,
                    "max_steps": max_steps,
                    "routing_mode": "auto"
                })),
            )
            .await?;
            println!("{}", serde_json::to_string_pretty(&data)?);
        }
    }

    Ok(())
}

async fn call_api(
    client: &Client,
    method: &str,
    url: &str,
    token: &Option<String>,
    body: Option<Value>,
) -> Result<Value> {
    let mut req = match method {
        "POST" => client.post(url),
        _ => client.get(url),
    };
    if let Some(jwt) = token {
        req = req.bearer_auth(jwt);
    }
    if let Some(payload) = body {
        req = req.json(&payload);
    }

    let resp = req
        .send()
        .await
        .with_context(|| format!("failed reaching Andando engine at {url}"))?;
    let envelope: Value = resp.json().await.context("invalid API JSON envelope")?;
    if envelope["success"].as_bool() != Some(true) {
        let err = envelope["error"].as_str().unwrap_or("API error");
        bail!("{err}");
    }
    Ok(envelope["data"].clone())
}
