//! # `andando-notifier` — Branded HTML SMTP Reporter & Realtime Event Bus
//!
//! Delivers dark-themed HTML executive summaries over STARTTLS SMTP ([`SmtpEmailNotifier`]) and
//! broadcasts live [`SystemEvent`] notifications to connected Desktop and Mobile WebSocket clients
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

pub mod email;
pub mod events;

pub use email::{render_executive_email_html, SmtpEmailNotifier};
pub use events::{RealtimeEventBus, SystemEvent};

#[cfg(test)]
mod tests {
    use chrono::Utc;

    use andando_core::AutonomyTier;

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
}
