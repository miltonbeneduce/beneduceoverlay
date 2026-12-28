//! Battlegrounds minion types.

use serde::{Deserialize, Serialize};

/// How many minion types are in each lobby.
pub const PER_LOBBY: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Tribe {
    Aberration,
    Beast,
    Demon,
    Dragon,
    Elemental,
    Mech,
    Murloc,
    Naga,
    Pirate,
    Quilboar,
    Undead,
}

/// Tribe, Hearthstone's race number, and its name in card data.
const TABLE: [(Tribe, i32, &str); 11] = [
    (Tribe::Aberration, 126, "ABERRATION"),
    (Tribe::Beast, 20, "BEAST"),
    (Tribe::Demon, 15, "DEMON"),
    (Tribe::Dragon, 24, "DRAGON"),
    (Tribe::Elemental, 18, "ELEMENTAL"),
    (Tribe::Mech, 17, "MECHANICAL"),
    (Tribe::Murloc, 14, "MURLOC"),
    (Tribe::Naga, 92, "NAGA"),
    (Tribe::Pirate, 23, "PIRATE"),
    (Tribe::Quilboar, 43, "QUILBOAR"),
    (Tribe::Undead, 11, "UNDEAD"),
];

impl Tribe {
    pub fn from_race(race: i32) -> Option<Self> {
        TABLE.iter().find(|row| row.1 == race).map(|row| row.0)
    }

    pub fn from_card_race(name: &str) -> Option<Self> {
        TABLE.iter().find(|row| row.2 == name).map(|row| row.0)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Aberration => "Aberration",
            Self::Beast => "Beast",
            Self::Demon => "Demon",
            Self::Dragon => "Dragon",
            Self::Elemental => "Elemental",
            Self::Mech => "Mech",
            Self::Murloc => "Murloc",
            Self::Naga => "Naga",
            Self::Pirate => "Pirate",
            Self::Quilboar => "Quilboar",
            Self::Undead => "Undead",
        }
    }
}

/// A complete, valid set of lobby tribes, or `None` if anything about it looks wrong.
pub fn lobby_from_races(races: &[i32]) -> Option<Vec<Tribe>> {
    let mut tribes: Vec<Tribe> = races
        .iter()
        .map(|&race| Tribe::from_race(race))
        .collect::<Option<_>>()?;
    tribes.sort_unstable();
    tribes.dedup();
    (tribes.len() == PER_LOBBY).then_some(tribes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_complete_known_lobbies() {
        assert_eq!(
            lobby_from_races(&[15, 24, 18, 14, 23]).unwrap(),
            [
                Tribe::Demon,
                Tribe::Dragon,
                Tribe::Elemental,
                Tribe::Murloc,
                Tribe::Pirate
            ]
        );
        assert_eq!(lobby_from_races(&[15, 24, 18, 14]), None);
        assert_eq!(lobby_from_races(&[15, 24, 18, 14, 9999]), None);
        assert_eq!(lobby_from_races(&[15, 15, 18, 14, 23]), None);
    }
}
