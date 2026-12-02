//! GitHub REST v3 repository inspector, CI workflow monitor, and guarded PR automation.

use std::sync::Arc;
use std::time::Duration;

use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use andando_core::{
    ActionKind, ApprovalRepositoryPort, ApprovalRequest, ApprovalStatus, AutonomyTier, CoreError,
    CoreResult, SecretVaultPort,
};

/// Concise summary of an open or recently created GitHub Pull Request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitHubPullRequestSummary {
    /// Pull Request number (`#42`).
    pub number: u64,
    /// Pull Request title.
    pub title: String,
    /// Lifecycle state (`open`, `closed`).
    pub state: String,
    /// Browser URL on GitHub.
    pub html_url: String,
    /// Source feature branch.
    pub head_branch: String,
    /// Target base branch (e.g. `main`).
    pub base_branch: String,
}

/// Summary of a GitHub Actions workflow execution run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitHubWorkflowRunSummary {
    /// Unique workflow run ID.
    pub id: u64,
    /// Workflow display name (e.g. `Andando CI`).
    pub name: String,
    /// Execution status (`queued`, `in_progress`, `completed`).
    pub status: String,
    /// Final conclusion (`success`, `failure`, `cancelled`, or `None` while running).
    pub conclusion: Option<String>,
    /// Browser URL to inspect job logs.
    pub html_url: String,
}

/// Aggregated repository health, open PRs, and recent CI status returned to Desktop & Mobile UIs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitHubRepoDashboard {
    /// Canonical `owner/repo` identifier.
    pub full_name: String,
    /// Repository description, if set.
    pub description: Option<String>,
    /// Default branch name (`main`).
    pub default_branch: String,
    /// Stargazer count.
    pub stars: u64,
    /// Open issue count.
    pub open_issues: u64,
    /// Up to 10 open Pull Requests.
    pub open_prs: Vec<GitHubPullRequestSummary>,
    /// Up to 5 most recent GitHub Actions runs.
    pub recent_runs: Vec<GitHubWorkflowRunSummary>,
}

/// Validated specification for proposing or opening a GitHub Pull Request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequestProposal {
    /// Repository owner/organization slug.
    pub owner: String,
    /// Repository name slug.
    pub repo: String,
    /// Pull Request title.
    pub title: String,
    /// Source branch containing commits.
    pub head_branch: String,
    /// Target branch (typically `main`).
    pub base_branch: String,
    /// Markdown summary and test plan.
    pub body: String,
}

impl PullRequestProposal {
    /// Validates repository identifiers and branch/title fields to prevent URL/path injection.
    ///
    /// # Errors
    /// Returns [`CoreError::Validation`] if any slug contains invalid characters or blank titles.
    pub fn validate(&self) -> CoreResult<()> {
        validate_github_slug("owner", &self.owner)?;
        validate_github_slug("repo", &self.repo)?;
        if self.title.trim().is_empty() {
            return Err(CoreError::Validation("PR title cannot be empty".into()));
        }
        if self.head_branch.trim().is_empty() || self.base_branch.trim().is_empty() {
            return Err(CoreError::Validation(
                "head_branch and base_branch cannot be empty".into(),
            ));
        }
        Ok(())
    }
}

/// Validates a GitHub `owner` or `repo` identifier against SSRF/path-injection characters.
///
/// # Example
///
/// ```rust
/// use andando_devops::validate_github_slug;
///
/// assert!(validate_github_slug("owner", "nosleepman1").is_ok());
/// assert!(validate_github_slug("repo", "../../evil").is_err());
/// ```
pub fn validate_github_slug(field: &str, value: &str) -> CoreResult<()> {
    let trimmed = value.trim();
    let valid = !trimmed.is_empty()
        && trimmed != "."
        && trimmed != ".."
        && trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));

    if !valid {
        return Err(CoreError::Validation(format!(
            "invalid GitHub {field} identifier: '{value}'"
        )));
    }
    Ok(())
}

/// GitHub REST v3 client integrating encrypted `GITHUB_TOKEN` resolution and `OrangeApproval` PR gates.
pub struct GitHubConnector {
    vault: Arc<dyn SecretVaultPort>,
    approvals: Arc<dyn ApprovalRepositoryPort>,
    api_base_url: String,
    client: Client,
}

impl GitHubConnector {
    /// Creates a new [`GitHubConnector`] pointing at `api_base_url` (e.g. `https://api.github.com`).
    pub fn new(
        vault: Arc<dyn SecretVaultPort>,
        approvals: Arc<dyn ApprovalRepositoryPort>,
        api_base_url: impl Into<String>,
    ) -> CoreResult<Self> {
        let client = Client::builder()
            .timeout(Duration::from_secs(20))
            .user_agent("andando-agent-os/0.2")
            .build()
            .map_err(|e| CoreError::ProviderFailure {
                provider: "github".into(),
                reason: e.to_string(),
            })?;

        Ok(Self {
            vault,
            approvals,
            api_base_url: api_base_url.into().trim_end_matches('/').to_string(),
            client,
        })
    }

    /// Fetches repository metadata, open PRs, and recent GitHub Actions workflow runs (`GreenAuto`).
    pub async fn get_repo_dashboard(
        &self,
        owner: &str,
        repo: &str,
    ) -> CoreResult<GitHubRepoDashboard> {
        validate_github_slug("owner", owner)?;
        validate_github_slug("repo", repo)?;

        let repo_url = format!("{}/repos/{owner}/{repo}", self.api_base_url);
        let prs_url = format!(
            "{}/repos/{owner}/{repo}/pulls?state=open&per_page=10",
            self.api_base_url
        );
        let runs_url = format!(
            "{}/repos/{owner}/{repo}/actions/runs?per_page=5",
            self.api_base_url
        );

        let repo_json = self.get_json(&repo_url).await?;
        let prs_json = self.get_json(&prs_url).await.unwrap_or_else(|_| json!([]));
        let runs_json = self
            .get_json(&runs_url)
            .await
            .unwrap_or_else(|_| json!({ "workflow_runs": [] }));

        let open_prs = prs_json
            .as_array()
            .map(|arr| {
                arr.iter()
                    .map(|item| GitHubPullRequestSummary {
                        number: item["number"].as_u64().unwrap_or(0),
                        title: item["title"].as_str().unwrap_or_default().to_string(),
                        state: item["state"].as_str().unwrap_or("open").to_string(),
                        html_url: item["html_url"].as_str().unwrap_or_default().to_string(),
                        head_branch: item["head"]["ref"].as_str().unwrap_or_default().to_string(),
                        base_branch: item["base"]["ref"].as_str().unwrap_or_default().to_string(),
                    })
                    .collect()
            })
            .unwrap_or_default();

        let recent_runs = runs_json["workflow_runs"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .map(|run| GitHubWorkflowRunSummary {
                        id: run["id"].as_u64().unwrap_or(0),
                        name: run["name"].as_str().unwrap_or("Workflow").to_string(),
                        status: run["status"].as_str().unwrap_or("unknown").to_string(),
                        conclusion: run["conclusion"].as_str().map(ToString::to_string),
                        html_url: run["html_url"].as_str().unwrap_or_default().to_string(),
                    })
                    .collect()
            })
            .unwrap_or_default();

        Ok(GitHubRepoDashboard {
            full_name: repo_json["full_name"]
                .as_str()
                .unwrap_or(&format!("{owner}/{repo}"))
                .to_string(),
            description: repo_json["description"].as_str().map(ToString::to_string),
            default_branch: repo_json["default_branch"]
                .as_str()
                .unwrap_or("main")
                .to_string(),
            stars: repo_json["stargazers_count"].as_u64().unwrap_or(0),
            open_issues: repo_json["open_issues_count"].as_u64().unwrap_or(0),
            open_prs,
            recent_runs,
        })
    }

    /// Parks a validated [`PullRequestProposal`] into the `OrangeApproval` queue for 1-click consent.
    pub fn propose_pull_request(
        &self,
        proposal: &PullRequestProposal,
    ) -> CoreResult<ApprovalRequest> {
        proposal.validate()?;
        let preview = serde_json::to_string_pretty(proposal)
            .map_err(|e| CoreError::Validation(format!("PR proposal serialize error: {e}")))?;

        let pending = ApprovalRequest::new_pending(
            format!(
                "GitHub PR [{}/{}]: {}",
                proposal.owner, proposal.repo, proposal.title
            ),
            "devops-vps-operator",
            ActionKind::OpenGitHubPr,
            AutonomyTier::OrangeApproval,
            preview,
        );
        self.approvals.save_approval(&pending)?;
        Ok(pending)
    }

    /// Opens the Pull Request on GitHub after verifying its [`ApprovalRequest`] was approved.
    pub async fn execute_approved_pull_request(
        &self,
        approval_id: &str,
    ) -> CoreResult<GitHubPullRequestSummary> {
        let req = self
            .approvals
            .get_approval(approval_id)?
            .ok_or_else(|| CoreError::NotFound(format!("approval '{approval_id}' not found")))?;

        if req.status != ApprovalStatus::Approved {
            return Err(CoreError::Forbidden(
                "Pull Request cannot be created until approved".into(),
            ));
        }

        let proposal: PullRequestProposal = serde_json::from_str(&req.payload_preview)
            .map_err(|e| CoreError::Validation(format!("stored PR proposal invalid: {e}")))?;
        proposal.validate()?;

        let token = self.resolve_token().ok_or_else(|| {
            CoreError::Unauthorized("GITHUB_TOKEN is required to create Pull Requests".into())
        })?;

        let url = format!(
            "{}/repos/{}/{}/pulls",
            self.api_base_url, proposal.owner, proposal.repo
        );
        let resp = self
            .client
            .post(url)
            .header("Accept", "application/vnd.github+json")
            .bearer_auth(token)
            .json(&json!({
                "title": proposal.title,
                "head": proposal.head_branch,
                "base": proposal.base_branch,
                "body": proposal.body
            }))
            .send()
            .await
            .map_err(|e| CoreError::ProviderFailure {
                provider: "github".into(),
                reason: e.to_string(),
            })?;

        if !resp.status().is_success() {
            let status = resp.status();
            let detail = resp.text().await.unwrap_or_default();
            return Err(CoreError::ProviderFailure {
                provider: "github".into(),
                reason: format!("GitHub PR creation HTTP {status}: {detail}"),
            });
        }

        let created: Value = resp.json().await.map_err(|e| CoreError::ProviderFailure {
            provider: "github".into(),
            reason: format!("invalid GitHub PR JSON: {e}"),
        })?;

        Ok(GitHubPullRequestSummary {
            number: created["number"].as_u64().unwrap_or(0),
            title: created["title"].as_str().unwrap_or_default().to_string(),
            state: created["state"].as_str().unwrap_or("open").to_string(),
            html_url: created["html_url"].as_str().unwrap_or_default().to_string(),
            head_branch: proposal.head_branch,
            base_branch: proposal.base_branch,
        })
    }

    async fn get_json(&self, url: &str) -> CoreResult<Value> {
        let mut req = self
            .client
            .get(url)
            .header("Accept", "application/vnd.github+json");
        if let Some(token) = self.resolve_token() {
            req = req.bearer_auth(token);
        }

        let resp = req.send().await.map_err(|e| CoreError::ProviderFailure {
            provider: "github".into(),
            reason: e.to_string(),
        })?;

        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(CoreError::ProviderFailure {
                provider: "github".into(),
                reason: format!("HTTP {status}: {text}"),
            });
        }

        resp.json().await.map_err(|e| CoreError::ProviderFailure {
            provider: "github".into(),
            reason: format!("invalid GitHub JSON: {e}"),
        })
    }

    fn resolve_token(&self) -> Option<String> {
        if let Ok(Some(t)) = self.vault.get_secret("GITHUB_TOKEN") {
            if !t.trim().is_empty() {
                return Some(t);
            }
        }
        std::env::var("GITHUB_TOKEN")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    }
}
