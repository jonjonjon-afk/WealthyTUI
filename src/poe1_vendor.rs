//! Pure Path of Exile 1 vendor regex building.
//!
//! Ported from poe.re's `Vendor-*.js` and the shared `OutputString-*.js` generator. The site builds
//! one long alternation from socket, link, colour, movement, gem, damage and weapon controls, then
//! runs a set of text rewrites that merge equivalent colour triples. The Rust version reproduces
//! those rewrites exactly so the copied string matches the site.

use serde::{Deserialize, Serialize};

/// A single vendor checkbox. The numeric specific-link counts are separate inputs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Poe1VendorToggle {
    Rrr,
    Ggg,
    Bbb,
    RrAny,
    GgAny,
    BbAny,
    Rrg,
    Rrb,
    Ggr,
    Ggb,
    Bbr,
    Bbg,
    Rgb,
    RAny,
    GAny,
    BAny,
    AnyTwoColorLink,
    AnyThreeColorLink,
    AnyFourColorLink,
    AnyFiveColorLink,
    AnySixColorLink,
    Rr,
    Gg,
    Bb,
    Rb,
    Gr,
    Bg,
    AnyTwoLink,
    AnyThreeLink,
    AnyFourLink,
    AnyFiveLink,
    AnySixLink,
    AnySixSocket,
    SpecLink,
    MovementTen,
    MovementFifteen,
    PlusLightning,
    PlusFire,
    PlusCold,
    PlusPhys,
    PlusChaos,
    PlusAny,
    DamagePhys,
    DamageFire,
    DamageCold,
    DamageChaos,
    WeaponSceptre,
    WeaponMace,
    WeaponAxe,
    WeaponSword,
    WeaponBow,
    WeaponClaw,
    WeaponDagger,
    WeaponStaff,
    WeaponWand,
    WeaponShield,
}

impl Poe1VendorToggle {
    pub const ALL: [Self; 56] = [
        Self::Rrr,
        Self::Ggg,
        Self::Bbb,
        Self::RrAny,
        Self::GgAny,
        Self::BbAny,
        Self::Rrg,
        Self::Rrb,
        Self::Ggr,
        Self::Ggb,
        Self::Bbr,
        Self::Bbg,
        Self::Rgb,
        Self::RAny,
        Self::GAny,
        Self::BAny,
        Self::AnyTwoColorLink,
        Self::AnyThreeColorLink,
        Self::AnyFourColorLink,
        Self::AnyFiveColorLink,
        Self::AnySixColorLink,
        Self::Rr,
        Self::Gg,
        Self::Bb,
        Self::Rb,
        Self::Gr,
        Self::Bg,
        Self::AnyTwoLink,
        Self::AnyThreeLink,
        Self::AnyFourLink,
        Self::AnyFiveLink,
        Self::AnySixLink,
        Self::AnySixSocket,
        Self::SpecLink,
        Self::MovementTen,
        Self::MovementFifteen,
        Self::PlusLightning,
        Self::PlusFire,
        Self::PlusCold,
        Self::PlusPhys,
        Self::PlusChaos,
        Self::PlusAny,
        Self::DamagePhys,
        Self::DamageFire,
        Self::DamageCold,
        Self::DamageChaos,
        Self::WeaponSceptre,
        Self::WeaponMace,
        Self::WeaponAxe,
        Self::WeaponSword,
        Self::WeaponBow,
        Self::WeaponClaw,
        Self::WeaponDagger,
        Self::WeaponStaff,
        Self::WeaponWand,
        Self::WeaponShield,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Rrr => "r-r-r",
            Self::Ggg => "g-g-g",
            Self::Bbb => "b-b-b",
            Self::RrAny => "r-r-*",
            Self::GgAny => "g-g-*",
            Self::BbAny => "b-b-*",
            Self::Rrg => "r-r-g",
            Self::Rrb => "r-r-b",
            Self::Ggr => "g-g-r",
            Self::Ggb => "g-g-b",
            Self::Bbr => "b-b-r",
            Self::Bbg => "b-b-g",
            Self::Rgb => "r-g-b",
            Self::RAny => "r-*-*",
            Self::GAny => "g-*-*",
            Self::BAny => "b-*-*",
            Self::AnyTwoColorLink => "Any 2 coloured links",
            Self::AnyThreeColorLink => "Any 3 coloured links",
            Self::AnyFourColorLink => "Any 4 coloured links",
            Self::AnyFiveColorLink => "Any 5 coloured links",
            Self::AnySixColorLink => "Any 6 coloured links",
            Self::Rr => "r-r",
            Self::Gg => "g-g",
            Self::Bb => "b-b",
            Self::Rb => "r-b",
            Self::Gr => "g-r",
            Self::Bg => "b-g",
            Self::AnyTwoLink => "Any 2 links",
            Self::AnyThreeLink => "Any 3 links",
            Self::AnyFourLink => "Any 4 links",
            Self::AnyFiveLink => "Any 5 links",
            Self::AnySixLink => "Any 6 links",
            Self::AnySixSocket => "Any 6 sockets",
            Self::SpecLink => "Specific socket colours",
            Self::MovementTen => "Movement speed 10%",
            Self::MovementFifteen => "Movement speed 15%",
            Self::PlusLightning => "+1 lightning gems",
            Self::PlusFire => "+1 fire gems",
            Self::PlusCold => "+1 cold gems",
            Self::PlusPhys => "+1 physical gems",
            Self::PlusChaos => "+1 chaos gems",
            Self::PlusAny => "+1 any gems",
            Self::DamagePhys => "Physical damage",
            Self::DamageFire => "Fire damage over time",
            Self::DamageCold => "Cold damage over time",
            Self::DamageChaos => "Chaos damage over time",
            Self::WeaponSceptre => "Sceptre",
            Self::WeaponMace => "Mace",
            Self::WeaponAxe => "Axe",
            Self::WeaponSword => "Sword",
            Self::WeaponBow => "Bow",
            Self::WeaponClaw => "Claw",
            Self::WeaponDagger => "Dagger",
            Self::WeaponStaff => "Staff",
            Self::WeaponWand => "Wand",
            Self::WeaponShield => "Shield",
        }
    }

    pub fn section(self) -> &'static str {
        match self {
            Self::Rrr
            | Self::Ggg
            | Self::Bbb
            | Self::RrAny
            | Self::GgAny
            | Self::BbAny
            | Self::Rrg
            | Self::Rrb
            | Self::Ggr
            | Self::Ggb
            | Self::Bbr
            | Self::Bbg
            | Self::Rgb
            | Self::RAny
            | Self::GAny
            | Self::BAny => "3-link colours",
            Self::AnyTwoColorLink
            | Self::AnyThreeColorLink
            | Self::AnyFourColorLink
            | Self::AnyFiveColorLink
            | Self::AnySixColorLink => "Any coloured links",
            Self::Rr | Self::Gg | Self::Bb | Self::Rb | Self::Gr | Self::Bg => "2-link colours",
            Self::AnyTwoLink
            | Self::AnyThreeLink
            | Self::AnyFourLink
            | Self::AnyFiveLink
            | Self::AnySixLink
            | Self::AnySixSocket => "Any links",
            Self::SpecLink => "Specific colours",
            Self::MovementTen | Self::MovementFifteen => "Movement speed",
            Self::PlusLightning
            | Self::PlusFire
            | Self::PlusCold
            | Self::PlusPhys
            | Self::PlusChaos
            | Self::PlusAny => "Gem levels",
            Self::DamagePhys | Self::DamageFire | Self::DamageCold | Self::DamageChaos => "Damage",
            Self::WeaponSceptre
            | Self::WeaponMace
            | Self::WeaponAxe
            | Self::WeaponSword
            | Self::WeaponBow
            | Self::WeaponClaw
            | Self::WeaponDagger
            | Self::WeaponStaff
            | Self::WeaponWand
            | Self::WeaponShield => "Weapon bases",
        }
    }
}

/// One row in the vendor grid: a section header or a toggle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Poe1VendorEntry {
    Header(&'static str),
    Toggle(Poe1VendorToggle),
}

const fn header(label: &'static str) -> Poe1VendorEntry {
    Poe1VendorEntry::Header(label)
}

const fn toggle(toggle: Poe1VendorToggle) -> Poe1VendorEntry {
    Poe1VendorEntry::Toggle(toggle)
}

/// The three-column layout. It keeps related controls together and fits the 56-row popup.
pub const POE1_VENDOR_COLUMNS: [&[Poe1VendorEntry]; 3] = [
    &[
        header("3-link colours"),
        toggle(Poe1VendorToggle::Rrr),
        toggle(Poe1VendorToggle::Ggg),
        toggle(Poe1VendorToggle::Bbb),
        toggle(Poe1VendorToggle::RrAny),
        toggle(Poe1VendorToggle::GgAny),
        toggle(Poe1VendorToggle::BbAny),
        toggle(Poe1VendorToggle::Rrg),
        toggle(Poe1VendorToggle::Rrb),
        toggle(Poe1VendorToggle::Ggr),
        toggle(Poe1VendorToggle::Ggb),
        toggle(Poe1VendorToggle::Bbr),
        toggle(Poe1VendorToggle::Bbg),
        toggle(Poe1VendorToggle::Rgb),
        toggle(Poe1VendorToggle::RAny),
        toggle(Poe1VendorToggle::GAny),
        toggle(Poe1VendorToggle::BAny),
        header("2-link colours"),
        toggle(Poe1VendorToggle::Rr),
        toggle(Poe1VendorToggle::Gg),
        toggle(Poe1VendorToggle::Bb),
        toggle(Poe1VendorToggle::Rb),
        toggle(Poe1VendorToggle::Gr),
        toggle(Poe1VendorToggle::Bg),
    ],
    &[
        header("Any coloured links"),
        toggle(Poe1VendorToggle::AnyTwoColorLink),
        toggle(Poe1VendorToggle::AnyThreeColorLink),
        toggle(Poe1VendorToggle::AnyFourColorLink),
        toggle(Poe1VendorToggle::AnyFiveColorLink),
        toggle(Poe1VendorToggle::AnySixColorLink),
        header("Any links"),
        toggle(Poe1VendorToggle::AnyTwoLink),
        toggle(Poe1VendorToggle::AnyThreeLink),
        toggle(Poe1VendorToggle::AnyFourLink),
        toggle(Poe1VendorToggle::AnyFiveLink),
        toggle(Poe1VendorToggle::AnySixLink),
        toggle(Poe1VendorToggle::AnySixSocket),
        header("Specific colours"),
        toggle(Poe1VendorToggle::SpecLink),
        header("Movement speed"),
        toggle(Poe1VendorToggle::MovementTen),
        toggle(Poe1VendorToggle::MovementFifteen),
        header("Gem levels"),
        toggle(Poe1VendorToggle::PlusLightning),
        toggle(Poe1VendorToggle::PlusFire),
        toggle(Poe1VendorToggle::PlusCold),
        toggle(Poe1VendorToggle::PlusPhys),
        toggle(Poe1VendorToggle::PlusChaos),
        toggle(Poe1VendorToggle::PlusAny),
    ],
    &[
        header("Weapon bases"),
        toggle(Poe1VendorToggle::WeaponSceptre),
        toggle(Poe1VendorToggle::WeaponMace),
        toggle(Poe1VendorToggle::WeaponAxe),
        toggle(Poe1VendorToggle::WeaponSword),
        toggle(Poe1VendorToggle::WeaponBow),
        toggle(Poe1VendorToggle::WeaponClaw),
        toggle(Poe1VendorToggle::WeaponDagger),
        toggle(Poe1VendorToggle::WeaponStaff),
        toggle(Poe1VendorToggle::WeaponWand),
        toggle(Poe1VendorToggle::WeaponShield),
        header("Damage"),
        toggle(Poe1VendorToggle::DamagePhys),
        toggle(Poe1VendorToggle::DamageFire),
        toggle(Poe1VendorToggle::DamageCold),
        toggle(Poe1VendorToggle::DamageChaos),
    ],
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Poe1VendorColors {
    pub rrr: bool,
    pub ggg: bool,
    pub bbb: bool,
    pub rr_any: bool,
    pub gg_any: bool,
    pub bb_any: bool,
    pub ggr: bool,
    pub ggb: bool,
    pub rrg: bool,
    pub rrb: bool,
    pub bbg: bool,
    pub bbr: bool,
    pub rgb: bool,
    pub raa: bool,
    pub gaa: bool,
    pub baa: bool,
    pub rr: bool,
    pub gg: bool,
    pub bb: bool,
    pub rb: bool,
    pub gr: bool,
    pub bg: bool,
    pub spec_link: bool,
    pub spec_link_r: Option<u8>,
    pub spec_link_g: Option<u8>,
    pub spec_link_b: Option<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Poe1VendorPlusGems {
    pub lightning: bool,
    pub fire: bool,
    pub cold: bool,
    pub phys: bool,
    pub chaos: bool,
    pub any: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Poe1VendorDamage {
    pub phys: bool,
    pub fire: bool,
    pub cold: bool,
    pub chaos: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Poe1VendorWeapons {
    pub sceptre: bool,
    pub mace: bool,
    pub axe: bool,
    pub sword: bool,
    pub bow: bool,
    pub claw: bool,
    pub dagger: bool,
    pub staff: bool,
    pub wand: bool,
    pub shield: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Poe1VendorBuilder {
    pub any_two_link: bool,
    pub any_three_link: bool,
    pub any_four_link: bool,
    pub any_five_link: bool,
    pub any_six_link: bool,
    pub any_two_color_link: bool,
    pub any_three_color_link: bool,
    pub any_four_color_link: bool,
    pub any_five_color_link: bool,
    pub any_six_color_link: bool,
    pub any_six_socket: bool,
    pub movement_ten: bool,
    pub movement_fifteen: bool,
    pub colors: Poe1VendorColors,
    pub plus_gems: Poe1VendorPlusGems,
    pub damage: Poe1VendorDamage,
    pub weapon: Poe1VendorWeapons,
}

impl Poe1VendorBuilder {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn is_set(&self, toggle: Poe1VendorToggle) -> bool {
        match toggle {
            Poe1VendorToggle::Rrr => self.colors.rrr,
            Poe1VendorToggle::Ggg => self.colors.ggg,
            Poe1VendorToggle::Bbb => self.colors.bbb,
            Poe1VendorToggle::RrAny => self.colors.rr_any,
            Poe1VendorToggle::GgAny => self.colors.gg_any,
            Poe1VendorToggle::BbAny => self.colors.bb_any,
            Poe1VendorToggle::Rrg => self.colors.rrg,
            Poe1VendorToggle::Rrb => self.colors.rrb,
            Poe1VendorToggle::Ggr => self.colors.ggr,
            Poe1VendorToggle::Ggb => self.colors.ggb,
            Poe1VendorToggle::Bbr => self.colors.bbr,
            Poe1VendorToggle::Bbg => self.colors.bbg,
            Poe1VendorToggle::Rgb => self.colors.rgb,
            Poe1VendorToggle::RAny => self.colors.raa,
            Poe1VendorToggle::GAny => self.colors.gaa,
            Poe1VendorToggle::BAny => self.colors.baa,
            Poe1VendorToggle::AnyTwoColorLink => self.any_two_color_link,
            Poe1VendorToggle::AnyThreeColorLink => self.any_three_color_link,
            Poe1VendorToggle::AnyFourColorLink => self.any_four_color_link,
            Poe1VendorToggle::AnyFiveColorLink => self.any_five_color_link,
            Poe1VendorToggle::AnySixColorLink => self.any_six_color_link,
            Poe1VendorToggle::Rr => self.colors.rr,
            Poe1VendorToggle::Gg => self.colors.gg,
            Poe1VendorToggle::Bb => self.colors.bb,
            Poe1VendorToggle::Rb => self.colors.rb,
            Poe1VendorToggle::Gr => self.colors.gr,
            Poe1VendorToggle::Bg => self.colors.bg,
            Poe1VendorToggle::AnyTwoLink => self.any_two_link,
            Poe1VendorToggle::AnyThreeLink => self.any_three_link,
            Poe1VendorToggle::AnyFourLink => self.any_four_link,
            Poe1VendorToggle::AnyFiveLink => self.any_five_link,
            Poe1VendorToggle::AnySixLink => self.any_six_link,
            Poe1VendorToggle::AnySixSocket => self.any_six_socket,
            Poe1VendorToggle::SpecLink => self.colors.spec_link,
            Poe1VendorToggle::MovementTen => self.movement_ten,
            Poe1VendorToggle::MovementFifteen => self.movement_fifteen,
            Poe1VendorToggle::PlusLightning => self.plus_gems.lightning,
            Poe1VendorToggle::PlusFire => self.plus_gems.fire,
            Poe1VendorToggle::PlusCold => self.plus_gems.cold,
            Poe1VendorToggle::PlusPhys => self.plus_gems.phys,
            Poe1VendorToggle::PlusChaos => self.plus_gems.chaos,
            Poe1VendorToggle::PlusAny => self.plus_gems.any,
            Poe1VendorToggle::DamagePhys => self.damage.phys,
            Poe1VendorToggle::DamageFire => self.damage.fire,
            Poe1VendorToggle::DamageCold => self.damage.cold,
            Poe1VendorToggle::DamageChaos => self.damage.chaos,
            Poe1VendorToggle::WeaponSceptre => self.weapon.sceptre,
            Poe1VendorToggle::WeaponMace => self.weapon.mace,
            Poe1VendorToggle::WeaponAxe => self.weapon.axe,
            Poe1VendorToggle::WeaponSword => self.weapon.sword,
            Poe1VendorToggle::WeaponBow => self.weapon.bow,
            Poe1VendorToggle::WeaponClaw => self.weapon.claw,
            Poe1VendorToggle::WeaponDagger => self.weapon.dagger,
            Poe1VendorToggle::WeaponStaff => self.weapon.staff,
            Poe1VendorToggle::WeaponWand => self.weapon.wand,
            Poe1VendorToggle::WeaponShield => self.weapon.shield,
        }
    }

    pub fn toggle(&mut self, toggle: Poe1VendorToggle) {
        let value = !self.is_set(toggle);
        match toggle {
            Poe1VendorToggle::Rrr => self.colors.rrr = value,
            Poe1VendorToggle::Ggg => self.colors.ggg = value,
            Poe1VendorToggle::Bbb => self.colors.bbb = value,
            Poe1VendorToggle::RrAny => self.colors.rr_any = value,
            Poe1VendorToggle::GgAny => self.colors.gg_any = value,
            Poe1VendorToggle::BbAny => self.colors.bb_any = value,
            Poe1VendorToggle::Rrg => self.colors.rrg = value,
            Poe1VendorToggle::Rrb => self.colors.rrb = value,
            Poe1VendorToggle::Ggr => self.colors.ggr = value,
            Poe1VendorToggle::Ggb => self.colors.ggb = value,
            Poe1VendorToggle::Bbr => self.colors.bbr = value,
            Poe1VendorToggle::Bbg => self.colors.bbg = value,
            Poe1VendorToggle::Rgb => self.colors.rgb = value,
            Poe1VendorToggle::RAny => self.colors.raa = value,
            Poe1VendorToggle::GAny => self.colors.gaa = value,
            Poe1VendorToggle::BAny => self.colors.baa = value,
            Poe1VendorToggle::AnyTwoColorLink => self.any_two_color_link = value,
            Poe1VendorToggle::AnyThreeColorLink => self.any_three_color_link = value,
            Poe1VendorToggle::AnyFourColorLink => self.any_four_color_link = value,
            Poe1VendorToggle::AnyFiveColorLink => self.any_five_color_link = value,
            Poe1VendorToggle::AnySixColorLink => self.any_six_color_link = value,
            Poe1VendorToggle::Rr => self.colors.rr = value,
            Poe1VendorToggle::Gg => self.colors.gg = value,
            Poe1VendorToggle::Bb => self.colors.bb = value,
            Poe1VendorToggle::Rb => self.colors.rb = value,
            Poe1VendorToggle::Gr => self.colors.gr = value,
            Poe1VendorToggle::Bg => self.colors.bg = value,
            Poe1VendorToggle::AnyTwoLink => self.any_two_link = value,
            Poe1VendorToggle::AnyThreeLink => self.any_three_link = value,
            Poe1VendorToggle::AnyFourLink => self.any_four_link = value,
            Poe1VendorToggle::AnyFiveLink => self.any_five_link = value,
            Poe1VendorToggle::AnySixLink => self.any_six_link = value,
            Poe1VendorToggle::AnySixSocket => self.any_six_socket = value,
            Poe1VendorToggle::SpecLink => self.colors.spec_link = value,
            Poe1VendorToggle::MovementTen => self.movement_ten = value,
            Poe1VendorToggle::MovementFifteen => self.movement_fifteen = value,
            Poe1VendorToggle::PlusLightning => self.plus_gems.lightning = value,
            Poe1VendorToggle::PlusFire => self.plus_gems.fire = value,
            Poe1VendorToggle::PlusCold => self.plus_gems.cold = value,
            Poe1VendorToggle::PlusPhys => self.plus_gems.phys = value,
            Poe1VendorToggle::PlusChaos => self.plus_gems.chaos = value,
            Poe1VendorToggle::PlusAny => self.plus_gems.any = value,
            Poe1VendorToggle::DamagePhys => self.damage.phys = value,
            Poe1VendorToggle::DamageFire => self.damage.fire = value,
            Poe1VendorToggle::DamageCold => self.damage.cold = value,
            Poe1VendorToggle::DamageChaos => self.damage.chaos = value,
            Poe1VendorToggle::WeaponSceptre => self.weapon.sceptre = value,
            Poe1VendorToggle::WeaponMace => self.weapon.mace = value,
            Poe1VendorToggle::WeaponAxe => self.weapon.axe = value,
            Poe1VendorToggle::WeaponSword => self.weapon.sword = value,
            Poe1VendorToggle::WeaponBow => self.weapon.bow = value,
            Poe1VendorToggle::WeaponClaw => self.weapon.claw = value,
            Poe1VendorToggle::WeaponDagger => self.weapon.dagger = value,
            Poe1VendorToggle::WeaponStaff => self.weapon.staff = value,
            Poe1VendorToggle::WeaponWand => self.weapon.wand = value,
            Poe1VendorToggle::WeaponShield => self.weapon.shield = value,
        }
    }

    /// The site's `e(vendor)` output string.
    pub fn build_regex(&self) -> String {
        let mut out = String::new();
        merge(&mut out, &six_socket(self));
        merge(&mut out, &two_to_six_colour_links(self));
        merge(&mut out, &any_four_link(self));
        merge(&mut out, &any_five_link(self));
        merge(&mut out, &any_six_link(self));
        merge(&mut out, &specific_link(self));
        merge(&mut out, &optimise_colours(&three_link_colours(self)));
        merge(&mut out, &two_link_colours(self));
        merge(&mut out, &movement(self));
        merge(&mut out, &plus_gems(self));
        merge(&mut out, &damage(self));
        merge(&mut out, &weapons(self));
        let out = collapse_colour_wildcards(&out);
        if out.contains('"') || out.contains(' ') {
            format!("\"{}\"", out.replace('"', ""))
        } else {
            out
        }
    }

    pub fn length(&self) -> usize {
        self.build_regex().chars().count()
    }

    pub fn spec_colour(&self, channel: char) -> Option<u8> {
        match channel {
            'r' => self.colors.spec_link_r,
            'g' => self.colors.spec_link_g,
            'b' => self.colors.spec_link_b,
            _ => None,
        }
    }

    pub fn set_spec_colour(&mut self, channel: char, value: Option<u8>) {
        let value = value.filter(|value| *value > 0).map(|value| value.min(6));
        match channel {
            'r' => self.colors.spec_link_r = value,
            'g' => self.colors.spec_link_g = value,
            'b' => self.colors.spec_link_b = value,
            _ => {}
        }
    }
}

fn merge(out: &mut String, part: &str) {
    if part.is_empty() {
        return;
    }
    if out.is_empty() {
        out.push_str(part);
    } else {
        out.push('|');
        out.push_str(part);
    }
}

fn merged(left: &str, right: &str) -> String {
    let mut out = left.to_owned();
    merge(&mut out, right);
    out
}

fn six_socket(builder: &Poe1VendorBuilder) -> String {
    if builder.any_six_socket {
        "(\\w[ -]){5}\\w".to_owned()
    } else {
        String::new()
    }
}

fn any_four_link(builder: &Poe1VendorBuilder) -> String {
    if builder.any_four_link {
        "-\\w-.-".to_owned()
    } else {
        String::new()
    }
}

fn any_five_link(builder: &Poe1VendorBuilder) -> String {
    if builder.any_five_link {
        "(-\\w){4}".to_owned()
    } else {
        String::new()
    }
}

fn any_six_link(builder: &Poe1VendorBuilder) -> String {
    if builder.any_six_link {
        "(-\\w){5}".to_owned()
    } else {
        String::new()
    }
}

fn two_to_six_colour_links(builder: &Poe1VendorBuilder) -> String {
    if builder.any_two_color_link {
        "[rgb]-[rgb]".to_owned()
    } else if builder.any_three_color_link {
        "([rgb]-){2}[rgb]".to_owned()
    } else if builder.any_four_color_link {
        "([rgb]-){3}[rgb]".to_owned()
    } else if builder.any_five_color_link {
        "([rgb]-){4}[rgb]".to_owned()
    } else if builder.any_six_color_link {
        "([rgb]-){5}[rgb]".to_owned()
    } else {
        String::new()
    }
}

fn specific_link(builder: &Poe1VendorBuilder) -> String {
    if !builder.colors.spec_link {
        return String::new();
    }
    let red = builder.colors.spec_link_r.unwrap_or(0);
    let green = builder.colors.spec_link_g.unwrap_or(0);
    let blue = builder.colors.spec_link_b.unwrap_or(0);
    if red == 0 && green == 0 && blue == 0 {
        return String::new();
    }
    let dominant = if blue == 0 && green == 0 {
        'r'
    } else if blue == 0 {
        'g'
    } else {
        'b'
    };
    let mut out = "ts:.+".to_owned();
    if red > 0 {
        if dominant == 'r' {
            out.push_str(&format!("(\\S*r){{{red}}}"));
        } else {
            out.push_str(&format!("(?=(\\S*r){{{red}}})"));
        }
    }
    if green > 0 {
        if dominant == 'g' {
            out.push_str(&format!("(\\S*g){{{green}}}"));
        } else {
            out.push_str(&format!("(?=(\\S*g){{{green}}})"));
        }
    }
    if blue > 0 {
        out.push_str(&format!("(\\S*b){{{blue}}}"));
    }
    out
}

fn three_link_colours(builder: &Poe1VendorBuilder) -> String {
    if builder.any_three_link {
        return "-[rgbw]-".to_owned();
    }
    let colors = builder.colors;
    let mut out = String::new();
    if colors.rrr {
        merge(&mut out, "r-r-r");
    }
    if colors.ggg {
        merge(&mut out, "g-g-g");
    }
    if colors.bbb {
        merge(&mut out, "b-b-b");
    }
    if colors.rr_any {
        merge(&mut out, &any_third('r'));
    }
    if colors.gg_any {
        merge(&mut out, &any_third('g'));
    }
    if colors.bb_any {
        merge(&mut out, &any_third('b'));
    }
    if colors.rrg {
        merge(&mut out, &colour_triple('r', 'g'));
    }
    if colors.rrb {
        merge(&mut out, &colour_triple('r', 'b'));
    }
    if colors.ggr {
        merge(&mut out, &colour_triple('g', 'r'));
    }
    if colors.ggb {
        merge(&mut out, &colour_triple('g', 'b'));
    }
    if colors.bbr {
        merge(&mut out, &colour_triple('b', 'r'));
    }
    if colors.bbg {
        merge(&mut out, &colour_triple('b', 'g'));
    }
    if colors.rgb {
        merge(&mut out, ":.*(?=\\S*r)(?=\\S*g)(?=\\S*b)");
    }
    if colors.raa {
        merge(&mut out, &any_position('r'));
    }
    if colors.gaa {
        merge(&mut out, &any_position('g'));
    }
    if colors.baa {
        merge(&mut out, &any_position('b'));
    }
    out
}

fn any_third(colour: char) -> String {
    format!("{colour}-{colour}-|-{colour}-{colour}|{colour}-[rgb]-{colour}")
}

fn colour_triple(first: char, second: char) -> String {
    format!("{first}-{first}-{second}|{first}-{second}-{first}|{second}-{first}-{first}")
}

fn any_position(colour: char) -> String {
    format!(".-.-{colour}|.-{colour}-.|{colour}-.-.")
}

fn two_link_colours(builder: &Poe1VendorBuilder) -> String {
    let colors = builder.colors;
    let mut out = String::new();
    if builder.any_two_link {
        merge(&mut out, "\"ts:.*\\w-\"");
    }
    if colors.rr {
        merge(&mut out, "r-r");
    }
    if colors.gg {
        merge(&mut out, "g-g");
    }
    if colors.bb {
        merge(&mut out, "b-b");
    }
    if colors.rb {
        merge(&mut out, "r-b|b-r");
    }
    if colors.gr {
        merge(&mut out, "g-r|r-g");
    }
    if colors.bg {
        merge(&mut out, "b-g|g-b");
    }
    out
}

fn movement(builder: &Poe1VendorBuilder) -> String {
    let mut out = String::new();
    if builder.movement_ten {
        merge(&mut out, "Runn");
    }
    if builder.movement_fifteen {
        merge(&mut out, "rint");
    }
    out
}

fn plus_gems(builder: &Poe1VendorBuilder) -> String {
    let gems = builder.plus_gems;
    if gems.any || (gems.lightning && gems.chaos && gems.cold && gems.fire && gems.phys) {
        return "\"ll g\"".to_owned();
    }
    let mut out = String::new();
    if gems.fire {
        merge(&mut out, "me Sh");
    }
    if gems.cold {
        merge(&mut out, "singe");
    }
    if gems.lightning {
        merge(&mut out, "derha");
    }
    if gems.chaos {
        merge(&mut out, "Lord");
    }
    if gems.phys {
        merge(&mut out, "Litho");
    }
    out
}

fn damage(builder: &Poe1VendorBuilder) -> String {
    let damage = builder.damage;
    let mut out = String::new();
    if damage.phys {
        merge(&mut out, "d.+cal d");
    }
    if damage.fire {
        merge(&mut out, "fi.+d.+er$");
    }
    if damage.cold {
        merge(&mut out, "co.+d.+er$");
    }
    if damage.chaos {
        merge(&mut out, "ch.+d.+er$");
    }
    out
}

fn weapons(builder: &Poe1VendorBuilder) -> String {
    let weapon = builder.weapon;
    let mut out = String::new();
    if weapon.sceptre {
        merge(&mut out, "sc");
    }
    if weapon.mace {
        merge(&mut out, "mac");
    }
    if weapon.axe {
        merge(&mut out, "ax");
    }
    if weapon.sword {
        merge(&mut out, "sw");
    }
    if weapon.bow {
        merge(&mut out, "bow");
    }
    if weapon.claw {
        merge(&mut out, "cl");
    }
    if weapon.dagger {
        merge(&mut out, "da");
    }
    if weapon.staff {
        merge(&mut out, "stave");
    }
    if weapon.wand {
        merge(&mut out, "wa");
    }
    if weapon.shield {
        merge(&mut out, "sh");
    }
    if out.contains('|') {
        format!("s:.+({out})")
    } else if out.is_empty() {
        String::new()
    } else {
        format!("s:.+{out}")
    }
}

fn collapse_colour_wildcards(input: &str) -> String {
    input.replace("-[rgb]-", "-.-")
}

/// The site's `m(colours)` merge pass.
fn optimise_colours(input: &str) -> String {
    if input.contains("|-[rgb]-|") || input.starts_with("-[rgb]-|") {
        return "-[rgb]-".to_owned();
    }
    let mut out = input.to_owned();
    out = merge_pair(&out, 'g', 'r');
    out = merge_pair(&out, 'g', 'b');
    out = merge_pair(&out, 'r', 'g');
    out = merge_pair(&out, 'r', 'b');
    out = merge_pair(&out, 'b', 'r');
    out = merge_pair(&out, 'b', 'g');
    out = remove_if_both(&out, 'r', 'g', 'b');
    out = remove_if_both(&out, 'g', 'b', 'r');
    out = remove_if_both(&out, 'b', 'r', 'g');
    out = merge_third(&out, 'r', 'g', 'b');
    out = merge_third(&out, 'g', 'r', 'b');
    out = merge_third(&out, 'b', 'r', 'g');
    out = merge_two_sets(&out, 'g', 'r');
    out = merge_two_sets(&out, 'r', 'b');
    out = merge_two_sets(&out, 'b', 'g');
    out = merge_three(&out, 'r', 'g', 'b');
    out = merge_three(&out, 'g', 'r', 'b');
    out = merge_three(&out, 'b', 'g', 'r');
    out = merge_two(&out, 'g', 'r');
    out = merge_two(&out, 'g', 'b');
    out = merge_two(&out, 'b', 'r');
    out = merge_two(&out, 'b', 'g');
    out = merge_two(&out, 'r', 'g');
    out = merge_two(&out, 'r', 'b');
    dedupe(&out)
}

/// The site's `h(e, t, n)`.
fn merge_pair(input: &str, first: char, second: char) -> String {
    let permutations = [
        format!("{first}-{first}-{first}"),
        format!("{second}-{second}-{second}"),
        format!("{first}-{first}-{second}"),
        format!("{first}-{second}-{first}"),
        format!("{second}-{first}-{first}"),
        format!("{second}-{second}-{first}"),
        format!("{second}-{first}-{second}"),
        format!("{first}-{second}-{second}"),
    ];
    if !permutations.iter().all(|value| input.contains(value)) {
        return input.to_owned();
    }
    let filtered = input
        .split('|')
        .filter(|token| !permutations.iter().any(|value| value.as_str() == *token))
        .collect::<Vec<_>>()
        .join("|");
    merged(
        &filtered,
        &format!("[{first}{second}]-[{first}{second}]-[{first}{second}]"),
    )
}

/// The site's `g(e, t, n, r)`.
fn merge_third(input: &str, first: char, second: char, third: char) -> String {
    let first_set =
        format!("{first}-{first}-{second}|{first}-{second}-{first}|{second}-{first}-{first}");
    let second_set =
        format!("{first}-{first}-{third}|{first}-{third}-{first}|{third}-{first}-{first}");
    if !input.contains(&first_set) || !input.contains(&second_set) {
        return input.to_owned();
    }
    let filtered = input
        .split('|')
        .filter(|token| !matches_any(token, &first_set) && !matches_any(token, &second_set))
        .collect::<Vec<_>>()
        .join("|");
    merged(
        &filtered,
        &format!(
            "{first}-{first}-[{second}{third}]|{first}-[{second}{third}]-{first}|[{second}{third}]-{first}-{first}"
        ),
    )
}

/// The site's `_(e, t, n)`.
fn merge_two(input: &str, first: char, second: char) -> String {
    let solid = format!("{first}-{first}-{first}");
    let mixed =
        format!("{first}-{first}-{second}|{first}-{second}-{first}|{second}-{first}-{first}");
    if !input.contains(&solid) || !input.contains(&mixed) {
        return input.to_owned();
    }
    let filtered = input
        .split('|')
        .filter(|token| *token != solid.as_str() && !matches_any(token, &mixed))
        .collect::<Vec<_>>()
        .join("|");
    merged(
        &filtered,
        &format!(
            "{first}-{first}-{second}|{first}-[{first}{second}]-{first}|{second}-{first}-{first}"
        ),
    )
}

/// The site's `v(e, t, n)`.
fn merge_two_sets(input: &str, first: char, second: char) -> String {
    let first_set =
        format!("{first}-{first}-{second}|{first}-{second}-{first}|{second}-{first}-{first}");
    let second_set =
        format!("{second}-{second}-{first}|{second}-{first}-{second}|{first}-{second}-{second}");
    if !input.contains(&first_set) || !input.contains(&second_set) {
        return input.to_owned();
    }
    let filtered = input
        .split('|')
        .filter(|token| !matches_any(token, &first_set) && !matches_any(token, &second_set))
        .collect::<Vec<_>>()
        .join("|");
    merged(
        &filtered,
        &format!(
            "{first}-[{first}{second}]-{second}|{second}-[{first}{second}]-{first}|{first}-{second}-{first}|{second}-{first}-{second}"
        ),
    )
}

/// The site's `y(e, t, n, r)`.
fn remove_if_both(input: &str, first: char, second: char, third: char) -> String {
    let trigger = format!("{first}-{first}-|-{first}-{first}|{first}-[rgb]-{first}");
    if !input.contains(&trigger) {
        return input.to_owned();
    }
    let pattern = format!(
        "{first}-{first}-{first}|{first}-{first}-[{second}{third}]|[{second}{third}]-{first}-{first}|{first}-[{second}{third}]-{first}"
    );
    input
        .split('|')
        .filter(|token| !matches_any(token, &pattern))
        .collect::<Vec<_>>()
        .join("|")
}

/// The site's `b(e, t, n, r)`.
fn merge_three(input: &str, first: char, second: char, third: char) -> String {
    if !(input.contains(&format!("{first}-{first}-{first}"))
        && input.contains(&format!("{first}-{first}-{second}"))
        && input.contains(&format!("{first}-{first}-{third}")))
    {
        return input.to_owned();
    }
    let pattern = format!(
        "{first}-{first}-{first}|{first}-{first}-{second}|{first}-{second}-{first}|{second}-{first}-{first}|{first}-{first}-{third}|{first}-{third}-{first}|{third}-{first}-{first}|{first}-{first}-|-{first}-{first}|{first}-[rgb]-{first}"
    );
    let filtered = input
        .split('|')
        .filter(|token| !matches_any(token, &pattern))
        .collect::<Vec<_>>()
        .join("|");
    merged(&filtered, &any_third(first))
}

/// The site's `y`/`b` helpers use `String.match(regex)`; these patterns only need literal
/// characters and single-character classes such as `[gr]`, so a tiny matcher avoids a regex crate.
fn matches_any(token: &str, pattern: &str) -> bool {
    pattern
        .split('|')
        .any(|alternative| alternative_matches(token, alternative))
}

fn alternative_matches(token: &str, alternative: &str) -> bool {
    let token: Vec<char> = token.chars().collect();
    let mut index = 0;
    let mut characters = alternative.chars().peekable();
    while let Some(character) = characters.next() {
        if character == '[' {
            let mut class = Vec::new();
            for member in characters.by_ref() {
                if member == ']' {
                    break;
                }
                class.push(member);
            }
            if index >= token.len() || !class.contains(&token[index]) {
                return false;
            }
        } else if index >= token.len() || token[index] != character {
            return false;
        }
        index += 1;
    }
    index == token.len()
}

fn dedupe(input: &str) -> String {
    let mut seen = Vec::new();
    for token in input.split('|') {
        if !seen.contains(&token) {
            seen.push(token);
        }
    }
    seen.join("|")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build(set: &[Poe1VendorToggle]) -> String {
        let mut builder = Poe1VendorBuilder::default();
        for toggle in set {
            builder.toggle(*toggle);
        }
        builder.build_regex()
    }

    #[test]
    fn defaults_are_empty() {
        assert_eq!(build(&[]), "");
        assert_eq!(Poe1VendorBuilder::default().length(), 0);
    }

    #[test]
    fn socket_and_link_controls_match_the_site() {
        assert_eq!(
            build(&[Poe1VendorToggle::AnySixSocket]),
            "\"(\\w[ -]){5}\\w\""
        );
        assert_eq!(
            build(&[Poe1VendorToggle::AnySixSocket, Poe1VendorToggle::AnySixLink]),
            "\"(\\w[ -]){5}\\w|(-\\w){5}\""
        );
        assert_eq!(
            build(&[Poe1VendorToggle::AnyThreeColorLink]),
            "([rgb]-){2}[rgb]"
        );
        assert_eq!(build(&[Poe1VendorToggle::AnyFourLink]), "-\\w-.-");
        assert_eq!(
            build(&[Poe1VendorToggle::AnySixColorLink]),
            "([rgb]-){5}[rgb]"
        );
    }

    #[test]
    fn colour_merging_matches_the_site() {
        assert_eq!(build(&[Poe1VendorToggle::Rrr]), "r-r-r");
        assert_eq!(build(&[Poe1VendorToggle::Rrg]), "r-r-g|r-g-r|g-r-r");
        assert_eq!(
            build(&[Poe1VendorToggle::Rrr, Poe1VendorToggle::Rrg]),
            "r-r-g|r-[rg]-r|g-r-r"
        );
        assert_eq!(
            build(&[
                Poe1VendorToggle::Rrr,
                Poe1VendorToggle::Rrg,
                Poe1VendorToggle::Rrb
            ]),
            "r-r-r|r-r-[gb]|r-[gb]-r|[gb]-r-r"
        );
        assert_eq!(
            build(&[
                Poe1VendorToggle::RrAny,
                Poe1VendorToggle::GgAny,
                Poe1VendorToggle::BbAny
            ]),
            "r-r-|-r-r|r-.-r|g-g-|-g-g|g-.-g|b-b-|-b-b|b-.-b"
        );
        assert_eq!(build(&[Poe1VendorToggle::Rr]), "r-r");
        assert_eq!(
            build(&[Poe1VendorToggle::Rb, Poe1VendorToggle::Gr]),
            "r-b|b-r|g-r|r-g"
        );
        assert_eq!(build(&[Poe1VendorToggle::Ggr]), "g-g-r|g-r-g|r-g-g");
        assert_eq!(build(&[Poe1VendorToggle::Ggb]), "g-g-b|g-b-g|b-g-g");
        assert_eq!(build(&[Poe1VendorToggle::Bbr]), "b-b-r|b-r-b|r-b-b");
        assert_eq!(build(&[Poe1VendorToggle::Bbg]), "b-b-g|b-g-b|g-b-b");
        assert_eq!(
            build(&[Poe1VendorToggle::Ggr, Poe1VendorToggle::Ggb]),
            "g-g-[rb]|g-[rb]-g|[rb]-g-g"
        );
        assert_eq!(
            build(&[Poe1VendorToggle::Bbr, Poe1VendorToggle::Bbg]),
            "b-b-[rg]|b-[rg]-b|[rg]-b-b"
        );
    }

    #[test]
    fn movement_gems_damage_and_weapons_match_the_site() {
        assert_eq!(
            build(&[
                Poe1VendorToggle::MovementTen,
                Poe1VendorToggle::MovementFifteen
            ]),
            "Runn|rint"
        );
        assert_eq!(build(&[Poe1VendorToggle::PlusAny]), "\"ll g\"");
        assert_eq!(
            build(&[
                Poe1VendorToggle::PlusLightning,
                Poe1VendorToggle::PlusFire,
                Poe1VendorToggle::PlusCold,
                Poe1VendorToggle::PlusPhys,
                Poe1VendorToggle::PlusChaos
            ]),
            "\"ll g\""
        );
        assert_eq!(
            build(&[Poe1VendorToggle::PlusFire, Poe1VendorToggle::PlusCold]),
            "\"me Sh|singe\""
        );
        assert_eq!(
            build(&[
                Poe1VendorToggle::DamagePhys,
                Poe1VendorToggle::DamageFire,
                Poe1VendorToggle::DamageCold,
                Poe1VendorToggle::DamageChaos
            ]),
            "\"d.+cal d|fi.+d.+er$|co.+d.+er$|ch.+d.+er$\""
        );
        assert_eq!(
            build(&[Poe1VendorToggle::WeaponAxe, Poe1VendorToggle::WeaponWand]),
            "s:.+(ax|wa)"
        );
        assert_eq!(build(&[Poe1VendorToggle::WeaponAxe]), "s:.+ax");
    }

    #[test]
    fn specific_link_counts_match_the_site() {
        let mut builder = Poe1VendorBuilder::default();
        builder.colors.spec_link = true;
        builder.colors.spec_link_r = Some(2);
        assert_eq!(builder.build_regex(), "ts:.+(\\S*r){2}");

        builder.colors.spec_link_r = None;
        builder.colors.spec_link_g = Some(1);
        builder.colors.spec_link_b = Some(3);
        assert_eq!(builder.build_regex(), "ts:.+(?=(\\S*g){1})(\\S*b){3}");
    }

    #[test]
    fn a_full_combination_matches_the_site() {
        let mut builder = Poe1VendorBuilder::default();
        for toggle in [
            Poe1VendorToggle::AnySixSocket,
            Poe1VendorToggle::MovementTen,
            Poe1VendorToggle::Rrr,
            Poe1VendorToggle::Rrg,
            Poe1VendorToggle::Rrb,
            Poe1VendorToggle::Rr,
            Poe1VendorToggle::PlusLightning,
            Poe1VendorToggle::DamagePhys,
            Poe1VendorToggle::WeaponAxe,
        ] {
            builder.toggle(toggle);
        }
        assert_eq!(
            builder.build_regex(),
            "\"(\\w[ -]){5}\\w|r-r-r|r-r-[gb]|r-[gb]-r|[gb]-r-r|r-r|Runn|derha|d.+cal d|s:.+ax\""
        );
    }

    #[test]
    fn reset_clears_every_control() {
        let mut builder = Poe1VendorBuilder::default();
        builder.toggle(Poe1VendorToggle::Rrr);
        builder.colors.spec_link = true;
        builder.colors.spec_link_r = Some(3);
        builder.reset();
        assert_eq!(builder, Poe1VendorBuilder::default());
    }

    #[test]
    fn every_toggle_has_a_unique_label_and_section() {
        for (index, toggle) in Poe1VendorToggle::ALL.iter().enumerate() {
            assert!(!toggle.label().is_empty());
            assert!(!toggle.section().is_empty());
            for other in Poe1VendorToggle::ALL.iter().skip(index + 1) {
                assert_ne!(toggle.label(), other.label());
            }
        }
    }
}
