use std::sync::Arc;

use async_trait::async_trait;
use chrono::Utc;
use lettre::message::{header::ContentType, Mailbox};
use lettre::transport::smtp::authentication::Credentials;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
use tracing::info;

use andando_core::{CoreError, CoreResult, EmailNotifierPort, SecretVaultPort};

#[must_use]
pub fn render_executive_email_html(subject: &str, inner_html: &str) -> String {
    let safe_subject = subject
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let generated_at = Utc::now().format("%Y-%m-%d %H:%M UTC");

    format!(
        "<!DOCTYPE html><html><body style=\"font-family:Inter,Arial,sans-serif;background:#090d16;color:#f8fafc;padding:24px;\">\
         <div style=\"max-width:680px;margin:0 auto;background:#111827;border:1px solid #1f2937;border-radius:12px;padding:24px;\">\
         <div style=\"color:#10b981;font-size:12px;font-weight:700;text-transform:uppercase;\">Andando Autonomous Report</div>\
         <h1 style=\"font-size:20px;margin:8px 0 16px;\">{safe_subject}</h1>\
         <div style=\"line-height:1.6;color:#e2e8f0;\">{inner_html}</div>\
         <hr style=\"border:none;border-top:1px solid #1f2937;margin:24px 0 12px;\"/>\
         <div style=\"font-size:12px;color:#94a3b8;\">Generated automatically by Andando at {generated_at}</div>\
         </div></body></html>"
    )
}

pub struct SmtpEmailNotifier {
    vault: Arc<dyn SecretVaultPort>,
}

impl SmtpEmailNotifier {
    #[must_use]
    pub fn new(vault: Arc<dyn SecretVaultPort>) -> Self {
        Self { vault }
    }

    fn read_setting(&self, key: &str) -> Option<String> {
        if let Ok(Some(v)) = self.vault.get_secret(key) {
            if !v.trim().is_empty() {
                return Some(v);
            }
        }
        std::env::var(key)
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
    }
}

#[async_trait]
impl EmailNotifierPort for SmtpEmailNotifier {
    async fn send_html_report(&self, subject: &str, html_body: &str) -> CoreResult<()> {
        let Some(host) = self.read_setting("SMTP_HOST") else {
            info!(subject = %subject, "SMTP_HOST not configured; skipping outbound email in local mode");
            return Err(CoreError::NotificationFailure(
                "SMTP_HOST is not configured".into(),
            ));
        };

        let port: u16 = self
            .read_setting("SMTP_PORT")
            .and_then(|p| p.parse().ok())
            .unwrap_or(587);
        let from_raw = self
            .read_setting("SMTP_FROM")
            .unwrap_or_else(|| "andando@localhost".to_string());
        let to_raw = self.read_setting("REPORT_RECIPIENT_EMAIL").ok_or_else(|| {
            CoreError::NotificationFailure("REPORT_RECIPIENT_EMAIL is not configured".into())
        })?;

        let from_box: Mailbox = from_raw
            .parse()
            .map_err(|e| CoreError::NotificationFailure(format!("invalid SMTP_FROM: {e}")))?;
        let to_box: Mailbox = to_raw.parse().map_err(|e| {
            CoreError::NotificationFailure(format!("invalid REPORT_RECIPIENT_EMAIL: {e}"))
        })?;

        let wrapped = render_executive_email_html(subject, html_body);
        let email = Message::builder()
            .from(from_box)
            .to(to_box)
            .subject(subject)
            .header(ContentType::TEXT_HTML)
            .body(wrapped)
            .map_err(|e| CoreError::NotificationFailure(format!("email build error: {e}")))?;

        let mut builder = AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&host)
            .map_err(|e| CoreError::NotificationFailure(format!("SMTP relay error: {e}")))?
            .port(port);

        if let (Some(user), Some(pass)) = (
            self.read_setting("SMTP_USERNAME"),
            self.read_setting("SMTP_PASSWORD"),
        ) {
            builder = builder.credentials(Credentials::new(user, pass));
        }

        let mailer = builder.build();
        mailer
            .send(email)
            .await
            .map_err(|e| CoreError::NotificationFailure(format!("SMTP send failed: {e}")))?;

        Ok(())
    }
}
