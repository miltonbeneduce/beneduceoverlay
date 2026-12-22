use crate::{
    Action, ActionKind, CombatSide, Entity, Phase,
    log::{Reference, reference},
};
use serde::{Deserialize, Serialize};
use std::{
    borrow::Cow,
    collections::{BTreeMap, HashMap},
};

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DecisionKind {
    HeroSelect,
    QuestOffer,
    TrinketLesser,
    TrinketGreater,
    TimewarpMinor,
    TimewarpMajor,
    Other(String),
}

impl DecisionKind {
    pub fn as_db_str(&self) -> Cow<'_, str> {
        match self {
            Self::HeroSelect => Cow::Borrowed("hero_select"),
            Self::QuestOffer => Cow::Borrowed("quest_offer"),
            Self::TrinketLesser => Cow::Borrowed("trinket_lesser"),
            Self::TrinketGreater => Cow::Borrowed("trinket_greater"),
            Self::TimewarpMinor => Cow::Borrowed("timewarp_minor"),
            Self::TimewarpMajor => Cow::Borrowed("timewarp_major"),
            Self::Other(custom) => Cow::Owned(format!("other:{custom}")),
        }
    }

    pub fn from_db_str(value: &str) -> Self {
        match value {
            "hero_select" => Self::HeroSelect,
            "quest_offer" => Self::QuestOffer,
            "trinket_lesser" => Self::TrinketLesser,
            "trinket_greater" => Self::TrinketGreater,
            "timewarp_minor" => Self::TimewarpMinor,
            "timewarp_major" => Self::TimewarpMajor,
            other => Self::Other(other.strip_prefix("other:").unwrap_or(other).to_owned()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CurrencyKind {
    Free,
    Gold,
    Chronum,
}

impl CurrencyKind {
    pub fn as_db_str(self) -> &'static str {
        match self {
            Self::Free => "free",
            Self::Gold => "gold",
            Self::Chronum => "chronum",
        }
    }

    pub fn from_db_str(value: &str) -> Self {
        match value {
            "gold" => Self::Gold,
            "chronum" => Self::Chronum,
            _ => Self::Free,
        }
    }

    pub fn suffix(self) -> &'static str {
        match self {
            Self::Free => "",
            Self::Gold => "g",
            Self::Chronum => "c",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DecisionOption {
    pub card_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost: Option<u8>,
    #[serde(default)]
    pub is_golden: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MatchDecision {
    pub turn: u8,
    pub kind: DecisionKind,
    pub currency: CurrencyKind,
    pub offered: Vec<DecisionOption>,
    pub chosen: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimewarpTier {
    Minor,
    Major,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModifierKind {
    Anomaly,
    QuestReward,
    TrinketLesser,
    TrinketGreater,
    TimewarpPassive,
}

impl ModifierKind {
    pub fn as_db_str(self) -> &'static str {
        match self {
            Self::Anomaly => "anomaly",
            Self::QuestReward => "quest_reward",
            Self::TrinketLesser => "trinket_lesser",
            Self::TrinketGreater => "trinket_greater",
            Self::TimewarpPassive => "timewarp_passive",
        }
    }

    pub fn from_db_str(value: &str) -> Option<Self> {
        match value {
            "anomaly" => Some(Self::Anomaly),
            "quest_reward" => Some(Self::QuestReward),
            "trinket_lesser" => Some(Self::TrinketLesser),
            "trinket_greater" => Some(Self::TrinketGreater),
            "timewarp_passive" => Some(Self::TimewarpPassive),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MatchModifier {
    pub side: CombatSide,
    pub kind: ModifierKind,
    pub card_id: String,
    pub acquired_turn: u8,
}

/// Parses Hearthstone's build number from Battle.net's `.build.info` file
/// (e.g. `Version!STRING:0` column containing `34.0.0.237001` -> `237001`).
pub fn parse_build_info(content: &str) -> Option<u32> {
    let mut lines = content.lines().filter(|line| !line.trim().is_empty());
    let header = lines.next()?;
    let columns: Vec<&str> = header.split('|').collect();
    let version_idx = columns.iter().position(|col| col.starts_with("Version"))?;
    let active_idx = columns.iter().position(|col| col.starts_with("Active"));

    let mut fallback = None;
    for row in lines {
        let fields: Vec<&str> = row.split('|').collect();
        let Some(version_str) = fields.get(version_idx) else {
            continue;
        };
        let Some(build) = extract_build_from_version(version_str) else {
            continue;
        };
        let is_active = active_idx
            .and_then(|idx| fields.get(idx))
            .is_none_or(|flag| flag.trim() == "1");
        if is_active {
            return Some(build);
        }
        fallback.get_or_insert(build);
    }
    fallback
}

/// Parses a build number from a `Power.log` header/game line if present.
pub fn parse_power_log_build(message: &str) -> Option<u32> {
    for prefix in ["BuildNumber=", "Build=", "Version="] {
        if let Some((_, rest)) = message.split_once(prefix) {
            let token = rest
                .split(|ch: char| ch.is_ascii_whitespace() || ch == ',' || ch == ';')
                .next()
                .unwrap_or("");
            if let Some(build) = extract_build_from_version(token) {
                return Some(build);
            }
        }
    }
    None
}

fn extract_build_from_version(version: &str) -> Option<u32> {
    let trimmed = version.trim();
    if trimmed.is_empty() {
        return None;
    }
    let last = trimmed.rsplit('.').next()?;
    last.parse::<u32>().ok().filter(|&build| build > 0)
}

pub fn infer_active_mechanic(decisions: &[MatchDecision], modifiers: &[MatchModifier]) -> String {
    if decisions.iter().any(|d| {
        matches!(
            d.kind,
            DecisionKind::TimewarpMinor | DecisionKind::TimewarpMajor
        )
    }) || modifiers
        .iter()
        .any(|m| m.kind == ModifierKind::TimewarpPassive)
    {
        return "timewarps".to_owned();
    }
    if decisions.iter().any(|d| {
        matches!(
            d.kind,
            DecisionKind::TrinketLesser | DecisionKind::TrinketGreater
        )
    }) || modifiers.iter().any(|m| {
        matches!(
            m.kind,
            ModifierKind::TrinketLesser | ModifierKind::TrinketGreater
        )
    }) {
        return "trinkets".to_owned();
    }
    if decisions.iter().any(|d| d.kind == DecisionKind::QuestOffer)
        || modifiers
            .iter()
            .any(|m| m.kind == ModifierKind::QuestReward)
    {
        return "quests".to_owned();
    }
    if modifiers.iter().any(|m| m.kind == ModifierKind::Anomaly) {
        return "anomalies".to_owned();
    }
    String::new()
}

/// Set from a verified live 37.2 build before enabling the build fallback.
pub const PATCH_37_2_BUILD: Option<u32> = Some(258_741);

pub fn is_season_15_build(hs_build: u32) -> bool {
    PATCH_37_2_BUILD.is_some_and(|build| hs_build >= build)
}

pub fn infer_season_tag(
    explicit: Option<&str>,
    hs_build: u32,
    decisions: &[MatchDecision],
    modifiers: &[MatchModifier],
) -> String {
    if let Some(tag) = explicit.filter(|tag| !tag.is_empty()) {
        return tag.to_owned();
    }
    if is_season_15_build(hs_build) {
        return "BG37".to_owned();
    }
    let max_bg_prefix = decisions
        .iter()
        .flat_map(|d| d.offered.iter().map(|opt| opt.card_id.as_str()))
        .chain(modifiers.iter().map(|m| m.card_id.as_str()))
        .filter_map(extract_bg_set_number)
        .max();
    match max_bg_prefix {
        Some(num) if num >= 37 => format!("BG{num}"),
        _ if hs_build >= 236_000 => "BG36".to_owned(),
        Some(num) => format!("BG{num}"),
        None => String::new(),
    }
}

fn extract_bg_set_number(card_id: &str) -> Option<u32> {
    let rest = card_id
        .strip_prefix("BGDUO")
        .or_else(|| card_id.strip_prefix("BG"))?;
    let digits_len = rest.bytes().take_while(u8::is_ascii_digit).count();
    if digits_len == 0 {
        return None;
    }
    rest[..digits_len].parse::<u32>().ok()
}

#[derive(Default)]
struct PendingChoice {
    turn: u8,
    choice_type: String,
    source_card: Option<String>,
    offered_entities: Vec<(u32, String)>,
}

struct TimewarpShopSession {
    turn: u8,
    kind: DecisionKind,
    offered_entity_ids: Vec<u32>,
    offered: Vec<DecisionOption>,
    chosen_entity_ids: Vec<u32>,
    chosen: Vec<String>,
}

#[derive(Default)]
pub(crate) struct DecisionTracker {
    pending_choices: HashMap<u32, PendingChoice>,
    active_offer_choice_id: Option<u32>,
    active_chosen_choice_id: Option<u32>,
    emitted_choice_index: HashMap<u32, usize>,
    active_timewarp_shop: Option<TimewarpShopSession>,
    pub(crate) decisions: Vec<MatchDecision>,
    pub(crate) modifiers: Vec<MatchModifier>,
}

pub(crate) struct TagContext<'a> {
    pub(crate) turn: u8,
    pub(crate) phase: Phase,
    pub(crate) local_seat: Option<u8>,
    pub(crate) player_seats: &'a BTreeMap<u8, u32>,
}

impl DecisionTracker {
    pub(crate) fn clear(&mut self) {
        self.pending_choices.clear();
        self.active_offer_choice_id = None;
        self.active_chosen_choice_id = None;
        self.emitted_choice_index.clear();
        self.active_timewarp_shop = None;
        self.decisions.clear();
        self.modifiers.clear();
    }

    pub(crate) fn open_choice_card_ids(
        &self,
        choice_id: u32,
        entities: &HashMap<u32, Entity>,
    ) -> Vec<String> {
        let Some(pending) = self.pending_choices.get(&choice_id) else {
            return Vec::new();
        };
        pending
            .offered_entities
            .iter()
            .filter_map(|(entity_id, card_from_choice)| {
                let resolved = if !card_from_choice.is_empty() {
                    Some(card_from_choice.as_str())
                } else {
                    entities.get(entity_id).and_then(|e| e.card.as_deref())
                };
                resolved.filter(|c| !c.is_empty()).map(str::to_owned)
            })
            .collect()
    }

    pub(crate) fn on_entity_choices(&mut self, message: &str, turn: u8) {
        if let Some(rest) = message.strip_prefix("id=") {
            let id_str = rest.split_ascii_whitespace().next().unwrap_or("");
            if let Ok(choice_id) = id_str.parse::<u32>() {
                let choice_type = rest
                    .split_once("ChoiceType=")
                    .and_then(|(_, tail)| tail.split_ascii_whitespace().next())
                    .unwrap_or("")
                    .to_owned();
                self.active_offer_choice_id = Some(choice_id);
                self.pending_choices.insert(
                    choice_id,
                    PendingChoice {
                        turn: turn.max(1),
                        choice_type,
                        source_card: None,
                        offered_entities: Vec::new(),
                    },
                );
            }
            return;
        }
        let Some(choice_id) = self.active_offer_choice_id else {
            return;
        };
        let Some(pending) = self.pending_choices.get_mut(&choice_id) else {
            return;
        };
        if let Some(source) = message.strip_prefix("Source=") {
            if let Some(Reference::Description(desc)) = reference(source)
                && !desc.card.is_empty()
            {
                pending.source_card = Some(desc.card.to_owned());
            }
        } else if let Some(rest) = message.strip_prefix("Entities[")
            && let Some((_, entity_str)) = rest.split_once("]=")
            && let Some(Reference::Description(desc)) = reference(entity_str)
            && !is_placeholder_modifier(desc.card)
            && !pending
                .offered_entities
                .iter()
                .any(|(existing_id, _)| *existing_id == desc.id)
        {
            pending
                .offered_entities
                .push((desc.id, desc.card.to_owned()));
        }
    }

    pub(crate) fn on_choice_selection(
        &mut self,
        message: &str,
        turn: u8,
        entities: &HashMap<u32, Entity>,
    ) {
        if let Some(rest) = message.strip_prefix("id=") {
            let id_str = rest.split_ascii_whitespace().next().unwrap_or("");
            self.active_chosen_choice_id = id_str.parse::<u32>().ok();
            return;
        }
        let Some(choice_id) = self.active_chosen_choice_id else {
            return;
        };
        let entity_str = message
            .strip_prefix("m_chosenEntities[")
            .or_else(|| message.strip_prefix("Entities["))
            .and_then(|rest| rest.split_once("]="))
            .map(|(_, val)| val);
        let Some(entity_str) = entity_str else {
            return;
        };
        let entity_str = entity_str
            .split_once(" error=")
            .map_or(entity_str, |(head, _)| head);
        let Some(Reference::Description(desc)) = reference(entity_str) else {
            return;
        };
        let chosen_card = if !desc.card.is_empty() {
            desc.card.to_owned()
        } else if let Some(ent) = entities.get(&desc.id).and_then(|e| e.card.clone()) {
            ent
        } else {
            return;
        };
        if is_placeholder_modifier(&chosen_card) {
            return;
        }

        if let Some(&idx) = self.emitted_choice_index.get(&choice_id) {
            if let Some(decision) = self.decisions.get_mut(idx)
                && !decision.chosen.contains(&chosen_card)
            {
                decision.chosen.push(chosen_card);
            }
            return;
        }

        let Some(pending) = self.pending_choices.get(&choice_id) else {
            return;
        };
        let Some((kind, currency)) = classify_choice(pending, entities, turn) else {
            return;
        };

        let mut offered = Vec::with_capacity(pending.offered_entities.len());
        for (entity_id, card_from_choice) in &pending.offered_entities {
            let entity = entities.get(entity_id);
            let card_id = if !card_from_choice.is_empty() {
                card_from_choice.clone()
            } else if let Some(card) = entity.and_then(|e| e.card.clone()) {
                card
            } else {
                continue;
            };
            if is_placeholder_modifier(&card_id) {
                continue;
            }
            let cost = entity.and_then(|e| entity_decision_cost(e, currency));
            let is_golden =
                entity.and_then(|e| e.golden).unwrap_or(false) || card_id.ends_with("_G");
            offered.push(DecisionOption {
                card_id,
                cost,
                is_golden,
            });
        }
        if offered.is_empty() {
            return;
        }

        let idx = self.decisions.len();
        self.decisions.push(MatchDecision {
            turn: pending.turn,
            kind,
            currency,
            offered,
            chosen: vec![chosen_card],
        });
        self.emitted_choice_index.insert(choice_id, idx);
    }

    pub(crate) fn on_entity_tag(
        &mut self,
        entity_id: u32,
        entity: &Entity,
        tag: &str,
        value: &str,
        ctx: &TagContext<'_>,
    ) {
        self.observe_timewarp_shop(entity_id, entity, tag, value, ctx);
        self.observe_modifier(entity, ctx);
    }

    pub(crate) fn on_action(&mut self, action: &Action) {
        if action.kind != ActionKind::Buy {
            return;
        }
        let Some(card_id) = action
            .card_id
            .as_deref()
            .filter(|c| !is_placeholder_modifier(c))
        else {
            return;
        };
        if let Some(session) = &mut self.active_timewarp_shop
            && session.offered.iter().any(|opt| opt.card_id == card_id)
            && !session.chosen.iter().any(|c| c == card_id)
        {
            session.chosen.push(card_id.to_owned());
        }
    }

    pub(crate) fn on_phase_change(&mut self, next: Phase) {
        if next != Phase::Recruit {
            self.flush_timewarp_shop();
        }
    }

    pub(crate) fn snapshot_decisions(&self) -> Vec<MatchDecision> {
        let mut out = self.decisions.clone();
        if let Some(session) = &self.active_timewarp_shop
            && !session.offered.is_empty()
        {
            out.push(MatchDecision {
                turn: session.turn,
                kind: session.kind.clone(),
                currency: CurrencyKind::Chronum,
                offered: session.offered.clone(),
                chosen: session.chosen.clone(),
            });
        }
        out
    }

    fn flush_timewarp_shop(&mut self) {
        if let Some(session) = self.active_timewarp_shop.take()
            && !session.offered.is_empty()
        {
            self.decisions.push(MatchDecision {
                turn: session.turn,
                kind: session.kind,
                currency: CurrencyKind::Chronum,
                offered: session.offered,
                chosen: session.chosen,
            });
        }
    }

    fn observe_timewarp_shop(
        &mut self,
        entity_id: u32,
        entity: &Entity,
        tag: &str,
        value: &str,
        ctx: &TagContext<'_>,
    ) {
        if !(ctx.phase == Phase::Recruit || (ctx.turn == 1 && ctx.phase == Phase::HeroSelect)) {
            return;
        }
        // Check if an already-offered Timewarp shop entity is being purchased by the local player.
        if let Some(session) = &mut self.active_timewarp_shop
            && session.offered_entity_ids.contains(&entity_id)
        {
            // Keep cost & golden state updated if cost tag arrives after ZONE=PLAY.
            if let Some(idx) = session
                .offered_entity_ids
                .iter()
                .position(|&id| id == entity_id)
            {
                if let Some(cost) = entity_decision_cost(entity, CurrencyKind::Chronum) {
                    session.offered[idx].cost = Some(cost);
                }
                if entity.golden == Some(true) {
                    session.offered[idx].is_golden = true;
                }
            }
            let purchased_by_local = ctx.local_seat.is_some_and(|local| {
                entity.seat == Some(local)
                    && ((tag == "CONTROLLER" && value.parse::<u8>().ok() == Some(local))
                        || (tag == "ZONE" && matches!(value, "HAND" | "PLAY")))
            });
            if purchased_by_local && !session.chosen_entity_ids.contains(&entity_id) {
                session.chosen_entity_ids.push(entity_id);
                if let Some(card_id) = entity.card.clone() {
                    session.chosen.push(card_id);
                }
            }
            return;
        }

        // Detect new Timewarp shop offerings entering Bob's shop (non-local seat in PLAY).
        if entity.in_play != Some(true)
            || ctx
                .local_seat
                .is_some_and(|local| entity.seat == Some(local))
            || !is_timewarp_shop_entity(entity)
        {
            return;
        }
        let Some(card_id) = entity
            .card
            .clone()
            .filter(|c| !c.is_empty() && !is_placeholder_modifier(c))
        else {
            return;
        };

        let turn = ctx.turn.max(1);
        let is_same_turn = self
            .active_timewarp_shop
            .as_ref()
            .is_some_and(|session| session.turn == turn);
        if !is_same_turn {
            self.flush_timewarp_shop();
            self.active_timewarp_shop = Some(TimewarpShopSession {
                turn,
                kind: timewarp_kind(turn, &card_id, Some(entity)),
                offered_entity_ids: Vec::new(),
                offered: Vec::new(),
                chosen_entity_ids: Vec::new(),
                chosen: Vec::new(),
            });
        }
        if let Some(session) = &mut self.active_timewarp_shop
            && !session.offered_entity_ids.contains(&entity_id)
        {
            let cost = entity_decision_cost(entity, CurrencyKind::Chronum);
            let is_golden = entity.golden.unwrap_or(false) || card_id.ends_with("_G");
            session.offered_entity_ids.push(entity_id);
            session.offered.push(DecisionOption {
                card_id,
                cost,
                is_golden,
            });
        }
    }

    fn observe_modifier(&mut self, entity: &Entity, ctx: &TagContext<'_>) {
        if entity.hidden {
            return;
        }
        let card_type = entity.card_type.as_deref();
        if !matches!(
            card_type,
            Some(
                "BATTLEGROUND_ANOMALY"
                    | "BATTLEGROUND_QUEST_REWARD"
                    | "BATTLEGROUND_TRINKET"
                    | "BATTLEGROUND_TIMEWARP_PASSIVE"
            )
        ) && !entity.is_hp_quest_reward
            && !entity.is_timewarp_passive
            && !entity.is_timewarp
        {
            return;
        }
        let Some(card_id) = entity
            .card
            .as_deref()
            .filter(|c| !c.is_empty() && !is_placeholder_modifier(c))
        else {
            return;
        };
        let zone = entity.zone.as_deref();

        let kind = if card_type == Some("BATTLEGROUND_ANOMALY") {
            if !matches!(zone, Some("PLAY" | "SETASIDE" | "SECRET")) {
                return;
            }
            ModifierKind::Anomaly
        } else if card_type == Some("BATTLEGROUND_QUEST_REWARD") || entity.is_hp_quest_reward {
            if zone != Some("PLAY") {
                return;
            }
            ModifierKind::QuestReward
        } else if card_type == Some("BATTLEGROUND_TRINKET") {
            if zone != Some("PLAY") {
                return;
            }
            if is_greater_trinket(entity, ctx.turn) {
                ModifierKind::TrinketGreater
            } else {
                ModifierKind::TrinketLesser
            }
        } else if is_timewarp_passive_entity(entity) {
            // Discover/Timewarp choice offers are created in SETASIDE with the local player's
            // controller; only record active modifiers that actually enter PLAY.
            if zone != Some("PLAY") {
                return;
            }
            ModifierKind::TimewarpPassive
        } else {
            return;
        };

        let side = if kind == ModifierKind::Anomaly {
            CombatSide::Friendly
        } else {
            let Some(seat) = entity.seat else {
                return;
            };
            let Some(local) = ctx.local_seat else {
                return;
            };
            if seat == local {
                CombatSide::Friendly
            } else if ctx.phase == Phase::Combat && ctx.player_seats.contains_key(&seat) {
                CombatSide::Opposing
            } else {
                return;
            }
        };

        if self
            .modifiers
            .iter()
            .any(|m| m.side == side && m.card_id == card_id)
        {
            return;
        }
        self.modifiers.push(MatchModifier {
            side,
            kind,
            card_id: card_id.to_owned(),
            acquired_turn: ctx.turn.max(1),
        });
    }
}

fn classify_choice(
    pending: &PendingChoice,
    entities: &HashMap<u32, Entity>,
    current_turn: u8,
) -> Option<(DecisionKind, CurrencyKind)> {
    let turn = pending.turn.max(current_turn);
    let source = pending.source_card.as_deref().unwrap_or("");
    let is_hero = pending.choice_type == "MULLIGAN"
        || pending.offered_entities.iter().all(|(id, card)| {
            card.contains("_HERO_")
                || entities
                    .get(id)
                    .and_then(|e| e.tags.get("CARDTYPE"))
                    .is_some_and(|t| &**t == "HERO")
        });
    if is_hero && !pending.offered_entities.is_empty() {
        return Some((DecisionKind::HeroSelect, CurrencyKind::Free));
    }

    let is_trinket = source.contains("Trinket")
        || pending.offered_entities.iter().any(|(id, card)| {
            !is_placeholder_modifier(card)
                && (card.contains("_MagicItem_")
                    || entities.get(id).is_some_and(|e| {
                        !e.card.as_deref().is_some_and(is_placeholder_modifier)
                            && (e
                                .tags
                                .get("CARDTYPE")
                                .is_some_and(|t| &**t == "BATTLEGROUND_TRINKET")
                                || e.tags.contains_key("BACON_TRINKET_SLOT"))
                    }))
        });
    if is_trinket {
        let greater = source.contains("Greater")
            || pending.offered_entities.iter().any(|(id, _)| {
                entities
                    .get(id)
                    .is_some_and(|e| is_greater_trinket(e, turn))
            });
        let kind = if greater {
            DecisionKind::TrinketGreater
        } else {
            DecisionKind::TrinketLesser
        };
        return Some((kind, CurrencyKind::Gold));
    }

    let is_quest = source.contains("Quest")
        || pending.offered_entities.iter().any(|(id, card)| {
            card.contains("_Reward_")
                || card.contains("_Quest_")
                || entities.get(id).is_some_and(|e| {
                    e.tags
                        .get("CARDTYPE")
                        .is_some_and(|t| &**t == "BATTLEGROUND_QUEST_REWARD")
                        || e.tags.get("QUEST").is_some_and(|v| &**v == "1")
                })
        });
    if is_quest {
        return Some((DecisionKind::QuestOffer, CurrencyKind::Free));
    }

    let is_timewarp = source.contains("Timewarp")
        || source.contains("BlackMarket")
        || pending.offered_entities.iter().any(|(id, card)| {
            is_timewarp_card_id(card) || entities.get(id).is_some_and(is_timewarp_shop_entity)
        });
    if is_timewarp {
        let shop_entity = pending.offered_entities.iter().find_map(|(id, _)| {
            entities
                .get(id)
                .filter(|entity| entity.tags.contains_key("BACON_TIMEWARP_TIER"))
        });
        let kind = timewarp_kind(turn, source, shop_entity);
        return Some((kind, CurrencyKind::Chronum));
    }

    None
}

fn timewarp_kind(turn: u8, source: &str, entity: Option<&Entity>) -> DecisionKind {
    if turn == 1
        || turn >= 7
        || source.contains("Major")
        || entity
            .and_then(|e| e.tags.get("BACON_TIMEWARP_TIER"))
            .is_some_and(|tier| &**tier == "2")
    {
        DecisionKind::TimewarpMajor
    } else {
        DecisionKind::TimewarpMinor
    }
}

/// Returns `true` for Battlegrounds' empty Turn-1 Trinket slot placeholders (`LT` / `GT`).
pub fn is_placeholder_modifier(card_id: &str) -> bool {
    matches!(
        card_id,
        "BG30_Trinket_1st" | "BG30_Trinket_2nd" | "BG30_Trinket_1st_t" | "BG30_Trinket_2nd_t"
    )
}

fn is_greater_trinket(entity: &Entity, turn: u8) -> bool {
    if let Some(slot) = entity
        .tags
        .get("BACON_TRINKET_SLOT")
        .or_else(|| entity.tags.get("TAG_SCRIPT_DATA_NUM_6"))
        .or_else(|| entity.tags.get("4009"))
    {
        return &**slot == "2";
    }
    turn >= 8
}

pub fn is_timewarp_card_id(card_id: &str) -> bool {
    card_id.contains("_Giant_")
        || card_id.contains("_Treasure_")
        || card_id.contains("_HeroPowerSpell_")
        || card_id.contains("_PreMadeChamp_")
        || card_id.contains("Timewarp")
}

fn is_timewarp_shop_entity(entity: &Entity) -> bool {
    entity.is_timewarp
        || entity.card_type.as_deref() == Some("BATTLEGROUND_TIMEWARP")
        || entity.tags.contains_key("BACON_CHRONUM_COST")
        || entity.tags.contains_key("CHRONUM_COST")
        || entity.card.as_deref().is_some_and(is_timewarp_card_id)
}

fn is_timewarp_passive_entity(entity: &Entity) -> bool {
    entity.card_type.as_deref() == Some("BATTLEGROUND_TIMEWARP_PASSIVE")
        || entity.is_timewarp_passive
        || (entity.is_timewarp
            && matches!(
                entity.card_type.as_deref(),
                Some("ENCHANTMENT" | "BATTLEGROUND_SPELL")
            )
            && entity.seat.is_some())
}

fn entity_decision_cost(entity: &Entity, currency: CurrencyKind) -> Option<u8> {
    let raw = match currency {
        CurrencyKind::Free => return None,
        CurrencyKind::Chronum => entity
            .tags
            .get("BACON_CHRONUM_COST")
            .or_else(|| entity.tags.get("CHRONUM_COST"))
            .or_else(|| entity.tags.get("BACON_OVERRIDE_BG_COST"))
            .or_else(|| entity.tags.get("COST")),
        CurrencyKind::Gold => entity
            .tags
            .get("BACON_TRINKET_COST")
            .or_else(|| entity.tags.get("COST"))
            .or_else(|| entity.tags.get("3894")),
    };
    raw.and_then(|v| v.parse::<u8>().ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Tracker;

    #[test]
    fn parse_build_info_extracts_active_build() {
        let sample = "\
Branch!STRING:0|Active!DEC:1|Build Key!HEX:16|CDN Key!HEX:16|Install Key!HEX:16|IM Size!DEC:4|CDN Path!STRING:0|CDN Hosts!STRING:0|CDN Servers!STRING:0|Tags!STRING:0|Armadillo!STRING:0|Last Activated!STRING:0|Version!STRING:0|KeyRing!HEX:16|Product!STRING:0
us|0|aaa|bbb|ccc||tpr/hs|host|srv|Windows|hs||33.6.0.236001||hsb
us|1|ddd|eee|fff||tpr/hs|host|srv|Windows|hs||34.0.0.237001||hsb
";
        assert_eq!(parse_build_info(sample), Some(237001));
        assert_eq!(parse_power_log_build("BuildNumber=236001"), Some(236001));
        assert_eq!(parse_power_log_build("Version=34.0.2.237455"), Some(237455));
    }

    #[test]
    fn resilient_log_aliases_share_the_canonical_keyword_bit() {
        let canonical = crate::keyword_index("RESILIENT").unwrap();
        assert_eq!(crate::keyword_index("BACON_RESILIENT"), Some(canonical));
        assert_eq!(crate::KEYWORDS[canonical], "RESILIENT");
        assert!(crate::is_combat_reveal_stat_tag("BACON_RESILIENT"));
    }

    #[test]
    fn eternus_turn_one_timewarp_and_season_inference() {
        let mut tracker = DecisionTracker::default();
        let mut entity = Entity {
            card: Some("BG34_Giant_680".to_owned()),
            seat: Some(2),
            in_play: Some(true),
            ..Entity::default()
        };
        entity.tags.insert("CHRONUM_COST".into(), "2".into());
        tracker.observe_timewarp_shop(
            100,
            &entity,
            "ZONE",
            "PLAY",
            &TagContext {
                turn: 1,
                phase: Phase::HeroSelect,
                local_seat: Some(1),
                player_seats: &BTreeMap::new(),
            },
        );
        let decisions = tracker.snapshot_decisions();
        assert_eq!(decisions[0].kind, DecisionKind::TimewarpMajor);
        assert_eq!(decisions[0].turn, 1);
        assert_eq!(infer_season_tag(None, 255_790, &decisions, &[]), "BG36");

        let mut decisions = decisions;
        decisions[0].offered[0].card_id = "BG37_005".into();
        assert_eq!(infer_season_tag(None, 0, &decisions, &[]), "BG37");
    }

    #[test]
    fn trinket_choice_and_modifier_extraction() {
        let log_lines = [
            "D 18:00:00.1000000 GameState.DebugPrintPower() - CREATE_GAME",
            "D 18:00:00.1000001 GameState.DebugPrintPower() - GameEntity EntityID=1",
            "D 18:00:00.1000002 GameState.DebugPrintPower() - Player EntityID=2 PlayerID=1 GameAccountId=[hi=1 lo=1]",
            "D 18:00:00.1000003 GameState.DebugPrintPower() - Player EntityID=3 PlayerID=2 GameAccountId=[hi=1 lo=2]",
            "D 18:00:00.1000004 GameState.DebugPrintGame() - GameType=GT_BATTLEGROUNDS",
            "D 18:00:00.1000005 GameState.DebugPrintGame() - BuildNumber=236001",
            "D 18:00:00.1000006 GameState.DebugPrintGame() - PlayerID=1, PlayerName=Alice",
            "D 18:00:00.1000007 GameState.DebugPrintGame() - PlayerID=2, PlayerName=BobOpponent",
            // Turn 1 Hero Select (1 of 4)
            "D 18:00:01.0000000 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=1",
            "D 18:00:01.0000001 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=STEP value=BEGIN_MULLIGAN",
            "D 18:00:01.1000000 GameState.DebugPrintEntityChoices() - id=1 Player=Alice TaskList=1 ChoiceType=MULLIGAN CountMin=1 CountMax=1",
            "D 18:00:01.1000001 GameState.DebugPrintEntityChoices() -   Entities[0]=[entityName=Patches id=10 zone=HAND zonePos=1 cardId=TB_BaconShop_HERO_18 player=1]",
            "D 18:00:01.1000002 GameState.DebugPrintEntityChoices() -   Entities[1]=[entityName=Brann id=11 zone=HAND zonePos=2 cardId=BG20_HERO_101 player=1]",
            "D 18:00:01.1000003 GameState.DebugPrintEntityChoices() -   Entities[2]=[entityName=Gallywix id=12 zone=HAND zonePos=3 cardId=TB_BaconShop_HERO_10 player=1]",
            "D 18:00:01.1000004 GameState.DebugPrintEntityChoices() -   Entities[3]=[entityName=Millhouse id=13 zone=HAND zonePos=4 cardId=TB_BaconShop_HERO_49 player=1]",
            "D 18:00:05.0000000 GameState.SendChoices() - id=1 ChoiceType=MULLIGAN",
            "D 18:00:05.0000001 GameState.SendChoices() -   m_chosenEntities[0]=[entityName=Patches id=10 zone=HAND zonePos=1 cardId=TB_BaconShop_HERO_18 player=1]",
            // Turn 6 (TURN=11 -> round 6) Lesser Trinket choice (1 of 4)
            "D 18:06:00.0000000 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=11",
            "D 18:06:00.1000000 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=101 CardID=BG30_MagicItem_998",
            "D 18:06:00.1000001 GameState.DebugPrintPower() -     tag=CARDTYPE value=BATTLEGROUND_TRINKET",
            "D 18:06:00.1000002 GameState.DebugPrintPower() -     tag=COST value=3",
            "D 18:06:00.1000003 GameState.DebugPrintPower() -     tag=BACON_TRINKET_SLOT value=1",
            "D 18:06:00.1000004 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=102 CardID=BG30_MagicItem_872",
            "D 18:06:00.1000005 GameState.DebugPrintPower() -     tag=CARDTYPE value=BATTLEGROUND_TRINKET",
            "D 18:06:00.1000006 GameState.DebugPrintPower() -     tag=COST value=2",
            "D 18:06:00.1000007 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=103 CardID=BG30_MagicItem_704",
            "D 18:06:00.1000008 GameState.DebugPrintPower() -     tag=CARDTYPE value=BATTLEGROUND_TRINKET",
            "D 18:06:00.1000009 GameState.DebugPrintPower() -     tag=COST value=4",
            "D 18:06:00.1000010 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=104 CardID=BG30_MagicItem_405",
            "D 18:06:00.1000011 GameState.DebugPrintPower() -     tag=CARDTYPE value=BATTLEGROUND_TRINKET",
            "D 18:06:00.1000012 GameState.DebugPrintPower() -     tag=COST value=1",
            "D 18:06:01.0000000 GameState.DebugPrintEntityChoices() - id=4 Player=Alice TaskList=12 ChoiceType=GENERAL CountMin=1 CountMax=1",
            "D 18:06:01.0000001 GameState.DebugPrintEntityChoices() -   Entities[0]=[entityName=Bob-blehead id=101 zone=SETASIDE zonePos=0 cardId=BG30_MagicItem_998 player=1]",
            "D 18:06:01.0000002 GameState.DebugPrintEntityChoices() -   Entities[1]=[entityName=Yogg-tastic Pastry id=102 zone=SETASIDE zonePos=0 cardId=BG30_MagicItem_872 player=1]",
            "D 18:06:01.0000003 GameState.DebugPrintEntityChoices() -   Entities[2]=[entityName=Dalaran Cheese Wheel id=103 zone=SETASIDE zonePos=0 cardId=BG30_MagicItem_704 player=1]",
            "D 18:06:01.0000004 GameState.DebugPrintEntityChoices() -   Entities[3]=[entityName=Norgannon Reward id=104 zone=SETASIDE zonePos=0 cardId=BG30_MagicItem_405 player=1]",
            "D 18:06:05.0000000 GameState.SendChoices() - id=4 ChoiceType=GENERAL",
            "D 18:06:05.0000001 GameState.SendChoices() -   m_chosenEntities[0]=[entityName=Bob-blehead id=101 zone=SETASIDE zonePos=0 cardId=BG30_MagicItem_998 player=1]",
            // Chosen lesser trinket enters PLAY for local player
            "D 18:06:05.1000000 GameState.DebugPrintPower() - TAG_CHANGE Entity=101 tag=CONTROLLER value=1",
            "D 18:06:05.1000001 GameState.DebugPrintPower() - TAG_CHANGE Entity=101 tag=ZONE value=PLAY",
            // Combat phase (TURN=12 -> round 6): opponent reveals their lesser trinket
            "D 18:06:40.0000000 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=12",
            "D 18:06:40.1000000 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=201 CardID=BG30_MagicItem_872",
            "D 18:06:40.1000001 GameState.DebugPrintPower() -     tag=CARDTYPE value=BATTLEGROUND_TRINKET",
            "D 18:06:40.1000002 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 18:06:40.1000003 GameState.DebugPrintPower() -     tag=BACON_TRINKET_SLOT value=1",
            "D 18:06:40.1000004 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            // Turn 9 (TURN=17 -> round 9) Greater Trinket choice
            "D 18:09:00.0000000 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=17",
            "D 18:09:00.1000000 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=301 CardID=BG30_MagicItem_420",
            "D 18:09:00.1000001 GameState.DebugPrintPower() -     tag=CARDTYPE value=BATTLEGROUND_TRINKET",
            "D 18:09:00.1000002 GameState.DebugPrintPower() -     tag=COST value=6",
            "D 18:09:00.1000003 GameState.DebugPrintPower() -     tag=BACON_TRINKET_SLOT value=2",
            "D 18:09:00.1000004 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=302 CardID=BG30_MagicItem_444",
            "D 18:09:00.1000005 GameState.DebugPrintPower() -     tag=CARDTYPE value=BATTLEGROUND_TRINKET",
            "D 18:09:00.1000006 GameState.DebugPrintPower() -     tag=COST value=5",
            "D 18:09:00.1000007 GameState.DebugPrintPower() -     tag=BACON_TRINKET_SLOT value=2",
            "D 18:09:01.0000000 GameState.DebugPrintEntityChoices() - id=7 Player=Alice TaskList=22 ChoiceType=GENERAL CountMin=1 CountMax=1",
            "D 18:09:01.0000001 GameState.DebugPrintEntityChoices() -   Entities[0]=[entityName=Greater A id=301 zone=SETASIDE zonePos=0 cardId=BG30_MagicItem_420 player=1]",
            "D 18:09:01.0000002 GameState.DebugPrintEntityChoices() -   Entities[1]=[entityName=Greater B id=302 zone=SETASIDE zonePos=0 cardId=BG30_MagicItem_444 player=1]",
            "D 18:09:05.0000000 GameState.SendChoices() - id=7 ChoiceType=GENERAL",
            "D 18:09:05.0000001 GameState.SendChoices() -   m_chosenEntities[0]=[entityName=Greater B id=302 zone=SETASIDE zonePos=0 cardId=BG30_MagicItem_444 player=1]",
            "D 18:09:05.1000000 GameState.DebugPrintPower() - TAG_CHANGE Entity=302 tag=CONTROLLER value=1",
            "D 18:09:05.1000001 GameState.DebugPrintPower() - TAG_CHANGE Entity=302 tag=ZONE value=PLAY",
        ];

        let mut tracker = Tracker::default();
        for line in log_lines {
            tracker.ingest(line.as_bytes());
        }
        let snap = tracker.snapshot().expect("snapshot");
        assert_eq!(snap.hs_build, 236001);
        assert_eq!(snap.active_mechanic, "trinkets");
        assert_eq!(snap.decisions.len(), 3);

        assert_eq!(snap.decisions[0].kind, DecisionKind::HeroSelect);
        assert_eq!(snap.decisions[0].offered.len(), 4);
        assert_eq!(snap.decisions[0].chosen, vec!["TB_BaconShop_HERO_18"]);

        assert_eq!(snap.decisions[1].kind, DecisionKind::TrinketLesser);
        assert_eq!(snap.decisions[1].currency, CurrencyKind::Gold);
        assert_eq!(snap.decisions[1].turn, 6);
        assert_eq!(snap.decisions[1].offered.len(), 4);
        assert_eq!(snap.decisions[1].offered[0].cost, Some(3));
        assert_eq!(snap.decisions[1].chosen, vec!["BG30_MagicItem_998"]);

        assert_eq!(snap.decisions[2].kind, DecisionKind::TrinketGreater);
        assert_eq!(snap.decisions[2].turn, 9);
        assert_eq!(snap.decisions[2].chosen, vec!["BG30_MagicItem_444"]);

        assert_eq!(snap.modifiers.len(), 3);
        assert!(snap.modifiers.iter().any(|m| {
            m.side == CombatSide::Friendly
                && m.kind == ModifierKind::TrinketLesser
                && m.card_id == "BG30_MagicItem_998"
        }));
        assert!(snap.modifiers.iter().any(|m| {
            m.side == CombatSide::Opposing
                && m.kind == ModifierKind::TrinketLesser
                && m.card_id == "BG30_MagicItem_872"
        }));
        assert!(snap.modifiers.iter().any(|m| {
            m.side == CombatSide::Friendly
                && m.kind == ModifierKind::TrinketGreater
                && m.card_id == "BG30_MagicItem_444"
        }));
    }

    #[test]
    fn timewarp_multi_buy_shop_extraction() {
        let log_lines = [
            "D 19:00:00.1000000 GameState.DebugPrintPower() - CREATE_GAME",
            "D 19:00:00.1000001 GameState.DebugPrintPower() - GameEntity EntityID=1",
            "D 19:00:00.1000002 GameState.DebugPrintPower() - Player EntityID=2 PlayerID=1 GameAccountId=[hi=1 lo=1]",
            "D 19:00:00.1000003 GameState.DebugPrintPower() - Player EntityID=3 PlayerID=2 GameAccountId=[hi=1 lo=2]",
            "D 19:00:00.1000004 GameState.DebugPrintGame() - GameType=GT_BATTLEGROUNDS",
            "D 19:00:00.1000005 GameState.DebugPrintGame() - BuildNumber=237001",
            "D 19:00:00.1000006 GameState.DebugPrintGame() - PlayerID=1, PlayerName=Alice",
            // Turn 5 (TURN=9 -> round 5): Minor Timewarp shop with 5 cards (1c/2c)
            "D 19:05:00.0000000 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=9",
            "D 19:05:01.0000000 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=501 CardID=BG34_Giant_001",
            "D 19:05:01.0000001 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 19:05:01.0000002 GameState.DebugPrintPower() -     tag=BACON_TIMEWARP value=1",
            "D 19:05:01.0000003 GameState.DebugPrintPower() -     tag=BACON_CHRONUM_COST value=1",
            "D 19:05:01.0000004 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 19:05:01.0000010 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=502 CardID=BG34_Giant_002",
            "D 19:05:01.0000011 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 19:05:01.0000012 GameState.DebugPrintPower() -     tag=BACON_TIMEWARP value=1",
            "D 19:05:01.0000013 GameState.DebugPrintPower() -     tag=BACON_CHRONUM_COST value=1",
            "D 19:05:01.0000014 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 19:05:01.0000020 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=503 CardID=BG34_Giant_003",
            "D 19:05:01.0000021 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 19:05:01.0000022 GameState.DebugPrintPower() -     tag=BACON_TIMEWARP value=1",
            "D 19:05:01.0000023 GameState.DebugPrintPower() -     tag=BACON_CHRONUM_COST value=2",
            "D 19:05:01.0000024 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 19:05:01.0000030 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=504 CardID=BG34_Giant_004",
            "D 19:05:01.0000031 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 19:05:01.0000032 GameState.DebugPrintPower() -     tag=BACON_TIMEWARP value=1",
            "D 19:05:01.0000033 GameState.DebugPrintPower() -     tag=BACON_CHRONUM_COST value=1",
            "D 19:05:01.0000034 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 19:05:01.0000040 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=505 CardID=BG34_Giant_005",
            "D 19:05:01.0000041 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 19:05:01.0000042 GameState.DebugPrintPower() -     tag=BACON_TIMEWARP value=1",
            "D 19:05:01.0000043 GameState.DebugPrintPower() -     tag=BACON_CHRONUM_COST value=2",
            "D 19:05:01.0000044 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            // Player buys TWO 1c Timewarp cards (501 and 504)
            "D 19:05:10.0000000 GameState.DebugPrintPower() - TAG_CHANGE Entity=501 tag=CONTROLLER value=1",
            "D 19:05:10.0000001 GameState.DebugPrintPower() - TAG_CHANGE Entity=501 tag=ZONE value=HAND",
            "D 19:05:12.0000000 GameState.DebugPrintPower() - TAG_CHANGE Entity=504 tag=CONTROLLER value=1",
            "D 19:05:12.0000001 GameState.DebugPrintPower() - TAG_CHANGE Entity=504 tag=ZONE value=HAND",
            // End of recruit -> Combat
            "D 19:05:45.0000000 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=10",
            // Turn 8 (TURN=15 -> round 8): Major Timewarp shop + passive modifier
            "D 19:08:00.0000000 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=15",
            "D 19:08:01.0000000 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=601 CardID=BG34_Giant_101",
            "D 19:08:01.0000001 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 19:08:01.0000002 GameState.DebugPrintPower() -     tag=BACON_TIMEWARP value=1",
            "D 19:08:01.0000003 GameState.DebugPrintPower() -     tag=BACON_TIMEWARP_TIER value=2",
            "D 19:08:01.0000004 GameState.DebugPrintPower() -     tag=BACON_CHRONUM_COST value=2",
            "D 19:08:01.0000005 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 19:08:01.0000010 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=602 CardID=BG34_Giant_102",
            "D 19:08:01.0000011 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 19:08:01.0000012 GameState.DebugPrintPower() -     tag=BACON_TIMEWARP value=1",
            "D 19:08:01.0000013 GameState.DebugPrintPower() -     tag=BACON_TIMEWARP_TIER value=2",
            "D 19:08:01.0000014 GameState.DebugPrintPower() -     tag=BACON_CHRONUM_COST value=2",
            "D 19:08:01.0000015 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            // Buy 602 and activate its Timewarp passive
            "D 19:08:10.0000000 GameState.DebugPrintPower() - TAG_CHANGE Entity=602 tag=CONTROLLER value=1",
            "D 19:08:10.0000001 GameState.DebugPrintPower() - TAG_CHANGE Entity=602 tag=ZONE value=HAND",
            "D 19:08:11.0000000 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=650 CardID=BG34_Giant_102",
            "D 19:08:11.0000001 GameState.DebugPrintPower() -     tag=CARDTYPE value=BATTLEGROUND_TIMEWARP_PASSIVE",
            "D 19:08:11.0000002 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 19:08:11.0000003 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
        ];

        let mut tracker = Tracker::default();
        for line in log_lines {
            tracker.ingest(line.as_bytes());
        }
        let snap = tracker.snapshot().expect("snapshot");
        assert_eq!(snap.hs_build, 237001);
        assert_eq!(snap.active_mechanic, "timewarps");
        assert_eq!(snap.decisions.len(), 2);

        let minor = &snap.decisions[0];
        assert_eq!(minor.turn, 5);
        assert_eq!(minor.kind, DecisionKind::TimewarpMinor);
        assert_eq!(minor.currency, CurrencyKind::Chronum);
        assert_eq!(minor.offered.len(), 5);
        assert_eq!(minor.offered[2].cost, Some(2));
        assert_eq!(minor.chosen, vec!["BG34_Giant_001", "BG34_Giant_004"]);

        let major = &snap.decisions[1];
        assert_eq!(major.turn, 8);
        assert_eq!(major.kind, DecisionKind::TimewarpMajor);
        assert_eq!(major.currency, CurrencyKind::Chronum);
        assert_eq!(major.offered.len(), 2);
        assert_eq!(major.chosen, vec!["BG34_Giant_102"]);

        assert_eq!(snap.modifiers.len(), 1);
        assert_eq!(snap.modifiers[0].side, CombatSide::Friendly);
        assert_eq!(snap.modifiers[0].kind, ModifierKind::TimewarpPassive);
        assert_eq!(snap.modifiers[0].card_id, "BG34_Giant_102");
    }

    #[test]
    fn placeholder_trinkets_are_filtered_and_modifiers_are_deduplicated() {
        let log_lines = [
            "D 18:00:00.0000001 GameState.DebugPrintPower() - CREATE_GAME",
            "D 18:00:00.0000002 GameState.DebugPrintPower() - GameEntity EntityID=1",
            "D 18:00:00.0000003 GameState.DebugPrintPower() - Player EntityID=2 PlayerID=1",
            "D 18:00:00.0000004 GameState.DebugPrintPower() - Player EntityID=3 PlayerID=2",
            "D 18:00:00.0000005 GameState.DebugPrintGame() - GameType=GT_BATTLEGROUNDS",
            "D 18:00:00.0000006 GameState.DebugPrintGame() - PlayerID=1, PlayerName=LocalPlayer#1",
            "D 18:00:00.0000010 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=STEP value=BEGIN_MULLIGAN",
            "D 18:00:01.0000000 GameState.DebugPrintEntityChoices() - id=1 Player=LocalPlayer#1 ChoiceType=MULLIGAN CountMin=1 CountMax=1",
            "D 18:00:01.0000001 GameState.DebugPrintEntityChoices() -   Entities[0]=[entityName=SkinHero id=10 zone=HAND zonePos=1 cardId=BG26_HERO_104_SKIN_A player=1]",
            "D 18:00:01.0000002 GameState.DebugPrintEntityChoices() -   Entities[1]=[entityName=AltHero id=11 zone=HAND zonePos=2 cardId=TB_BaconShop_HERO_18 player=1]",
            "D 18:00:05.0000000 GameState.DebugPrintEntitiesChosen() - id=1 Player=LocalPlayer#1 EntitiesCount=1",
            "D 18:00:05.0000001 GameState.DebugPrintEntitiesChosen() -   Entities[0]=[entityName=SkinHero id=10 zone=HAND zonePos=1 cardId=BG26_HERO_104_SKIN_A player=1]",
            // Turn 1: empty placeholder trinket slots (must NEVER be saved as modifiers or decisions)
            "D 18:01:00.0000000 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=1",
            "D 18:01:00.0000001 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=50 CardID=BG30_Trinket_1st",
            "D 18:01:00.0000002 GameState.DebugPrintPower() -     tag=CARDTYPE value=BATTLEGROUND_TRINKET",
            "D 18:01:00.0000003 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 18:01:00.0000004 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 18:01:00.0000005 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=51 CardID=BG30_Trinket_2nd",
            "D 18:01:00.0000006 GameState.DebugPrintPower() -     tag=CARDTYPE value=BATTLEGROUND_TRINKET",
            "D 18:01:00.0000007 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 18:01:00.0000008 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 18:01:00.0000009 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=52 CardID=BG30_Trinket_1st_t",
            "D 18:01:00.0000010 GameState.DebugPrintPower() -     tag=CARDTYPE value=BATTLEGROUND_TRINKET",
            "D 18:01:00.0000011 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 18:01:00.0000012 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 18:01:00.0000013 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=53 CardID=BG30_Trinket_2nd_t",
            "D 18:01:00.0000014 GameState.DebugPrintPower() -     tag=CARDTYPE value=BATTLEGROUND_TRINKET",
            "D 18:01:00.0000015 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 18:01:00.0000016 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            // Turn 6: real lesser trinket acquired twice / updated on Turn 9 without duplicating
            "D 18:06:00.0000000 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=11",
            "D 18:06:00.0000001 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=60 CardID=BG30_MagicItem_707",
            "D 18:06:00.0000002 GameState.DebugPrintPower() -     tag=CARDTYPE value=BATTLEGROUND_TRINKET",
            "D 18:06:00.0000003 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 18:06:00.0000004 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 18:06:00.0000005 GameState.DebugPrintPower() -     tag=BACON_TRINKET_SLOT value=1",
            "D 18:06:01.0000000 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=61 CardID=BG30_MagicItem_707",
            "D 18:06:01.0000001 GameState.DebugPrintPower() -     tag=CARDTYPE value=BATTLEGROUND_TRINKET",
            "D 18:06:01.0000002 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 18:06:01.0000003 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 18:09:00.0000000 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=17",
            "D 18:09:00.0000001 GameState.DebugPrintPower() - TAG_CHANGE Entity=60 tag=TAG_SCRIPT_DATA_NUM_1 value=3",
            "D 18:09:00.0000002 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=62 CardID=BG35_MagicItem_930",
            "D 18:09:00.0000003 GameState.DebugPrintPower() -     tag=CARDTYPE value=BATTLEGROUND_TRINKET",
            "D 18:09:00.0000004 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 18:09:00.0000005 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 18:09:00.0000006 GameState.DebugPrintPower() -     tag=BACON_TRINKET_SLOT value=2",
        ];

        let mut tracker = Tracker::default();
        for line in log_lines {
            tracker.ingest(line.as_bytes());
        }
        let snap = tracker.snapshot().expect("snapshot");
        assert_eq!(snap.decisions.len(), 1);
        assert_eq!(snap.decisions[0].chosen, vec!["BG26_HERO_104_SKIN_A"]);
        assert_eq!(snap.modifiers.len(), 2);
        assert_eq!(snap.modifiers[0].card_id, "BG30_MagicItem_707");
        assert_eq!(snap.modifiers[0].kind, ModifierKind::TrinketLesser);
        assert_eq!(snap.modifiers[1].card_id, "BG35_MagicItem_930");
        assert_eq!(snap.modifiers[1].kind, ModifierKind::TrinketGreater);
    }

    #[test]
    fn season_15_black_market_timewarp_choice_with_bg37_cards_is_classified() {
        let log_lines = [
            "D 16:45:00.0000001 GameState.DebugPrintPower() - CREATE_GAME",
            "D 16:45:00.0000002 GameState.DebugPrintPower() - GameEntity EntityID=1",
            "D 16:45:00.0000003 GameState.DebugPrintPower() - Player EntityID=2 PlayerID=5",
            "D 16:45:00.0000004 GameState.DebugPrintGame() - GameType=GT_BATTLEGROUNDS",
            "D 16:45:00.0000005 GameState.DebugPrintGame() - PlayerID=5, PlayerName=LocalPlayer#1",
            "D 16:51:07.0000000 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=11",
            "D 16:51:07.1000000 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=2854 CardID=BG37_Giant_525",
            "D 16:51:07.1000001 GameState.DebugPrintPower() -     tag=BACON_TIMEWARPED value=1",
            "D 16:51:07.1000002 GameState.DebugPrintPower() -     tag=BACON_OVERRIDE_BG_COST value=2",
            "D 16:51:07.2000000 GameState.DebugPrintEntityChoices() - id=2 Player=LocalPlayer#1 TaskList=1096 ChoiceType=GENERAL CountMin=1 CountMax=1",
            "D 16:51:07.2000001 GameState.DebugPrintEntityChoices() -   Source=[entityName=Timewarped Tavern System id=338 zone=PLAY zonePos=0 cardId=BG34_BlackMarket player=5]",
            "D 16:51:07.2000002 GameState.DebugPrintEntityChoices() -   Entities[0]=[entityName=Timewarped Sr. Scout id=2853 zone=SETASIDE zonePos=0 cardId=BG37_Giant_895 player=5]",
            "D 16:51:07.2000003 GameState.DebugPrintEntityChoices() -   Entities[1]=[entityName=Timewarped Tumor id=2854 zone=SETASIDE zonePos=0 cardId=BG37_Giant_525 player=5]",
            "D 16:51:47.9000000 GameState.SendChoices() - id=2 ChoiceType=GENERAL",
            "D 16:51:47.9000001 GameState.SendChoices() -   m_chosenEntities[0]=[entityName=Timewarped Tumor id=2854 zone=SETASIDE zonePos=0 cardId=BG37_Giant_525 player=5]",
            "D 16:51:48.2000000 GameState.DebugPrintEntitiesChosen() - id=2 Player=LocalPlayer#1 EntitiesCount=1",
            "D 16:51:48.2000001 GameState.DebugPrintEntitiesChosen() -   Entities[0]=[entityName=Timewarped Tumor id=2854 zone=SETASIDE zonePos=0 cardId=BG37_Giant_525 player=5]",
        ];
        let mut tracker = Tracker::default();
        for line in log_lines {
            tracker.ingest(line.as_bytes());
        }
        let snap = tracker.snapshot().expect("snapshot");
        assert_eq!(snap.decisions.len(), 1);
        assert_eq!(snap.decisions[0].kind, DecisionKind::TimewarpMinor);
        assert_eq!(snap.decisions[0].currency, CurrencyKind::Chronum);
        assert_eq!(snap.decisions[0].chosen, vec!["BG37_Giant_525"]);
        assert_eq!(snap.decisions[0].offered[1].cost, Some(2));
        assert_eq!(snap.active_mechanic, "timewarps");
    }

    #[test]
    fn unchosen_timewarp_spell_in_setaside_and_override_cost_shop_minion_are_not_false_timewarps() {
        let log_lines = [
            "D 19:45:00.0000001 GameState.DebugPrintPower() - CREATE_GAME",
            "D 19:45:00.0000002 GameState.DebugPrintPower() - GameEntity EntityID=1",
            "D 19:45:00.0000003 GameState.DebugPrintPower() - Player EntityID=2 PlayerID=2",
            "D 19:45:00.0000004 GameState.DebugPrintPower() - Player EntityID=3 PlayerID=10",
            "D 19:45:00.0000005 GameState.DebugPrintGame() - GameType=GT_BATTLEGROUNDS",
            "D 19:45:00.0000006 GameState.DebugPrintGame() - PlayerID=2, PlayerName=LocalPlayer#1",
            // Turn 1 recruit: normal 2-gold pirate Cut-rate Crewman (BG37_238) with BACON_OVERRIDE_BG_COST=2
            // appears in Bob's shop and in a normal Discover — must NOT be classified as a Timewarp!
            "D 19:46:00.0000000 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=1",
            "D 19:46:00.1000000 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=100 CardID=BG37_238",
            "D 19:46:00.1000001 GameState.DebugPrintPower() -     tag=CONTROLLER value=10",
            "D 19:46:00.1000002 GameState.DebugPrintPower() -     tag=CARDTYPE value=MINION",
            "D 19:46:00.1000003 GameState.DebugPrintPower() -     tag=BACON_OVERRIDE_BG_COST value=2",
            "D 19:46:00.1000004 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 19:46:05.0000000 GameState.DebugPrintPower() - TAG_CHANGE Entity=100 tag=CONTROLLER value=2",
            "D 19:46:05.0000001 GameState.DebugPrintPower() - TAG_CHANGE Entity=100 tag=ZONE value=HAND",
            // Turn 6 Minor Timewarp offer: 2 cards created in SETASIDE with CONTROLLER=2,
            // including an unchosen BATTLEGROUND_SPELL (BG34_Treasure_607) and a chosen minion (BG34_Giant_360).
            "D 19:51:41.0000000 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=11",
            "D 19:51:41.1000000 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=2853 CardID=BG34_Treasure_607",
            "D 19:51:41.1000001 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 19:51:41.1000002 GameState.DebugPrintPower() -     tag=CARDTYPE value=BATTLEGROUND_SPELL",
            "D 19:51:41.1000003 GameState.DebugPrintPower() -     tag=COST value=1",
            "D 19:51:41.1000004 GameState.DebugPrintPower() -     tag=BACON_TIMEWARPED value=1",
            "D 19:51:41.1000005 GameState.DebugPrintPower() -     tag=ZONE value=SETASIDE",
            "D 19:51:41.2000000 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=2854 CardID=BG34_Giant_360",
            "D 19:51:41.2000001 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 19:51:41.2000002 GameState.DebugPrintPower() -     tag=CARDTYPE value=MINION",
            "D 19:51:41.2000003 GameState.DebugPrintPower() -     tag=COST value=1",
            "D 19:51:41.2000004 GameState.DebugPrintPower() -     tag=BACON_TIMEWARPED value=1",
            "D 19:51:41.2000005 GameState.DebugPrintPower() -     tag=ZONE value=SETASIDE",
            "D 19:51:41.3000000 GameState.DebugPrintEntityChoices() - id=5 Player=LocalPlayer#1 TaskList=100 ChoiceType=GENERAL CountMin=1 CountMax=1",
            "D 19:51:41.3000001 GameState.DebugPrintEntityChoices() -   Source=[entityName=Timewarped Tavern System id=320 zone=PLAY zonePos=0 cardId=BG34_BlackMarket player=2]",
            "D 19:51:41.3000002 GameState.DebugPrintEntityChoices() -   Entities[0]=[entityName=Timewarped Trainee id=2853 zone=SETASIDE zonePos=0 cardId=BG34_Treasure_607 player=2]",
            "D 19:51:41.3000003 GameState.DebugPrintEntityChoices() -   Entities[1]=[entityName=Timewarped Shadowdancer id=2854 zone=SETASIDE zonePos=0 cardId=BG34_Giant_360 player=2]",
            "D 19:51:45.0000000 GameState.SendChoices() - id=5 ChoiceType=GENERAL",
            "D 19:51:45.0000001 GameState.SendChoices() -   m_chosenEntities[0]=[entityName=Timewarped Shadowdancer id=2854 zone=SETASIDE zonePos=0 cardId=BG34_Giant_360 player=2]",
        ];

        let mut tracker = Tracker::default();
        for line in log_lines {
            tracker.ingest(line.as_bytes());
        }
        let snap = tracker.snapshot().expect("snapshot");
        // Only the real Turn 6 Timewarp decision should exist (no fake Turn 1 Cut-rate Crewman decision).
        assert_eq!(snap.decisions.len(), 1);
        assert_eq!(snap.decisions[0].turn, 6);
        assert_eq!(snap.decisions[0].kind, DecisionKind::TimewarpMinor);
        assert_eq!(snap.decisions[0].chosen, vec!["BG34_Giant_360"]);
        // Unchosen SETASIDE Timewarp spell BG34_Treasure_607 must NOT leak into modifiers.
        assert!(
            snap.modifiers.is_empty(),
            "unchosen SETASIDE timewarp spell leaked into modifiers: {:?}",
            snap.modifiers
        );
    }
}
