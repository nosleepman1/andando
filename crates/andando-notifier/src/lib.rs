//! # `andando-notifier` — Branded HTML SMTP, Telegram/Webhook Push & Realtime Event Bus
//!
//! Delivers dark-themed HTML executive summaries over STARTTLS SMTP ([`SmtpEmailNotifier`]),
//! broadcasts smartphone push alerts across Telegram & SSRF-safe webhooks ([`MultiChannelNotifier`]),
//! and emits live [`SystemEvent`] notifications to connected Desktop and Mobile WebSocket clients
//! via [`RealtimeEventBus`].
//!
//! ## Example
//!
//! ```rust
//! use andando_notifier::render_executive_email_html;
//!
//! let html = render_executive_email_html("Morning VPS Audit", "<p>All 6 containers healthy.</p>");
//! assert!(html.contains("Morning VPS Audit"));
//! ```

pub mod channels;
pub mod email;
pub mod events;

pub use channels::{
    validate_webhook_url, AlertFanoutResult, MultiChannelNotifier, TelegramNotifier,
    WebhookNotifier,
};
pub use email::{render_executive_email_html, SmtpEmailNotifier};
pub use events::{RealtimeEventBus, SystemEvent};

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use axum::routing::post;
    use axum::{Json, Router};
    use chrono::Utc;
    use serde_json::json;
    use tokio::net::TcpListener;

    use andando_core::{AutonomyTier, SecretVaultPort};
    use andando_db::SqliteStore;

    use super::*;

    #[test]
    fn renders_escaped_branded_html_report() {
        let html = render_executive_email_html(
            "Daily Digest <Rust & AI>",
            "<p>5 redesign leads ready.</p>",
        );
        assert!(html.contains("Daily Digest &lt;Rust &amp; AI&gt;"));
        assert!(html.contains("<p>5 redesign leads ready.</p>"));
        assert!(html.contains("Andando Autonomous Report"));
    }

    #[tokio::test]
    async fn realtime_event_bus_broadcasts_to_subscribers() {
        let bus = RealtimeEventBus::new(32);
        let mut rx = bus.subscribe();

        bus.publish(SystemEvent::ApprovalQueued {
            approval_id: "ap-1".into(),
            title: "Publish LinkedIn Post".into(),
            tier: AutonomyTier::OrangeApproval,
            timestamp: Utc::now(),
        });

        let received = rx.recv().await.expect("receive broadcast event");
        match received {
            SystemEvent::ApprovalQueued { approval_id, .. } => assert_eq!(approval_id, "ap-1"),
            _ => panic!("unexpected event variant"),
        }
    }

    #[test]
    fn webhook_validator_blocks_loopback_and_metadata_in_production_mode() {
        assert!(validate_webhook_url("http://127.0.0.1:8080/hook", false).is_err());
        assert!(validate_webhook_url("http://169.254.169.254/latest/meta-data", false).is_err());
        assert!(validate_webhook_url("https://192.168.1.10/hook", false).is_err());
        assert!(validate_webhook_url("https://discord.com/api/webhooks/123/abc", false).is_ok());
        assert!(validate_webhook_url("http://127.0.0.1:8080/hook", true).is_ok());
    }

    #[tokio::test]
    async fn multi_channel_notifier_broadcasts_to_telegram_and_webhook_mocks() {
        let app = Router::new()
            .route(
                "/bot12345:secret/sendMessage",
                post(|| async { Json(json!({ "ok": true })) }),
            )
            .route("/hook", post(|| async { Json(json!({ "status": "ok" })) }));

        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let store =
            Arc::new(SqliteStore::open_in_memory("notifier_test_master_secret_32b!").expect("db"));
        store
            .put_secret("TELEGRAM_BOT_TOKEN", "12345:secret")
            .expect("tg token");
        store
            .put_secret("TELEGRAM_CHAT_ID", "987654321")
            .expect("tg chat");
        store
            .put_secret("ALERT_WEBHOOK_URL", &format!("http://{addr}/hook"))
            .expect("webhook url");

        let tg =
            Arc::new(TelegramNotifier::new(store.clone(), format!("http://{addr}")).expect("tg"));
        let wh = Arc::new(WebhookNotifier::new(store.clone(), true).expect("wh"));
        let multi = MultiChannelNotifier::new(vec![tg, wh]);

        let outcomes = multi
            .broadcast("Cron Ready", "Nightly audit finished.")
            .await;
        assert_eq!(outcomes.len(), 2);
        assert!(outcomes.iter().all(|o| o.delivered));
    }
}
