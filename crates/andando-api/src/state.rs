use std::path::PathBuf;
use std::sync::Arc;

use andando_core::{CoreResult, SafetyPolicy, ServerMode};
use andando_db::SqliteStore;
use andando_llm::{DeepSeekProvider, GeminiProvider, MultiModelRouter, OllamaProvider};
use andando_notifier::{RealtimeEventBus, SmtpEmailNotifier};
use andando_scheduler::SchedulerEngine;
use andando_skills::FileSystemSkillRegistry;

use crate::auth::PairingManager;

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub host: String,
    pub port: u16,
    pub mode: ServerMode,
    pub data_dir: PathBuf,
    pub skills_dir: PathBuf,
    pub agents_dir: PathBuf,
    pub master_key: String,
    pub jwt_secret: String,
    pub daily_budget_usd: f64,
    pub deepseek_base_url: String,
    pub gemini_base_url: String,
    pub ollama_base_url: String,
    pub ollama_default_model: String,
}

impl AppConfig {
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
        }
    }
}

pub struct AppState {
    pub mode: ServerMode,
    pub public_base_url: String,
    pub store: Arc<SqliteStore>,
    pub skills: Arc<FileSystemSkillRegistry>,
    pub router: Arc<MultiModelRouter>,
    pub scheduler: Arc<SchedulerEngine>,
    pub events: RealtimeEventBus,
    pub pairing: PairingManager,
}

pub type SharedState = Arc<AppState>;

impl AppState {
    pub fn bootstrap(config: &AppConfig) -> CoreResult<SharedState> {
        let db_path = config.data_dir.join("andando.sqlite3");
        let store = Arc::new(SqliteStore::open(db_path, &config.master_key)?);
        let skills = Arc::new(FileSystemSkillRegistry::new(
            &config.skills_dir,
            &config.agents_dir,
        )?);

        let vault_port: Arc<dyn andando_core::SecretVaultPort> = store.clone();
        let deepseek = Arc::new(DeepSeekProvider::new(
            vault_port.clone(),
            &config.deepseek_base_url,
        )?);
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

        let mailer = Arc::new(SmtpEmailNotifier::new(vault_port));
        let scheduler = Arc::new(SchedulerEngine::new(
            store.clone(),
            store.clone(),
            skills.clone(),
            router.clone(),
            mailer,
            SafetyPolicy::new(),
        ));

        let pairing = PairingManager::new(&config.jwt_secret)?;
        let public_base_url = format!("http://{}:{}", config.host, config.port);

        Ok(Arc::new(Self {
            mode: config.mode,
            public_base_url,
            store,
            skills,
            router,
            scheduler,
            events: RealtimeEventBus::default(),
            pairing,
        }))
    }
}
