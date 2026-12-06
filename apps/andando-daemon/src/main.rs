use std::sync::Arc;

use anyhow::{Context, Result};
use tokio::net::TcpListener;
use tracing::info;
use tracing_subscriber::EnvFilter;

use andando_api::{build_router, AppConfig, AppState};

fn load_dotenv_if_present() {
    let Ok(raw) = std::fs::read_to_string(".env") else {
        return;
    };
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            let key = k.trim();
            let val = v.trim().trim_matches('"');
            if !key.is_empty() && std::env::var_os(key).is_none() {
                std::env::set_var(key, val);
            }
        }
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    load_dotenv_if_present();

    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let config = AppConfig::from_env();
    let bind_addr = format!("{}:{}", config.host, config.port);
    let state = AppState::bootstrap(&config).context("failed to bootstrap Andando engine")?;

    let _cron_handle = Arc::clone(&state.scheduler).spawn_background_loop();
    let _tg_handle = andando_api::telegram_bot::spawn_telegram_polling_loop(Arc::clone(&state));

    let router = build_router(state);
    let listener = TcpListener::bind(&bind_addr)
        .await
        .with_context(|| format!("failed binding TCP listener on {bind_addr}"))?;

    info!(
        address = %bind_addr,
        mode = ?config.mode,
        "Andando hybrid engine online (REST + WebSocket + 24/7 Cron)"
    );

    axum_serve(listener, router).await
}

async fn axum_serve(listener: TcpListener, router: axum::Router) -> Result<()> {
    axum::serve(listener, router)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
            info!("Shutdown signal received; stopping Andando daemon cleanly.");
        })
        .await
        .context("Andando HTTP server terminated with error")
}
