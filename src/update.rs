//! GitHub release check. Runs once in the background at launch; failures are logged, never shown
//! as a blocking error.

use std::time::Duration;

use serde::Deserialize;

pub const RELEASES_PAGE: &str = "https://github.com/jonjonjon-afk/WealthyTUI/releases/latest";
const RELEASE_API: &str = "https://api.github.com/repos/jonjonjon-afk/WealthyTUI/releases/latest";
const USER_AGENT: &str = concat!("wealthytui/", env!("CARGO_PKG_VERSION"));

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct LatestRelease {
    #[serde(default)]
    pub tag_name: String,
    #[serde(default)]
    pub html_url: String,
}

impl LatestRelease {
    /// Browser target, falling back to the releases/latest page when GitHub omits `html_url`.
    pub fn url(&self) -> &str {
        if self.html_url.is_empty() {
            RELEASES_PAGE
        } else {
            &self.html_url
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum UpdateError {
    #[error("update request failed: {0}")]
    Http(String),
    #[error("GitHub answered with HTTP {0}")]
    Status(u16),
    #[error("release response is not valid JSON: {0}")]
    Json(String),
}

/// Running package version.
pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Parse a tag such as `v1.2.3` or `1.2`. Missing minor/patch parts count as zero.
pub fn parse_version(text: &str) -> Option<(u64, u64, u64)> {
    let text = text.trim();
    let start = text.find(|character: char| character.is_ascii_digit())?;
    let core = text[start..].split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().unwrap_or("0").parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    matches!(
        (parse_version(latest), parse_version(current)),
        (Some(latest), Some(current)) if latest > current
    )
}

/// Fetch the latest release and return it only when it is newer than this build.
pub fn check_for_update() -> Result<Option<LatestRelease>, UpdateError> {
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(6))
        .connect_timeout(Duration::from_secs(3))
        .user_agent(USER_AGENT)
        .build()
        .map_err(|error| UpdateError::Http(error.to_string()))?;
    let response = client
        .get(RELEASE_API)
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .send()
        .map_err(|error| UpdateError::Http(error.to_string()))?;
    let status = response.status().as_u16();
    if status == 404 {
        return Ok(None);
    }
    if !(200..300).contains(&status) {
        return Err(UpdateError::Status(status));
    }
    let body = response
        .text()
        .map_err(|error| UpdateError::Http(error.to_string()))?;
    let release: LatestRelease =
        serde_json::from_str(&body).map_err(|error| UpdateError::Json(error.to_string()))?;
    if is_newer(&release.tag_name, current_version()) {
        Ok(Some(release))
    } else {
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_tags_compare_with_or_without_a_v() {
        assert!(is_newer("v0.2.0", "0.1.0"));
        assert!(is_newer("0.2.0", "0.1.9"));
        assert!(is_newer("1.0", "0.9.9"));
        assert!(is_newer("wealthytui-v0.2.0", "0.1.0"));
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert!(!is_newer("v0.1.0", "0.1.0"));
        assert!(!is_newer("0.0.9", "0.1.0"));
        assert!(!is_newer("nightly", "0.1.0"));
    }

    #[test]
    #[ignore = "live network; run with make live-smoke"]
    fn real_github_release_check_is_typed() {
        let result = check_for_update();
        assert!(result.is_ok(), "update check failed: {result:?}");
    }

    #[test]
    fn release_json_parses_and_falls_back_to_the_releases_page() {
        let release: LatestRelease =
            serde_json::from_str(r#"{"tag_name":"v0.2.0","html_url":"https://example.test/r"}"#)
                .unwrap();
        assert_eq!(release.tag_name, "v0.2.0");
        assert_eq!(release.url(), "https://example.test/r");

        let missing: LatestRelease = serde_json::from_str("{}").unwrap();
        assert_eq!(missing.url(), RELEASES_PAGE);
    }
}
