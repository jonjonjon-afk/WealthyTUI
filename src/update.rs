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

/// Strip the tag decorations this project publishes, then require a numeric version core.
/// Missing minor/patch parts count as zero, so `1.2` becomes `1.2.0`.
fn normalize_tag(text: &str) -> Option<String> {
    let text = text.trim();
    let text = text
        .strip_prefix("wealthytui-v")
        .or_else(|| text.strip_prefix("wealthytui-"))
        .or_else(|| text.strip_prefix('v'))
        .unwrap_or(text);
    let (core, suffix) = match text.find(['-', '+']) {
        Some(index) => (&text[..index], &text[index..]),
        None => (text, ""),
    };
    let parts: Vec<&str> = core.split('.').collect();
    if parts.len() < 2
        || parts.len() > 3
        || parts
            .iter()
            .any(|part| part.is_empty() || !part.chars().all(|c| c.is_ascii_digit()))
    {
        return None;
    }
    let mut normalized = core.to_owned();
    for _ in parts.len()..3 {
        normalized.push_str(".0");
    }
    normalized.push_str(suffix);
    Some(normalized)
}

/// Parse a release tag such as `v1.2.3`, `1.2`, `wealthytui-v0.2.0` or `v0.2.0-rc.1`.
///
/// The tag must begin with a recognised project prefix or a digit, and the numeric core must be
/// `MAJOR.MINOR` or `MAJOR.MINOR.PATCH`; arbitrary strings such as `nightly` or
/// `release-2026-01-01` are rejected instead of being read as a version.
///
/// Release tags for this project use `v<MAJOR>.<MINOR>.<PATCH>` (for example `v0.1.2`). The
/// `wealthytui-` / `wealthytui-v` forms are accepted too, so a tag rename cannot silently disable
/// the update button.
pub fn parse_version(text: &str) -> Option<semver::Version> {
    semver::Version::parse(&normalize_tag(text)?).ok()
}

/// Stable builds ignore prerelease tags; prerelease builds may update to a newer prerelease.
pub fn is_newer(latest: &str, current: &str) -> bool {
    let (Some(latest), Some(current)) = (parse_version(latest), parse_version(current)) else {
        return false;
    };
    if !latest.pre.is_empty() && current.pre.is_empty() {
        return false;
    }
    // SemVer precedence ignores build metadata, unlike `Version`'s derived `Ord`.
    latest.cmp_precedence(&current) == std::cmp::Ordering::Greater
}

/// Fetch the latest release and return it only when it is newer than this build.
pub fn check_for_update() -> Result<Option<LatestRelease>, UpdateError> {
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(6))
        .connect_timeout(Duration::from_secs(3))
        .redirect(reqwest::redirect::Policy::none())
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
    fn version_tags_are_parsed_strictly() {
        assert_eq!(
            parse_version("1.2").map(|version| (version.major, version.minor, version.patch)),
            Some((1, 2, 0))
        );
        assert!(parse_version("release-2026-01-01").is_none());
        assert!(parse_version("2026-01-01").is_none());
        assert!(parse_version("v1.2.3.4").is_none());
        assert!(parse_version("v1.2.3foo").is_none());
        assert!(parse_version("v").is_none());
        assert!(parse_version("").is_none());
    }

    /// The release we publish must be readable by the parser; otherwise the update button would
    /// silently never appear. `vX.Y.Z` is the documented tag format, with the prefixed forms kept
    /// working for older conventions.
    #[test]
    fn the_published_release_tag_convention_is_accepted() {
        for tag in ["v0.1.2", "0.1.2", "wealthytui-v0.1.2", "wealthytui-0.1.2"] {
            assert_eq!(
                parse_version(tag).map(|version| version.to_string()),
                Some("0.1.2".to_owned()),
                "tag {tag} must parse"
            );
            assert!(
                is_newer(tag, "0.1.1"),
                "tag {tag} must be offered to an older build"
            );
            assert!(
                !is_newer(tag, "0.1.2"),
                "tag {tag} must not be offered to itself"
            );
        }
    }

    #[test]
    fn prereleases_are_only_offered_to_prerelease_builds() {
        assert!(!is_newer("v0.2.0-rc.1", "0.1.0"));
        assert!(!is_newer("v0.2.0-rc.1", "0.2.0"));
        assert!(is_newer("v0.2.0-rc.2", "0.2.0-rc.1"));
        assert!(is_newer("v0.2.0", "0.2.0-rc.1"));
        assert!(!is_newer("v0.2.0+build", "0.2.0"));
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
