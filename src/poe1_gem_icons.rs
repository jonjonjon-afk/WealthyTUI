//! Gem name → official PoE CDN icon URL lookup.
//!
//! The name → art-path map is generated from the public poedb Skill Gems and Support Gems pages,
//! then pointed at `web.poecdn.com`. Images are fetched and cached by `icons::IconRuntime`; this
//! module only holds the URLs.

use std::collections::HashMap;
use std::sync::OnceLock;

static ICONS: OnceLock<HashMap<String, String>> = OnceLock::new();

fn icons() -> &'static HashMap<String, String> {
    ICONS.get_or_init(|| {
        serde_json::from_str(include_str!("../assets/gem_icons.json")).unwrap_or_default()
    })
}

/// Official CDN icon URL for a gem's display name, if the mapping has one.
pub fn icon_url(name: &str) -> Option<&'static str> {
    icons().get(name).map(String::as_str)
}

/// Every mapped URL, used for the start-up prefetch. Duplicates are removed by the icon runtime.
pub fn all_urls() -> impl Iterator<Item = &'static str> {
    icons().values().map(String::as_str)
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

    #[test]
    fn all_urls_covers_the_mapping() {
        assert!(all_urls().count() > 600);
        assert!(all_urls().all(|url| url.starts_with("https://web.poecdn.com/")));
    }
}
