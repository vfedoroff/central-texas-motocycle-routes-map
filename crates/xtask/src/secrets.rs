use anyhow::{Context, Result, bail};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub file: String,
    pub line: Option<usize>,
    pub rule: &'static str,
}

const BINARY_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "webp", "gif", "ico", "svg", "woff", "woff2", "ttf", "otf", "wasm",
    "mp4", "webm", "pdf", "zip", "gz", "gpx",
];

pub fn check_forbidden_filename(rel_path: &str) -> Option<&'static str> {
    let normalized = rel_path.replace('\\', "/");
    let lower = normalized.to_ascii_lowercase();
    let file_name = lower.rsplit('/').next().unwrap_or(&lower);

    if file_name == ".env" || (file_name.starts_with(".env.") && file_name != ".env.example") {
        return Some("forbidden environment file (.env*)");
    }
    if file_name == ".firebaserc" {
        return Some("forbidden local Firebase project config (.firebaserc)");
    }
    if file_name == ".secrets"
        || file_name == "google-services.json"
        || file_name == "googleservice-info.plist"
        || file_name == "application_default_credentials.json"
    {
        return Some("forbidden cloud/mobile credentials file");
    }
    if (file_name.contains("service-account")
        || file_name.contains("service_account")
        || file_name.contains("credentials"))
        && file_name.ends_with(".json")
    {
        return Some("forbidden JSON credentials/service-account file");
    }
    if lower.starts_with("config/") && file_name.ends_with(".local.json") {
        return Some("forbidden local config override");
    }

    let ext = file_name.rsplit('.').next().unwrap_or("");
    if matches!(
        ext,
        "pem"
            | "key"
            | "p8"
            | "p12"
            | "pfx"
            | "jks"
            | "keystore"
            | "mobileprovision"
            | "tfstate"
            | "tfplan"
    ) || (ext == "tfvars" && file_name != "terraform.tfvars.example")
        || file_name.ends_with(".tfstate.backup")
    {
        return Some("forbidden key/certificate/state file");
    }

    None
}

pub fn scan_text(rel_path: &str, content: &str) -> Vec<Finding> {
    let mut findings = Vec::new();
    let private_key_markers = [
        concat!("-----BEGIN ", "PRIVATE KEY-----"),
        concat!("-----BEGIN ", "RSA PRIVATE KEY-----"),
        concat!("-----BEGIN ", "EC PRIVATE KEY-----"),
        concat!("-----BEGIN ", "OPENSSH PRIVATE KEY-----"),
        concat!("-----BEGIN ", "PGP PRIVATE KEY BLOCK-----"),
    ];
    let gcp_sa_email_marker = concat!("gserviceaccount", ".com");
    let gcp_type_key = concat!("\"type\"", ": \"service_account\"");
    let gcp_type_key_compact = concat!("\"type\":\"service_", "account\"");
    let google_api_prefix = concat!("AI", "za");
    let cloud_run_suffix = concat!(".a.run", ".app");
    let firebase_db_suffix = concat!(".firebaseio", ".com");
    let firebase_app_suffix = concat!(".firebaseapp", ".com");
    let firebase_web_suffix = concat!(".web", ".app");
    let stripe_live = concat!("sk_", "live_");
    let stripe_restricted = concat!("rk_", "live_");
    let slack_bot = concat!("xox", "b-");
    let slack_user = concat!("xox", "p-");
    let aws_akid = concat!("AK", "IA");
    let aws_temp = concat!("AS", "IA");

    for (idx, line) in content.lines().enumerate() {
        let line_no = idx + 1;
        let trimmed = line.trim();
        let lower = trimmed.to_ascii_lowercase();

        if private_key_markers.iter().any(|m| line.contains(m)) {
            findings.push(Finding {
                file: rel_path.to_string(),
                line: Some(line_no),
                rule: "private key header detected",
            });
            continue;
        }

        if line.contains(gcp_type_key)
            || line.contains(gcp_type_key_compact)
            || (line.contains(gcp_sa_email_marker)
                && !lower.contains("example")
                && !line.contains("securetoken@system.gserviceaccount.com"))
        {
            findings.push(Finding {
                file: rel_path.to_string(),
                line: Some(line_no),
                rule: "GCP service account credential/email detected",
            });
        }

        if contains_token_after_prefix(line, google_api_prefix, 35, is_url_token_char)
            && !lower.contains("example")
        {
            findings.push(Finding {
                file: rel_path.to_string(),
                line: Some(line_no),
                rule: "Google API key pattern detected",
            });
        }

        if has_github_token(line) {
            findings.push(Finding {
                file: rel_path.to_string(),
                line: Some(line_no),
                rule: "GitHub personal access/app token detected",
            });
        }

        if has_exact_alnum_token(line, aws_akid, 16) || has_exact_alnum_token(line, aws_temp, 16) {
            findings.push(Finding {
                file: rel_path.to_string(),
                line: Some(line_no),
                rule: "AWS access key ID detected",
            });
        }

        if contains_token_after_prefix(line, stripe_live, 16, is_alnum_or_underscore)
            || contains_token_after_prefix(line, stripe_restricted, 16, is_alnum_or_underscore)
            || contains_token_after_prefix(line, slack_bot, 16, is_slack_char)
            || contains_token_after_prefix(line, slack_user, 16, is_slack_char)
        {
            findings.push(Finding {
                file: rel_path.to_string(),
                line: Some(line_no),
                rule: "third-party secret token detected",
            });
        }

        if !lower.contains("example")
            && !line.contains('<')
            && (line.contains(cloud_run_suffix)
                || line.contains(firebase_db_suffix)
                || line.contains(firebase_app_suffix)
                || line.contains(firebase_web_suffix))
        {
            findings.push(Finding {
                file: rel_path.to_string(),
                line: Some(line_no),
                rule: "private Cloud Run / Firebase hosting URL detected",
            });
        }
    }

    findings
}

fn is_url_token_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'-' || b == b'_'
}

fn is_alnum_or_underscore(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn is_slack_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'-'
}

fn contains_token_after_prefix(
    line: &str,
    prefix: &str,
    min_len: usize,
    pred: fn(u8) -> bool,
) -> bool {
    let mut start = 0;
    while let Some(pos) = line[start..].find(prefix) {
        let abs = start + pos;
        let boundary_ok = abs == 0 || !line.as_bytes()[abs - 1].is_ascii_alphanumeric();
        if boundary_ok {
            let tail = &line.as_bytes()[abs + prefix.len()..];
            let count = tail.iter().take_while(|&&b| pred(b)).count();
            if count >= min_len {
                return true;
            }
        }
        start = abs + prefix.len();
    }
    false
}

fn has_exact_alnum_token(line: &str, prefix: &str, exact_len: usize) -> bool {
    let mut start = 0;
    while let Some(pos) = line[start..].find(prefix) {
        let abs = start + pos;
        let before_ok = abs == 0 || !line.as_bytes()[abs - 1].is_ascii_alphanumeric();
        if before_ok {
            let tail = &line.as_bytes()[abs + prefix.len()..];
            let count = tail
                .iter()
                .take_while(|&&b| b.is_ascii_uppercase() || b.is_ascii_digit())
                .count();
            if count == exact_len {
                return true;
            }
        }
        start = abs + prefix.len();
    }
    false
}

fn has_github_token(line: &str) -> bool {
    let prefixes = [
        concat!("gh", "p_"),
        concat!("gh", "o_"),
        concat!("gh", "u_"),
        concat!("gh", "s_"),
        concat!("gh", "r_"),
        concat!("github_", "pat_"),
    ];
    prefixes
        .iter()
        .any(|p| contains_token_after_prefix(line, p, 20, is_alnum_or_underscore))
}

fn git_files(root: &Path, staged_only: bool) -> Result<Vec<PathBuf>> {
    let mut cmd = Command::new("git");
    cmd.current_dir(root);
    if staged_only {
        cmd.args(["diff", "--cached", "--name-only", "--diff-filter=ACMR"]);
    } else {
        cmd.args(["ls-files"]);
    }

    let output = cmd.output().context("failed to invoke git")?;
    if !output.status.success() {
        bail!(
            "git file listing failed with status {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    Ok(stdout
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .collect())
}

fn is_binary_path(rel_path: &str) -> bool {
    let ext = rel_path
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    BINARY_EXTENSIONS.contains(&ext.as_str())
}

pub fn run_secret_scan(root: &Path, staged_only: bool) -> Result<()> {
    let files = git_files(root, staged_only)?;
    let mut findings = Vec::new();

    for rel in &files {
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        if let Some(rule) = check_forbidden_filename(&rel_str) {
            findings.push(Finding {
                file: rel_str,
                line: None,
                rule,
            });
            continue;
        }

        if is_binary_path(&rel_str) {
            continue;
        }

        let full_path = root.join(rel);
        let Ok(bytes) = fs::read(&full_path) else {
            continue;
        };
        if bytes.iter().take(8192).any(|&b| b == 0) {
            continue;
        }
        let Ok(text) = std::str::from_utf8(&bytes) else {
            continue;
        };

        findings.extend(scan_text(&rel_str, text));
    }

    if findings.is_empty() {
        eprintln!(
            "==> [xtask] secret scan passed ({} {} files checked)",
            files.len(),
            if staged_only { "staged" } else { "tracked" }
        );
        return Ok(());
    }

    eprintln!(
        "==> [xtask] SECRET SCAN FAILED ({} finding(s)):",
        findings.len()
    );
    for f in &findings {
        match f.line {
            Some(line) => eprintln!("  - {}:{}: {}", f.file, line, f.rule),
            None => eprintln!("  - {}: {}", f.file, f.rule),
        }
    }
    bail!("secret scan aborted due to sensitive file or token pattern");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forbidden_filenames_blocked_and_examples_allowed() {
        assert!(check_forbidden_filename(".firebaserc").is_some());
        assert!(check_forbidden_filename(".env").is_some());
        assert!(check_forbidden_filename(".env.local").is_some());
        assert!(check_forbidden_filename("keys/prod-service-account.json").is_some());
        assert!(check_forbidden_filename("certs/dev.pem").is_some());

        assert!(check_forbidden_filename(".firebaserc.example").is_none());
        assert!(check_forbidden_filename(".env.example").is_none());
        assert!(check_forbidden_filename("config/site.json").is_none());
    }

    #[test]
    fn detects_private_keys_tokens_and_cloud_urls() {
        let key_sample = concat!(
            "-----BEGIN ",
            "PRIVATE KEY-----\nMIIEvQIBADANBgkqhkiG\n-----END PRIVATE KEY-----"
        );
        assert_eq!(scan_text("key.txt", key_sample).len(), 1);

        let gcp_sa = concat!(
            "{\"type\"",
            ": \"service_account\", \"client_email\": \"bot@proj.iam.gserviceaccount",
            ".com\"}"
        );
        assert!(!scan_text("sa.json", gcp_sa).is_empty());

        // Public Firebase JWT signing key identifier is allowed
        let public_jwks = concat!(
            "https://www.googleapis.com/service_accounts/v1/jwk/securetoken@system.gserviceaccount",
            ".com"
        );
        assert!(scan_text("auth.rs", public_jwks).is_empty());

        let api_key = concat!("AI", "zaSyDaGmWKa4JsXZ-HjGw7ISLn_3namBGew123");
        assert_eq!(scan_text("cfg.ts", api_key).len(), 1);

        let run_url = concat!("https://ride-atlas-api-xyz-uc", ".a.run", ".app/api/v1");
        assert_eq!(scan_text("readme.md", run_url).len(), 1);

        // Placeholders and example lines stay allowed
        let safe_doc = "export GCP_URL=\"https://<YOUR_SERVICE>.example.com\"";
        assert!(scan_text("README.md", safe_doc).is_empty());
    }
}
