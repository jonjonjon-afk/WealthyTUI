//! The three regex-builder modes inside the `[Regex]` popup.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RegexMode {
    #[default]
    Tablets,
    Waystones,
    Vendor,
}

impl RegexMode {
    pub const ALL: [Self; 3] = [Self::Tablets, Self::Waystones, Self::Vendor];

    pub fn label(self) -> &'static str {
        match self {
            Self::Tablets => "Tablets",
            Self::Waystones => "Waystones",
            Self::Vendor => "Vendor",
        }
    }
}
