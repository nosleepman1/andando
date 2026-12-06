//! Bidirectional Telegram ChatOps remote controller locked to the operator's `TELEGRAM_CHAT_ID`.
//!
//! Supports interactive management directly from Telegram (`/status`, `/approvals`, `/approve <id>`,
//! `/reject <id>`, `/vps [playbook]`, and `/ask <prompt>`) while strictly enforcing Andando's
//! `RedRestricted` double-confirmation safety boundary.

use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use reqwest::Client;
use serde_json::{json, Value};
use tracing::{info, warn};
use uuid::Uuid;

use andando_core::{
    ApprovalRepositoryPort, ApprovalStatus, AutonomyTier, ChatMessageRecord, ChatSession,
    ChatSessionRepositoryPort, CompletionRequest, CronRepositoryPort, RoutingPreference,
    SecretVaultPort, UsageRepositoryPort,
};
use andando_devops::{VpsCommandOutcome, VpsPlaybook};
use andando_notifier::SystemEvent;

use crate::routes::dispatch_approved_action;
use crate::state::SharedState;

fn read_secret(vault: &Arc<dyn SecretVaultPort>, key: &str) -> Option<String> {
    if let Ok(Some(v)) = vault.get_secret(key) {
        let trimmed = v.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    std::env::var(key)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

/// Executes an authorized operator ChatOps command from Telegram or `/api/v1/telegram/command`.
pub async fn handle_telegram_command(state: &SharedState, raw_text: &str) -> String {
    let trimmed = raw_text.trim();
    if trimmed.is_empty() {
        return "Empty command. Send /help to view available Andando ChatOps commands.".into();
    }

    let (cmd_raw, arg) = match trimmed.split_once(char::is_whitespace) {
        Some((head, rest)) => (head.to_lowercase(), rest.trim()),
        None => (trimmed.to_lowercase(), ""),
    };
    let cmd = cmd_raw.split('@').next().unwrap_or(&cmd_raw);

    match cmd {
        "/start" | "/help" => "Andando ChatOps Commands:\n\
             /status — Engine health, CostGuard spend, active crons & pending approvals\n\
             /approvals — List pending Orange/Red items\n\
             /approve <id_prefix> — Approve & auto-execute an Orange item\n\
             /reject <id_prefix> [reason] — Reject a pending item\n\
             /vps [overview|docker|nginx|journal] — Run Green read-only VPS diagnostic\n\
             /ask <prompt> — Ask Andando with Second Brain RAG context"
            .into(),
        "/status" => handle_status_cmd(state).await,
        "/approvals" => handle_approvals_cmd(state),
        "/approve" => handle_approve_cmd(state, arg).await,
        "/reject" => handle_reject_cmd(state, arg),
        "/vps" => handle_vps_cmd(state, arg).await,
        "/ask" => {
            if arg.is_empty() {
                "Usage: /ask <your question or task>".into()
            } else {
                handle_ask_cmd(state, arg).await
            }
        }
        _ => {
            if trimmed.starts_with('/') {
                format!("Unknown command '{cmd}'. Send /help for supported commands.")
            } else {
                handle_ask_cmd(state, trimmed).await
            }
        }
    }
}

async fn handle_status_cmd(state: &SharedState) -> String {
    let usage = match state.store.summarize_today(state.router.daily_budget_usd()) {
        Ok(u) => format!(
            "${:.4} / ${:.2} ({} reqs, {} tokens)",
            u.today_cost_usd, u.daily_limit_usd, u.total_requests_today, u.total_tokens_today
        ),
        Err(e) => format!("unavailable ({e})"),
    };
    let pending = state
        .store
        .list_approvals()
        .map(|list| {
            list.into_iter()
                .filter(|a| a.status == ApprovalStatus::Pending)
                .count()
        })
        .unwrap_or(0);
    let active_crons = state
        .store
        .list_jobs()
        .map(|list| list.into_iter().filter(|c| c.enabled).count())
        .unwrap_or(0);
    let providers = state.router.health_snapshot().await;
    let ready_count = providers.iter().filter(|p| p.configured).count();

    format!(
        "Andando v{} ({:?})\nProviders configured: {}/{}\nToday Spend: {}\nActive Crons: {}\nPending Approvals: {}",
        env!("CARGO_PKG_VERSION"),
        state.mode,
        ready_count,
        providers.len(),
        usage,
        active_crons,
        pending
    )
}

fn handle_approvals_cmd(state: &SharedState) -> String {
    let Ok(list) = state.store.list_approvals() else {
        return "Failed reading approval queue.".into();
    };
    let pending: Vec<_> = list
        .into_iter()
        .filter(|a| a.status == ApprovalStatus::Pending)
        .take(8)
        .collect();
    if pending.is_empty() {
        return "No pending approvals waiting in queue.".into();
    }
    let lines: Vec<String> = pending
        .into_iter()
        .map(|a| {
            let short_id: String = a.id.chars().take(8).collect();
            format!("[{short_id}] ({:?}) {}", a.tier, a.title)
        })
        .collect();
    format!(
        "Pending Approvals (use /approve <id> or /reject <id>):\n{}",
        lines.join("\n")
    )
}

fn find_unique_pending(
    state: &SharedState,
    prefix: &str,
) -> Result<andando_core::ApprovalRequest, String> {
    let clean = prefix.trim();
    if clean.is_empty() {
        return Err("Missing approval ID or prefix.".into());
    }
    let list = state
        .store
        .list_approvals()
        .map_err(|e| format!("Failed reading approvals: {e}"))?;
    let matches: Vec<_> = list
        .into_iter()
        .filter(|a| {
            a.status == ApprovalStatus::Pending && (a.id == clean || a.id.starts_with(clean))
        })
        .collect();
    match matches.len() {
        0 => Err(format!("No pending approval matching '{clean}'.")),
        1 => Ok(matches
            .into_iter()
            .next()
            .ok_or_else(|| "missing".to_string())?),
        n => Err(format!(
            "Ambiguous prefix '{clean}' matched {n} pending approvals; pass more characters."
        )),
    }
}

async fn handle_approve_cmd(state: &SharedState, arg: &str) -> String {
    let item = match find_unique_pending(state, arg) {
        Ok(item) => item,
        Err(msg) => return msg,
    };

    if item.tier == AutonomyTier::RedRestricted {
        return format!(
            "Blocked by safety policy: '{}' is RedRestricted and requires explicit double confirmation in Desktop or Mobile PWA.",
            item.title
        );
    }

    let mut next = match item.approve(Some("Approved via Telegram ChatOps".into()), false) {
        Ok(a) => a,
        Err(e) => return format!("Approval failed: {e}"),
    };
    if let Err(e) = state.store.save_approval(&next) {
        return format!("Failed persisting approval: {e}");
    }

    let receipt = dispatch_approved_action(state, &next.id, &next).await;
    if let Some(ref extra) = receipt {
        let combined = match next.decision_note.as_deref().map(str::trim) {
            Some(prev) if !prev.is_empty() => format!("{prev} | {extra}"),
            _ => extra.clone(),
        };
        next = andando_core::ApprovalRequest {
            decision_note: Some(combined),
            ..next
        };
        let _ = state.store.save_approval(&next);
    }

    state.events.publish(SystemEvent::ApprovalDecided {
        approval_id: next.id.clone(),
        approved: true,
        timestamp: Utc::now(),
    });

    match receipt {
        Some(r) => format!("Approved '{}'.\n{}", next.title, r),
        None => format!("Approved '{}' cleanly.", next.title),
    }
}

fn handle_reject_cmd(state: &SharedState, arg: &str) -> String {
    let (id_part, reason_part) = match arg.split_once(char::is_whitespace) {
        Some((id, rest)) => (id, rest.trim()),
        None => (arg, ""),
    };
    let item = match find_unique_pending(state, id_part) {
        Ok(item) => item,
        Err(msg) => return msg,
    };
    let reason = if reason_part.is_empty() {
        "Rejected via Telegram ChatOps".to_string()
    } else {
        reason_part.to_string()
    };

    let next = match item.reject(Some(reason)) {
        Ok(a) => a,
        Err(e) => return format!("Reject failed: {e}"),
    };
    if let Err(e) = state.store.save_approval(&next) {
        return format!("Failed persisting rejection: {e}");
    }

    state.events.publish(SystemEvent::ApprovalDecided {
        approval_id: next.id.clone(),
        approved: false,
        timestamp: Utc::now(),
    });
    format!("Rejected '{}'.", next.title)
}

async fn handle_vps_cmd(state: &SharedState, arg: &str) -> String {
    let lower = arg.trim().to_lowercase();
    let playbook = if lower.contains("docker") {
        VpsPlaybook::DockerContainers
    } else if lower.contains("nginx") {
        VpsPlaybook::NginxStatus
    } else if lower.contains("journal") || lower.contains("log") {
        VpsPlaybook::RecentJournalErrors
    } else {
        VpsPlaybook::SystemOverview
    };
    match state.vps_operator.run_playbook(playbook).await {
        Ok(VpsCommandOutcome::ExecutedAuto {
            command,
            exit_code,
            stdout,
            ..
        }) => {
            let truncated: String = stdout.chars().take(1_500).collect();
            format!("VPS `{command}` (exit {exit_code}):\n{truncated}")
        }
        Ok(VpsCommandOutcome::QueuedForApproval { approval_id, .. }) => {
            format!("Command queued for approval ({approval_id}).")
        }
        Err(e) => format!("VPS diagnostic failed: {e}"),
    }
}

async fn handle_ask_cmd(state: &SharedState, prompt: &str) -> String {
    let agent_slug = "fullstack-coder";
    let (agent, _, mut system_prompt) = match state.skills.compose_agent_prompt(agent_slug, &[]) {
        Ok(tuple) => tuple,
        Err(e) => return format!("Failed loading agent skills: {e}"),
    };

    if let Ok(Some(rag)) = state.memory.build_rag_context(prompt, 4).await {
        system_prompt.push_str(&rag);
    }

    let completion = match state
        .router
        .execute(&CompletionRequest {
            system_prompt,
            history: Vec::new(),
            user_prompt: prompt.to_string(),
            intent: agent.default_intent,
            routing: RoutingPreference::Auto,
            expect_json: false,
            temperature: 0.2,
            estimated_context_tokens: (prompt.len() / 3) + 1024,
            stream_id: None,
        })
        .await
    {
        Ok(resp) => resp,
        Err(e) => return format!("Agent execution failed: {e}"),
    };

    let session = ChatSession::new(format!("Telegram: {prompt}"), agent.slug);
    let now = Utc::now();
    let updated = session.with_appended_messages(vec![
        ChatMessageRecord {
            id: Uuid::new_v4().to_string(),
            role: "user".into(),
            content: prompt.to_string(),
            model: None,
            reasoning_content: None,
            tokens: 0,
            cost_usd: 0.0,
            latency_ms: 0,
            workspace_dir: None,
            written_files: Vec::new(),
            created_at: now,
        },
        ChatMessageRecord {
            id: Uuid::new_v4().to_string(),
            role: "assistant".into(),
            content: completion.content.clone(),
            model: Some(completion.model.clone()),
            reasoning_content: completion.reasoning_content,
            tokens: completion.prompt_tokens + completion.completion_tokens,
            cost_usd: completion.estimated_cost_usd,
            latency_ms: completion.latency_ms,
            workspace_dir: None,
            written_files: Vec::new(),
            created_at: Utc::now(),
        },
    ]);
    let _ = state.store.save_chat_session(&updated);

    completion.content.chars().take(3_200).collect()
}

/// Spawns the lightweight background Telegram Bot API long-polling loop for `andando-daemon`.
///
/// Only accepts messages whose `chat.id` matches the vaulted `TELEGRAM_CHAT_ID`.
pub fn spawn_telegram_polling_loop(state: SharedState) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let Ok(client) = Client::builder().timeout(Duration::from_secs(30)).build() else {
            return;
        };
        let vault: Arc<dyn SecretVaultPort> = state.store.clone();
        let mut offset: i64 = 0;

        loop {
            let Some(token) = read_secret(&vault, "TELEGRAM_BOT_TOKEN") else {
                tokio::time::sleep(Duration::from_secs(15)).await;
                continue;
            };
            let Some(authorized_chat) = read_secret(&vault, "TELEGRAM_CHAT_ID") else {
                tokio::time::sleep(Duration::from_secs(15)).await;
                continue;
            };

            let url = format!(
                "{}/bot{}/getUpdates",
                state.telegram_api_base_url.trim_end_matches('/'),
                token
            );
            let resp = match client
                .get(&url)
                .query(&[("offset", offset), ("timeout", 20)])
                .send()
                .await
            {
                Ok(r) => r,
                Err(e) => {
                    warn!(error = %e, "Telegram getUpdates network error");
                    tokio::time::sleep(Duration::from_secs(10)).await;
                    continue;
                }
            };

            let Ok(payload) = resp.json::<Value>().await else {
                tokio::time::sleep(Duration::from_secs(5)).await;
                continue;
            };
            let Some(updates) = payload["result"].as_array() else {
                tokio::time::sleep(Duration::from_secs(3)).await;
                continue;
            };

            for item in updates {
                if let Some(uid) = item["update_id"].as_i64() {
                    offset = uid + 1;
                }
                let Some(chat_id_num) = item["message"]["chat"]["id"].as_i64() else {
                    continue;
                };
                if chat_id_num.to_string() != authorized_chat {
                    warn!(
                        sender_chat = chat_id_num,
                        "Ignored Telegram message from unauthorized chat ID"
                    );
                    continue;
                }
                let Some(text) = item["message"]["text"].as_str() else {
                    continue;
                };

                info!(
                    chat_id = chat_id_num,
                    "Processing authorized Telegram ChatOps command"
                );
                let reply = handle_telegram_command(&state, text).await;

                let send_url = format!(
                    "{}/bot{}/sendMessage",
                    state.telegram_api_base_url.trim_end_matches('/'),
                    token
                );
                let _ = client
                    .post(&send_url)
                    .json(&json!({
                        "chat_id": authorized_chat,
                        "text": reply
                    }))
                    .send()
                    .await;
            }
        }
    })
}
