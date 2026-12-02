#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::Arc;

use tokio::net::TcpListener;
use tracing::{info, warn};

use andando_api::{build_router, AppConfig, AppState};

fn spawn_embedded_engine() {
    tauri::async_runtime::spawn(async move {
        let config = AppConfig::from_env();
        let bind_addr = format!("{}:{}", config.host, config.port);

        let listener = match TcpListener::bind(&bind_addr).await {
            Ok(l) => l,
            Err(_) => {
                info!(
                    address = %bind_addr,
                    "Local Andando daemon already listening; Desktop shell attaching to existing engine"
                );
                return;
            }
        };

        let state = match AppState::bootstrap(&config) {
            Ok(s) => s,
            Err(err) => {
                warn!(error = %err, "Failed bootstrapping embedded Andando engine");
                return;
            }
        };

        let _cron_handle = Arc::clone(&state.scheduler).spawn_background_loop();
        let router = build_router(state);

        if let Err(err) = axum::serve(listener, router).await {
            warn!(error = %err, "Embedded Andando HTTP server stopped");
        }
    });
}

fn main() {
    tauri::Builder::default()
        .setup(|_app| {
            spawn_embedded_engine();
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running Andando Tauri desktop application");
}
