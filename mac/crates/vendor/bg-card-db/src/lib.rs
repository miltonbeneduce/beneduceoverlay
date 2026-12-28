use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, io::Read};

const MAGIC: &[u8] = b"BGCARD\x01";

#[derive(Debug, Serialize, Deserialize)]
pub struct Card {
    pub id: String,
    pub dbf_id: u32,
    pub name: String,
    pub kind: String,
    pub tier: Option<u8>,
    pub attack: Option<i32>,
    pub health: Option<i32>,
    pub cost: Option<u8>,
    pub pool_minion: bool,
    pub pool_spell: bool,
    pub duos_exclusive: bool,
    pub buddy: bool,
    pub hero_dbf_id: Option<u32>,
    pub normal_dbf_id: Option<u32>,
    pub golden_dbf_id: Option<u32>,
    pub races: Vec<String>,
    pub mechanics: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SourceCard {
    id: String,
    dbf_id: Option<u32>,
    name: Option<String>,
    text: Option<String>,
    #[serde(rename = "type")]
    kind: Option<String>,
    set: Option<String>,
    tech_level: Option<u8>,
    attack: Option<i32>,
    health: Option<i32>,
    cost: Option<u8>,
    #[serde(default)]
    races: Vec<String>,
    race: Option<String>,
    #[serde(default)]
    mechanics: Vec<String>,
    #[serde(default)]
    is_battlegrounds_pool_minion: bool,
    #[serde(default)]
    is_battlegrounds_pool_spell: bool,
    #[serde(default)]
    is_battlegrounds_buddy: bool,
    #[serde(default)]
    is_battlegrounds_duos_exclusive: bool,
    battlegrounds_skin_parent_id: Option<u32>,
    battlegrounds_normal_dbf_id: Option<u32>,
    battlegrounds_premium_dbf_id: Option<u32>,
}

pub fn import(input: impl Read) -> Result<Vec<Card>> {
    Ok(import_with_text(input)?
        .into_iter()
        .map(|(card, _)| card)
        .collect())
}

pub fn import_with_text(input: impl Read) -> Result<Vec<(Card, Option<String>)>> {
    let source: Vec<SourceCard> =
        serde_json::from_reader(input).context("invalid HearthstoneJSON cards file")?;
    finalize_source_cards(source)
}

pub fn import_with_text_slice(bytes: &[u8]) -> Result<Vec<(Card, Option<String>)>> {
    let source: Vec<SourceCard> =
        serde_json::from_slice(bytes).context("invalid HearthstoneJSON cards file")?;
    finalize_source_cards(source)
}

fn finalize_source_cards(source: Vec<SourceCard>) -> Result<Vec<(Card, Option<String>)>> {
    let mut cards: Vec<_> = source
        .into_iter()
        .filter_map(|card| {
            if card.set.as_deref() != Some("BATTLEGROUNDS")
                && !card.is_battlegrounds_pool_minion
                && !card.is_battlegrounds_pool_spell
                && !card.is_battlegrounds_buddy
            {
                return None;
            }
            let mut races: BTreeSet<_> = card.races.into_iter().collect();
            races.extend(card.race);
            let imported = Card {
                id: card.id,
                dbf_id: card.dbf_id?,
                name: card.name?,
                kind: card.kind?,
                tier: card.tech_level,
                attack: card.attack,
                health: card.health,
                cost: card.cost,
                pool_minion: card.is_battlegrounds_pool_minion,
                pool_spell: card.is_battlegrounds_pool_spell,
                duos_exclusive: card.is_battlegrounds_duos_exclusive,
                buddy: card.is_battlegrounds_buddy,
                hero_dbf_id: card.battlegrounds_skin_parent_id,
                normal_dbf_id: card.battlegrounds_normal_dbf_id,
                golden_dbf_id: card.battlegrounds_premium_dbf_id,
                races: races.into_iter().collect(),
                mechanics: card.mechanics,
            };
            Some((imported, card.text))
        })
        .collect();
    cards.sort_unstable_by(|(a, _), (b, _)| a.id.cmp(&b.id));
    ensure!(!cards.is_empty(), "no Battlegrounds cards in source");
    Ok(cards)
}

pub fn encode(cards: &[Card]) -> Result<Vec<u8>> {
    let mut binary = MAGIC.to_vec();
    binary.extend(bincode::serde::encode_to_vec(
        cards,
        bincode::config::standard(),
    )?);
    Ok(binary)
}

pub fn decode(binary: &[u8]) -> Result<Vec<Card>> {
    let data = binary
        .strip_prefix(MAGIC)
        .context("unsupported Battlegrounds card database format")?;
    let (cards, read) = bincode::serde::decode_from_slice(
        data,
        bincode::config::standard().with_limit::<{ 32 * 1024 * 1024 }>(),
    )?;
    ensure!(
        read == data.len(),
        "unexpected trailing bytes in card database"
    );
    Ok(cards)
}
