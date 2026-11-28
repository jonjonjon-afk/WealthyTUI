//! The regex-builder pages inside the `[Regex]` popup.
//!
//! PoE 2 and PoE 1 have different pages; the toolbar only shows the active game's three.

use crate::model::Game;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RegexMode {
    #[default]
    Tablets,
    Waystones,
    Vendor,
    Poe1Vendor,
    Poe1Gems,
    Poe1MapMods,
}

impl RegexMode {
    pub const POE2: [Self; 3] = [Self::Tablets, Self::Waystones, Self::Vendor];
    pub const POE1: [Self; 3] = [Self::Poe1Vendor, Self::Poe1Gems, Self::Poe1MapMods];

    pub fn for_game(game: Game) -> &'static [Self] {
        match game {
            Game::Poe1 => &Self::POE1,
            Game::Poe2 => &Self::POE2,
        }
    }

    pub fn default_for_game(game: Game) -> Self {
        match game {
            Game::Poe1 => Self::Poe1Vendor,
            Game::Poe2 => Self::Tablets,
        }
    }

    /// Vendor pages are generated purely from controls, with no catalog to refresh.
    pub fn needs_data(self) -> bool {
        !matches!(self, Self::Vendor | Self::Poe1Vendor)
    }

    pub fn is_poe1(self) -> bool {
        matches!(self, Self::Poe1Vendor | Self::Poe1Gems | Self::Poe1MapMods)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Tablets => "Tablets",
            Self::Waystones => "Waystones",
            Self::Vendor => "Vendor",
            Self::Poe1Vendor => "Vendor",
            Self::Poe1Gems => "Gems",
            Self::Poe1MapMods => "Map mods",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pages_follow_the_game() {
        assert_eq!(RegexMode::for_game(Game::Poe2), &RegexMode::POE2);
        assert_eq!(RegexMode::for_game(Game::Poe1), &RegexMode::POE1);
        assert_eq!(RegexMode::default_for_game(Game::Poe2), RegexMode::Tablets);
        assert_eq!(
            RegexMode::default_for_game(Game::Poe1),
            RegexMode::Poe1Vendor
        );
        assert!(!RegexMode::Vendor.needs_data());
        assert!(!RegexMode::Poe1Vendor.needs_data());
        assert!(RegexMode::Poe1Gems.needs_data());
    }

    #[test]
    fn poe1_pages_are_identified() {
        for mode in RegexMode::POE1 {
            assert!(mode.is_poe1(), "{mode:?}");
        }
        for mode in RegexMode::POE2 {
            assert!(!mode.is_poe1(), "{mode:?}");
        }
    }
}
