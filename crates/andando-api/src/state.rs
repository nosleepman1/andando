//! Shared application state and bootstrap wiring for the Andando HTTP/WebSocket engine.

use std::path::PathBuf;
use std::sync::Arc;

use andando_coder::{EngineeringPipeline, WorkspaceVerifier};
use andando_content::{LinkedInPublisher, NewsToEditorialStudio};
use andando_core::{AgentToolExecutorPort, CoreResult, SafetyPolicy, ServerMode};
use andando_db::SqliteStore;
use andando_devops::{GitHubConnector, RusshTransport, SshTransportPort, VpsSshOperator};
use andando_growth::{CareerOpportunityMatcher, WebsiteRedesignAuditor};
use andando_llm::{DeepSeekProvider, GeminiProvider, MultiModelRouter, OllamaProvider};
use andando_mcp::{AndandoMcpServer, McpHttpClient};
use andando_memory::HybridMemoryEngine;
use andando_notifier::{
    MultiChannelNotifier, RealtimeEventBus, SmtpEmailNotifier, SystemEvent, TelegramNotifier,
    WebhookNotifier,
};
use andando_scheduler::SchedulerEngine;
use andando_skills::FileSystemSkillRegistry;
use andando_workflows::WorkflowOrchestrator;

use crate::auth::PairingManager;
use crate::mcp_adapter::AppStateMcpHandler;
use crate::pipeline_cron::DomainPipelineCronExecutor;
use crate::tool_executor::AppStateAgentToolExecutor;

/// Runtime configuration used to bootstrap an [`AppState`] instance locally or on a VPS.
#[derive(Debug, Clone)]
pub struct AppConfig {
    /// Bind host address (`127.0.0.1` in local mode, `0.0.0.0` behind TLS/Tailscale on VPS).
    pub host: String,
    /// Bind TCP port (defaults to `4747`).
    pub port: u16,
    /// Execution topology (`Local` vs `RemoteVps` zero-trust JWT enforcement).
    pub mode: ServerMode,
    /// Directory storing the encrypted SQLite database (`andando.sqlite3`).
    pub data_dir: PathBuf,
    /// Directory containing dynamic ECC `skills/<slug>/SKILL.md` packs.
    pub skills_dir: PathBuf,
    /// Directory containing dynamic `agents/<slug>.md` personas.
    pub agents_dir: PathBuf,
    /// Master passphrase/key deriving the `AES-256-GCM` secret vault key.
    pub master_key: String,
    /// Signing key for paired mobile/remote `HS256` device JWTs.
    pub jwt_secret: String,
    /// Daily cloud LLM spend cap in USD enforced by `CostGuard`.
    pub daily_budget_usd: f64,
    /// Base URL for DeepSeek's OpenAI-compatible API.
    pub deepseek_base_url: String,
    /// Base URL for Google Gemini's `generateContent` API.
    pub gemini_base_url: String,
    /// Base URL for local Ollama daemon.
    pub ollama_base_url: String,
    /// Default local Ollama model tag.
    pub ollama_default_model: String,
    /// Base URL for GitHub REST v3 API (`https://api.github.com`).
    pub github_api_base_url: String,
    /// Base URL for LinkedIn UGC REST API (`https://api.linkedin.com`).
    pub linkedin_api_base_url: String,
    /// Base URL for Telegram Bot API (`https://api.telegram.org`).
    pub telegram_api_base_url: String,
    /// Permits `127.0.0.1` targets in Growth/Content/Webhook HTTP tools during automated tests (`false` in prod).
    pub allow_loopback_targets: bool,
}

impl AppConfig {
    /// Loads [`AppConfig`] from process environment variables with sensible local defaults.
    #[must_use]
    pub fn from_env() -> Self {
        let mode = match std::env::var("ANDANDO_MODE")
            .unwrap_or_else(|_| "local".into())
            .to_lowercase()
            .as_str()
        {
            "vps" | "remote_vps" => ServerMode::RemoteVps,
            _ => ServerMode::Local,
        };

        Self {
            host: std::env::var("ANDANDO_HOST").unwrap_or_else(|_| "127.0.0.1".into()),
            port: std::env::var("ANDANDO_PORT")
                .ok()
                .and_then(|p| p.parse().ok())
                .unwrap_or(4747),
            mode,
            data_dir: PathBuf::from(
                std::env::var("ANDANDO_DATA_DIR").unwrap_or_else(|_| "./.andando".into()),
            ),
            skills_dir: PathBuf::from(
                std::env::var("ANDANDO_SKILLS_DIR").unwrap_or_else(|_| "./skills".into()),
            ),
            agents_dir: PathBuf::from(
                std::env::var("ANDANDO_AGENTS_DIR").unwrap_or_else(|_| "./agents".into()),
            ),
            master_key: std::env::var("ANDANDO_MASTER_KEY")
                .unwrap_or_else(|_| "andando_dev_local_master_key_minimum_32_bytes!".into()),
            jwt_secret: std::env::var("ANDANDO_JWT_SECRET")
                .unwrap_or_else(|_| "andando_dev_local_jwt_secret_minimum_32_bytes!".into()),
            daily_budget_usd: std::env::var("ANDANDO_DAILY_BUDGET_USD")
                .ok()
                .and_then(|b| b.parse().ok())
                .unwrap_or(2.50),
            deepseek_base_url: std::env::var("DEEPSEEK_BASE_URL")
                .unwrap_or_else(|_| "https://api.deepseek.com/v1".into()),
            gemini_base_url: std::env::var("GEMINI_BASE_URL")
                .unwrap_or_else(|_| "https://generativelanguage.googleapis.com/v1beta".into()),
            ollama_base_url: std::env::var("OLLAMA_BASE_URL")
                .unwrap_or_else(|_| "http://127.0.0.1:11434".into()),
            ollama_default_model: std::env::var("OLLAMA_DEFAULT_MODEL")
                .unwrap_or_else(|_| "qwen2.5-coder:7b".into()),
            github_api_base_url: std::env::var("GITHUB_API_BASE_URL")
                .unwrap_or_else(|_| "https://api.github.com".into()),
            linkedin_api_base_url: std::env::var("LINKEDIN_API_BASE_URL")
                .unwrap_or_else(|_| "https://api.linkedin.com".into()),
            telegram_api_base_url: std::env::var("TELEGRAM_API_BASE_URL")
                .unwrap_or_else(|_| "https://api.telegram.org".into()),
            allow_loopback_targets: false,
        }
    }
}

/// Thread-safe dependency container shared across Axum HTTP and WebSocket handlers.
pub struct AppState {
    /// Active server topology mode (`Local` vs `RemoteVps`).
    pub mode: ServerMode,
    /// Public base URL encoded into QR pairing payloads.
    pub public_base_url: String,
    /// SQLite repository and `AES-256-GCM` secret vault.
    pub store: Arc<SqliteStore>,
    /// Hot-reloadable ECC `SKILL.md` and `AGENT.md` registry.
    pub skills: Arc<FileSystemSkillRegistry>,
    /// Multi-LLM router (`DeepSeek`, `Gemini`, `Ollama`) with JSON guardrails and `CostGuard`.
    pub router: Arc<MultiModelRouter>,
    /// Phase 2 polyglot Clean Architecture code generation & review pipeline.
    pub coder_pipeline: Arc<EngineeringPipeline>,
    /// Phase 2 sandboxed local build/test toolchain verifier.
    pub workspace_verifier: Arc<WorkspaceVerifier>,
    /// Phase 2 guarded pure-Rust SSHv2 VPS operator.
    pub vps_operator: Arc<VpsSshOperator>,
    /// Phase 2 GitHub repository, CI, and Pull Request connector.
    pub github: Arc<GitHubConnector>,
    /// Phase 3 concurrent client website redesign scanner.
    pub growth_auditor: Arc<WebsiteRedesignAuditor>,
    /// Phase 3 RSS/Atom career & freelance opportunity matcher.
    pub career_matcher: Arc<CareerOpportunityMatcher>,
    /// Phase 3 Tech/AI news -> blog Markdown & LinkedIn draft studio.
    pub content_studio: Arc<NewsToEditorialStudio>,
    /// Phase 3 guarded LinkedIn `/v2/ugcPosts` publisher.
    pub linkedin_publisher: Arc<LinkedInPublisher>,
    /// Phase 4 persistent hybrid BM25 + vector RAG Second Brain.
    pub memory: Arc<HybridMemoryEngine>,
    /// Phase 5 multi-channel push notifier (Telegram + SSRF-guarded Webhooks).
    pub alerts: Arc<MultiChannelNotifier>,
    /// Phase 5 HTML SMTP email transporter for digests and approved outreach.
    pub mailer: Arc<SmtpEmailNotifier>,
    /// Base URL for Telegram Bot API (`https://api.telegram.org`) used by polling ChatOps.
    pub telegram_api_base_url: String,
    /// Whether loopback HTTP targets (`127.0.0.1` / `localhost`) are permitted in SSRF validators.
    pub allow_loopback_targets: bool,
    /// Phase 7 inbound MCP JSON-RPC 2.0 server exposing Andando tools and resources.
    pub mcp_server: Arc<AndandoMcpServer>,
    /// Phase 7 outbound SSRF-guarded HTTP MCP client for calling external MCP servers.
    pub mcp_client: Arc<McpHttpClient>,
    /// Phase 8 sandboxed tool executor powering ReAct agents.
    pub agent_tools: Arc<dyn AgentToolExecutorPort>,
    /// Phase 8 concurrent multi-agent DAG workflow orchestrator.
    pub workflow_orchestrator: Arc<WorkflowOrchestrator>,
    /// 24/7 Cron scheduler and Human-in-the-Loop dispatcher.
    pub scheduler: Arc<SchedulerEngine>,
    /// Broadcast channel feeding live WebSocket clients.
    pub events: RealtimeEventBus,
    /// QR pairing code issuer and `HS256` device JWT verifier.
    pub pairing: PairingManager,
}

/// Atomic reference-counted handle to [`AppState`].
pub type SharedState = Arc<AppState>;

impl AppState {
    /// Bootstraps all production subsystems including the pure-Rust `russh` SSH transport.
    pub fn bootstrap(config: &AppConfig) -> CoreResult<SharedState> {
        Self::bootstrap_with_ssh(config, Arc::new(RusshTransport::new()))
    }

    /// Bootstraps all subsystems with a custom [`SshTransportPort`] (useful for integration tests).
    pub fn bootstrap_with_ssh(
        config: &AppConfig,
        ssh_transport: Arc<dyn SshTransportPort>,
    ) -> CoreResult<SharedState> {
        let db_path = config.data_dir.join("andando.sqlite3");
        let store = Arc::new(SqliteStore::open(db_path, &config.master_key)?);
        let skills = Arc::new(FileSystemSkillRegistry::new(
            &config.skills_dir,
            &config.agents_dir,
        )?);

        let vault_port: Arc<dyn andando_core::SecretVaultPort> = store.clone();
        let approval_port: Arc<dyn andando_core::ApprovalRepositoryPort> = store.clone();
        let events = RealtimeEventBus::default();
        let events_for_stream = events.clone();

        let deepseek = Arc::new(
            DeepSeekProvider::new(vault_port.clone(), &config.deepseek_base_url)?.with_delta_sink(
                Arc::new(move |stream_id, delta, is_reasoning| {
                    events_for_stream.publish(SystemEvent::AgentTokenDelta {
                        stream_id: stream_id.to_string(),
                        delta: delta.to_string(),
                        is_reasoning,
                    });
                }),
            ),
        );
        let gemini = Arc::new(GeminiProvider::new(
            vault_port.clone(),
            &config.gemini_base_url,
        )?);
        let ollama = Arc::new(OllamaProvider::new(
            vault_port.clone(),
            &config.ollama_base_url,
            &config.ollama_default_model,
        )?);

        let router = Arc::new(MultiModelRouter::new(
            vec![deepseek, gemini, ollama],
            store.clone(),
            config.daily_budget_usd,
        ));

        let coder_pipeline = Arc::new(EngineeringPipeline::new(skills.clone(), router.clone()));
        let workspace_verifier = Arc::new(WorkspaceVerifier::default());
        let vps_operator = Arc::new(VpsSshOperator::new(
            vault_port.clone(),
            approval_port.clone(),
            ssh_transport,
            SafetyPolicy::new(),
        ));
        let github = Arc::new(GitHubConnector::new(
            vault_port.clone(),
            approval_port.clone(),
            &config.github_api_base_url,
        )?);

        let mailer_impl = Arc::new(SmtpEmailNotifier::new(vault_port.clone()));
        let mailer: Arc<dyn andando_core::EmailNotifierPort> = mailer_impl.clone();

        let growth_auditor = Arc::new(WebsiteRedesignAuditor::with_loopback_policy(
            skills.clone(),
            router.clone(),
            approval_port.clone(),
            mailer.clone(),
            config.allow_loopback_targets,
        )?);
        let career_matcher = Arc::new(CareerOpportunityMatcher::with_loopback_policy(
            skills.clone(),
            router.clone(),
            approval_port.clone(),
            config.allow_loopback_targets,
        )?);
        let content_studio = Arc::new(NewsToEditorialStudio::with_loopback_policy(
            skills.clone(),
            router.clone(),
            approval_port.clone(),
            mailer.clone(),
            config.allow_loopback_targets,
        )?);
        let linkedin_publisher = Arc::new(LinkedInPublisher::new(
            vault_port.clone(),
            approval_port,
            &config.linkedin_api_base_url,
        )?);
        let memory = Arc::new(HybridMemoryEngine::new(
            store.clone(),
            &config.ollama_base_url,
            "nomic-embed-text",
        )?);

        let telegram = Arc::new(TelegramNotifier::new(
            vault_port.clone(),
            &config.telegram_api_base_url,
        )?);
        let webhook = Arc::new(WebhookNotifier::new(
            vault_port.clone(),
            config.allow_loopback_targets,
        )?);
        let alerts = Arc::new(MultiChannelNotifier::new(vec![telegram, webhook]));

        let pipeline_executor = Arc::new(DomainPipelineCronExecutor::new(
            growth_auditor.clone(),
            career_matcher.clone(),
            content_studio.clone(),
            vps_operator.clone(),
            vault_port.clone(),
        ));

        let mcp_handler = Arc::new(AppStateMcpHandler::new(
            store.clone(),
            skills.clone(),
            memory.clone(),
            vps_operator.clone(),
            coder_pipeline.clone(),
            router.clone(),
        ));
        let mcp_server = Arc::new(AndandoMcpServer::new(
            mcp_handler,
            env!("CARGO_PKG_VERSION"),
        ));
        let mcp_client = Arc::new(McpHttpClient::new(
            vault_port,
            config.allow_loopback_targets,
        )?);

        let workspace_root = std::env::var("ANDANDO_WORKSPACE_DIR")
            .ok()
            .map(PathBuf::from)
            .or_else(|| config.skills_dir.parent().map(std::path::Path::to_path_buf))
            .unwrap_or_else(|| config.data_dir.clone());
        let agent_tools: Arc<dyn AgentToolExecutorPort> = Arc::new(AppStateAgentToolExecutor::new(
            store.clone(),
            memory.clone(),
            vps_operator.clone(),
            mcp_client.clone(),
            workspace_root,
        ));
        let events_for_workflows = events.clone();
        let workflow_orchestrator = Arc::new(
            WorkflowOrchestrator::new(
                router.clone(),
                agent_tools.clone(),
                skills.clone(),
                store.clone(),
                store.clone(),
            )
            .with_rag_provider(memory.clone())
            .with_progress_callback(Arc::new(move |ev| {
                events_for_workflows.publish(SystemEvent::WorkflowStepUpdated {
                    run_id: ev.run_id,
                    workflow_id: ev.workflow_id,
                    step_id: ev.step_id,
                    agent_slug: ev.agent_slug,
                    status: ev.status,
                    message: ev.message,
                    timestamp: chrono::Utc::now(),
                });
            })),
        );

        let scheduler = Arc::new(
            SchedulerEngine::new(
                store.clone(),
                store.clone(),
                skills.clone(),
                router.clone(),
                mailer,
                SafetyPolicy::new(),
            )
            .with_run_repo(store.clone())
            .with_rag_provider(memory.clone())
            .with_alert_channel(alerts.clone())
            .with_action_executor(pipeline_executor),
        );

        let pairing = PairingManager::new(&config.jwt_secret)?;
        let public_base_url = format!("http://{}:{}", config.host, config.port);

        Ok(Arc::new(Self {
            mode: config.mode,
            public_base_url,
            store,
            skills,
            router,
            coder_pipeline,
            workspace_verifier,
            vps_operator,
            github,
            growth_auditor,
            career_matcher,
            content_studio,
            linkedin_publisher,
            memory,
            alerts,
            mailer: mailer_impl,
            telegram_api_base_url: config.telegram_api_base_url.clone(),
            allow_loopback_targets: config.allow_loopback_targets,
            mcp_server,
            mcp_client,
            agent_tools,
            workflow_orchestrator,
            scheduler,
            events,
            pairing,
        }))
    }
}
