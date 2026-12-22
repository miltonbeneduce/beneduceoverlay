//! The Battlegrounds part of HearthstoneJSON's card list.

use bg_card_db::Card as SimCard;
use bo_core::tribe::{PER_LOBBY, Tribe};
use serde::{Deserialize, Deserializer, Serialize, de};
use std::{
    collections::{BTreeSet, HashMap},
    fmt,
    io::Read,
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Card {
    pub id: String,
    pub name: String,
    pub tier: Option<u8>,
    /// What the card does, as plain text. Empty for heroes.
    pub text: String,
    /// Types this card belongs to, or is tied to without belonging (such as Kangor's Apprentice).
    pub tribes: Vec<Tribe>,
    /// Counts as every type.
    pub all_tribes: bool,
    /// Can appear in Bob's normal shop.
    pub in_pool: bool,
    dbf: u32,
    /// For golden minions: the normal version.
    normal: Option<u32>,
}

#[derive(Debug, Default)]
pub struct Cards {
    list: Vec<Card>,
    by_id: HashMap<String, usize>,
    by_dbf: HashMap<u32, usize>,
}

impl Cards {
    pub fn new(list: Vec<Card>) -> Self {
        let by_id = list.iter().enumerate().map(|(i, c)| (c.id.clone(), i));
        let by_dbf = list.iter().enumerate().map(|(i, c)| (c.dbf, i));
        Self {
            by_id: by_id.collect(),
            by_dbf: by_dbf.collect(),
            list,
        }
    }

    /// Separates the cards for this app from those for the simulator.
    pub fn split(entries: Vec<Entry>) -> (Self, Vec<SimCard>) {
        let (mut cards, mut sim) = (Vec::new(), Vec::new());
        for entry in entries {
            cards.extend(entry.card);
            sim.extend(entry.sim);
        }
        // The simulator expects them in this order.
        sim.sort_unstable_by(|a, b| a.id.cmp(&b.id));
        (Self::new(cards), sim)
    }

    /// Bob only sells types that are in the lobby, so five different ones settle it. Empty before
    /// that.
    pub fn lobby_from_shop(&self, seen: &BTreeSet<String>) -> Vec<Tribe> {
        let types: BTreeSet<Tribe> = seen
            .iter()
            .filter_map(|id| self.get(id))
            .filter(|card| card.in_pool && !card.all_tribes && card.tribes.len() == 1)
            .map(|card| card.tribes[0])
            .collect();
        if types.len() == PER_LOBBY {
            types.into_iter().collect()
        } else {
            Vec::new()
        }
    }

    pub fn list(&self) -> &[Card] {
        &self.list
    }

    pub fn get(&self, id: &str) -> Option<&Card> {
        self.by_id.get(id).map(|&index| &self.list[index])
    }

    /// The normal version of a golden minion; any other card is returned as it is.
    pub fn normal(&self, id: &str) -> Option<&Card> {
        let card = self.get(id)?;
        let normal = card.normal.and_then(|dbf| self.by_dbf.get(&dbf));
        Some(normal.map_or(card, |&index| &self.list[index]))
    }
}

/// One card as this app uses it, and as the fight simulator needs it.
#[derive(Serialize, Deserialize)]
pub struct Entry {
    pub card: Option<Card>,
    pub sim: Option<SimCard>,
}

/// Hero skins share the statistics of the original hero.
pub fn base_hero(id: &str) -> &str {
    match id.split_once("_SKIN_").map_or(id, |(base, _)| base) {
        // Aranna turns into this during the match.
        "TB_BaconShop_HERO_59t" => "TB_BaconShop_HERO_59",
        base => base,
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawCard {
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    text: String,
    dbf_id: u32,
    #[serde(rename = "type")]
    kind: Option<String>,
    tech_level: Option<u8>,
    race: Option<String>,
    #[serde(default)]
    races: Vec<String>,
    #[serde(default)]
    battlegrounds_associated_races: Vec<String>,
    #[serde(default)]
    battlegrounds_hero: bool,
    battlegrounds_normal_dbf_id: Option<u32>,
    #[serde(default)]
    is_battlegrounds_pool_minion: bool,
    #[serde(default)]
    is_battlegrounds_pool_spell: bool,
    #[serde(default)]
    is_battlegrounds_buddy: bool,
    #[serde(default)]
    is_battlegrounds_duos_exclusive: bool,
    set: Option<String>,
    attack: Option<i32>,
    health: Option<i32>,
    cost: Option<u8>,
    #[serde(default)]
    mechanics: Vec<String>,
    battlegrounds_skin_parent_id: Option<u32>,
    battlegrounds_premium_dbf_id: Option<u32>,
}

impl RawCard {
    /// The same choice of cards and fields as `bg_card_db::import`, which would need the whole
    /// file in memory.
    fn sim(&self) -> Option<SimCard> {
        let wanted = self.set.as_deref() == Some("BATTLEGROUNDS")
            || self.is_battlegrounds_pool_minion
            || self.is_battlegrounds_pool_spell
            || self.is_battlegrounds_buddy;
        if !wanted || self.name.is_empty() {
            return None;
        }
        let mut races: Vec<_> = self.races.iter().chain(&self.race).cloned().collect();
        races.sort_unstable();
        races.dedup();
        Some(SimCard {
            id: self.id.clone(),
            dbf_id: self.dbf_id,
            name: self.name.clone(),
            kind: self.kind.clone()?,
            tier: self.tech_level,
            attack: self.attack,
            health: self.health,
            cost: self.cost,
            pool_minion: self.is_battlegrounds_pool_minion,
            pool_spell: self.is_battlegrounds_pool_spell,
            duos_exclusive: self.is_battlegrounds_duos_exclusive,
            buddy: self.is_battlegrounds_buddy,
            hero_dbf_id: self.battlegrounds_skin_parent_id,
            normal_dbf_id: self.battlegrounds_normal_dbf_id,
            golden_dbf_id: self.battlegrounds_premium_dbf_id,
            races,
            mechanics: self.mechanics.clone(),
        })
    }

    fn keep(self) -> Option<Card> {
        let wanted = match self.kind.as_deref()? {
            "HERO" => self.battlegrounds_hero,
            "MINION" => self.tech_level.is_some() || self.battlegrounds_normal_dbf_id.is_some(),
            _ => false,
        };
        if !wanted {
            return None;
        }
        let races = || self.races.iter().chain(&self.race);
        let mut tribes: Vec<Tribe> = races()
            .chain(&self.battlegrounds_associated_races)
            .filter_map(|race| Tribe::from_card_race(race))
            .collect();
        tribes.sort_unstable();
        tribes.dedup();
        Some(Card {
            tier: self.tech_level,
            text: if self.kind.as_deref() == Some("MINION") {
                plain(&self.text)
            } else {
                String::new()
            },
            all_tribes: races().any(|race| race == "ALL"),
            tribes,
            in_pool: self.is_battlegrounds_pool_minion,
            dbf: self.dbf_id,
            normal: self.battlegrounds_normal_dbf_id,
            id: self.id,
            name: self.name,
        })
    }
}

/// Removes formatting such as `<b>` and the line breaks made for the printed card.
fn plain(text: &str) -> String {
    let text = text.trim_start_matches("[x]");
    // Keywords on a line of their own have no full stop: `<b>Taunt</b>\n<b>Deathrattle:</b> ...`
    let (first, rest) = match text.split_once('\n') {
        Some((first, rest))
            if first.starts_with("<b>")
                && first.ends_with("</b>")
                && first.matches("<b>").count() == 1
                && !first.ends_with(":</b>")
                && !first.ends_with(".</b>") =>
        {
            (first, format!(". {rest}"))
        }
        _ => (text, String::new()),
    };
    let mut clean = String::with_capacity(text.len());
    let mut in_tag = false;
    for letter in first.chars().chain(rest.chars()) {
        match letter {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if in_tag => {}
            _ => clean.push(letter),
        }
    }
    clean.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Reads the full card list one card at a time and keeps only what is needed.
pub fn parse(input: impl Read) -> serde_json::Result<Vec<Entry>> {
    struct Kept(Vec<Entry>);
    impl<'de> Deserialize<'de> for Kept {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            struct Visitor;
            impl<'de> de::Visitor<'de> for Visitor {
                type Value = Kept;
                fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                    f.write_str("a list of cards")
                }
                fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<Kept, A::Error> {
                    let mut kept = Vec::new();
                    while let Some(card) = seq.next_element::<RawCard>()? {
                        let sim = card.sim();
                        let card = card.keep();
                        if card.is_some() || sim.is_some() {
                            kept.push(Entry { card, sim });
                        }
                    }
                    Ok(Kept(kept))
                }
            }
            deserializer.deserialize_seq(Visitor)
        }
    }
    serde_json::from_reader(input).map(|Kept(cards)| cards)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const CARDS: &str = r#"[
        {"id":"BGS_012","dbfId":1,"name":"Kangor's Apprentice","type":"MINION","techLevel":5,
         "battlegroundsAssociatedRaces":["MECHANICAL"],"isBattlegroundsPoolMinion":true},
        {"id":"TB_BaconUps_087","dbfId":2,"name":"Kangor's Apprentice","type":"MINION",
         "techLevel":5,"battlegroundsNormalDbfId":1},
        {"id":"DRAKKARI","dbfId":3,"name":"Drakkari Enchanter","type":"MINION","techLevel":5},
        {"id":"DUAL","dbfId":4,"name":"Dual","type":"MINION","techLevel":2,"race":"BEAST",
         "races":["BEAST","UNDEAD"],"isBattlegroundsPoolMinion":true},
        {"id":"AMALGAM","dbfId":5,"name":"Amalgam","type":"MINION","techLevel":6,"race":"ALL"},
        {"id":"DEMON","dbfId":8,"name":"Tichondrius","type":"MINION","techLevel":6,"race":"DEMON"},
        {"id":"HERO_A","dbfId":6,"name":"Hero A","type":"HERO","battlegroundsHero":true},
        {"id":"EX1_001","dbfId":7,"name":"Constructed","type":"MINION"}
    ]"#;

    pub fn sample() -> Cards {
        Cards::split(parse(CARDS.as_bytes()).unwrap()).0
    }

    #[test]
    fn keeps_battlegrounds_cards_and_maps_golden_ones() {
        let cards = sample();
        assert_eq!(cards.list().len(), 7);
        assert!(cards.get("EX1_001").is_none());
        assert_eq!(cards.normal("TB_BaconUps_087").unwrap().id, "BGS_012");
        assert_eq!(cards.normal("DUAL").unwrap().id, "DUAL");
        assert_eq!(cards.get("BGS_012").unwrap().tribes, [Tribe::Mech]);
        assert_eq!(
            cards.get("DUAL").unwrap().tribes,
            [Tribe::Beast, Tribe::Undead]
        );
        assert!(cards.get("AMALGAM").unwrap().all_tribes);
    }

    #[test]
    fn card_text_becomes_plain() {
        assert_eq!(
            plain(
                "[x]<b>Windfury</b>. At the end of your turn,\n\u{a0}\u{a0}this gains +2/+2. <i>(Once!)</i>"
            ),
            "Windfury. At the end of your turn, this gains +2/+2. (Once!)"
        );
        assert_eq!(
            plain("<b>Taunt</b>\n<b>Deathrattle:</b> Get a\nrandom Elemental."),
            "Taunt. Deathrattle: Get a random Elemental."
        );
        assert_eq!(
            plain("<b>Battlecry:</b>\nGain +1/+1."),
            "Battlecry: Gain +1/+1."
        );
        assert_eq!(plain("<b>Discover</b> a\nBeast."), "Discover a Beast.");
    }

    #[test]
    fn simulator_cards_match_the_original_import() {
        let file = r#"[
            {"id":"B","dbfId":2,"name":"B","type":"MINION","set":"BATTLEGROUNDS","techLevel":3,
             "attack":4,"health":5,"cost":1,"race":"BEAST","races":["UNDEAD","BEAST"],
             "mechanics":["TAUNT"],"battlegroundsPremiumDbfId":9},
            {"id":"A","dbfId":1,"name":"A","type":"SPELL","isBattlegroundsPoolSpell":true},
            {"id":"C","dbfId":3,"name":"C","type":"MINION","set":"CORE"},
            {"id":"E","dbfId":4,"name":"E","type":"ENCHANTMENT","set":"BATTLEGROUNDS"}
        ]"#;
        let (_, ours) = Cards::split(parse(file.as_bytes()).unwrap());
        let original = bg_card_db::import(file.as_bytes()).unwrap();
        assert_eq!(ours.len(), 3);
        assert_eq!(
            serde_json::to_string(&ours).unwrap(),
            serde_json::to_string(&original).unwrap()
        );
    }

    #[test]
    fn skins_map_to_their_hero() {
        assert_eq!(base_hero("BG20_HERO_100_SKIN_A4"), "BG20_HERO_100");
        assert_eq!(base_hero("BG20_HERO_100"), "BG20_HERO_100");
    }
}
