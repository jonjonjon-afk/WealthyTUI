//! Pure PoE 2 vendor regex building.
//!
//! The site's `v()`/`y()` generator is ported here. It is code-only: no catalog is needed and the
//! whole feature works offline. A vendor configuration is one or more groups; conditions inside a
//! group are joined with OR or AND, and groups are joined with a space (implicit AND).

/// How the conditions inside one group combine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VendorCondition {
    #[default]
    Or,
    And,
}

impl VendorCondition {
    pub fn label(self) -> &'static str {
        match self {
            Self::Or => "OR",
            Self::And => "AND",
        }
    }
}

/// One group of vendor conditions.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct VendorGroup {
    pub condition: VendorCondition,
    pub quality: bool,
    pub sockets: bool,
    pub attack_speed: bool,
    pub cast_speed: bool,
    pub move30: bool,
    pub move25: bool,
    pub move20: bool,
    pub move15: bool,
    pub move10: bool,
    pub fire_res: bool,
    pub cold_res: bool,
    pub lightning_res: bool,
    pub chaos_res: bool,
    pub physical: bool,
    pub spell_damage: bool,
    pub elemental: bool,
    pub cold_damage: bool,
    pub fire_damage: bool,
    pub lightning_damage: bool,
    pub chaos_damage: bool,
    pub spirit: bool,
    pub rarity: bool,
    pub max_life: bool,
    pub max_mana: bool,
    pub skill_level: bool,
    pub skill_level_minion: bool,
    pub skill_level_melee: bool,
    pub skill_level_spell: bool,
    pub skill_level_fire: bool,
    pub skill_level_cold: bool,
    pub skill_level_lightning: bool,
    pub skill_level_chaos: bool,
    pub skill_level_physical: bool,
    pub skill_level_projectile: bool,
    pub strength: bool,
    pub dexterity: bool,
    pub intelligence: bool,
    pub rare: bool,
    pub magic: bool,
    pub normal: bool,
    pub amulets: bool,
    pub rings: bool,
    pub belts: bool,
    pub daggers: bool,
    pub wands: bool,
    pub one_hand_maces: bool,
    pub sceptres: bool,
    pub bows: bool,
    pub staves: bool,
    pub two_hand_maces: bool,
    pub quarterstaves: bool,
    pub spears: bool,
    pub crossbows: bool,
    pub talisman: bool,
    pub gloves: bool,
    pub boots: bool,
    pub body_armours: bool,
    pub helmets: bool,
    pub quivers: bool,
    pub foci: bool,
    pub shields: bool,
    pub bucklers: bool,
    /// 0/0 means "no level filter"; the generator treats a missing max as 99.
    pub item_level_min: u8,
    pub item_level_max: u8,
    pub character_level_min: u8,
    pub character_level_max: u8,
}

impl VendorGroup {
    fn is_empty(&self) -> bool {
        VendorToggle::ALL.iter().all(|toggle| !toggle.is_set(self))
            && self.item_level_min == 0
            && self.item_level_max == 0
            && self.character_level_min == 0
            && self.character_level_max == 0
    }
}

/// A vendor condition that can be toggled on one group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VendorToggle {
    Quality,
    Sockets,
    AttackSpeed,
    CastSpeed,
    Move30,
    Move25,
    Move20,
    Move15,
    Move10,
    FireRes,
    ColdRes,
    LightningRes,
    ChaosRes,
    Physical,
    SpellDamage,
    Elemental,
    ColdDamage,
    FireDamage,
    LightningDamage,
    ChaosDamage,
    Spirit,
    Rarity,
    MaxLife,
    MaxMana,
    SkillLevel,
    SkillLevelMinion,
    SkillLevelMelee,
    SkillLevelSpell,
    SkillLevelFire,
    SkillLevelCold,
    SkillLevelLightning,
    SkillLevelChaos,
    SkillLevelPhysical,
    SkillLevelProjectile,
    Strength,
    Dexterity,
    Intelligence,
    Rare,
    Magic,
    Normal,
    Amulets,
    Rings,
    Belts,
    Daggers,
    Wands,
    OneHandMaces,
    Sceptres,
    Bows,
    Staves,
    TwoHandMaces,
    Quarterstaves,
    Spears,
    Crossbows,
    Talisman,
    Gloves,
    Boots,
    BodyArmours,
    Helmets,
    Quivers,
    Foci,
    Shields,
    Bucklers,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VendorSection {
    Properties,
    Movement,
    Resistances,
    Modifiers,
    SkillLevels,
    Attributes,
    Rarity,
    ItemClass,
}

macro_rules! vendor_toggles {
    ($( $variant:ident => $field:ident, $section:ident, $label:expr );* $(;)?) => {
        impl VendorToggle {
            pub const ALL: &'static [Self] = &[$(Self::$variant),*];

            pub fn section(self) -> VendorSection {
                match self { $(Self::$variant => VendorSection::$section),* }
            }

            pub fn label(self) -> &'static str {
                match self { $(Self::$variant => $label),* }
            }

            pub fn is_set(self, group: &VendorGroup) -> bool {
                match self { $(Self::$variant => group.$field),* }
            }

            pub fn set(self, group: &mut VendorGroup, value: bool) {
                match self { $(Self::$variant => group.$field = value),* }
            }
        }
    };
}

vendor_toggles! {
    Quality => quality, Properties, "Quality";
    Sockets => sockets, Properties, "Sockets";
    AttackSpeed => attack_speed, Properties, "Attack speed";
    CastSpeed => cast_speed, Properties, "Cast speed";

    Move30 => move30, Movement, "Movement speed 30%";
    Move25 => move25, Movement, "Movement speed 25%";
    Move20 => move20, Movement, "Movement speed 20%";
    Move15 => move15, Movement, "Movement speed 15%";
    Move10 => move10, Movement, "Movement speed 10%";

    FireRes => fire_res, Resistances, "Fire resistance";
    ColdRes => cold_res, Resistances, "Cold resistance";
    LightningRes => lightning_res, Resistances, "Lightning resistance";
    ChaosRes => chaos_res, Resistances, "Chaos resistance";

    Physical => physical, Modifiers, "Physical damage";
    SpellDamage => spell_damage, Modifiers, "Spell damage";
    Elemental => elemental, Modifiers, "Elemental damage";
    ColdDamage => cold_damage, Modifiers, "Cold damage";
    FireDamage => fire_damage, Modifiers, "Fire damage";
    LightningDamage => lightning_damage, Modifiers, "Lightning damage";
    ChaosDamage => chaos_damage, Modifiers, "Chaos damage";
    Spirit => spirit, Modifiers, "+# Spirit";
    Rarity => rarity, Modifiers, "Increased rarity";
    MaxLife => max_life, Modifiers, "Maximum life";
    MaxMana => max_mana, Modifiers, "Maximum mana";

    SkillLevel => skill_level, SkillLevels, "+# skill levels";
    SkillLevelMinion => skill_level_minion, SkillLevels, "+# minion skills";
    SkillLevelMelee => skill_level_melee, SkillLevels, "+# melee skills";
    SkillLevelSpell => skill_level_spell, SkillLevels, "+# spell skills";
    SkillLevelFire => skill_level_fire, SkillLevels, "+# fire spell skills";
    SkillLevelCold => skill_level_cold, SkillLevels, "+# cold spell skills";
    SkillLevelLightning => skill_level_lightning, SkillLevels, "+# lightning spell skills";
    SkillLevelChaos => skill_level_chaos, SkillLevels, "+# chaos spell skills";
    SkillLevelPhysical => skill_level_physical, SkillLevels, "+# physical spell skills";
    SkillLevelProjectile => skill_level_projectile, SkillLevels, "+# projectile skills";

    Strength => strength, Attributes, "Strength";
    Dexterity => dexterity, Attributes, "Dexterity";
    Intelligence => intelligence, Attributes, "Intelligence";

    Rare => rare, Rarity, "Rare";
    Magic => magic, Rarity, "Magic";
    Normal => normal, Rarity, "Normal";

    Amulets => amulets, ItemClass, "Amulets";
    Rings => rings, ItemClass, "Rings";
    Belts => belts, ItemClass, "Belts";
    Daggers => daggers, ItemClass, "Daggers";
    Wands => wands, ItemClass, "Wands";
    OneHandMaces => one_hand_maces, ItemClass, "One-hand maces";
    Sceptres => sceptres, ItemClass, "Sceptres";
    Bows => bows, ItemClass, "Bows";
    Staves => staves, ItemClass, "Staves";
    TwoHandMaces => two_hand_maces, ItemClass, "Two-hand maces";
    Quarterstaves => quarterstaves, ItemClass, "Quarterstaves";
    Spears => spears, ItemClass, "Spears";
    Crossbows => crossbows, ItemClass, "Crossbows";
    Talisman => talisman, ItemClass, "Talismans";
    Gloves => gloves, ItemClass, "Gloves";
    Boots => boots, ItemClass, "Boots";
    BodyArmours => body_armours, ItemClass, "Body armours";
    Helmets => helmets, ItemClass, "Helmets";
    Quivers => quivers, ItemClass, "Quivers";
    Foci => foci, ItemClass, "Foci";
    Shields => shields, ItemClass, "Shields";
    Bucklers => bucklers, ItemClass, "Bucklers";
}

pub const VENDOR_SECTIONS: [VendorSection; 8] = [
    VendorSection::Properties,
    VendorSection::Movement,
    VendorSection::Resistances,
    VendorSection::Modifiers,
    VendorSection::SkillLevels,
    VendorSection::Attributes,
    VendorSection::Rarity,
    VendorSection::ItemClass,
];

impl VendorSection {
    pub fn label(self) -> &'static str {
        match self {
            Self::Properties => "Item property",
            Self::Movement => "Movement speed",
            Self::Resistances => "Resistances",
            Self::Modifiers => "Item modifiers",
            Self::SkillLevels => "Skill levels",
            Self::Attributes => "Attributes",
            Self::Rarity => "Item rarity",
            Self::ItemClass => "Item class",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VendorBuilder {
    pub groups: Vec<VendorGroup>,
    pub selected: usize,
}

impl Default for VendorBuilder {
    fn default() -> Self {
        Self {
            groups: vec![VendorGroup::default()],
            selected: 0,
        }
    }
}

impl VendorBuilder {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn selected_group(&self) -> &VendorGroup {
        &self.groups[self.selected.min(self.groups.len().saturating_sub(1))]
    }

    pub fn selected_group_mut(&mut self) -> &mut VendorGroup {
        let index = self.selected.min(self.groups.len().saturating_sub(1));
        &mut self.groups[index]
    }

    pub fn select(&mut self, index: usize) {
        if index < self.groups.len() {
            self.selected = index;
        }
    }

    pub fn add_group(&mut self) {
        self.groups.push(VendorGroup::default());
        self.selected = self.groups.len() - 1;
    }

    pub fn remove_group(&mut self) {
        if self.groups.len() <= 1 {
            self.groups[0] = VendorGroup::default();
            self.selected = 0;
            return;
        }
        self.selected = self.selected.min(self.groups.len() - 1);
        self.groups.remove(self.selected);
        self.selected = self.selected.min(self.groups.len() - 1);
    }

    pub fn active_conditions(&self) -> usize {
        self.groups
            .iter()
            .map(|group| {
                VendorToggle::ALL
                    .iter()
                    .filter(|toggle| toggle.is_set(group))
                    .count()
                    + [group.item_level_min, group.item_level_max]
                        .iter()
                        .filter(|v| **v > 0)
                        .count()
                    + [group.character_level_min, group.character_level_max]
                        .iter()
                        .filter(|v| **v > 0)
                        .count()
            })
            .sum()
    }

    pub fn build_regex(&self) -> String {
        self.groups
            .iter()
            .map(group_regex)
            .filter(|group| !group.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
            .trim()
            .to_owned()
    }

    pub fn length(&self) -> usize {
        self.build_regex().chars().count()
    }
}

fn group_regex(group: &VendorGroup) -> String {
    if group.is_empty() {
        return String::new();
    }
    let mut parts = Vec::new();
    if group.quality {
        parts.push("y: \\+".to_owned());
    }
    if group.sockets {
        parts.push("ts: S".to_owned());
    }
    if let Some(rarity) = rarity_regex(group) {
        parts.push(rarity);
    }
    if let Some(level) = level_regex(group.item_level_min, group.item_level_max, "m level: ") {
        parts.push(level);
    }
    if let Some(level) = level_regex(
        group.character_level_min,
        group.character_level_max,
        "s: level ",
    ) {
        parts.push(level);
    }
    if let Some(resistances) = resistance_regex(group) {
        parts.push(resistances);
    }
    if let Some(movement) = movement_regex(group) {
        parts.push(movement);
    }
    parts.extend(mod_parts(group));
    if let Some(classes) = class_regex(group) {
        parts.push(classes);
    }
    match group.condition {
        VendorCondition::Or => format!("\"{}\"", parts.join("|")),
        VendorCondition::And => parts
            .iter()
            .map(|part| format!("\"{part}\""))
            .collect::<Vec<_>>()
            .join(" "),
    }
}

fn rarity_regex(group: &VendorGroup) -> Option<String> {
    let mut letters = Vec::new();
    if group.rare {
        letters.push("r");
    }
    if group.magic {
        letters.push("m");
    }
    if group.normal {
        letters.push("n");
    }
    if letters.is_empty() || letters.len() == 3 {
        return None;
    }
    let set = letters.join("|");
    Some(if letters.len() == 1 {
        format!("y: {set}")
    } else {
        format!("y: ({set})")
    })
}

fn resistance_regex(group: &VendorGroup) -> Option<String> {
    let mut parts = Vec::new();
    if group.fire_res {
        parts.push("re");
    }
    if group.cold_res {
        parts.push("ld");
    }
    if group.lightning_res {
        parts.push("ng");
    }
    if group.chaos_res {
        parts.push("os");
    }
    if parts.is_empty() {
        return None;
    }
    let set = parts.join("|");
    Some(if parts.len() > 1 {
        format!("({set}) res")
    } else {
        format!("{set} res")
    })
}

fn movement_regex(group: &VendorGroup) -> Option<String> {
    let high: Vec<&str> = [
        (group.move30, "30"),
        (group.move20, "20"),
        (group.move10, "10"),
    ]
    .into_iter()
    .filter_map(|(enabled, value)| enabled.then_some(value))
    .collect();
    let special: Vec<&str> = [(group.move25, "25"), (group.move15, "15")]
        .into_iter()
        .filter_map(|(enabled, value)| enabled.then_some(value))
        .collect();
    let count = high.len() + special.len();
    match count {
        0 => None,
        1 => Some(format!("{}% i.+mov", [high, special].concat().join(""))),
        5 => Some("\\d+% i.+mov".to_owned()),
        _ => {
            let high_part = if high.len() > 1 {
                format!(
                    "[{}]0",
                    high.iter()
                        .map(|value| value.chars().next().unwrap_or('0'))
                        .collect::<String>()
                )
            } else {
                high.join("|")
            };
            let special_part = if special.len() > 1 {
                format!(
                    "[{}]5",
                    special
                        .iter()
                        .map(|value| value.chars().next().unwrap_or('0'))
                        .collect::<String>()
                )
            } else {
                special.join("|")
            };
            let set = [high_part, special_part]
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join("|");
            Some(format!("({set})% i.+mov"))
        }
    }
}

fn mod_parts(group: &VendorGroup) -> Vec<String> {
    let damage = if group.elemental {
        "[cfl]".to_owned()
    } else {
        [
            (group.cold_damage, "co"),
            (group.chaos_damage, "ch"),
            (group.fire_damage, "f"),
            (group.lightning_damage, "l"),
        ]
        .into_iter()
        .filter_map(|(enabled, value)| enabled.then_some(value))
        .collect::<Vec<_>>()
        .join("|")
    };
    let damage_set = if damage.contains('|') {
        format!("({damage})")
    } else {
        damage.clone()
    };
    let attributes = [
        (group.strength, "str"),
        (group.dexterity, "d"),
        (group.intelligence, "int"),
    ]
    .into_iter()
    .filter_map(|(enabled, value)| enabled.then_some(value))
    .collect::<Vec<_>>()
    .join("|");
    [
        group.physical.then_some("ph.*da".to_owned()),
        group.spell_damage.then_some("ell.*ge$".to_owned()),
        (!damage.is_empty()).then(|| format!("\\d {damage_set}.+da")),
        group.skill_level.then_some("^\\+.*ills$".to_owned()),
        group
            .skill_level_minion
            .then_some("^\\+.*ion skills$".to_owned()),
        group
            .skill_level_melee
            .then_some("^\\+.*ee skills$".to_owned()),
        group
            .skill_level_spell
            .then_some("^\\+.*all sp.*ls$".to_owned()),
        group
            .skill_level_fire
            .then_some("^\\+.*re sp.*ls$".to_owned()),
        group
            .skill_level_cold
            .then_some("^\\+.*ld sp.*ls$".to_owned()),
        group
            .skill_level_lightning
            .then_some("^\\+.*ng sp.*ls$".to_owned()),
        group
            .skill_level_chaos
            .then_some("^\\+.*os sp.*ls$".to_owned()),
        group
            .skill_level_physical
            .then_some("^\\+.*al sp.*ls$".to_owned()),
        group
            .skill_level_projectile
            .then_some("^\\+.*ile skills$".to_owned()),
        group.spirit.then_some("o sp".to_owned()),
        group.rarity.then_some("d rari".to_owned()),
        group.attack_speed.then_some("ck spe".to_owned()),
        group.cast_speed.then_some("st spe".to_owned()),
        group.max_life.then_some("\\d.+m life".to_owned()),
        group.max_mana.then_some("\\d.+mana".to_owned()),
        (!attributes.is_empty()).then(|| format!("o (all a|{attributes})")),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn class_regex(group: &VendorGroup) -> Option<String> {
    let classes = [
        (group.amulets, "am"),
        (group.rings, "ri"),
        (group.belts, "be"),
        (group.daggers, "da"),
        (group.wands, "wa"),
        (group.one_hand_maces, "on"),
        (group.sceptres, "sc"),
        (group.bows, "bow"),
        (group.staves, "st"),
        (group.two_hand_maces, "tw"),
        (group.quarterstaves, "qua"),
        (group.spears, "spe"),
        (group.crossbows, "cr"),
        (group.talisman, "tali"),
        (group.gloves, "gl"),
        (group.boots, "boo"),
        (group.body_armours, "bod"),
        (group.helmets, "he"),
        (group.quivers, "qui"),
        (group.foci, "fo"),
        (group.shields, "sh"),
        (group.bucklers, "bu"),
    ];
    let selected: Vec<&str> = classes
        .into_iter()
        .filter_map(|(enabled, value)| enabled.then_some(value))
        .collect();
    match selected.len() {
        0 => None,
        1 => Some(format!("s: {}", selected[0])),
        _ => Some(format!("s: ({})", selected.join("|"))),
    }
}

/// The vendor-level `O(min,max,prefix)` helper.
fn level_regex(min: u8, max: u8, prefix: &str) -> Option<String> {
    let min = i32::from(min);
    let max = i32::from(max);
    if (min == 0 && max == 0) || (max > 0 && min > max) {
        return None;
    }
    let top = if max == 0 { 99 } else { max };
    if min == 0 && top == 99 {
        return Some(format!("{prefix}(\\d{{1,2}})\\b"));
    }
    if min > 0 && min == top {
        return Some(format!("{prefix}({min})\\b"));
    }
    let mut parts = Vec::new();
    if min <= 9 {
        parts.push(single_digit(min, 9.min(top)));
    }
    let low_tens = (10.max(min) / 10).min(top / 10);
    let high_tens = top / 10;
    if low_tens <= high_tens {
        if low_tens == high_tens {
            let start = if min > 9 { min % 10 } else { 0 };
            let end = top % 10;
            parts.push(format!("{low_tens}[{start}-{end}]"));
        } else {
            if min <= low_tens * 10 + 9 && min > low_tens * 10 {
                parts.push(format!("{low_tens}[{}-9]", min % 10));
            } else if min <= low_tens * 10 {
                parts.push(format!("{low_tens}\\d"));
            }
            if high_tens > low_tens + 1 {
                parts.push(format!("[{}-{}]\\d", low_tens + 1, high_tens - 1));
            }
            if top % 10 > 0 {
                parts.push(format!("{high_tens}[0-{}]", top % 10));
            } else {
                parts.push(format!("{high_tens}0"));
            }
        }
    }
    Some(format!("{prefix}({})\\b", parts.join("|")))
}

fn single_digit(min: i32, max: i32) -> String {
    if min > max {
        String::new()
    } else if min == max {
        min.to_string()
    } else if min == 0 && max == 9 {
        "\\d".to_owned()
    } else {
        format!("[{min}-{max}]")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group() -> VendorGroup {
        VendorGroup::default()
    }

    fn builder() -> VendorBuilder {
        VendorBuilder::default()
    }

    #[test]
    fn an_empty_vendor_builder_emits_nothing() {
        assert_eq!(builder().build_regex(), "");
        assert_eq!(builder().length(), 0);
    }

    #[test]
    fn the_or_group_matches_the_site() {
        let mut group = group();
        group.quality = true;
        group.rare = true;
        group.fire_res = true;
        group.cold_res = true;
        group.move30 = true;
        group.move25 = true;
        group.physical = true;
        group.spirit = true;
        group.item_level_min = 10;
        group.item_level_max = 20;
        group.character_level_min = 1;
        group.character_level_max = 99;
        group.rings = true;
        group.amulets = true;
        let mut builder = builder();
        builder.groups[0] = group;
        assert_eq!(
            builder.build_regex(),
            "\"y: \\+|y: r|m level: (1\\d|20)\\b|s: level ([1-9]|1\\d|[2-8]\\d|9[0-9])\\b|(re|ld) res|(30|25)% i.+mov|ph.*da|o sp|s: (am|ri)\""
        );
    }

    #[test]
    fn the_and_group_matches_the_site() {
        let mut group = group();
        group.condition = VendorCondition::And;
        group.quality = true;
        group.rare = true;
        group.fire_res = true;
        group.physical = true;
        group.item_level_min = 10;
        group.item_level_max = 20;
        group.rings = true;
        let mut builder = builder();
        builder.groups[0] = group;
        assert_eq!(
            builder.build_regex(),
            "\"y: \\+\" \"y: r\" \"m level: (1\\d|20)\\b\" \"re res\" \"ph.*da\" \"s: ri\""
        );
    }

    #[test]
    fn level_and_movement_helpers_match_the_site() {
        assert_eq!(level_regex(5, 5, "m level: ").unwrap(), "m level: (5)\\b");
        assert_eq!(
            level_regex(0, 99, "m level: ").unwrap(),
            "m level: (\\d{1,2})\\b"
        );
        assert_eq!(
            level_regex(40, 99, "m level: ").unwrap(),
            "m level: (4\\d|[5-8]\\d|9[0-9])\\b"
        );
        assert_eq!(level_regex(0, 0, "m level: "), None);
        let mut group = group();
        group.move30 = true;
        group.move20 = true;
        group.move10 = true;
        assert_eq!(movement_regex(&group).unwrap(), "([321]0)% i.+mov");
        group = VendorGroup::default();
        group.move25 = true;
        group.move15 = true;
        assert_eq!(movement_regex(&group).unwrap(), "([21]5)% i.+mov");
        group = VendorGroup::default();
        for toggle in [
            VendorToggle::Move30,
            VendorToggle::Move25,
            VendorToggle::Move20,
            VendorToggle::Move15,
            VendorToggle::Move10,
        ] {
            toggle.set(&mut group, true);
        }
        assert_eq!(movement_regex(&group).unwrap(), "\\d+% i.+mov");
    }

    #[test]
    fn modifier_parts_match_the_site() {
        let mut group = group();
        group.elemental = true;
        group.strength = true;
        group.dexterity = true;
        group.skill_level_spell = true;
        group.max_life = true;
        group.attack_speed = true;
        assert_eq!(
            mod_parts(&group),
            vec![
                "\\d [cfl].+da",
                "^\\+.*all sp.*ls$",
                "ck spe",
                "\\d.+m life",
                "o (all a|str|d)"
            ]
        );
    }

    #[test]
    fn classes_and_multiple_groups_match_the_site() {
        let mut first = group();
        first.rare = true;
        let mut second = group();
        second.condition = VendorCondition::And;
        second.quality = true;
        second.rings = true;
        let mut builder = builder();
        builder.groups = vec![first, second];
        assert_eq!(builder.build_regex(), "\"y: r\" \"y: \\+\" \"s: ri\"");
        assert_eq!(builder.active_conditions(), 3);
    }

    #[test]
    fn removing_the_last_group_keeps_one_empty_group() {
        let mut builder = builder();
        builder.groups[0].rare = true;
        builder.remove_group();
        assert_eq!(builder.groups.len(), 1);
        assert_eq!(builder.build_regex(), "");
        builder.add_group();
        assert_eq!(builder.groups.len(), 2);
        assert_eq!(builder.selected, 1);
        builder.groups[1].rings = true;
        builder.remove_group();
        assert_eq!(builder.groups.len(), 1);
        assert_eq!(builder.build_regex(), "");
    }
}
