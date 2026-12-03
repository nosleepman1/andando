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
            let data = call_api(
                &client,
                "POST",
                &format!("{base}/api/v1/auth/pair/init"),
                &cli.token,
                None,
            )
            .await?;
            println!("{}", serde_json::to_string_pretty(&data)?);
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
