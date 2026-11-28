//! Gem name → poedb icon URL lookup.
//!
//! The map is generated from the public poedb Skill Gems and Support Gems pages. Images are fetched
//! and cached by `icons::IconRuntime`; this module only holds the URLs.

use std::collections::HashMap;
use std::sync::OnceLock;

static ICONS: OnceLock<HashMap<String, String>> = OnceLock::new();

fn icons() -> &'static HashMap<String, String> {
    ICONS.get_or_init(|| {
        serde_json::from_str(include_str!("../assets/gem_icons.json")).unwrap_or_default()
    })
}

/// Icon URL for a gem's display name, if poedb has one.
pub fn icon_url(name: &str) -> Option<&'static str> {
    icons().get(name).map(String::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_gems_have_icon_urls() {
        assert!(icon_url("Divine Sentinel Support").is_some());
        assert!(icon_url("Cleave").is_some());
        assert!(
            icon_url("Divine Sentinel Support")
                .is_some_and(|url| url.starts_with("https://web.poecdn.com/"))
        );
    }

    #[test]
    fn unknown_names_are_none() {
        assert!(icon_url("Not a real gem").is_none());
    }
}
