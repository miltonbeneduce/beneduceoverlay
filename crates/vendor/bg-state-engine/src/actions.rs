use crate::log::{Description, Reference, reference};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionKind {
    Buy,
    Sell,
    Play,
    Refresh,
    Upgrade,
    Freeze,
    Unfreeze,
    Reposition,
    ChooseHero,
    ChooseCard,
    Ability,
    EndTurn,
    Other,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Action {
    pub round: u32,
    pub clock: String,
    pub kind: ActionKind,
    pub card_id: Option<String>,
    pub number: Option<u8>,
}

#[derive(Default)]
pub(crate) struct Selections {
    options: HashMap<u16, OptionEntry>,
    cards: HashMap<u32, String>,
    action_is_hero_choice: bool,
}

#[derive(Default)]
struct OptionEntry {
    card: String,
    from_hand: bool,
    play_position: Option<u8>,
    player: Option<u8>,
    end_turn: bool,
}

impl Selections {
    pub fn options(&mut self, message: &str) {
        if message.starts_with("id=") {
            self.options.clear();
            self.cards.clear();
        } else if let Some(option) = message.strip_prefix("option ")
            && let Some((number, fields)) = option.split_once(" type=")
            && let Ok(number) = number.parse()
            && let Some((kind, entity)) = fields.split_once(" mainEntity=")
        {
            let mut entry = OptionEntry {
                end_turn: kind == "END_TURN",
                ..Default::default()
            };
            if let Some(description) = description(entity) {
                entry.from_hand = description.zone == "HAND";
                entry.play_position = (description.zone == "PLAY").then_some(description.position);
                entry.player = Some(description.player);
                entry.card.push_str(description.card);
                if !description.card.is_empty() {
                    self.cards
                        .insert(description.id, description.card.to_owned());
                }
            }
            self.options.insert(number, entry);
        } else if let Some((_, entity)) = message.split_once(" entity=")
            && let Some(description) = description(entity)
            && !description.card.is_empty()
        {
            self.cards
                .insert(description.id, description.card.to_owned());
        }
    }

    pub fn action(
        &self,
        clock: &str,
        round: u32,
        local: Option<u8>,
        message: &str,
    ) -> Option<Action> {
        let mut fields = message.split_ascii_whitespace();
        let number = fields
            .next()?
            .strip_prefix("selectedOption=")?
            .parse()
            .ok()?;
        fields.next()?.strip_prefix("selectedSubOption=")?;
        let target_number: u32 = fields
            .next()?
            .strip_prefix("selectedTarget=")?
            .parse()
            .ok()?;
        let target = self.cards.get(&target_number).map(String::as_str);
        let position: u8 = fields
            .next()?
            .strip_prefix("selectedPosition=")?
            .parse()
            .ok()?;
        let mut number_value = None;
        let (kind, card_id) = match self.options.get(&number) {
            Some(entry) if entry.end_turn => (ActionKind::EndTurn, None),
            Some(entry) => {
                let card = entry.card.as_str();
                if card.starts_with("TB_BaconShop_DragBuy") {
                    (ActionKind::Buy, target)
                } else if card.starts_with("TB_BaconShop_DragSell") {
                    (ActionKind::Sell, target)
                } else if card.ends_with("Reroll_Button") {
                    (ActionKind::Refresh, None)
                } else if card.ends_with("UnlockAll_Button") {
                    (ActionKind::Unfreeze, None)
                } else if card.ends_with("LockAll_Button") {
                    (ActionKind::Freeze, None)
                } else if let Some(tier) = card
                    .strip_prefix("TB_BaconShopTechUp")
                    .and_then(|v| v.strip_suffix("_Button"))
                {
                    number_value = tier.parse().ok();
                    (ActionKind::Upgrade, None)
                } else if entry.from_hand {
                    (ActionKind::Play, Some(card))
                } else if entry.play_position == Some(0) {
                    (ActionKind::Ability, Some(card))
                } else if entry.play_position.is_some()
                    && local.is_some()
                    && entry.player == local
                    && position != 0
                    && target_number == 0
                {
                    number_value = Some(position);
                    (ActionKind::Reposition, Some(card))
                } else {
                    (ActionKind::Other, Some(card))
                }
            }
            None => (ActionKind::Other, None),
        };
        Some(Action {
            round,
            clock: clock.into(),
            kind,
            card_id: card_id.filter(|card| !card.is_empty()).map(str::to_owned),
            number: number_value,
        })
    }

    pub fn choice(&mut self, clock: &str, round: u32, message: &str) -> Option<Action> {
        if message.starts_with("id=") {
            self.action_is_hero_choice = message.ends_with("ChoiceType=MULLIGAN");
            return None;
        }
        let (_, entity) = message
            .strip_prefix("m_chosenEntities[")?
            .split_once("]=")?;
        let card = description(entity)
            .map(|description| description.card)
            .filter(|card| !card.is_empty());
        Some(Action {
            round,
            clock: clock.into(),
            kind: if self.action_is_hero_choice {
                ActionKind::ChooseHero
            } else {
                ActionKind::ChooseCard
            },
            card_id: card.map(str::to_owned),
            number: None,
        })
    }
}

fn description(entity: &str) -> Option<Description<'_>> {
    let entity = entity
        .split_once(" error=")
        .map_or(entity, |(part, _)| part);
    match reference(entity)? {
        Reference::Description(description) => Some(description),
        _ => None,
    }
}
