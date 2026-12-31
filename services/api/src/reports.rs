use crate::{
    conditions::BoxFuture,
    matcher::{CatalogIds, encode_hex_prefix},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

pub const MIN_REPORT_MESSAGE_LEN: usize = 10;
pub const MAX_REPORT_MESSAGE_LEN: usize = 1500;
const MAX_REPORT_TITLE_LEN: usize = 120;
const MAX_PAGE_PATH_LEN: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReportTargetKind {
    Route,
    Place,
    Post,
    General,
}

impl ReportTargetKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Route => "route",
            Self::Place => "place",
            Self::Post => "post",
            Self::General => "general",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Route => "Route",
            Self::Place => "Stop / Place",
            Self::Post => "Blog Post",
            Self::General => "Site / General",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReportCategory {
    RoadClosure,
    MapGpx,
    OutdatedInfo,
    PlaceClosed,
    WrongLocation,
    SiteBug,
    Suggestion,
    Other,
}

impl ReportCategory {
    pub fn label(self) -> &'static str {
        match self {
            Self::RoadClosure => "Road closed / construction",
            Self::MapGpx => "Map line or GPX issue",
            Self::OutdatedInfo => "Outdated info / surface",
            Self::PlaceClosed => "Closed or wrong hours",
            Self::WrongLocation => "Wrong pin or address",
            Self::SiteBug => "Bug on site or map",
            Self::Suggestion => "Suggestion",
            Self::Other => "Other",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct CreateReportRequest {
    pub kind: ReportTargetKind,
    #[serde(default)]
    pub id: Option<String>,
    pub category: ReportCategory,
    pub message: String,
    #[serde(default)]
    pub page_path: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateReportResponse {
    pub status: String,
    pub issue_number: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issue_url: Option<String>,
}

#[derive(Clone, Debug)]
pub struct PreparedIssue {
    pub title: String,
    pub body: String,
    pub labels: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct SubmittedReport {
    pub issue_number: u64,
    pub issue_url: Option<String>,
}

#[derive(Debug)]
pub enum ReportValidationError {
    BadRequest(String),
    NotFound(String),
}

pub trait ReportSink: Send + Sync {
    fn submit_report<'a>(
        &'a self,
        issue: PreparedIssue,
    ) -> BoxFuture<'a, anyhow::Result<SubmittedReport>>;
}

pub fn prepare_issue(
    req: &CreateReportRequest,
    catalog_ids: &CatalogIds,
    site_url: &str,
    reporter_uid: &str,
    reporter_name: &str,
    reporter_bike: Option<&str>,
) -> Result<PreparedIssue, ReportValidationError> {
    let cleaned_msg = sanitize_report_message(&req.message);
    let msg_len = cleaned_msg.chars().count();
    if msg_len < MIN_REPORT_MESSAGE_LEN {
        return Err(ReportValidationError::BadRequest(format!(
            "message must be at least {MIN_REPORT_MESSAGE_LEN} characters"
        )));
    }
    if msg_len > MAX_REPORT_MESSAGE_LEN {
        return Err(ReportValidationError::BadRequest(format!(
            "message must be at most {MAX_REPORT_MESSAGE_LEN} characters"
        )));
    }

    let (target_label, default_path) = match req.kind {
        ReportTargetKind::General => ("General".to_string(), "/".to_string()),
        ReportTargetKind::Route | ReportTargetKind::Place | ReportTargetKind::Post => {
            let id = req
                .id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    ReportValidationError::BadRequest(
                        "id is required for route, place, or post reports".into(),
                    )
                })?;
            let Some(title) = catalog_ids.title_for(req.kind.as_str(), id) else {
                return Err(ReportValidationError::NotFound(format!(
                    "{} '{}' not found",
                    req.kind.as_str(),
                    id
                )));
            };
            let path = match req.kind {
                ReportTargetKind::Route => format!("/routes/{id}/"),
                ReportTargetKind::Place => format!("/places/{id}/"),
                ReportTargetKind::Post => format!("/blog/{id}/"),
                ReportTargetKind::General => "/".to_string(),
            };
            (sanitize_single_line(title), path)
        }
    };

    let page_path = match req
        .page_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) => {
            if !is_safe_page_path(raw) {
                return Err(ReportValidationError::BadRequest(
                    "page_path must start with '/' and contain only safe URL characters".into(),
                ));
            }
            raw.to_string()
        }
        None => default_path,
    };

    let raw_title = format!("[Rider Report] {}: {}", req.category.label(), target_label);
    let title = truncate_chars(&raw_title, MAX_REPORT_TITLE_LEN);

    let safe_name = sanitize_single_line(reporter_name);
    let reporter_display = match reporter_bike
        .map(sanitize_single_line)
        .filter(|b| !b.is_empty())
    {
        Some(bike) => format!("{safe_name} ({bike})"),
        None => safe_name,
    };
    let reporter_ref = anonymized_ref(reporter_uid);
    let base_url = site_url.trim_end_matches('/');
    let full_url = format!("{base_url}{page_path}");

    let quoted_message = neutralize_github_mentions(&cleaned_msg)
        .lines()
        .map(|line| {
            if line.is_empty() {
                ">".to_string()
            } else {
                format!("> {line}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n");

    let target_id_line = req
        .id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && req.kind != ReportTargetKind::General)
        .map(|id| format!("- **ID:** `{id}`\n"))
        .unwrap_or_default();

    let body = format!(
        "Submitted through the Ride Atlas in-app report form.\n\n\
        - **Category:** {}\n\
        - **Target:** {} ({})\n\
        {target_id_line}- **Page:** {full_url}\n\
        - **Reporter:** {reporter_display} (ref `{reporter_ref}`)\n\n\
        ### Message\n\n\
        {quoted_message}\n",
        req.category.label(),
        req.kind.label(),
        target_label,
    );

    Ok(PreparedIssue {
        title,
        body,
        labels: vec!["rider-report".to_string()],
    })
}

pub fn sanitize_report_message(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch == '\n' {
            out.push('\n');
        } else if ch == '\r' {
            continue;
        } else if ch == '\t' {
            out.push(' ');
        } else if !ch.is_control() {
            out.push(ch);
        }
    }
    out.trim().to_string()
}

pub fn sanitize_single_line(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn is_safe_page_path(path: &str) -> bool {
    path.starts_with('/')
        && !path.starts_with("//")
        && path.len() <= MAX_PAGE_PATH_LEN
        && path.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || matches!(
                    b,
                    b'/' | b'-' | b'_' | b'.' | b'?' | b'&' | b'=' | b'%' | b'#'
                )
        })
}

fn anonymized_ref(uid: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"ride-atlas-report-ref-v1:");
    hasher.update(uid.as_bytes());
    encode_hex_prefix(&hasher.finalize(), 4)
}

/// Wraps GitHub `@handle` tokens in inline code so rider reports cannot ping arbitrary users.
pub fn neutralize_github_mentions(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len() + 8);
    let mut i = 0;
    while i < bytes.len() {
        let ch = input[i..].chars().next().unwrap();
        if ch == '@' {
            let prev_is_ident = if i == 0 {
                false
            } else {
                let prev = input[..i].chars().next_back().unwrap();
                prev.is_ascii_alphanumeric() || prev == '_' || prev == '`'
            };
            let after = &input[i + 1..];
            let handle_len = after
                .bytes()
                .take_while(|b| b.is_ascii_alphanumeric() || *b == b'-' || *b == b'/')
                .count();
            if !prev_is_ident && handle_len > 0 {
                let handle = &after[..handle_len];
                out.push('`');
                out.push('@');
                out.push_str(handle);
                out.push('`');
                i += 1 + handle_len;
                continue;
            }
        }
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

pub struct GitHubIssuesReportSink {
    token: String,
    repository: String,
    endpoint: String,
    client: reqwest::Client,
}

impl GitHubIssuesReportSink {
    pub fn new(token: String, repository: String) -> anyhow::Result<Self> {
        let repo = repository.trim().trim_matches('/').to_string();
        let parts: Vec<&str> = repo.split('/').collect();
        if parts.len() != 2 || parts.iter().any(|p| p.is_empty()) {
            anyhow::bail!("GITHUB_REPOSITORY must be formatted as owner/repo");
        }
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(10))
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        let endpoint = format!("https://api.github.com/repos/{repo}/issues");
        Ok(Self {
            token,
            repository: repo,
            endpoint,
            client,
        })
    }

    pub fn repository(&self) -> &str {
        &self.repository
    }

    async fn post_issue(
        &self,
        title: &str,
        body: &str,
        labels: Option<&[String]>,
    ) -> anyhow::Result<reqwest::Response> {
        let payload = match labels {
            Some(l) if !l.is_empty() => serde_json::json!({
                "title": title,
                "body": body,
                "labels": l,
            }),
            _ => serde_json::json!({
                "title": title,
                "body": body,
            }),
        };

        let resp = self
            .client
            .post(&self.endpoint)
            .bearer_auth(&self.token)
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .header("User-Agent", "ride-atlas-api")
            .json(&payload)
            .send()
            .await?;
        Ok(resp)
    }
}

#[derive(Deserialize)]
struct GitHubIssueCreated {
    number: u64,
    #[serde(default)]
    html_url: Option<String>,
}

impl ReportSink for GitHubIssuesReportSink {
    fn submit_report<'a>(
        &'a self,
        issue: PreparedIssue,
    ) -> BoxFuture<'a, anyhow::Result<SubmittedReport>> {
        Box::pin(async move {
            let mut resp = self
                .post_issue(&issue.title, &issue.body, Some(&issue.labels))
                .await?;
            // Retry once without labels if the repository rejects the label name.
            if resp.status() == reqwest::StatusCode::UNPROCESSABLE_ENTITY
                && !issue.labels.is_empty()
            {
                resp = self.post_issue(&issue.title, &issue.body, None).await?;
            }
            if !resp.status().is_success() {
                let status = resp.status();
                let err_text = resp.text().await.unwrap_or_default();
                let snippet = truncate_chars(&err_text, 240);
                anyhow::bail!("GitHub Issues API returned HTTP {status}: {snippet}");
            }
            let created: GitHubIssueCreated = resp.json().await?;
            Ok(SubmittedReport {
                issue_number: created.number,
                issue_url: created.html_url,
            })
        })
    }
}

#[derive(Default)]
pub struct InMemoryReportSink {
    next_number: AtomicU64,
    issues: Mutex<Vec<PreparedIssue>>,
}

impl InMemoryReportSink {
    pub fn new() -> Self {
        Self {
            next_number: AtomicU64::new(1),
            issues: Mutex::new(Vec::new()),
        }
    }

    pub fn submitted(&self) -> Vec<PreparedIssue> {
        self.issues.lock().expect("report sink mutex").clone()
    }
}

impl ReportSink for InMemoryReportSink {
    fn submit_report<'a>(
        &'a self,
        issue: PreparedIssue,
    ) -> BoxFuture<'a, anyhow::Result<SubmittedReport>> {
        Box::pin(async move {
            let num = self.next_number.fetch_add(1, Ordering::Relaxed);
            self.issues.lock().expect("report sink mutex").push(issue);
            Ok(SubmittedReport {
                issue_number: num,
                issue_url: None,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neutralizes_github_mentions_without_breaking_emails() {
        assert_eq!(
            neutralize_github_mentions("Hey @octocat and @org/team check foo@bar.com"),
            "Hey `@octocat` and `@org/team` check foo@bar.com"
        );
        assert_eq!(
            neutralize_github_mentions("Already `@safe` mention"),
            "Already `@safe` mention"
        );
    }

    #[test]
    fn prepares_structured_issue_without_raw_uid() {
        let mut catalog = CatalogIds::default();
        catalog.routes.insert(
            "willow-city-loop".to_string(),
            "Willow City Loop".to_string(),
        );
        let req = CreateReportRequest {
            kind: ReportTargetKind::Route,
            id: Some("willow-city-loop".to_string()),
            category: ReportCategory::RoadClosure,
            message: "Bridge closed near mile 4, ping @someone please.".to_string(),
            page_path: Some("/routes/willow-city-loop/".to_string()),
        };

        let issue = prepare_issue(
            &req,
            &catalog,
            "https://ride.v79tx.com",
            "secret-uid-12345",
            "Alex",
            Some("BMW R1250GS"),
        )
        .expect("should build issue");

        assert_eq!(
            issue.title,
            "[Rider Report] Road closed / construction: Willow City Loop"
        );
        assert!(issue.body.contains("Alex (BMW R1250GS)"));
        assert!(issue.body.contains("`@someone`"));
        assert!(!issue.body.contains("secret-uid-12345"));
        assert!(
            issue
                .body
                .contains("https://ride.v79tx.com/routes/willow-city-loop/")
        );
    }

    #[test]
    fn rejects_short_message_and_unknown_target() {
        let catalog = CatalogIds::default();
        let short = CreateReportRequest {
            kind: ReportTargetKind::General,
            id: None,
            category: ReportCategory::SiteBug,
            message: "Too short".to_string(),
            page_path: None,
        };
        assert!(matches!(
            prepare_issue(&short, &catalog, "https://ride.v79tx.com", "u1", "R", None),
            Err(ReportValidationError::BadRequest(_))
        ));

        let missing = CreateReportRequest {
            kind: ReportTargetKind::Route,
            id: Some("no-such-route".to_string()),
            category: ReportCategory::MapGpx,
            message: "The GPX file has a gap near the river crossing.".to_string(),
            page_path: None,
        };
        assert!(matches!(
            prepare_issue(
                &missing,
                &catalog,
                "https://ride.v79tx.com",
                "u1",
                "R",
                None
            ),
            Err(ReportValidationError::NotFound(_))
        ));
    }
}
