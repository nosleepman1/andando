#![allow(clippy::expect_used)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{json, Value};
use tokio::net::TcpListener;
use tower::ServiceExt;
use uuid::Uuid;

use andando_api::{build_router, AppConfig, AppState};
use andando_core::{SecretVaultPort, ServerMode};

async fn spawn_phase3_mock_world() -> (String, String) {
    let call_idx = Arc::new(AtomicUsize::new(0));
    let call_clone = Arc::clone(&call_idx);

    let mock_ollama = Router::new().route(
        "/api/chat",
        post(move || {
            let step = call_clone.fetch_add(1, Ordering::SeqCst);
            async move {
                let content = if step < 2 {
                    "Bonjour, suite à notre audit de votre site, voici nos recommandations.".to_string()
                } else {
                    json!({
                        "topic_summary": "Rust 2026 Autonomous Agents",
                        "article_title": "Autonomous Rust Daemons on 20MB VPS",
                        "article_markdown": "# Autonomous Rust Daemons\n\nFull technical deep dive.",
                        "linkedin_post": "We cut our AI agent RAM footprint by 98% with Rust."
                    })
                    .to_string()
                };
                Json(json!({
                    "message": { "content": content },
                    "prompt_eval_count": 100,
                    "eval_count": 120
                }))
            }
        }),
    );

    let mock_world = Router::new()
        .route(
            "/legacy-clinic",
            get(|| async {
                "<html><body><table><tr><td><table><tr><td>Clinique</td></tr></table></td></tr></table></body></html>"
            }),
        )
        .route(
            "/jobs.xml",
            get(|| async {
                r#"<rss version="2.0"><channel><item>
                    <title>Lead NestJS &amp; Rust Backend Architect</title>
                    <link>https://jobs.example.com/lead-rust-nestjs</link>
                    <description>Clean Architecture, Laravel migration, AWS.</description>
                </item></channel></rss>"#
            }),
        )
        .route(
            "/news.xml",
            get(|| async {
                r#"<rss version="2.0"><channel><item>
                    <title>Axum &amp; Tauri v2 Ecosystem Update</title>
                    <link>https://news.example.com/axum-tauri</link>
                    <description>Lightweight hybrid apps.</description>
                </item></channel></rss>"#
            }),
        )
        .route(
            "/v2/ugcPosts",
            post(|| async { Json(json!({ "id": "urn:li:share:99887766" })) }),
        );

    let l1 = TcpListener::bind("127.0.0.1:0").await.expect("bind ollama");
    let ollama_url = format!("http://{}", l1.local_addr().expect("addr"));
    tokio::spawn(async move {
        let _ = axum::serve(l1, mock_ollama).await;
    });

    let l2 = TcpListener::bind("127.0.0.1:0").await.expect("bind world");
    let world_url = format!("http://{}", l2.local_addr().expect("addr"));
    tokio::spawn(async move {
        let _ = axum::serve(l2, mock_world).await;
    });

    (ollama_url, world_url)
}

#[tokio::test]
async fn phase3_growth_websites_jobs_editorial_and_linkedin_publish_routes_succeed() {
    let (ollama_url, world_url) = spawn_phase3_mock_world().await;

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("root")
        .to_path_buf();
    let temp_dir = std::env::temp_dir().join(format!("andando-p3-e2e-{}", Uuid::new_v4()));

    let cfg = AppConfig {
        host: "127.0.0.1".into(),
        port: 4747,
        mode: ServerMode::Local,
        data_dir: temp_dir.join("data"),
        skills_dir: root.join("skills"),
        agents_dir: root.join("agents"),
        master_key: "andando_phase3_e2e_master_secret_32b!".into(),
        jwt_secret: "andando_phase3_e2e_jwt_secret_32_bytes!".into(),
        daily_budget_usd: 5.0,
        deepseek_base_url: "http://127.0.0.1:9".into(),
        gemini_base_url: "http://127.0.0.1:9".into(),
        ollama_base_url: ollama_url,
        ollama_default_model: "qwen2.5-coder:7b".into(),
        github_api_base_url: "https://api.github.com".into(),
        linkedin_api_base_url: world_url.clone(),
        telegram_api_base_url: "https://api.telegram.org".into(),
        allow_loopback_targets: true,
    };

    let state = AppState::bootstrap(&cfg).expect("bootstrap phase3");
    state
        .store
        .put_secret("LINKEDIN_ACCESS_TOKEN", "li_e2e_secret")
        .expect("li token");
    state
        .store
        .put_secret("LINKEDIN_AUTHOR_URN", "urn:li:person:nosleepman1")
        .expect("li urn");

    let app = build_router(Arc::clone(&state));

    // 1. Audit client website & queue outreach
    let audit_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/growth/websites/audit")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "urls": [format!("{world_url}/legacy-clinic")],
                        "queue_outreach_approvals": true,
                        "send_email_digest": false
                    })
                    .to_string(),
                ))
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(audit_resp.status(), StatusCode::OK);

    // 2. Match RSS job feed & queue application
    let jobs_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/growth/jobs/match")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "feed_url": format!("{world_url}/jobs.xml"),
                        "keywords": [],
                        "min_score": 30,
                        "queue_applications": true
                    })
                    .to_string(),
                ))
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(jobs_resp.status(), StatusCode::OK);

    // 3. Generate Editorial Markdown article on disk & queue LinkedIn post
    let articles_dir = temp_dir.join("articles");
    let ed_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/content/editorial/generate")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "feed_urls": [format!("{world_url}/news.xml")],
                        "custom_topic": "Rust AI OS",
                        "output_dir": articles_dir.to_string_lossy(),
                        "send_email_digest": false
                    })
                    .to_string(),
                ))
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(ed_resp.status(), StatusCode::OK);
    let ed_bytes = axum::body::to_bytes(ed_resp.into_body(), 65536)
        .await
        .expect("bytes");
    let ed_json: Value = serde_json::from_slice(&ed_bytes).expect("json");
    let li_approval_id = ed_json["data"]["queued_linkedin_approval_id"]
        .as_str()
        .expect("approval id")
        .to_string();
    let saved_md = ed_json["data"]["saved_article_path"]
        .as_str()
        .expect("saved md");
    assert!(PathBuf::from(saved_md).is_file());

    // 4. Approve LinkedIn post in 1 click -> Publish to LinkedIn UGC API
    let _ = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/approvals/{li_approval_id}/decide"))
                .header("content-type", "application/json")
                .body(Body::from(json!({ "approve": true }).to_string()))
                .expect("req"),
        )
        .await
        .expect("resp");

    let pub_resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/content/linkedin/{li_approval_id}/publish"))
                .body(Body::empty())
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(pub_resp.status(), StatusCode::OK);

    let _ = std::fs::remove_dir_all(temp_dir);
}
