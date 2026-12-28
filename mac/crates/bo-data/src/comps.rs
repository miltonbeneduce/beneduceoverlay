//! Composition statistics, filtered by what can appear in the lobby.

use crate::{
    Bracket,
    cards::Cards,
    heroes::{RawPlace, shares},
};
use bo_core::tribe::{PER_LOBBY, Tribe};
use serde::{Deserialize, Deserializer, Serialize, de};
use std::{
    collections::{HashMap, HashSet},
    fmt,
    io::Read,
};

/// Fewer games than this say very little.
const MIN_GAMES: u32 = 200;
/// Share of final boards a card must be on to count as core, or as a common addition.
const CORE: f64 = 0.5;
const ADDON: f64 = 0.25;
/// A comp that nearly always has a card cannot be built without it.
const REQUIRED: f64 = 0.7;
const KEPT_CARDS: usize = 12;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompStats {
    pub archetype: String,
    pub brackets: Vec<BracketStats>,
    /// Normal card ids with the share of sampled final boards they are on, most common first.
    pub cards: Vec<(String, f64)>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BracketStats {
    pub bracket: Bracket,
    pub games: u32,
    pub average: f64,
    pub places: [f64; 8],
}

/// What the panel shows for one comp.
#[derive(Debug, Clone, PartialEq)]
pub struct Comp {
    /// Stays the same while the list changes.
    pub archetype: String,
    pub name: String,
    pub average: f64,
    /// Share of games finishing in the top four.
    pub top_four: f64,
    pub games: u32,
    pub core: Vec<CompCard>,
    pub addons: Vec<CompCard>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompCard {
    pub id: String,
    pub name: String,
    pub tier: Option<u8>,
    pub text: String,
}

/// Comps that can be built in this lobby, best average placement first.
/// With an unknown lobby (`lobby` not complete) nothing is filtered out.
pub fn available(
    comps: &[CompStats],
    cards: &Cards,
    lobby: &[Tribe],
    bracket: Bracket,
) -> Vec<Comp> {
    let mut list: Vec<Comp> = comps
        .iter()
        .filter(|comp| lobby.len() != PER_LOBBY || can_be_built(comp, cards, lobby))
        .filter_map(|comp| {
            let stats = comp
                .brackets
                .iter()
                .find(|stats| stats.bracket == bracket)?;
            let pick = |from: f64, below: f64| {
                comp.cards
                    .iter()
                    .filter(|(_, share)| *share >= from && *share < below)
                    .filter_map(|(id, _)| cards.get(id))
                    .filter(|card| lobby.len() != PER_LOBBY || in_lobby(card, lobby))
                    .map(|card| CompCard {
                        id: card.id.clone(),
                        name: card.name.clone(),
                        tier: card.tier,
                        text: card.text.clone(),
                    })
                    .collect()
            };
            (stats.games >= MIN_GAMES).then(|| Comp {
                archetype: comp.archetype.clone(),
                name: display_name(&comp.archetype),
                average: stats.average,
                top_four: stats.places[..4].iter().sum(),
                games: stats.games,
                core: pick(CORE, f64::INFINITY),
                addons: pick(ADDON, CORE),
            })
        })
        .collect();
    list.sort_by(|a, b| a.average.total_cmp(&b.average));
    list
}

/// The comp a final board belongs to: the one with most of its core cards on it.
pub fn classify<'a>(
    stats: &'a [CompStats],
    cards: &Cards,
    board: impl Iterator<Item = &'a str>,
) -> Option<&'a str> {
    let board: HashSet<&str> = board
        .map(|id| cards.normal(id).map_or(id, |card| &card.id))
        .collect();
    let score = |comp: &CompStats| {
        let core: Vec<_> = comp
            .cards
            .iter()
            .filter(|(_, share)| *share >= CORE)
            .collect();
        let present = core.iter().filter(|(id, _)| board.contains(id.as_str()));
        let (count, found) = present.fold((0, 0.0), |(count, sum), (_, share)| {
            (count + 1, sum + share)
        });
        let all: f64 = core.iter().map(|(_, share)| share).sum();
        (count >= 2 && found >= all / 2.0).then(|| found / all)
    };
    stats
        .iter()
        .filter_map(|comp| Some((score(comp)?, comp.archetype.as_str())))
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, archetype)| archetype)
}

fn in_lobby(card: &crate::cards::Card, lobby: &[Tribe]) -> bool {
    card.all_tribes || card.tribes.is_empty() || card.tribes.iter().any(|t| lobby.contains(t))
}

fn can_be_built(comp: &CompStats, cards: &Cards, lobby: &[Tribe]) -> bool {
    main_tribe(&comp.archetype).is_none_or(|tribe| lobby.contains(&tribe))
        && comp
            .cards
            .iter()
            .filter(|(_, share)| *share >= REQUIRED)
            .filter_map(|(id, _)| cards.get(id))
            .all(|card| in_lobby(card, lobby))
}

/// Archetypes are named like `mech_divine_shield`; `neutral_...` has no main tribe.
fn main_tribe(archetype: &str) -> Option<Tribe> {
    match archetype.split('_').next()? {
        "mech" => Some(Tribe::Mech),
        first => Tribe::from_card_race(&first.to_ascii_uppercase()),
    }
}

pub fn display_name(archetype: &str) -> String {
    let title = |word: &str| {
        let mut letters = word.chars();
        letters.next().map_or_else(String::new, |first| {
            first.to_uppercase().chain(letters).collect()
        })
    };
    let mut words = archetype.split('_').map(|word| match word {
        "apm" => "APM".into(),
        "of" => "of".into(),
        word => title(word),
    });
    let first = words.next().unwrap_or_default();
    let rest = words.collect::<Vec<_>>().join(" ");
    if rest.is_empty() {
        first
    } else {
        format!("{first}: {rest}")
    }
}

/// Reads Firestone's comp file, which holds tens of megabytes of sample boards, as a stream.
/// Only the share of boards with each card is kept.
pub fn parse(input: impl Read, cards: &Cards) -> serde_json::Result<Vec<CompStats>> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct File {
        comp_stats: Vec<RawComp>,
    }
    let file: File = serde_json::from_reader(input)?;
    Ok(file
        .comp_stats
        .into_iter()
        .map(|comp| {
            let mut counts: HashMap<&str, u32> = HashMap::new();
            // Golden and normal versions count as the same card, once per board.
            for (board, times) in &comp.hero_stats.0 {
                let distinct: HashSet<&str> = board
                    .iter()
                    .map(|id| cards.normal(id).map_or(id.as_str(), |card| &card.id))
                    .collect();
                for id in distinct {
                    *counts.entry(id).or_default() += times;
                }
            }
            let boards: u32 = comp.hero_stats.0.values().sum();
            let mut shares_by_card: Vec<(String, f64)> = counts
                .into_iter()
                .map(|(id, count)| (id.to_owned(), f64::from(count) / f64::from(boards.max(1))))
                .collect();
            shares_by_card.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            shares_by_card.truncate(KEPT_CARDS);
            CompStats {
                archetype: comp.archetype,
                brackets: brackets(
                    &comp.average_placement_at_mmr,
                    &comp.placement_distribution_at_mmr,
                ),
                cards: shares_by_card,
            }
        })
        .collect())
}

fn brackets(averages: &[RawAverage], places: &[RawPlaces]) -> Vec<BracketStats> {
    averages
        .iter()
        .map(|raw| BracketStats {
            bracket: Bracket(raw.mmr),
            games: raw.data_points,
            average: raw.placement,
            places: places
                .iter()
                .find(|places| places.mmr == raw.mmr)
                .map_or([0.0; 8], |places| shares(&places.placement_distribution)),
        })
        .collect()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawComp {
    archetype: String,
    #[serde(default)]
    average_placement_at_mmr: Vec<RawAverage>,
    #[serde(default)]
    placement_distribution_at_mmr: Vec<RawPlaces>,
    #[serde(default)]
    hero_stats: Boards,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawAverage {
    mmr: u8,
    data_points: u32,
    placement: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawPlaces {
    mmr: u8,
    placement_distribution: Vec<RawPlace>,
}

/// Distinct boards with how often each was seen.
#[derive(Default)]
struct Boards(HashMap<Vec<String>, u32>);

impl<'de> Deserialize<'de> for Boards {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Hero {
            #[serde(default)]
            final_boards: Vec<Final>,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Final {
            final_comp: Board,
        }
        #[derive(Deserialize)]
        struct Board {
            board: Vec<Minion>,
        }
        #[derive(Deserialize)]
        struct Minion {
            #[serde(rename = "cardID")]
            card_id: String,
        }
        struct Visitor;
        impl<'de> de::Visitor<'de> for Visitor {
            type Value = Boards;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a list of heroes with final boards")
            }
            fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<Boards, A::Error> {
                let mut boards = HashMap::new();
                while let Some(hero) = seq.next_element::<Hero>()? {
                    for last in hero.final_boards {
                        let mut ids: Vec<String> = last
                            .final_comp
                            .board
                            .into_iter()
                            .map(|m| m.card_id)
                            .collect();
                        ids.sort_unstable();
                        *boards.entry(ids).or_default() += 1;
                    }
                }
                Ok(Boards(boards))
            }
        }
        deserializer.deserialize_seq(Visitor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::tests::sample;

    const FILE: &str = r#"{"compStats":[
        {"archetype":"mech_divine_shield",
         "averagePlacementAtMmr":[{"mmr":100,"dataPoints":1000,"placement":3.3},{"mmr":10,"dataPoints":50,"placement":2.0}],
         "placementDistributionAtMmr":[{"mmr":100,"placementDistribution":[{"rank":1,"totalMatches":600},{"rank":8,"totalMatches":400}]}],
         "heroStats":[{"finalBoards":[
            {"mmr":1,"finalComp":{"turn":9,"board":[{"cardID":"BGS_012","tags":{"ATK":1}},{"cardID":"TB_BaconUps_087"}]}},
            {"mmr":1,"finalComp":{"turn":9,"board":[{"cardID":"TB_BaconUps_087"},{"cardID":"DUAL"}]}}]}]},
        {"archetype":"neutral_tea_set",
         "averagePlacementAtMmr":[{"mmr":100,"dataPoints":1000,"placement":3.1}],
         "heroStats":[{"finalBoards":[{"mmr":1,"finalComp":{"turn":9,"board":[{"cardID":"AMALGAM"},{"cardID":"DEMON"}]}}]}]},
        {"archetype":"beast_leviathan",
         "averagePlacementAtMmr":[{"mmr":100,"dataPoints":3,"placement":1.3}],"heroStats":[]}
    ]}"#;

    const NO_DEMON: [Tribe; 5] = [
        Tribe::Mech,
        Tribe::Beast,
        Tribe::Naga,
        Tribe::Pirate,
        Tribe::Murloc,
    ];
    const NO_MECH: [Tribe; 5] = [
        Tribe::Demon,
        Tribe::Beast,
        Tribe::Naga,
        Tribe::Pirate,
        Tribe::Murloc,
    ];

    #[test]
    fn counts_golden_copies_once_per_board() {
        let comps = parse(FILE.as_bytes(), &sample()).unwrap();
        assert_eq!(
            comps[0].cards,
            [("BGS_012".into(), 1.0), ("DUAL".into(), 0.5)]
        );
        assert_eq!(comps[0].brackets[0].places[0], 0.6);
    }

    #[test]
    fn filters_by_lobby_and_sample_size() {
        let cards = sample();
        let comps = parse(FILE.as_bytes(), &cards).unwrap();
        let names = |lobby: &[Tribe]| -> Vec<String> {
            available(&comps, &cards, lobby, Bracket(100))
                .into_iter()
                .map(|comp| comp.name)
                .collect()
        };
        assert_eq!(names(&[]), ["Neutral: Tea Set", "Mech: Divine Shield"]);
        // The neutral comp always runs a Demon, so it needs Demons in the lobby.
        assert_eq!(names(&NO_DEMON), ["Mech: Divine Shield"]);
        assert_eq!(names(&NO_MECH), ["Neutral: Tea Set"]);
        assert!(available(&comps, &cards, &[], Bracket(10)).is_empty());
    }

    #[test]
    fn readable_names() {
        assert_eq!(display_name("murloc_apm"), "Murloc: APM");
        assert_eq!(
            display_name("beast_goldrinn's_blessing"),
            "Beast: Goldrinn's Blessing"
        );
        assert_eq!(main_tribe("mech_automaton"), Some(Tribe::Mech));
        assert_eq!(main_tribe("neutral_tea_set"), None);
    }
}
