mod actions;
pub mod counters;
pub mod decisions;
pub mod log;
pub mod replay;

use actions::Selections;
pub use actions::{Action, ActionKind};
pub use counters::{BoardCounterEntity, LiveBgCounterState};
pub use decisions::{
    CurrencyKind, DecisionKind, DecisionOption, MatchDecision, MatchModifier, ModifierKind,
    TimewarpTier, is_timewarp_card_id, parse_build_info,
};
use log::{Event, Reference};
use serde::{Deserialize, Serialize};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    sync::Arc,
};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    #[default]
    Lobby,
    HeroSelect,
    Recruit,
    Combat,
    GameOver,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct RecruitTimer {
    pub started_ms: u32,
    pub seconds: u16,
}

pub fn elapsed_clock_ms(started_ms: u32, now_ms: u32) -> u32 {
    const DAY: u32 = 86_400_000;
    (now_ms % DAY + DAY - started_ms % DAY) % DAY
}

impl RecruitTimer {
    pub fn remaining_ms(self, now_ms: u32) -> u32 {
        (u32::from(self.seconds) * 1000).saturating_sub(elapsed_clock_ms(self.started_ms, now_ms))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Minion {
    pub entity_id: u32,
    pub card_id: Option<String>,
    pub position: u8,
    pub attack: Option<i32>,
    pub health: Option<i32>,
    pub keywords: Vec<String>,
    pub golden: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tavern_tier: Option<u8>,
    #[serde(default)]
    pub enchantments: Vec<EntityState>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CombatSide {
    Friendly,
    Opposing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DamageCap {
    Uncapped,
    Capped(u8),
}

#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize)]
pub struct Fighter {
    pub tavern_tier: Option<u8>,
    pub effective_health: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eternal_knight_deaths: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undead_attack_bonus: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blood_gem: Option<BloodGem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beetle_attack_bonus: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beetle_health_bonus: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub whelps_summoned: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub automatons_summoned: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sanlayn_scribe_deaths: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spells_cast_this_game: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tavern_spells_cast_this_game: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub discards_this_game: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BloodGem {
    pub attack: u32,
    pub health: u32,
}

impl Default for BloodGem {
    fn default() -> Self {
        Self {
            attack: 1,
            health: 1,
        }
    }
}

fn is_zero_u32(value: &u32) -> bool {
    *value == 0
}

#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize)]
pub struct CombatSetup {
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub hs_build: u32,
    pub friendly: Fighter,
    pub opposing: Fighter,
    pub damage_cap: Option<DamageCap>,
    pub first_attacker: Option<CombatSide>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_attacker_position: Option<u8>,
    #[serde(default)]
    pub first_attacker_is_immediate: bool,
    /// Power entity whose trigger block contains the first minion attack.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_attack_wingmen_source: Option<u32>,
    /// Local change: how many minions from the left had their turn to attack before this fight, on
    /// the friendly and the opposing side. In Duos a board keeps its order when it fights again.
    #[serde(default, skip_serializing_if = "has_no_attacks")]
    pub attacked: [u8; 2],
}

fn has_no_attacks(attacked: &[u8; 2]) -> bool {
    *attacked == [0; 2]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Combat {
    pub round: u32,
    pub clock: String,
    pub expected_opponent_seat: Option<u8>,
    pub observed_opponent_seat: Option<u8>,
    pub observed_opponent_hero: Option<String>,
    pub observed_ghost: Option<bool>,
    pub friendly: Vec<Minion>,
    pub opposing: Vec<Minion>,
    #[serde(default)]
    pub setup: CombatSetup,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed_damage: Option<i16>,
    /// Every entity and tag of both combat sides at the first logged attack.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<Arc<CombatSnapshot>>,
    /// Both sides when the combat step began, before any Start of Combat effect.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<Arc<CombatStart>>,
    #[serde(default)]
    pub combat_resolved: bool,
    #[serde(default)]
    pub lookahead_revision: u32,
    /// Estimated real-time combat animation length in seconds, computed passively from
    /// resolved `Power.log` attack/trigger/summon/death counts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estimated_combat_secs: Option<u16>,
}

/// The fight as logged at `STEP=MAIN_START` of the combat turn: boards, fighters and every
/// entity before Start of Combat effects (hero powers, trinkets, quests, anomalies, minions).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CombatStart {
    pub clock: String,
    pub friendly: Vec<Minion>,
    pub opposing: Vec<Minion>,
    pub setup: CombatSetup,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<Arc<CombatSnapshot>>,
}

/// One logged entity with every tag the log reported for it, as raw strings.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntityState {
    pub entity_id: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zone: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub tags: BTreeMap<String, String>,
    /// Enchantments whose ATTACHED tag points at this entity.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub enchantments: Vec<EntityState>,
}

fn preferred_entity_state<'a>(
    entities: impl Iterator<Item = &'a EntityState> + Clone,
) -> Option<&'a EntityState> {
    entities
        .clone()
        .find(|entity| entity.zone.as_deref() == Some("PLAY"))
        .or_else(|| {
            entities
                .clone()
                .find(|entity| entity.zone.as_deref() == Some("SETASIDE"))
        })
        .or_else(|| entities.into_iter().next())
}

fn nonneg_counter(value: Option<i64>) -> Option<u32> {
    u32::try_from(value.unwrap_or(0)).ok()
}

impl EntityState {
    pub fn tag(&self, name: &str) -> Option<&str> {
        self.tags.get(name).map(String::as_str)
    }

    pub fn tag_i64(&self, name: &str) -> Option<i64> {
        self.tag(name)?.parse().ok()
    }

    /// Reads `TAG_SCRIPT_DATA_NUM_1`..`TAG_SCRIPT_DATA_NUM_4`.
    pub fn script_num(&self, index: u8) -> Option<i64> {
        let name = match index {
            1 => "TAG_SCRIPT_DATA_NUM_1",
            2 => "TAG_SCRIPT_DATA_NUM_2",
            3 => "TAG_SCRIPT_DATA_NUM_3",
            4 => "TAG_SCRIPT_DATA_NUM_4",
            _ => return None,
        };
        self.tag_i64(name)
    }

    /// Reads `TAG_SCRIPT_DATA_ENT_1` or `TAG_SCRIPT_DATA_ENT_2` when non-zero.
    pub fn script_entity(&self, index: u8) -> Option<u32> {
        let name = match index {
            1 => "TAG_SCRIPT_DATA_ENT_1",
            2 => "TAG_SCRIPT_DATA_ENT_2",
            _ => return None,
        };
        self.tag(name)?.parse::<u32>().ok().filter(|&id| id > 0)
    }

    pub fn copied_from_entity_id(&self) -> Option<u32> {
        self.tag("COPIED_FROM_ENTITY_ID")?
            .parse::<u32>()
            .ok()
            .filter(|&id| id > 0)
    }

    pub fn is_kel_thuzad(&self) -> bool {
        self.card_id.as_deref() == Some("TB_BaconShop_HERO_KelThuzad")
            || self.tag("BACON_IS_KEL_THUZAD") == Some("1")
    }

    pub fn enchantment(&self, card_id: &str) -> Option<&EntityState> {
        preferred_entity_state(
            self.enchantments
                .iter()
                .filter(|enchantment| enchantment.card_id.as_deref() == Some(card_id)),
        )
    }

    pub fn enchantment_counter(&self, card_id: &str) -> Option<u32> {
        let enchantment = self.enchantment(card_id)?;
        nonneg_counter(enchantment.script_num(1))
    }

    pub fn enchantment_counter_pair(&self, card_id: &str) -> Option<(u32, u32)> {
        let enchantment = self.enchantment(card_id)?;
        Some((
            nonneg_counter(enchantment.script_num(1))?,
            nonneg_counter(enchantment.script_num(2))?,
        ))
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SideSnapshot {
    pub seat: u8,
    pub player: Option<EntityState>,
    pub hero: Option<EntityState>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hero_powers: Vec<EntityState>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trinkets: Vec<EntityState>,
    /// Quests and quest rewards, including hero-power quest rewards.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub quests: Vec<EntityState>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub minions: Vec<EntityState>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hand: Vec<EntityState>,
    /// Other in-play entities of this side, such as active spells or buddies.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub other: Vec<EntityState>,
    /// Flat observations for this controller, including inactive and hidden entities.
    /// The classified lists above describe the entities eligible for combat modeling.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub logged_entities: Vec<EntityState>,
}

impl SideSnapshot {
    fn captured_entities(&self) -> impl Iterator<Item = &EntityState> {
        self.player
            .iter()
            .chain(self.hero.iter())
            .chain(self.hero_powers.iter())
            .chain(self.trinkets.iter())
            .chain(self.quests.iter())
            .chain(self.minions.iter())
            .chain(self.hand.iter())
            .chain(self.other.iter())
    }

    /// Finds an active captured entity or attached enchantment by `entity_id`.
    pub fn entity_by_id(&self, entity_id: u32) -> Option<&EntityState> {
        self.captured_entities().find_map(|entity| {
            if entity.entity_id == entity_id {
                Some(entity)
            } else {
                entity
                    .enchantments
                    .iter()
                    .find(|enchantment| enchantment.entity_id == entity_id)
            }
        })
    }

    pub fn tag_transfer(&self) -> Option<&EntityState> {
        self.player_enchantment("Bacon_TagTransferPlayerE")
    }

    pub fn player_or_transfer_tag_i64(&self, tag: &str) -> Option<i64> {
        self.player
            .as_ref()
            .and_then(|player| player.tag_i64(tag))
            .or_else(|| {
                self.tag_transfer()
                    .and_then(|transfer| transfer.tag_i64(tag))
            })
            .or_else(|| self.hero.as_ref().and_then(|hero| hero.tag_i64(tag)))
    }

    pub fn spells_cast_this_game(&self) -> Option<u32> {
        self.player_or_transfer_tag_i64("NUM_SPELLS_PLAYED_THIS_GAME")
            .or_else(|| self.player_or_transfer_tag_i64("3809"))
            .and_then(|value| u32::try_from(value).ok())
    }

    pub fn tavern_spells_cast_this_game(&self) -> Option<u32> {
        self.player_or_transfer_tag_i64("3088")
            .and_then(|value| u32::try_from(value).ok())
    }

    pub fn discards_this_game(&self) -> Option<u32> {
        self.player_or_transfer_tag_i64("4768")
            .and_then(|value| u32::try_from(value).ok())
    }

    pub fn elementals_played_this_game(&self) -> Option<u32> {
        self.player_counter("BG26_537pe")
    }

    pub fn golden_minions_played_this_game(&self) -> Option<u32> {
        self.player_or_transfer_tag_i64("4799")
            .and_then(|value| u32::try_from(value).ok())
    }

    pub fn spells_cast_this_turn(&self) -> Option<u32> {
        self.player_or_transfer_tag_i64("4837")
            .and_then(|value| u32::try_from(value).ok())
    }

    pub fn player_enchantment(&self, card_id: &str) -> Option<&EntityState> {
        self.player
            .as_ref()
            .and_then(|player| player.enchantment(card_id))
            .or_else(|| {
                let player_id = self
                    .player
                    .as_ref()
                    .map(|player| i64::from(player.entity_id));
                preferred_entity_state(self.other.iter().filter(|entity| {
                    entity.card_id.as_deref() == Some(card_id)
                        && player_id.is_none_or(|id| entity.tag_i64("ATTACHED") == Some(id))
                }))
            })
    }

    pub fn player_counter(&self, card_id: &str) -> Option<u32> {
        let enchantment = self.player_enchantment(card_id)?;
        nonneg_counter(enchantment.script_num(1))
    }

    pub fn player_counter_pair(&self, card_id: &str) -> Option<(u32, u32)> {
        let enchantment = self.player_enchantment(card_id)?;
        Some((
            nonneg_counter(enchantment.script_num(1))?,
            nonneg_counter(enchantment.script_num(2))?,
        ))
    }

    pub fn eternal_knight_deaths(&self) -> Option<u32> {
        self.player_counter("BG25_008pe")
    }

    pub fn undead_attack_bonus(&self) -> Option<u32> {
        self.player_counter("BG25_011pe")
    }

    pub fn whelps_summoned(&self) -> Option<u32> {
        self.player_counter("BG22_HERO_305tpe")
    }

    pub fn automatons_summoned(&self) -> Option<u32> {
        self.player_counter("BG_TTN_401pe")
    }

    pub fn sanlayn_scribe_deaths(&self) -> Option<u32> {
        self.player_counter("BGDUO31_208pe")
    }

    pub fn burgeoning_whelp_bonus(&self) -> Option<(u32, u32)> {
        self.player_counter_pair("BG34_402pe")
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CombatSnapshot {
    pub game: Option<EntityState>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unassigned_effects: Vec<EntityState>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub anomalies: Vec<EntityState>,
    pub friendly: SideSnapshot,
    pub opposing: SideSnapshot,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Triple {
    pub round: u32,
    pub hero: Option<String>,
    pub entity_id: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seat: Option<u8>,
    pub tavern_tier: Option<u8>,
    pub increase: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Hero {
    pub entity_id: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seat: Option<u8>,
    pub card_id: Option<String>,
    pub tavern_tier: Option<u8>,
    pub leaderboard_place: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visual_leaderboard_place: Option<u8>,
    pub triples: Option<u16>,
    pub health: Option<i32>,
    pub last_seen_round: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TavernUpgrade {
    pub round: u32,
    pub entity_id: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seat: Option<u8>,
    pub hero: Option<String>,
    pub from_tier: Option<u8>,
    pub to_tier: u8,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Teammate {
    pub seat: u8,
    pub hero: Option<String>,
    pub tavern_tier: Option<u8>,
    pub gold: Option<i32>,
    pub triples: Option<u16>,
    pub friendly: Vec<Minion>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effective_health: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fighter: Option<Fighter>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<SideSnapshot>,
}

impl Teammate {
    pub fn hand(&self) -> &[EntityState] {
        self.snapshot
            .as_ref()
            .map_or(&[], |snapshot| snapshot.hand.as_slice())
    }

    pub fn hero_powers(&self) -> &[EntityState] {
        self.snapshot
            .as_ref()
            .map_or(&[], |snapshot| snapshot.hero_powers.as_slice())
    }

    pub fn trinkets(&self) -> &[EntityState] {
        self.snapshot
            .as_ref()
            .map_or(&[], |snapshot| snapshot.trinkets.as_slice())
    }

    pub fn quests(&self) -> &[EntityState] {
        self.snapshot
            .as_ref()
            .map_or(&[], |snapshot| snapshot.quests.as_slice())
    }
}

/// One combat wave in Battlegrounds Duos, where either partner's warband may fight first.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuosCombat {
    pub round: u32,
    pub wave: u8,
    pub friendly_seat: u8,
    pub opposing_seat: u8,
    pub friendly_is_teammate: bool,
    pub combat: Combat,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Snapshot {
    pub match_number: u32,
    pub mode: String,
    pub phase: Phase,
    pub round: u32,
    pub local_seat: Option<u8>,
    pub local_hero: Option<String>,
    #[serde(default)]
    pub teammate: Option<Teammate>,
    pub observed_placement: Option<u8>,
    pub next_opponent_seat: Option<u8>,
    pub reported_timeout_seconds: Option<u16>,
    #[serde(default)]
    pub recruit_timer: Option<RecruitTimer>,
    #[serde(default)]
    pub phase_clock_ms: Option<u32>,
    pub friendly: Vec<Minion>,
    pub lobby_heroes: Vec<Hero>,
    pub fights: Vec<Combat>,
    pub triples: Vec<Triple>,
    pub upgrades: Vec<TavernUpgrade>,
    pub actions: Vec<Action>,
    pub scaling: BTreeMap<String, i32>,
    #[serde(default)]
    pub hs_build: u32,
    #[serde(default)]
    pub season_tag: String,
    #[serde(default)]
    pub active_mechanic: String,
    #[serde(default)]
    pub decisions: Vec<MatchDecision>,
    #[serde(default)]
    pub modifiers: Vec<MatchModifier>,
    #[serde(default)]
    pub active_tribes: Vec<String>,
    #[serde(default)]
    pub tier7_active: bool,
    #[serde(default)]
    pub visual_phase: Option<Phase>,
    #[serde(default)]
    pub game_seed: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    None,
    Match,
    Phase,
    Combat,
    Triple,
    Action,
}

#[derive(Debug, Clone, Copy)]
pub struct MatchObservation {
    pub match_number: u32,
    pub round: u32,
    pub phase: Phase,
    pub friendly_minions: u8,
    pub action_count: u32,
    pub opponent_seen: bool,
    pub opponent_triple: bool,
}

#[derive(Debug, Clone)]
pub struct LiveFriendlyState {
    pub seat: u8,
    pub hero_card_id: Option<String>,
    pub board: Vec<Minion>,
    pub fighter: Fighter,
    pub side_snapshot: SideSnapshot,
    pub anomalies: Vec<EntityState>,
    pub game: Option<EntityState>,
    pub damage_cap: Option<DamageCap>,
}

#[derive(Default)]
pub struct Tracker {
    entities: HashMap<u32, Entity>,
    attached_children: HashMap<u32, Vec<u32>>,
    seats: BTreeMap<u8, u32>,
    aliases: HashMap<String, Option<u32>>,
    game_entity: Option<u32>,
    initial_entity: Option<u32>,
    observed_local_seat: Option<u8>,
    match_open: bool,
    fresh_history: bool,
    awaiting_type: bool,
    mode: String,
    match_number: u32,
    phase: Phase,
    visual_phase: Option<Phase>,
    visual_turn: u32,
    recruit_leaderboard: HashMap<u32, u8>,
    pre_combat_leaderboard: HashMap<u32, u8>,
    turn: u32,
    recruit_timer: Option<RecruitTimer>,
    phase_clock_ms: Option<u32>,
    fights: Vec<Combat>,
    duos_fights: Vec<DuosCombat>,
    triples: Vec<Triple>,
    upgrades: Vec<TavernUpgrade>,
    actions: Vec<Action>,
    selections: Selections,
    block_depth: u32,
    combat_base_depth: Option<u32>,
    immediate_triggers: Vec<ImmediateAttackTrigger>,
    combat_heroes: Option<[u32; 2]>,
    hero_strike: Option<HeroStrike>,
    combat_starts: Vec<(u32, u8, Arc<CombatStart>)>,
    /// Local change: who fought in each seat on the boards in `combat_starts`.
    start_fighters: Vec<(u8, u8)>,
    /// Local change: the last attacker of each seat and everything left of it, with the round and
    /// who was fighting in that seat.
    attacked: HashMap<u8, (u32, u8, Vec<u32>)>,
    awaiting_combat_start: Option<u32>,
    combat_hero_attacked: bool,
    combat_lookahead: CombatLookahead,
    hs_build: u32,
    explicit_season_tag: Option<String>,
    decision_tracker: decisions::DecisionTracker,
    active_tribes: BTreeSet<&'static str>,
    tier7_active: bool,
    local_state_seq: u64,
    cached_accordotron_gold: u32,
    open_choice_id: Option<u32>,
    game_seed: Option<i64>,
    prev_game_seed: Option<i64>,
}

#[derive(Clone, Copy)]
struct ImmediateAttackTrigger {
    depth: u32,
    seat: Option<u8>,
    source_id: u32,
    kind: ImmediateTriggerKind,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ImmediateTriggerKind {
    Wingmen,
    TycoonAvenge,
    Direct,
}

struct TeammateEntities<'a> {
    seat: u8,
    player: &'a Entity,
    hero: Option<(u32, &'a Entity)>,
}

fn is_combat_reveal_stat_tag(tag: &str) -> bool {
    matches!(
        tag,
        "ATK"
            | "HEALTH"
            | "TAUNT"
            | "DIVINE_SHIELD"
            | "REBORN"
            | "VENOMOUS"
            | "POISONOUS"
            | "WINDFURY"
            | "STEALTH"
            | "RESILIENT"
            | "BACON_RESILIENT"
            | "BACON_RALLY"
            | "DEATHRATTLE"
            | "TAG_SCRIPT_DATA_NUM_1"
            | "TAG_SCRIPT_DATA_NUM_2"
    )
}

#[derive(Default)]
struct CombatLookahead {
    pending_reveal: Option<u32>,
    active_summons: Vec<(u32, u32)>,
    reveals: HashMap<u32, EntityState>,
    copied_reveals: HashMap<u32, EntityState>,
    creator_reveals: HashMap<u32, Vec<EntityState>>,
    watched_ids: HashSet<u32>,
    watched_creators: HashSet<u32>,
    watched_round: Option<u32>,
    seen_main_start: bool,
    anim_minion_attacks: u16,
    anim_minion_triggers: u16,
    anim_deathrattle_triggers: u16,
    anim_secret_triggers: u16,
    anim_soc_triggers: u16,
    anim_mid_summons: u16,
}

impl CombatLookahead {
    fn clear(&mut self) {
        self.pending_reveal = None;
        self.active_summons.clear();
        self.active_summons.shrink_to_fit();
        self.reveals.clear();
        self.reveals.shrink_to_fit();
        self.copied_reveals.clear();
        self.copied_reveals.shrink_to_fit();
        self.creator_reveals.clear();
        self.creator_reveals.shrink_to_fit();
        self.watched_ids.clear();
        self.watched_ids.shrink_to_fit();
        self.watched_creators.clear();
        self.watched_creators.shrink_to_fit();
        self.watched_round = None;
        self.seen_main_start = false;
        self.anim_minion_attacks = 0;
        self.anim_minion_triggers = 0;
        self.anim_deathrattle_triggers = 0;
        self.anim_secret_triggers = 0;
        self.anim_soc_triggers = 0;
        self.anim_mid_summons = 0;
    }

    /// Estimates real-time combat animation length (seconds) from logged combat actions,
    /// calibrated against live `PowerTaskList` visual combat playback durations.
    fn estimated_combat_secs(&self, had_hero_strike: bool) -> u16 {
        let base = 5.54_f32 + if had_hero_strike { 7.26 } else { 0.0 };
        let a = f32::from(self.anim_minion_attacks);
        let attacks = a.min(10.0) * 1.71 + (a - 10.0).max(0.0) * 0.48;
        let t = f32::from(self.anim_minion_triggers);
        let triggers = t.min(16.0) * 0.24 + (t - 16.0).max(0.0) * 0.14;
        let dr = f32::from(self.anim_deathrattle_triggers) * 0.94;
        let secrets = f32::from(self.anim_secret_triggers) * 4.18;
        let soc = f32::from(self.anim_soc_triggers) * 0.41;
        let summons = f32::from(self.anim_mid_summons) * 0.49;
        (base + attacks + triggers + dr + secrets + soc + summons)
            .round()
            .clamp(5.0, 180.0) as u16
    }

    fn matches_watch(&self, id: u32, copied_id: Option<u32>, creator_id: Option<u32>) -> bool {
        self.watched_ids.contains(&id)
            || copied_id.is_some_and(|cid| self.watched_ids.contains(&cid))
            || creator_id.is_some_and(|cid| self.watched_creators.contains(&cid))
    }

    fn refresh_watch_set(
        &mut self,
        round: u32,
        fights: &[Combat],
        duos_fights: &[DuosCombat],
        game_entity: Option<u32>,
        seats: &BTreeMap<u8, u32>,
    ) {
        self.watched_ids.clear();
        self.watched_creators.clear();
        self.watched_round = Some(round);
        if let Some(fight) = fights.last().filter(|fight| fight.round == round) {
            if let Some(start) = &fight.start
                && let Some(snap) = &start.snapshot
            {
                self.collect_snapshot_watch_targets(snap, game_entity, seats);
            }
            if let Some(snap) = &fight.snapshot {
                self.collect_snapshot_watch_targets(snap, game_entity, seats);
            }
        }
        for wave in duos_fights
            .iter()
            .rev()
            .take_while(|wave| wave.round == round)
        {
            if let Some(start) = &wave.combat.start
                && let Some(snap) = &start.snapshot
            {
                self.collect_snapshot_watch_targets(snap, game_entity, seats);
            }
            if let Some(snap) = &wave.combat.snapshot {
                self.collect_snapshot_watch_targets(snap, game_entity, seats);
            }
        }
    }

    fn collect_snapshot_watch_targets(
        &mut self,
        snapshot: &CombatSnapshot,
        game_entity: Option<u32>,
        seats: &BTreeMap<u8, u32>,
    ) {
        for ent in &snapshot.unassigned_effects {
            if ent.card_id.is_none() {
                self.watched_ids.insert(ent.entity_id);
            }
        }
        self.collect_side_watch_targets(&snapshot.friendly, game_entity, seats);
        self.collect_side_watch_targets(&snapshot.opposing, game_entity, seats);
    }

    fn collect_side_watch_targets(
        &mut self,
        side: &SideSnapshot,
        game_entity: Option<u32>,
        seats: &BTreeMap<u8, u32>,
    ) {
        for power in &side.hero_powers {
            if power.card_id.as_deref() == Some("BG22_HERO_000p_Alt") {
                self.watched_creators.insert(power.entity_id);
                if let Some(target_id) = power.script_entity(1) {
                    self.watched_ids.insert(target_id);
                }
            }
        }
        for hand_ent in &side.hand {
            self.watched_ids.insert(hand_ent.entity_id);
        }
        for ent in side
            .other
            .iter()
            .chain(side.hero_powers.iter())
            .chain(side.trinkets.iter())
            .chain(side.quests.iter())
            .chain(side.minions.iter())
        {
            if ent.card_id.is_none() {
                self.watched_ids.insert(ent.entity_id);
            }
        }
        for ent in side.captured_entities() {
            for idx in [1, 2] {
                if let Some(ref_id) = ent.script_entity(idx)
                    && Some(ref_id) != game_entity
                    && !seats.values().any(|&player_id| player_id == ref_id)
                    && side
                        .entity_by_id(ref_id)
                        .is_none_or(|entity| entity.card_id.is_none())
                {
                    self.watched_ids.insert(ref_id);
                }
            }
            for ench in &ent.enchantments {
                for idx in [1, 2] {
                    if let Some(ref_id) = ench.script_entity(idx)
                        && Some(ref_id) != game_entity
                        && !seats.values().any(|&player_id| player_id == ref_id)
                        && side
                            .entity_by_id(ref_id)
                            .is_none_or(|entity| entity.card_id.is_none())
                    {
                        self.watched_ids.insert(ref_id);
                    }
                }
            }
        }
    }

    fn evict(&mut self, id: u32) {
        if self.pending_reveal == Some(id) {
            self.pending_reveal = None;
        }
        self.active_summons.retain(|&(eid, _)| eid != id);
        self.reveals.remove(&id);
        self.copied_reveals.retain(|_, state| state.entity_id != id);
        for entries in self.creator_reveals.values_mut() {
            entries.retain(|state| state.entity_id != id);
        }
    }

    fn normalize_copied_reveal(mut state: EntityState) -> EntityState {
        if state.card_id.as_deref() == Some("BG32_330_G")
            && state
                .enchantments
                .iter()
                .any(|ench| ench.card_id.as_deref() == Some("BG32_330_Ge"))
        {
            if let Some(atk) = state
                .tags
                .get("ATK")
                .and_then(|value| value.parse::<i64>().ok())
            {
                state
                    .tags
                    .insert("ATK".into(), (atk / 2).max(0).to_string());
            }
            if let Some(hp) = state
                .tags
                .get("HEALTH")
                .and_then(|value| value.parse::<i64>().ok())
            {
                state
                    .tags
                    .insert("HEALTH".into(), (hp / 2).max(1).to_string());
            }
            state
                .enchantments
                .retain(|ench| ench.card_id.as_deref() != Some("BG32_330_Ge"));
        }
        state
    }

    fn record_revealed_state(&mut self, id: u32, state: EntityState, refresh: bool) -> bool {
        let copied_id = state.copied_from_entity_id();
        let creator_id = state
            .tag("CREATOR")
            .and_then(|value| value.parse::<u32>().ok())
            .filter(|&creator| creator > 0);
        let watched = self.matches_watch(id, copied_id, creator_id);
        if refresh {
            self.reveals.insert(id, state.clone());
        } else {
            self.reveals.entry(id).or_insert_with(|| state.clone());
        }
        if let Some(copied_id) = copied_id {
            let copied_state = Self::normalize_copied_reveal(state.clone());
            if refresh {
                self.copied_reveals.insert(copied_id, copied_state);
            } else {
                self.copied_reveals.entry(copied_id).or_insert(copied_state);
            }
        }
        if let Some(creator_id) = creator_id {
            let entries = self.creator_reveals.entry(creator_id).or_default();
            if let Some(existing) = entries.iter_mut().find(|existing| existing.entity_id == id) {
                if refresh {
                    *existing = state;
                }
            } else {
                entries.push(state);
            }
        }
        watched
    }

    fn is_empty(&self) -> bool {
        self.reveals.is_empty() && self.copied_reveals.is_empty() && self.creator_reveals.is_empty()
    }

    fn backfill_combat(
        &self,
        fight: &mut Combat,
        game_entity: Option<u32>,
        seats: &BTreeMap<u8, u32>,
    ) -> bool {
        if self.is_empty() {
            return false;
        }
        let mut changed = false;
        if let Some(start_arc) = fight.start.as_mut()
            && let Some(snap_arc) = Arc::make_mut(start_arc).snapshot.as_mut()
        {
            changed |= self.backfill_snapshot(Arc::make_mut(snap_arc), game_entity, seats);
        }
        if let Some(snap_arc) = fight.snapshot.as_mut() {
            changed |= self.backfill_snapshot(Arc::make_mut(snap_arc), game_entity, seats);
        }
        if changed {
            fight.lookahead_revision = fight.lookahead_revision.saturating_add(1);
        }
        changed
    }

    fn backfill_snapshot(
        &self,
        snapshot: &mut CombatSnapshot,
        game_entity: Option<u32>,
        seats: &BTreeMap<u8, u32>,
    ) -> bool {
        let mut changed = false;
        changed |= self.backfill_side(&mut snapshot.friendly, game_entity, seats);
        changed |= self.backfill_side(&mut snapshot.opposing, game_entity, seats);
        for ent in &mut snapshot.unassigned_effects {
            if ent.card_id.is_none()
                && let Some(revealed) = self.reveals.get(&ent.entity_id)
                && revealed.card_id.is_some()
            {
                let preserve = ent.zone.clone();
                if Self::merge_static_reveal(ent, revealed, preserve.as_deref()) {
                    changed = true;
                }
            }
        }
        changed
    }

    fn backfill_side(
        &self,
        side: &mut SideSnapshot,
        game_entity: Option<u32>,
        seats: &BTreeMap<u8, u32>,
    ) -> bool {
        let mut changed = false;

        // 1. Lock and Load (BG22_HERO_000p_Alt): resolve missing or hidden stored tavern minion.
        let lock_indices: Vec<usize> = side
            .hero_powers
            .iter()
            .enumerate()
            .filter_map(|(idx, power)| {
                (power.card_id.as_deref() == Some("BG22_HERO_000p_Alt")).then_some(idx)
            })
            .collect();
        for idx in lock_indices {
            let power_id = side.hero_powers[idx].entity_id;
            let target_id = side.hero_powers[idx].script_entity(1);
            let missing_target = target_id.is_none_or(|id| {
                side.entity_by_id(id)
                    .is_none_or(|entity| entity.card_id.is_none())
            });
            if !missing_target {
                continue;
            }
            let revealed = target_id
                .and_then(|id| {
                    self.reveals
                        .get(&id)
                        .or_else(|| self.copied_reveals.get(&id))
                })
                .or_else(|| {
                    self.creator_reveals.get(&power_id).and_then(|list| {
                        list.iter()
                            .find(|entity| entity.card_type.as_deref() == Some("MINION"))
                            .or_else(|| list.first())
                    })
                });
            if let Some(revealed) = revealed
                && revealed.card_id.is_some()
            {
                let resolved_id = target_id.unwrap_or(revealed.entity_id);
                if target_id.is_none() {
                    side.hero_powers[idx]
                        .tags
                        .insert("TAG_SCRIPT_DATA_ENT_1".into(), resolved_id.to_string());
                    changed = true;
                }
                let mut backfilled = revealed.clone();
                backfilled.entity_id = resolved_id;
                backfilled.zone = Some("SETASIDE".into());
                backfilled.tags.insert("ZONE".into(), "SETASIDE".into());
                if let Some(existing) = side
                    .other
                    .iter_mut()
                    .find(|entity| entity.entity_id == resolved_id)
                {
                    if Self::merge_static_reveal(existing, &backfilled, Some("SETASIDE")) {
                        changed = true;
                    }
                } else {
                    side.other.push(backfilled);
                    changed = true;
                }
            }
        }

        // 2. Hidden or stat-updated hand minions revealed via SHOW_ENTITY or COPIED_FROM_ENTITY_ID during combat.
        for hand_ent in &mut side.hand {
            if let Some(revealed) = self
                .reveals
                .get(&hand_ent.entity_id)
                .or_else(|| self.copied_reveals.get(&hand_ent.entity_id))
                && revealed.card_id.is_some()
                && Self::merge_static_reveal(hand_ent, revealed, Some("HAND"))
            {
                changed = true;
            }
        }

        // 3. Hidden secrets and general cardless pre-combat entities.
        for ent in side
            .other
            .iter_mut()
            .chain(side.hero_powers.iter_mut())
            .chain(side.trinkets.iter_mut())
            .chain(side.quests.iter_mut())
            .chain(side.minions.iter_mut())
        {
            if ent.card_id.is_some() {
                continue;
            }
            if let Some(revealed) = self.reveals.get(&ent.entity_id)
                && revealed.card_id.is_some()
            {
                let preserve = ent.zone.clone();
                if Self::merge_static_reveal(ent, revealed, preserve.as_deref()) {
                    changed = true;
                }
            }
        }

        // 4. General referenced script targets missing from the side snapshot.
        let mut referenced = BTreeSet::new();
        for ent in side.captured_entities() {
            for idx in [1, 2] {
                if let Some(ref_id) = ent.script_entity(idx) {
                    referenced.insert(ref_id);
                }
            }
            for ench in &ent.enchantments {
                for idx in [1, 2] {
                    if let Some(ref_id) = ench.script_entity(idx) {
                        referenced.insert(ref_id);
                    }
                }
            }
        }
        for ref_id in referenced {
            if Some(ref_id) == game_entity
                || seats.values().any(|&player_id| player_id == ref_id)
                || side
                    .entity_by_id(ref_id)
                    .is_some_and(|entity| entity.card_id.is_some())
            {
                continue;
            }
            if let Some(revealed) = self
                .reveals
                .get(&ref_id)
                .or_else(|| self.copied_reveals.get(&ref_id))
                && revealed.card_id.is_some()
                && revealed.card_type.as_deref() != Some("HERO")
            {
                let mut backfilled = revealed.clone();
                backfilled.entity_id = ref_id;
                if let Some(existing) = side
                    .other
                    .iter_mut()
                    .find(|entity| entity.entity_id == ref_id)
                {
                    let preserve = existing.zone.clone();
                    if Self::merge_static_reveal(existing, &backfilled, preserve.as_deref()) {
                        changed = true;
                    }
                } else {
                    backfilled.zone = Some("SETASIDE".into());
                    backfilled.tags.insert("ZONE".into(), "SETASIDE".into());
                    side.other.push(backfilled);
                    changed = true;
                }
            }
        }

        changed
    }

    fn merge_static_reveal(
        dest: &mut EntityState,
        revealed: &EntityState,
        preserve_zone: Option<&str>,
    ) -> bool {
        let mut changed = false;
        if revealed.card_id.is_some() && dest.card_id != revealed.card_id {
            dest.card_id = revealed.card_id.clone();
            changed = true;
        }
        if let Some(kind) = &revealed.card_type
            && dest.card_type.as_ref() != Some(kind)
        {
            dest.card_type = Some(kind.clone());
            changed = true;
        }
        for (key, value) in &revealed.tags {
            if preserve_zone.is_some() && key == "ZONE" {
                continue;
            }
            if dest.tags.get(key) != Some(value) {
                dest.tags.insert(key.clone(), value.clone());
                changed = true;
            }
        }
        if let Some(zone) = preserve_zone {
            if dest.zone.as_deref() != Some(zone) {
                dest.zone = Some(zone.to_owned());
                changed = true;
            }
            if dest.tags.get("ZONE").map(String::as_str) != Some(zone) {
                dest.tags.insert("ZONE".into(), zone.to_owned());
                changed = true;
            }
        } else if dest.zone.is_none() && revealed.zone.is_some() {
            dest.zone = revealed.zone.clone();
            changed = true;
        }
        if dest.enchantments.is_empty() && !revealed.enchantments.is_empty() {
            dest.enchantments = revealed.enchantments.clone();
            changed = true;
        }
        changed
    }
}

struct HeroStrike {
    depth: u32,
    side: CombatSide,
    defender: u32,
    before: i32,
    confirmed: bool,
}

impl Tracker {
    /// Fights recorded for the current match, oldest first.
    pub fn fights(&self) -> &[Combat] {
        &self.fights
    }

    /// Duos combat waves recorded for the current match, including teammate-first and reserve waves.
    pub fn duos_fights(&self) -> &[DuosCombat] {
        &self.duos_fights
    }

    /// Duos combat waves for a specific round, oldest wave first.
    pub fn duos_fights_for_round(&self, round: u32) -> Vec<&DuosCombat> {
        self.duos_fights
            .iter()
            .filter(|wave| wave.round == round)
            .collect()
    }

    /// Full side snapshot for the local player's Duos teammate, if uniquely identified.
    pub fn teammate_snapshot(&self) -> Option<SideSnapshot> {
        self.local_seat()
            .and_then(|seat| self.teammate_info(seat))
            .map(|info| self.side_snapshot_only(info.seat, info.hero.map(|(id, _)| id)))
    }

    pub fn match_number(&self) -> u32 {
        self.match_number
    }

    pub fn mode(&self) -> &str {
        &self.mode
    }

    pub fn local_state_seq(&self) -> u64 {
        self.local_state_seq
    }

    pub fn live_friendly_state(&self) -> Option<LiveFriendlyState> {
        if self.mode.is_empty() || matches!(self.phase, Phase::Lobby | Phase::GameOver) {
            return None;
        }
        let local = self.local_seat()?;
        let hero_pair = self.hero_with_id(local);
        let hero_id = hero_pair.map(|(id, _)| id);
        let hero_entity = hero_pair.map(|(_, entity)| entity);
        let board = self.board(local);
        let fighter = self.fighter_for_seat(local, hero_entity, true);
        let mut side_snapshot = self.side_snapshot_only(local, hero_id);
        side_snapshot.logged_entities.clear();
        side_snapshot.logged_entities.shrink_to_fit();

        let mut ids: Vec<_> = self.entities.keys().copied().collect();
        ids.sort_unstable();
        let mut attached = self.collect_attached_enchantments(&ids);
        let mut anomalies: Vec<EntityState> = ids
            .iter()
            .copied()
            .filter(|id| {
                let entity = &self.entities[id];
                Self::entity_card_type(entity) == Some("BATTLEGROUND_ANOMALY")
                    && Self::entity_is_live(entity, &["PLAY", "SECRET"])
            })
            .map(|id| self.entity_state(id, &self.entities[&id]))
            .collect();
        let mut game = self
            .game_entity
            .and_then(|id| Some(self.entity_state(id, self.entities.get(&id)?)));
        game.iter_mut()
            .chain(anomalies.iter_mut())
            .for_each(|state| Self::attach_entity_enchantments(&mut attached, state));
        let damage_cap = self
            .game_entity
            .and_then(|id| self.entities.get(&id))
            .and_then(|entity| match entity.damage_cap_enabled? {
                true => entity.damage_cap.map(DamageCap::Capped),
                false => Some(DamageCap::Uncapped),
            });

        Some(LiveFriendlyState {
            seat: local,
            hero_card_id: hero_entity.and_then(|entity| entity.card.clone()),
            board,
            fighter,
            side_snapshot,
            anomalies,
            game,
            damage_cap,
        })
    }

    pub fn live_bg_counters(&self) -> LiveBgCounterState {
        let mut out = LiveBgCounterState::default();
        if self.mode.is_empty() || matches!(self.phase, Phase::Lobby | Phase::GameOver) {
            return out;
        }
        let Some(local) = self.local_seat() else {
            return out;
        };
        out.in_bg_match = true;
        out.choice_open = self.open_choice_id.is_some();
        let player_id = self.seats.get(&local).copied();
        let hero_pair = self.hero_with_id(local);
        let player = player_id.and_then(|id| self.entities.get(&id));
        let hero = hero_pair.map(|(_, entity)| entity);
        let game = self.game_entity.and_then(|id| self.entities.get(&id));

        let read_tag_i32 = |entity: &Entity, names: &[&str]| -> Option<i32> {
            for &name in names {
                if let Some(&v) = entity.scaling.get(name) {
                    return Some(v);
                }
                if let Some(raw) = entity.tags.get(name)
                    && let Ok(v) = raw.parse::<i32>()
                {
                    return Some(v);
                }
            }
            None
        };

        let player_or_transfer_i32 = |names: &[&str]| -> Option<i32> {
            player
                .and_then(|p| read_tag_i32(p, names))
                .or_else(|| {
                    player_id.and_then(|pid| {
                        self.active_attached_entities(local, pid, "Bacon_TagTransferPlayerE")
                            .find_map(|e| read_tag_i32(e, names))
                    })
                })
                .or_else(|| hero.and_then(|h| read_tag_i32(h, names)))
        };

        let active_local_entities_by_card = |card_id: &str| -> Vec<&Entity> {
            let mut matching: Vec<&Entity> = self
                .entities
                .values()
                .filter(|e| {
                    e.card.as_deref() == Some(card_id)
                        && !e.hidden
                        && e.seat.is_none_or(|owner| owner == local)
                        && (e.seat == Some(local)
                            || player_id.is_some_and(|pid| e.attached == Some(pid)))
                        && (e.in_play == Some(true) || e.set_aside)
                })
                .collect();
            if matching.iter().any(|e| e.in_play == Some(true)) {
                matching.retain(|e| e.in_play == Some(true));
            }
            matching
        };

        let latest_num_pair = |card_id: &str| -> (i32, i32) {
            let list = active_local_entities_by_card(card_id);
            let Some(last) = list.into_iter().last() else {
                return (0, 0);
            };
            (
                read_tag_i32(last, &["TAG_SCRIPT_DATA_NUM_1"]).unwrap_or(0),
                read_tag_i32(last, &["TAG_SCRIPT_DATA_NUM_2"]).unwrap_or(0),
            )
        };

        let bg_gem_atk = player_or_transfer_i32(&["BACON_BLOODGEMBUFFATKVALUE", "1844"])
            .or_else(|| {
                let (a, _) = latest_num_pair("BG26_159pe");
                (a > 0).then_some(a)
            })
            .unwrap_or(0);
        let bg_gem_hp = player_or_transfer_i32(&["BACON_BLOODGEMBUFFHEALTHVALUE", "2827"])
            .or_else(|| {
                let (_, h) = latest_num_pair("BG26_159pe");
                (h > 0).then_some(h)
            })
            .unwrap_or(0);
        out.blood_gem_bonus = (bg_gem_atk, bg_gem_hp);

        out.blood_gem_barrage = latest_num_pair("BG34_689e2");
        out.tavern_spells_buff = (
            player_or_transfer_i32(&["TAVERN_SPELL_ATTACK_INCREASE", "3989"]).unwrap_or(0),
            player_or_transfer_i32(&["TAVERN_SPELL_HEALTH_INCREASE", "3990"]).unwrap_or(0),
        );

        let (mut elem_atk, mut elem_hp) = (0_i32, 0_i32);
        for e in active_local_entities_by_card("BG_ShopBuff_Elemental") {
            elem_atk += read_tag_i32(e, &["TAG_SCRIPT_DATA_NUM_1"]).unwrap_or(0);
            elem_hp += read_tag_i32(e, &["TAG_SCRIPT_DATA_NUM_2"]).unwrap_or(0);
        }
        for e in active_local_entities_by_card("BG30_MagicItem_544pe") {
            let v = read_tag_i32(e, &["TAG_SCRIPT_DATA_NUM_1"]).unwrap_or(0);
            elem_atk += v;
            elem_hp += v;
        }
        out.elemental_tavern_buff = (elem_atk, elem_hp);

        out.elemental_extra_stats = (
            player_or_transfer_i32(&["BACON_ELEMENTAL_BUFFATKVALUE", "4002"]).unwrap_or(0),
            player_or_transfer_i32(&["BACON_ELEMENTAL_BUFFHEALTHVALUE", "4001"]).unwrap_or(0),
        );
        out.random_tavern_minion_buff = latest_num_pair("BG34_854pe");
        out.undead_buff = latest_num_pair("BG25_011pe");
        out.beetle_bonus = latest_num_pair("BG31_808pe");
        out.automaton_summons = latest_num_pair("BG_TTN_401pe").0;
        out.eternal_knight_deaths = latest_num_pair("BG25_008pe").0;

        out.deity_stats = (
            player
                .and_then(|p| read_tag_i32(p, &["BACON_OLD_GOD_ATTACK", "4914"]))
                .unwrap_or(0),
            player
                .and_then(|p| read_tag_i32(p, &["BACON_OLD_GOD_HEALTH", "4915"]))
                .unwrap_or(0),
        );
        out.deity_dbf_id = self
            .entities
            .values()
            .filter(|e| {
                e.card.as_deref() == Some("BG_OldGod")
                    && e.seat.is_none_or(|s| s == local)
                    && e.zone.as_deref() != Some("REMOVEDFROMGAME")
            })
            .find_map(|e| {
                read_tag_i32(e, &["BACON_EVOLUTION_CARD_ID", "2519"])
                    .and_then(|v| u32::try_from(v).ok())
                    .filter(|&v| v > 0)
            })
            .or_else(|| {
                game.and_then(|g| {
                    read_tag_i32(g, &["BACON_GLOBAL_OLD_GOD_DBID", "4902"])
                        .and_then(|v| u32::try_from(v).ok())
                        .filter(|&v| v > 0)
                })
            });

        out.gold_next_turn_sure =
            player_or_transfer_i32(&["BACON_PLAYER_EXTRA_GOLD_NEXT_TURN", "4286"]).unwrap_or(0);
        out.overconfidence_count = self
            .entities
            .values()
            .filter(|e| {
                e.card.as_deref() == Some("BG28_884e")
                    && e.seat == Some(local)
                    && e.in_play == Some(true)
                    && !e.hidden
            })
            .count() as u32;
        out.accordotron_gold = self.cached_accordotron_gold;

        let local_non_setaside_tag = |names: &[&str]| -> i32 {
            player
                .and_then(|p| (!p.set_aside).then(|| read_tag_i32(p, names)).flatten())
                .or_else(|| {
                    self.entities
                        .values()
                        .filter(|e| e.seat == Some(local) && !e.set_aside && !e.hidden)
                        .filter_map(|e| read_tag_i32(e, names))
                        .last()
                })
                .unwrap_or(0)
        };
        out.free_refreshes = local_non_setaside_tag(&["BACON_FREE_REFRESH_COUNT", "4536"]);
        out.demon_fodder_next_refresh =
            local_non_setaside_tag(&["BACON_FODDERS_IN_REFRESH", "4664"]);
        out.naga_spells_played =
            player_or_transfer_i32(&["3809", "NUM_SPELLS_PLAYED_THIS_GAME"]).unwrap_or(0);
        out.volumizer_buff = latest_num_pair("BG34_170e");
        out.whelp_buff = latest_num_pair("BG34_402pe");

        for entity in self.entities.values() {
            if entity.hidden {
                continue;
            }
            if entity.seat != Some(local) {
                if self.phase == Phase::Recruit
                    && entity.in_play == Some(true)
                    && let Some(card_id) = entity.card.as_deref()
                    && (entity.is_minion
                        || matches!(
                            Self::entity_card_type(entity),
                            Some("MINION" | "BATTLEGROUND_SPELL" | "SPELL")
                        ))
                {
                    out.shop_card_ids.push(card_id.to_owned());
                }
                continue;
            }
            if entity.in_play == Some(true)
                && let Some(card_id) = entity.card.as_deref()
            {
                let kind = Self::entity_card_type(entity);
                if kind == Some("HERO_POWER") {
                    out.local_hero_power_card_id = Some(card_id.to_owned());
                    continue;
                }
                let is_minion = entity.is_board_minion(local);
                let is_relevant_attachment = matches!(
                    kind,
                    Some("BATTLEGROUND_TRINKET" | "BATTLEGROUND_QUEST_REWARD")
                ) || (kind == Some("ENCHANTMENT")
                    && entity.attached.is_some_and(|host| {
                        self.entities
                            .get(&host)
                            .is_some_and(|h| h.is_board_minion(local))
                    }));
                if is_minion || is_relevant_attachment {
                    let live_race = entity
                        .tags
                        .get("CARDRACE")
                        .map(|r| r.to_string())
                        .or_else(|| entity.race.map(str::to_owned));
                    out.board_entities.push(BoardCounterEntity {
                        card_id: card_id.to_owned(),
                        is_minion,
                        live_race,
                    });
                }
            } else if entity.zone.as_deref() == Some("HAND")
                && Self::entity_card_type(entity) != Some("ENCHANTMENT")
                && let Some(card_id) = entity.card.as_deref()
            {
                out.hand_card_ids.push(card_id.to_owned());
            }
        }
        if let Some(choice_id) = self.open_choice_id {
            out.choice_card_ids = self
                .decision_tracker
                .open_choice_card_ids(choice_id, &self.entities);
        }

        out
    }

    fn compute_accordotron_gold(&self) -> u32 {
        let Some(local) = self.local_seat() else {
            return 0;
        };
        let mut total = 0_u32;
        for e in self.entities.values() {
            if e.in_play != Some(true) || e.seat != Some(local) || e.hidden {
                continue;
            }
            match e.card.as_deref() {
                Some("BG26_147") => total = total.saturating_add(1),
                Some("BG26_147_G") => total = total.saturating_add(2),
                Some("BG26_147e") => {
                    let host_in_play = e
                        .attached
                        .and_then(|hid| self.entities.get(&hid))
                        .is_some_and(|h| h.in_play == Some(true));
                    if host_in_play {
                        total = total.saturating_add(e.counter.unwrap_or(0));
                    }
                }
                _ => {}
            }
        }
        total
    }

    /// Stamps Hearthstone build and optional season tag (e.g. from `.build.info`).
    pub fn set_build_metadata(&mut self, hs_build: u32, season_tag: impl Into<String>) {
        if hs_build > 0 {
            self.hs_build = hs_build;
        }
        let tag = season_tag.into();
        if !tag.is_empty() {
            self.explicit_season_tag = Some(tag);
        }
    }

    /// Seeds `match_number` when attaching mid-file after `preceding_matches` earlier
    /// Battlegrounds matches in the same `Power.log`, preserving `(session, match_number)` keys.
    pub fn set_match_number(&mut self, match_number: u32) {
        self.match_number = match_number;
    }

    /// Releases heavy per-match entity and combat-history allocations once a match finishes.
    pub fn compact_completed_match(&mut self) {
        if self.phase != Phase::GameOver || self.match_open {
            return;
        }
        self.entities.clear();
        self.entities.shrink_to_fit();
        self.attached_children.clear();
        self.attached_children.shrink_to_fit();
        self.seats.clear();
        self.aliases.clear();
        self.aliases.shrink_to_fit();
        self.game_entity = None;
        self.initial_entity = None;
        self.fights.clear();
        self.fights.shrink_to_fit();
        self.duos_fights.clear();
        self.duos_fights.shrink_to_fit();
        self.triples.clear();
        self.triples.shrink_to_fit();
        self.upgrades.clear();
        self.upgrades.shrink_to_fit();
        self.actions.clear();
        self.actions.shrink_to_fit();
        self.combat_starts.clear();
        self.combat_starts.shrink_to_fit();
        self.immediate_triggers.clear();
        self.immediate_triggers.shrink_to_fit();
        self.combat_lookahead.clear();
        self.selections = Selections::default();
        self.decision_tracker.clear();
        self.open_choice_id = None;
        self.visual_turn = 0;
        self.recruit_leaderboard.clear();
        self.recruit_leaderboard.shrink_to_fit();
        self.pre_combat_leaderboard.clear();
        self.pre_combat_leaderboard.shrink_to_fit();
    }

    pub fn observation(&self) -> Option<MatchObservation> {
        if self.mode.is_empty() {
            return None;
        }
        let local_seat = self.local_seat();
        let friendly_minions = local_seat.map_or(0, |seat| {
            self.entities
                .values()
                .filter(|entity| entity.is_board_minion(seat))
                .count()
        });
        let opponent_triple = self.triples.last().is_some_and(|triple| {
            self.entities.get(&triple.entity_id).is_some_and(|entity| {
                entity.is_hero
                    && entity
                        .seat
                        .zip(local_seat)
                        .is_some_and(|(seat, local)| seat != local)
            })
        });
        Some(MatchObservation {
            match_number: self.match_number,
            round: self.round(),
            phase: self.phase,
            friendly_minions: friendly_minions.min(7) as u8,
            action_count: self.actions.len().min(u32::MAX as usize) as u32,
            opponent_seen: self
                .fights
                .last()
                .is_some_and(|fight| fight.observed_opponent_hero.is_some()),
            opponent_triple,
        })
    }

    pub fn ingest(&mut self, line: &[u8]) -> Change {
        let Some((clock, event)) = log::parse(line) else {
            return Change::None;
        };
        match event {
            Event::Create => {
                self.entities.clear();
                self.entities.shrink_to_fit();
                self.attached_children.clear();
                self.attached_children.shrink_to_fit();
                self.seats.clear();
                self.aliases.clear();
                self.aliases.shrink_to_fit();
                self.game_entity = None;
                self.initial_entity = None;
                self.observed_local_seat = None;
                self.awaiting_type = true;
                self.mode.clear();
                self.phase = Phase::Lobby;
                self.visual_phase = None;
                self.visual_turn = 0;
                self.recruit_leaderboard.clear();
                self.recruit_leaderboard.shrink_to_fit();
                self.pre_combat_leaderboard.clear();
                self.pre_combat_leaderboard.shrink_to_fit();
                self.turn = 0;
                self.recruit_timer = None;
                self.phase_clock_ms = None;
                self.selections = Selections::default();
                self.block_depth = 0;
                self.combat_base_depth = None;
                self.immediate_triggers.clear();
                self.immediate_triggers.shrink_to_fit();
                self.combat_heroes = None;
                self.hero_strike = None;
                self.combat_starts.clear();
                self.combat_starts.shrink_to_fit();
                self.awaiting_combat_start = None;
                self.combat_hero_attacked = false;
                self.combat_lookahead.clear();
                self.tier7_active = false;
                self.local_state_seq = 0;
                self.cached_accordotron_gold = 0;
                self.open_choice_id = None;
                self.prev_game_seed = self.game_seed.take();
            }
            Event::GameEntity(id) => {
                self.game_entity = Some(id);
                self.initial_entity = Some(id);
            }
            Event::Player { id, seat } => {
                self.seats.insert(seat, id);
                self.initial_entity = Some(id);
            }
            Event::GameType(mode) => {
                if !mode.starts_with("GT_BATTLEGROUNDS") {
                    self.match_open = false;
                    self.awaiting_type = false;
                    return Change::None;
                }
                self.mode = mode.into();
                if self.awaiting_type {
                    self.awaiting_type = false;
                    let same_seed =
                        self.game_seed.is_some() && self.game_seed == self.prev_game_seed;
                    let resume = (self.match_open && self.turn > 0) || same_seed;
                    self.match_open = true;
                    if !resume {
                        self.fresh_history = self.turn == 0;
                        self.match_number += 1;
                        self.fights.clear();
                        self.fights.shrink_to_fit();
                        self.duos_fights.clear();
                        self.duos_fights.shrink_to_fit();
                        self.triples.clear();
                        self.triples.shrink_to_fit();
                        self.upgrades.clear();
                        self.upgrades.shrink_to_fit();
                        self.actions.clear();
                        self.actions.shrink_to_fit();
                        self.decision_tracker.clear();
                        self.combat_lookahead.clear();
                        self.active_tribes.clear();
                        self.tier7_active = false;
                        self.local_state_seq = 0;
                        self.cached_accordotron_gold = 0;
                        self.open_choice_id = None;
                    }
                    return Change::Match;
                }
            }
            Event::BuildVersion(build) => {
                if build > 0 {
                    self.hs_build = build;
                }
            }
            Event::PlayerName { seat, name } => {
                self.observed_local_seat.get_or_insert(seat);
                if !name.is_empty()
                    && let Some(&entity) = self.seats.get(&seat)
                {
                    self.aliases.insert(name.to_owned(), Some(entity));
                }
            }
            Event::Entity {
                entity,
                card,
                created,
                replace,
            } => {
                let backfilled = self.finalize_pending_combat_reveal();
                if let Some(id) = self.resolve(entity) {
                    let entry = self.entities.entry(id).or_default();
                    if created && !card.is_empty() {
                        // Full creations omit tags that have their default value.
                        entry.attack.get_or_insert(0);
                    }
                    if replace || !card.is_empty() {
                        entry.card = (!card.is_empty()).then(|| card.to_owned());
                    }
                    entry.hidden = false;
                    self.initial_entity = Some(id);
                    if !self.mode.is_empty() && is_tier7_anomaly(card) {
                        self.tier7_active = true;
                    }
                    if self.phase == Phase::Combat
                        && !card.is_empty()
                        && !self.combat_lookahead.reveals.contains_key(&id)
                    {
                        self.combat_lookahead.pending_reveal = Some(id);
                    }
                    let seat = entry.seat;
                    if !self.mode.is_empty()
                        && matches!(self.phase, Phase::Recruit | Phase::HeroSelect)
                        && (seat.is_none() || seat == self.observed_local_seat)
                    {
                        self.local_state_seq = self.local_state_seq.wrapping_add(1);
                    }
                }
                if backfilled && !self.mode.is_empty() {
                    return Change::Combat;
                }
            }
            Event::Hide { entity, zone } => {
                let hidden_id = self.resolve(entity);
                if let Some(id) = hidden_id {
                    self.combat_lookahead.evict(id);
                }
                let backfilled = self.finalize_pending_combat_reveal();
                self.initial_entity = None;
                if let Some(id) = hidden_id {
                    let seat = {
                        let entry = self.entities.entry(id).or_default();
                        entry.in_play = Some(zone == "PLAY");
                        entry.set_aside = zone == "SETASIDE";
                        entry.hidden = true;
                        entry.zone = Some(intern_zone(zone));
                        entry.tags.insert("ZONE".into(), zone.into());
                        entry.seat
                    };
                    if !self.mode.is_empty()
                        && matches!(self.phase, Phase::Recruit | Phase::HeroSelect)
                        && (seat.is_none() || seat == self.observed_local_seat)
                    {
                        self.local_state_seq = self.local_state_seq.wrapping_add(1);
                    }
                }
                if backfilled && !self.mode.is_empty() {
                    return Change::Combat;
                }
            }
            Event::Tag { entity, tag, value } => {
                let changed = entity.is_some();
                let named = matches!(entity, Some(Reference::Name(_)));
                let id = match entity {
                    Some(entity) => {
                        self.initial_entity = None;
                        self.resolve(entity)
                    }
                    None => self.initial_entity,
                };
                let id = if named && tag == "BACON_CURRENT_COMBAT_PLAYER_ID" {
                    self.duos_player(id)
                } else {
                    id
                };
                let pending_inactive =
                    self.combat_lookahead.pending_reveal.is_some_and(|pending| {
                        self.entities.get(&pending).is_some_and(|entity| {
                            matches!(
                                entity.zone.as_deref(),
                                Some("GRAVEYARD" | "REMOVEDFROMGAME")
                            )
                        })
                    });
                let backfilled = if changed
                    && (id != self.combat_lookahead.pending_reveal || pending_inactive)
                {
                    self.finalize_pending_combat_reveal()
                } else {
                    false
                };
                if let Some(id) = id {
                    let change = self.tag(id, tag, value, changed, clock);
                    if change != Change::None {
                        return change;
                    }
                }
                if backfilled && !self.mode.is_empty() {
                    return Change::Combat;
                }
            }
            Event::BlockStart {
                kind,
                source,
                target,
                trigger_keyword,
            } => {
                let backfilled = self.finalize_pending_combat_reveal();
                self.initial_entity = None;
                let outer = self.block_depth <= self.combat_base_depth.unwrap_or(0);
                self.block_depth = self.block_depth.saturating_add(1);
                let source = source.and_then(|source| self.resolve(source));
                let target = target.and_then(|target| self.resolve(target));
                if self.awaiting_combat_start == Some(self.block_depth - 1)
                    && !self.is_system_source(source)
                {
                    self.awaiting_combat_start = None;
                    self.capture_start(clock);
                }
                if self.phase == Phase::Combat {
                    if kind == "ATTACK" {
                        if source
                            .and_then(|id| self.entities.get(&id))
                            .is_some_and(|entity| entity.is_minion)
                        {
                            self.combat_lookahead.anim_minion_attacks =
                                self.combat_lookahead.anim_minion_attacks.saturating_add(1);
                        }
                        self.combat_lookahead.active_summons.clear();
                        let change = self.record_combat_attack(clock, source, target, outer);
                        self.remember_attacker(source);
                        if let Some(change) = change {
                            return change;
                        }
                    } else if kind == "TRIGGER" {
                        if !self.combat_lookahead.seen_main_start {
                            if !self.is_system_source(source)
                                && source
                                    .and_then(|id| self.entities.get(&id))
                                    .is_some_and(|e| {
                                        e.is_minion
                                            || matches!(
                                                Self::entity_card_type(e),
                                                Some(
                                                    "HERO_POWER"
                                                        | "BATTLEGROUND_TRINKET"
                                                        | "BATTLEGROUND_QUEST_REWARD"
                                                )
                                            )
                                    })
                            {
                                self.combat_lookahead.anim_soc_triggers =
                                    self.combat_lookahead.anim_soc_triggers.saturating_add(1);
                            }
                        } else if trigger_keyword == Some("DEATHRATTLE") {
                            self.combat_lookahead.anim_deathrattle_triggers = self
                                .combat_lookahead
                                .anim_deathrattle_triggers
                                .saturating_add(1);
                        } else if let Some(entity) = source.and_then(|id| self.entities.get(&id)) {
                            if entity.zone.as_deref() == Some("SECRET")
                                && entity.card.as_deref() != Some("BG_OldGod")
                            {
                                self.combat_lookahead.anim_secret_triggers =
                                    self.combat_lookahead.anim_secret_triggers.saturating_add(1);
                            } else if entity.is_minion
                                && entity.zone.as_deref() == Some("GRAVEYARD")
                            {
                                self.combat_lookahead.anim_deathrattle_triggers = self
                                    .combat_lookahead
                                    .anim_deathrattle_triggers
                                    .saturating_add(1);
                            } else if entity.is_minion && entity.zone.as_deref() == Some("PLAY") {
                                self.combat_lookahead.anim_minion_triggers =
                                    self.combat_lookahead.anim_minion_triggers.saturating_add(1);
                            }
                        }
                        if let Some(id) = source
                            && let Some(entity) = self.entities.get(&id)
                            && let Some(trigger_kind) =
                                immediate_trigger_kind(entity, trigger_keyword)
                        {
                            self.immediate_triggers.push(ImmediateAttackTrigger {
                                depth: self.block_depth,
                                seat: entity.seat,
                                source_id: id,
                                kind: trigger_kind,
                            });
                        }
                    }
                }
                if backfilled && !self.mode.is_empty() {
                    return Change::Combat;
                }
            }
            Event::BlockEnd => {
                let mut resolved = self.finalize_pending_combat_reveal();
                self.initial_entity = None;
                self.immediate_triggers
                    .retain(|trigger| trigger.depth < self.block_depth);
                if self
                    .hero_strike
                    .as_ref()
                    .is_some_and(|strike| strike.depth == self.block_depth)
                    && self.finish_hero_strike()
                {
                    resolved = true;
                }
                self.block_depth = self.block_depth.saturating_sub(1);
                if self.phase == Phase::Combat {
                    self.combat_lookahead
                        .active_summons
                        .retain(|&(_, depth)| depth > 0 && depth <= self.block_depth);
                    if let Some(base) = &mut self.combat_base_depth {
                        *base = (*base).min(self.block_depth);
                    }
                    if let Some(awaiting) = &mut self.awaiting_combat_start {
                        *awaiting = (*awaiting).min(self.block_depth);
                    }
                }
                if resolved && !self.mode.is_empty() {
                    return Change::Combat;
                }
            }
            Event::VisualTurn(turn) => {
                if turn > 0 {
                    let prev_visual_turn = self.visual_turn;
                    self.visual_turn = turn;
                    let next = if turn % 2 == 0 {
                        Phase::Combat
                    } else {
                        Phase::Recruit
                    };
                    let phase_changed = self.visual_phase != Some(next);
                    self.visual_phase = Some(next);
                    let caught_up_turn = prev_visual_turn < self.turn && turn >= self.turn;
                    if (phase_changed || caught_up_turn) && !self.mode.is_empty() {
                        return Change::Phase;
                    }
                }
            }
            Event::VisualStep("BEGIN_MULLIGAN") => {
                if self.visual_phase != Some(Phase::HeroSelect) {
                    self.visual_phase = Some(Phase::HeroSelect);
                    if !self.mode.is_empty() {
                        return Change::Phase;
                    }
                }
            }
            Event::VisualStep(_) => {}
            Event::VisualComplete => {
                if self.visual_phase != Some(Phase::GameOver) {
                    self.visual_phase = Some(Phase::GameOver);
                    if !self.mode.is_empty() {
                        return Change::Phase;
                    }
                }
            }
            Event::Other => {
                self.initial_entity = None;
                if self.finalize_pending_combat_reveal() && !self.mode.is_empty() {
                    return Change::Combat;
                }
            }
            Event::Options(message) if self.match_open && !self.mode.is_empty() => {
                self.selections.options(message);
            }
            Event::SubmitOption(message) if self.match_open && !self.mode.is_empty() => {
                if let Some(action) =
                    self.selections
                        .action(clock, self.round(), self.local_seat(), message)
                {
                    self.decision_tracker.on_action(&action);
                    self.actions.push(action);
                    return Change::Action;
                }
            }
            Event::SubmitChoice(message) if self.match_open && !self.mode.is_empty() => {
                let turn = u8::try_from(self.round().max(1)).unwrap_or(u8::MAX);
                self.decision_tracker
                    .on_choice_selection(message, turn, &self.entities);
                if message
                    .strip_prefix("id=")
                    .and_then(|rest| rest.split_ascii_whitespace().next()?.parse::<u32>().ok())
                    .is_some()
                    && self.open_choice_id.take().is_some()
                {
                    self.local_state_seq = self.local_state_seq.wrapping_add(1);
                }
                if let Some(action) = self.selections.choice(clock, self.round(), message) {
                    self.actions.push(action);
                    return Change::Action;
                }
            }
            Event::EntityChoices(message) if self.match_open && !self.mode.is_empty() => {
                let turn = u8::try_from(self.round().max(1)).unwrap_or(u8::MAX);
                self.decision_tracker.on_entity_choices(message, turn);
                if let Some(rest) = message.strip_prefix("id=")
                    && let Ok(choice_id) = rest
                        .split_ascii_whitespace()
                        .next()
                        .unwrap_or("")
                        .parse::<u32>()
                    && !self.is_nonlocal_choice_header(rest)
                {
                    let next = Some(choice_id);
                    if self.open_choice_id != next {
                        self.open_choice_id = next;
                        self.local_state_seq = self.local_state_seq.wrapping_add(1);
                    }
                } else if message.starts_with("Entities[") && self.open_choice_id.is_some() {
                    self.local_state_seq = self.local_state_seq.wrapping_add(1);
                }
            }
            Event::ChosenEntities(message) if self.match_open && !self.mode.is_empty() => {
                let turn = u8::try_from(self.round().max(1)).unwrap_or(u8::MAX);
                self.decision_tracker
                    .on_choice_selection(message, turn, &self.entities);
                if let Some(choice_id) = message
                    .strip_prefix("id=")
                    .and_then(|rest| rest.split_ascii_whitespace().next()?.parse::<u32>().ok())
                    && self.open_choice_id == Some(choice_id)
                {
                    self.open_choice_id = None;
                    self.local_state_seq = self.local_state_seq.wrapping_add(1);
                }
            }
            Event::Options(_)
            | Event::SubmitOption(_)
            | Event::SubmitChoice(_)
            | Event::EntityChoices(_)
            | Event::ChosenEntities(_) => {}
        }
        Change::None
    }

    pub fn snapshot(&self) -> Option<Snapshot> {
        if self.mode.is_empty() {
            return None;
        }
        let local = self.local_seat();
        let local_hero = local.and_then(|seat| self.hero_for(seat));
        let use_pre_combat_leaderboard = !self.pre_combat_leaderboard.is_empty()
            && (self.phase == Phase::Combat
                || self.visual_phase == Some(Phase::Combat)
                || (self.visual_turn > 0
                    && self.visual_turn < self.turn
                    && matches!(self.phase, Phase::Recruit | Phase::GameOver)
                    && self.visual_phase != Some(Phase::GameOver)));
        let use_recruit_leaderboard = !use_pre_combat_leaderboard
            && self.phase == Phase::Recruit
            && !self.recruit_leaderboard.is_empty()
            && self.recruit_leaderboard.iter().any(|(id, &frozen)| {
                self.entities.get(id).and_then(|e| e.leaderboard_place) != Some(frozen)
            });
        let visual_places = if use_pre_combat_leaderboard {
            Some(&self.pre_combat_leaderboard)
        } else if use_recruit_leaderboard {
            Some(&self.recruit_leaderboard)
        } else {
            None
        };
        let mut lobby_heroes: Vec<_> = self
            .entities
            .iter()
            .filter_map(|(&id, entity)| {
                let place = entity.leaderboard_place?;
                let discarded_clone = entity.discover_option
                    || (entity.tags.contains_key("COPIED_FROM_ENTITY_ID")
                        && matches!(
                            entity.zone.as_deref(),
                            Some("GRAVEYARD" | "REMOVEDFROMGAME")
                        ));
                if !entity.is_hero
                    || place == 0
                    || entity.combat_proxy_round.is_some()
                    || discarded_clone
                {
                    return None;
                }
                let hero_seat = entity
                    .player_id
                    .or_else(|| local.filter(|&ls| entity.seat == Some(ls)));
                Some(Hero {
                    entity_id: id,
                    seat: hero_seat,
                    card_id: entity.card.clone(),
                    tavern_tier: entity.tier,
                    leaderboard_place: place,
                    visual_leaderboard_place: visual_places.and_then(|m| m.get(&id).copied()),
                    triples: entity.triples,
                    health: entity.remaining_health(),
                    last_seen_round: self
                        .fights
                        .iter()
                        .rev()
                        .find(|fight| {
                            let fight_seat = fight
                                .observed_opponent_seat
                                .or(fight.expected_opponent_seat);
                            (hero_seat.is_some() && hero_seat == fight_seat)
                                || (entity.card.is_some()
                                    && entity.card == fight.observed_opponent_hero)
                        })
                        .map(|fight| fight.round),
                })
            })
            .collect();
        lobby_heroes.sort_unstable_by_key(|hero| (hero.leaderboard_place, hero.entity_id));
        Some(Snapshot {
            match_number: self.match_number,
            mode: self.mode.clone(),
            phase: self.phase,
            round: self.round(),
            local_seat: local,
            local_hero: local_hero.and_then(|hero| hero.card.clone()),
            teammate: local.and_then(|seat| self.teammate(seat)),
            observed_placement: if self.phase == Phase::GameOver {
                self.local_placement(local, local_hero)
            } else {
                None
            },
            next_opponent_seat: self.expected_opponent(),
            reported_timeout_seconds: self.local_player().and_then(|player| player.timeout),
            recruit_timer: self.recruit_timer,
            phase_clock_ms: self.phase_clock_ms,
            friendly: local.map_or_else(Vec::new, |seat| self.board(seat)),
            lobby_heroes,
            fights: self.fights.clone(),
            triples: self.triples.clone(),
            upgrades: self.upgrades.clone(),
            actions: self.actions.clone(),
            scaling: self
                .local_scaling(local, local_hero)
                .into_iter()
                .map(|(key, value)| (key.to_owned(), value))
                .collect(),
            hs_build: self.hs_build,
            season_tag: decisions::infer_season_tag(
                self.explicit_season_tag.as_deref(),
                self.hs_build,
                &self.decision_tracker.snapshot_decisions(),
                &self.decision_tracker.modifiers,
            ),
            active_mechanic: decisions::infer_active_mechanic(
                &self.decision_tracker.snapshot_decisions(),
                &self.decision_tracker.modifiers,
            ),
            decisions: self.decision_tracker.snapshot_decisions(),
            modifiers: self.decision_tracker.modifiers.clone(),
            active_tribes: self
                .active_tribes
                .iter()
                .map(|&tribe| tribe.to_owned())
                .collect(),
            tier7_active: self.tier7_active
                || self.entities.values().any(|entity| {
                    entity.card.as_deref().is_some_and(is_tier7_anomaly)
                        || (entity.is_minion && entity.tier.is_some_and(|tier| tier >= 7))
                        || entity
                            .tags
                            .get("BACON_MAX_PLAYER_TECH_LEVEL")
                            .and_then(|value| value.parse::<u8>().ok())
                            .is_some_and(|tier| tier >= 7)
                }),
            visual_phase: self.visual_phase,
            game_seed: self.game_seed,
        })
    }

    /// Local change: Duos names the opponent's side after whoever fights there, which the log does
    /// not introduce. There is only one player besides the local one.
    fn duos_player(&self, named: Option<u32>) -> Option<u32> {
        let is_player = |id: &u32| self.seats.values().any(|player| player == id);
        if !self.mode.contains("DUO") || named.as_ref().is_some_and(is_player) {
            return named;
        }
        let local = self.local_seat()?;
        let mut others = self.seats.iter().filter(|&(&seat, _)| seat != local);
        let (_, &other) = others.next()?;
        others.next().is_none().then_some(other)
    }

    fn resolve(&mut self, entity: Reference<'_>) -> Option<u32> {
        match entity {
            Reference::Game => self.game_entity,
            Reference::Id(id) => Some(id),
            Reference::Name(name) => self.aliases.get(name).copied().flatten(),
            Reference::Description(description) => {
                let entity = self.entities.entry(description.id).or_default();
                if entity.card.is_none() && !description.card.is_empty() && !entity.hidden {
                    entity.card = Some(description.card.to_owned());
                }
                entity.seat.get_or_insert(description.player);
                entity.in_play.get_or_insert(description.zone == "PLAY");
                entity.position.get_or_insert(description.position);
                if !description.name.is_empty() && description.name != "UNKNOWN ENTITY" {
                    if let Some(existing) = self.aliases.get_mut(description.name) {
                        if *existing != Some(description.id) {
                            *existing = None;
                        }
                    } else {
                        self.aliases
                            .insert(description.name.to_owned(), Some(description.id));
                    }
                }
                Some(description.id)
            }
        }
    }

    fn tag(&mut self, id: u32, tag: &str, value: &str, changed: bool, clock: &str) -> Change {
        {
            let tags = &mut self.entities.entry(id).or_default().tags;
            match tags.get_mut(tag) {
                Some(current) if **current == *value => {}
                Some(current) => *current = value.into(),
                None => {
                    tags.insert(tag.into(), value.into());
                }
            }
        }
        if Some(id) == self.game_entity {
            if tag == "GAME_SEED"
                && let Ok(seed) = value.parse::<i64>()
                && seed != 0
            {
                self.game_seed = Some(seed);
            }
            if tag == "PROPOSED_DEFENDER"
                && let Some(strike) = &mut self.hero_strike
                && strike.depth == self.block_depth
                && value.parse() == Ok(strike.defender)
            {
                strike.confirmed = true;
            }
            let prev_round = self.round();
            let next = match (tag, value) {
                ("TURN", value) => {
                    if let Ok(turn) = value.parse() {
                        if turn == self.turn {
                            return Change::None;
                        }
                        self.turn = turn;
                        if turn > 0 {
                            Some(if turn % 2 == 0 {
                                Phase::Combat
                            } else {
                                Phase::Recruit
                            })
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                }
                ("STEP", "BEGIN_MULLIGAN") => Some(Phase::HeroSelect),
                ("STEP", "MAIN_START") if changed && self.phase == Phase::Combat => {
                    // Start of Combat triggers follow this step (some fights never log
                    // MAIN_ACTION), after the system triggers that may still build the boards.
                    // Nesting can drift over a long log, so compare with this step's depth.
                    self.awaiting_combat_start = Some(self.block_depth);
                    self.combat_base_depth = Some(self.block_depth);
                    self.combat_lookahead.seen_main_start = true;
                    None
                }
                ("STEP", "MAIN_ACTION") if changed && self.phase == Phase::Recruit => {
                    // Hearthstone locks the visual left-edge leaderboard order when Recruit
                    // becomes interactive (after start-of-turn triggers settle) and does NOT
                    // re-sort tiles mid-shop when heroes gain armor or take self-damage.
                    if self.recruit_leaderboard.is_empty() {
                        self.recruit_leaderboard = self.snapshot_current_leaderboard();
                    }
                    if self.phase_clock_ms.is_none() {
                        self.phase_clock_ms = clock_ms(clock);
                        self.recruit_timer = self
                            .phase_clock_ms
                            .zip(self.local_player().and_then(|player| player.timeout))
                            .map(|(started_ms, seconds)| RecruitTimer {
                                started_ms,
                                seconds,
                            });
                        return Change::Phase;
                    }
                    None
                }
                ("STEP", "MAIN_END") if self.phase == Phase::Recruit => {
                    self.recruit_timer = None;
                    self.phase_clock_ms = None;
                    None
                }
                ("STATE", "COMPLETE") => {
                    self.match_open = false;
                    Some(Phase::GameOver)
                }
                _ => None,
            };
            if let Some(next) = next {
                if self.phase == Phase::Combat {
                    self.finish_combat(prev_round);
                    self.combat_lookahead.clear();
                }
                self.decision_tracker.on_phase_change(next);
                if self.open_choice_id.take().is_some() {
                    self.local_state_seq = self.local_state_seq.wrapping_add(1);
                }
                if next == Phase::Combat
                    && self.phase != Phase::Combat
                    && (self.visual_turn == 0
                        || self.visual_turn >= self.turn.saturating_sub(1)
                        || self.pre_combat_leaderboard.is_empty())
                {
                    self.pre_combat_leaderboard = if !self.recruit_leaderboard.is_empty() {
                        self.recruit_leaderboard.clone()
                    } else {
                        self.snapshot_current_leaderboard()
                    };
                }
                self.phase = next;
                if next == Phase::Recruit {
                    self.recruit_leaderboard.clear();
                    self.cached_accordotron_gold = self.compute_accordotron_gold();
                }
                self.recruit_timer = None;
                self.combat_heroes = None;
                self.combat_starts.clear();
                self.awaiting_combat_start = None;
                self.combat_base_depth = None;
                self.combat_hero_attacked = false;
                self.immediate_triggers.clear();
                self.hero_strike = None;
                self.phase_clock_ms = (changed && next == Phase::HeroSelect)
                    .then(|| clock_ms(clock))
                    .flatten();
                return if self.mode.is_empty() {
                    Change::None
                } else {
                    Change::Phase
                };
            }
        }

        let round = self.round();
        let local_seat_now = self.local_seat();
        let entity = self.entities.entry(id).or_default();
        match tag {
            "TIMEOUT" => entity.timeout = value.parse::<u16>().ok().filter(|&seconds| seconds > 0),
            "CONTROLLER" => entity.seat = value.parse().ok(),
            "PLAYER_ID" => {
                entity.player_id = value.parse::<u8>().ok().filter(|&pid| pid != 0);
            }
            "ZONE" => {
                entity.zone = Some(intern_zone(value));
                entity.in_play = Some(value == "PLAY");
                entity.set_aside = value == "SETASIDE";
                if matches!(value, "GRAVEYARD" | "REMOVEDFROMGAME") {
                    self.combat_lookahead
                        .active_summons
                        .retain(|&(eid, _)| eid != id);
                }
            }
            "ZONE_POSITION" => entity.position = value.parse().ok(),
            "CARDTYPE" => {
                entity.card_type = Some(intern_card_type(value));
                entity.is_minion = value == "MINION";
                entity.is_hero = value == "HERO";
                if !self.mode.is_empty()
                    && entity.is_minion
                    && let Some(race) = entity.race
                {
                    self.active_tribes.insert(race);
                }
            }
            "CARDRACE" => {
                entity.race = canonical_tribe(value);
                if !self.mode.is_empty()
                    && entity.is_minion
                    && let Some(race) = entity.race
                {
                    self.active_tribes.insert(race);
                }
            }
            "ATK" => entity.attack = value.parse().ok(),
            "HEALTH" => entity.health = value.parse().ok(),
            "DAMAGE" => entity.damage = value.parse().ok(),
            "ARMOR" => entity.armor = value.parse().ok(),
            "ATTACHED" => {
                let prev = entity.attached;
                let next = value.parse().ok();
                entity.attached = next;
                if prev != next {
                    if let Some(old_owner) = prev
                        && let Some(children) = self.attached_children.get_mut(&old_owner)
                        && let Some(pos) = children.iter().position(|&cid| cid == id)
                    {
                        children.swap_remove(pos);
                    }
                    if let Some(new_owner) = next {
                        self.attached_children
                            .entry(new_owner)
                            .or_default()
                            .push(id);
                    }
                }
            }
            "BACON_IS_HEROPOWER_QUESTREWARD" => entity.is_hp_quest_reward = value == "1",
            "BACON_TIMEWARP" | "BACON_TIMEWARPED" => entity.is_timewarp = value == "1",
            "BACON_TIMEWARP_PASSIVE" => entity.is_timewarp_passive = value == "1",
            "TAG_SCRIPT_DATA_NUM_1" => entity.counter = value.parse().ok(),
            "TAG_SCRIPT_DATA_NUM_2" => entity.counter2 = value.parse().ok(),
            "BACON_COMBAT_DAMAGE_CAP" => {
                entity.damage_cap = value.parse::<u8>().ok().filter(|&cap| cap > 0);
            }
            "BACON_COMBAT_DAMAGE_CAP_ENABLED" => {
                entity.damage_cap_enabled = match value {
                    "0" => Some(false),
                    "1" => Some(true),
                    _ => None,
                };
            }
            "HERO_ENTITY" => entity.hero_id = value.parse().ok(),
            "BACON_MAX_PLAYER_TECH_LEVEL" => {
                if !self.mode.is_empty() && value.parse::<u8>().is_ok_and(|tier| tier >= 7) {
                    self.tier7_active = true;
                }
            }
            "PLAYER_TECH_LEVEL" | "TECH_LEVEL" => {
                if let Ok(tier) = value.parse::<u8>() {
                    if !self.mode.is_empty()
                        && tier >= 7
                        && (entity.is_minion || entity.is_hero || entity.seat.is_some())
                    {
                        self.tier7_active = true;
                    }
                    let previous = entity.tier.replace(tier);
                    if changed
                        && entity.is_hero
                        && entity.combat_proxy_round.is_none()
                        && !entity.discover_option
                        && !self.mode.is_empty()
                        && tier >= 2
                        && tier > previous.unwrap_or(1).max(1)
                    {
                        let upgrade_seat = entity
                            .player_id
                            .or_else(|| local_seat_now.filter(|&ls| entity.seat == Some(ls)));
                        self.upgrades.push(TavernUpgrade {
                            round,
                            entity_id: id,
                            seat: upgrade_seat,
                            hero: entity.card.clone(),
                            from_tier: previous,
                            to_tier: tier,
                        });
                    }
                }
            }
            "PLAYER_LEADERBOARD_PLACE" => entity.leaderboard_place = value.parse().ok(),
            "TEAM_ID" => entity.team_id = value.parse::<u8>().ok().filter(|&team| team != 0),
            "RESOURCES" => entity.gold = value.parse().ok(),
            "RESOURCES_USED" => entity.gold_spent = value.parse().ok(),
            "TEMP_RESOURCES" => entity.temp_gold = value.parse().ok(),
            "PLAYSTATE" => {
                entity.play_state = match value {
                    "WON" => Some(true),
                    "LOST" | "CONCEDED" => Some(false),
                    _ => None,
                }
            }
            "NEXT_OPPONENT_PLAYER_ID" => entity.next_opponent = value.parse().ok(),
            "BACON_CURRENT_COMBAT_PLAYER_ID" => {
                entity.combat_seat = value.parse::<u8>().ok().filter(|&seat| seat != 0)
            }
            "BACON_COMBAT_PHASE_HERO" if value == "1" => entity.combat_proxy_round = Some(round),
            "WAS_DISCOVER_OPTION" if value == "1" => {
                entity.discover_option = true;
                self.upgrades.retain(|u| u.entity_id != id);
                self.triples.retain(|t| t.entity_id != id);
            }
            "PREMIUM" => entity.golden = value.parse::<u8>().ok().map(|v| v != 0),
            "OPPONENT_SIDE_GHOSTLY" => entity.ghostly = value.parse::<u8>().ok().map(|v| v != 0),
            "PLAYER_TRIPLES" => {
                if let Ok(total) = value.parse::<u16>() {
                    let previous = entity.triples.replace(total);
                    if changed
                        && entity.combat_proxy_round.is_none()
                        && !entity.discover_option
                        && !self.mode.is_empty()
                        && let Some(previous) = previous.or(self.fresh_history.then_some(0))
                        && total > previous
                    {
                        let triple_seat = entity
                            .player_id
                            .or_else(|| local_seat_now.filter(|&ls| entity.seat == Some(ls)));
                        self.triples.push(Triple {
                            round,
                            hero: entity.card.clone(),
                            entity_id: id,
                            seat: triple_seat,
                            tavern_tier: entity.tier,
                            increase: total - previous,
                        });
                        return Change::Triple;
                    }
                }
            }
            _ => {
                if let Some(name) = scaling_tag_name(tag)
                    && let Ok(value) = value.parse()
                {
                    entity.scaling.insert(name, value);
                } else if let Some(index) = keyword_index(tag) {
                    if value == "1" {
                        entity.keywords |= 1 << index;
                    } else {
                        entity.keywords &= !(1 << index);
                    }
                }
            }
        }
        if !self.mode.is_empty()
            && let Some(entity_ref) = self.entities.get(&id)
        {
            let ctx = decisions::TagContext {
                turn: u8::try_from(round.max(1)).unwrap_or(u8::MAX),
                phase: self.phase,
                local_seat: self.observed_local_seat,
                player_seats: &self.seats,
            };
            self.decision_tracker
                .on_entity_tag(id, entity_ref, tag, value, &ctx);
        }
        if !self.mode.is_empty() && self.phase == Phase::Recruit {
            let is_accordotron = self.entities.get(&id).is_some_and(|e| {
                matches!(
                    e.card.as_deref(),
                    Some("BG26_147" | "BG26_147_G" | "BG26_147e")
                )
            });
            if is_accordotron
                && matches!(
                    tag,
                    "ZONE"
                        | "PREMIUM"
                        | "TAG_SCRIPT_DATA_NUM_1"
                        | "ATTACHED"
                        | "CONTROLLER"
                        | "CARDTYPE"
                )
            {
                self.cached_accordotron_gold = self.compute_accordotron_gold();
            }
        }
        if !self.mode.is_empty() && self.phase != Phase::Lobby && is_live_local_sim_tag(tag) {
            let local_seat = self.observed_local_seat;
            let local_player_id = local_seat.and_then(|s| self.seats.get(&s).copied());
            let is_local_related = Some(id) == self.game_entity
                || Some(id) == local_player_id
                || self.entities.get(&id).is_some_and(|e| {
                    local_seat.is_some_and(|local| {
                        e.seat == Some(local)
                            || e.attached.is_some_and(|owner_id| {
                                Some(owner_id) == local_player_id
                                    || self
                                        .entities
                                        .get(&owner_id)
                                        .is_some_and(|owner| owner.seat == Some(local))
                            })
                    }) || Self::entity_card_type(e) == Some("BATTLEGROUND_ANOMALY")
                });
            if is_local_related {
                self.local_state_seq = self.local_state_seq.wrapping_add(1);
            }
        }
        if changed
            && self.phase == Phase::Combat
            && self
                .combat_lookahead
                .active_summons
                .iter()
                .any(|&(eid, _)| eid == id)
            && is_combat_reveal_stat_tag(tag)
            && self.refresh_active_combat_reveal(id)
            && !self.mode.is_empty()
        {
            return Change::Combat;
        }
        Change::None
    }

    fn round(&self) -> u32 {
        self.turn.div_ceil(2)
    }

    fn snapshot_current_leaderboard(&self) -> HashMap<u32, u8> {
        let mut out = HashMap::with_capacity(8);
        for (&eid, ent) in &self.entities {
            let discarded_clone = ent.discover_option
                || (ent.tags.contains_key("COPIED_FROM_ENTITY_ID")
                    && matches!(ent.zone.as_deref(), Some("GRAVEYARD" | "REMOVEDFROMGAME")));
            if ent.is_hero
                && ent.combat_proxy_round.is_none()
                && !discarded_clone
                && let Some(place) = ent.leaderboard_place
                && place > 0
            {
                out.insert(eid, place);
            }
        }
        out
    }

    fn local_seat(&self) -> Option<u8> {
        self.observed_local_seat
    }

    fn is_nonlocal_choice_header(&self, rest: &str) -> bool {
        let Some(local) = self.local_seat() else {
            return false;
        };
        let Some((_, after_player)) = rest.split_once("Player=") else {
            return false;
        };
        let player_name = after_player.split_once(" TaskList=").map_or_else(
            || after_player.split_ascii_whitespace().next().unwrap_or(""),
            |(name, _)| name.trim(),
        );
        let Some(Some(player_eid)) = self.aliases.get(player_name) else {
            return false;
        };
        self.seats
            .iter()
            .find(|(_, id)| *id == player_eid)
            .is_some_and(|(&seat, _)| seat != local)
    }

    fn local_player(&self) -> Option<&Entity> {
        self.local_seat()
            .and_then(|seat| self.seats.get(&seat))
            .and_then(|id| self.entities.get(id))
    }

    fn hero_for(&self, seat: u8) -> Option<&Entity> {
        let player = self.seats.get(&seat).and_then(|id| self.entities.get(id))?;
        self.entities.get(&player.hero_id?)
    }

    fn hero_with_id(&self, seat: u8) -> Option<(u32, &Entity)> {
        let player = self.seats.get(&seat).and_then(|id| self.entities.get(id))?;
        let hero_id = player.hero_id?;
        Some((hero_id, self.entities.get(&hero_id)?))
    }

    fn teammate_info(&self, local: u8) -> Option<TeammateEntities<'_>> {
        if !self.mode.contains("DUO") {
            return None;
        }
        let local_player = self.seats.get(&local).and_then(|id| self.entities.get(id));
        let team = self
            .hero_for(local)
            .and_then(|hero| hero.team_id)
            .or_else(|| local_player.and_then(|player| player.team_id))?;
        let mut same_team = self.seats.iter().filter_map(|(&seat, id)| {
            if seat == local {
                return None;
            }
            let player = self.entities.get(id)?;
            let hero = self.hero_with_id(seat);
            let candidate_team = hero.and_then(|(_, h)| h.team_id).or(player.team_id);
            (candidate_team == Some(team)).then_some(TeammateEntities { seat, player, hero })
        });
        let found = same_team.next()?;
        same_team.next().is_none().then_some(found)
    }

    fn teammate_seat(&self, local: u8) -> Option<u8> {
        self.teammate_info(local).map(|info| info.seat)
    }

    fn teammate(&self, local: u8) -> Option<Teammate> {
        let TeammateEntities { seat, player, hero } = self.teammate_info(local)?;
        let hero_entity = hero.map(|(_, entity)| entity);
        let gold = player.gold.zip(player.gold_spent).map(|(total, spent)| {
            total
                .saturating_add(player.temp_gold.unwrap_or(0))
                .saturating_sub(spent)
                .max(0)
        });
        let fighter = self.fighter_for_seat(seat, hero_entity, true);
        let snapshot = self.side_snapshot_only(seat, hero.map(|(id, _)| id));
        Some(Teammate {
            seat,
            hero: hero_entity.and_then(|hero| hero.card.clone()),
            tavern_tier: fighter.tavern_tier,
            gold,
            triples: hero_entity.and_then(|hero| hero.triples).or(player.triples),
            friendly: self.board(seat),
            effective_health: fighter.effective_health,
            fighter: Some(fighter),
            snapshot: Some(snapshot),
        })
    }

    fn expected_opponent(&self) -> Option<u8> {
        let seat = self.local_seat()?;
        let player = self.seats.get(&seat).and_then(|id| self.entities.get(id));
        self.hero_for(seat)
            .and_then(|hero| hero.next_opponent)
            .or_else(|| player.and_then(|player| player.next_opponent))
    }

    fn local_placement(&self, seat: Option<u8>, hero: Option<&Entity>) -> Option<u8> {
        let player = seat
            .and_then(|seat| self.seats.get(&seat))
            .and_then(|id| self.entities.get(id));
        match hero
            .and_then(|hero| hero.play_state)
            .or_else(|| player.and_then(|player| player.play_state))
        {
            Some(true) => Some(1),
            Some(false) => hero
                .and_then(|hero| hero.leaderboard_place)
                .filter(|place| (2..=8).contains(place)),
            None => None,
        }
    }

    fn local_scaling(
        &self,
        seat: Option<u8>,
        hero: Option<&Entity>,
    ) -> BTreeMap<&'static str, i32> {
        let mut scaling = hero.map_or_else(BTreeMap::new, |hero| hero.scaling.clone());
        if let Some(seat) = seat
            && let Some(&player_id) = self.seats.get(&seat)
            && let Some(player) = self.entities.get(&player_id)
        {
            for transfer in
                self.active_attached_entities(seat, player_id, "Bacon_TagTransferPlayerE")
            {
                scaling.extend(&transfer.scaling);
            }
            scaling.extend(&player.scaling);
        }
        scaling
    }

    fn board(&self, seat: u8) -> Vec<Minion> {
        let mut board: Vec<_> = self
            .entities
            .iter()
            .filter_map(|(&id, entity)| {
                if !entity.is_board_minion(seat) {
                    return None;
                }
                let position = entity.position?;
                Some(Minion {
                    entity_id: id,
                    card_id: entity.card.clone(),
                    position,
                    attack: entity.attack,
                    health: entity.remaining_health(),
                    keywords: KEYWORDS
                        .iter()
                        .enumerate()
                        .filter(|(index, _)| entity.keywords & (1 << index) != 0)
                        .map(|(_, keyword)| (*keyword).to_owned())
                        .collect(),
                    golden: entity.golden,
                    tavern_tier: entity.tier.filter(|&tier| (1..=7).contains(&tier)),
                    enchantments: self
                        .attached_children
                        .get(&id)
                        .into_iter()
                        .flatten()
                        .filter_map(|&child_id| {
                            let child = self.entities.get(&child_id)?;
                            (child.attached == Some(id)
                                && !child.hidden
                                && (child.in_play == Some(true) || child.set_aside))
                                .then(|| self.entity_state(child_id, child))
                        })
                        .collect(),
                })
            })
            .collect();
        board.sort_unstable_by_key(|minion| (minion.position, minion.entity_id));
        board
    }

    fn active_attached_entities<'a>(
        &'a self,
        seat: u8,
        player_id: u32,
        card_id: &'a str,
    ) -> impl Iterator<Item = &'a Entity> {
        let child_ids = self
            .attached_children
            .get(&player_id)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let matches_base = move |entity: &Entity| {
            entity.card.as_deref() == Some(card_id)
                && entity.attached == Some(player_id)
                && !entity.hidden
                && entity.seat.is_none_or(|owner| owner == seat)
        };
        let has_in_play = child_ids
            .iter()
            .filter_map(|cid| self.entities.get(cid))
            .filter(|entity| matches_base(entity))
            .any(|entity| entity.in_play == Some(true));
        child_ids
            .iter()
            .filter_map(|cid| self.entities.get(cid))
            .filter(move |entity| {
                matches_base(entity)
                    && if has_in_play {
                        entity.in_play == Some(true)
                    } else {
                        entity.set_aside
                    }
            })
    }

    fn combat_counter_by<T: Copy + Eq>(
        &self,
        seat: u8,
        card_id: &str,
        extract: impl Fn(&Entity) -> T,
    ) -> Option<T> {
        let player = *self.seats.get(&seat)?;
        let mut values = self
            .active_attached_entities(seat, player, card_id)
            .map(extract);
        let initial = values.next()?;
        values.all(|value| value == initial).then_some(initial)
    }

    fn combat_counter(&self, seat: u8, card_id: &str) -> Option<u32> {
        self.combat_counter_by(seat, card_id, |entity| entity.counter.unwrap_or(0))
    }

    fn combat_counter_pair(&self, seat: u8, card_id: &str) -> Option<(u32, u32)> {
        self.combat_counter_by(seat, card_id, |entity| {
            (entity.counter.unwrap_or(0), entity.counter2.unwrap_or(0))
        })
    }

    fn player_or_transfer_u32(
        &self,
        seat: u8,
        hero: Option<&Entity>,
        tag: &str,
        read_player_tags: bool,
    ) -> Option<u32> {
        let player = self.seats.get(&seat).and_then(|id| self.entities.get(id));
        let parse = |entity: &Entity| {
            entity
                .tags
                .get(tag)
                .and_then(|value| value.parse::<u32>().ok())
        };
        read_player_tags
            .then_some(player)
            .flatten()
            .and_then(parse)
            .or_else(|| {
                self.combat_counter_by(seat, "Bacon_TagTransferPlayerE", parse)
                    .flatten()
            })
            .or_else(|| hero.and_then(parse))
            .or_else(|| {
                (!read_player_tags)
                    .then_some(player)
                    .flatten()
                    .and_then(parse)
            })
    }

    fn fighter_for_seat(&self, seat: u8, hero: Option<&Entity>, read_player_tags: bool) -> Fighter {
        let player = self.seats.get(&seat).and_then(|id| self.entities.get(id));
        let blood_gem = self
            .combat_counter_pair(seat, "BG26_159pe")
            .map(|(atk, hp)| BloodGem {
                attack: atk.saturating_add(1),
                health: hp.saturating_add(1),
            })
            .or_else(|| {
                read_player_tags
                    .then_some(player)
                    .flatten()
                    .and_then(Entity::blood_gem)
            })
            .or_else(|| hero.and_then(Entity::blood_gem));
        let beetle = self.combat_counter_pair(seat, "BG31_808pe");
        Fighter {
            tavern_tier: hero.and_then(|entity| entity.tier).or_else(|| {
                read_player_tags
                    .then_some(player)
                    .flatten()
                    .and_then(|entity| entity.tier)
            }),
            effective_health: hero.and_then(Entity::positive_effective_health),
            eternal_knight_deaths: self.combat_counter(seat, "BG25_008pe"),
            undead_attack_bonus: self.combat_counter(seat, "BG25_011pe"),
            blood_gem,
            beetle_attack_bonus: beetle.map(|(atk, _)| atk),
            beetle_health_bonus: beetle.map(|(_, hp)| hp),
            whelps_summoned: self.combat_counter(seat, "BG22_HERO_305tpe"),
            automatons_summoned: self.combat_counter(seat, "BG_TTN_401pe"),
            sanlayn_scribe_deaths: self.combat_counter(seat, "BGDUO31_208pe"),
            spells_cast_this_game: self
                .player_or_transfer_u32(seat, hero, "NUM_SPELLS_PLAYED_THIS_GAME", read_player_tags)
                .or_else(|| self.player_or_transfer_u32(seat, hero, "3809", read_player_tags)),
            tavern_spells_cast_this_game: self.player_or_transfer_u32(
                seat,
                hero,
                "3088",
                read_player_tags,
            ),
            discards_this_game: self.player_or_transfer_u32(seat, hero, "4768", read_player_tags),
        }
    }

    fn combat_proxy_hero(&self, seat: u8, round: u32) -> Option<(u32, &Entity)> {
        let player = self.seats.get(&seat).and_then(|id| self.entities.get(id));
        let mut proxies = self.entities.iter().filter(|(_, entity)| {
            entity.combat_proxy_round == Some(round)
                && entity.seat == Some(seat)
                && entity.in_play == Some(true)
                && entity.card.is_some()
        });
        player
            .and_then(|player| player.hero_id)
            .and_then(|hero_id| proxies.clone().find(|&(&id, _)| id == hero_id))
            .or_else(|| {
                let first = proxies.next()?;
                proxies.next().is_none().then_some(first)
            })
            .map(|(&id, entity)| (id, entity))
    }

    fn resolve_combat_seats(&self, source: Option<u32>, target: Option<u32>) -> Option<(u8, u8)> {
        let local = self.local_seat()?;
        let teammate = self.teammate_seat(local);
        let round = self.round();
        let is_friendly = |seat: u8| seat == local || Some(seat) == teammate;
        let seat_of = |id: Option<u32>| {
            id.and_then(|id| self.entities.get(&id))
                .and_then(|e| e.seat)
        };
        let expected = self.expected_opponent();
        let opposing_proxy = |seat_filter: Option<u8>| {
            self.entities
                .iter()
                .filter_map(|(&id, entity)| {
                    (entity.combat_proxy_round == Some(round)
                        && entity.in_play == Some(true)
                        && entity.card.is_some())
                    .then_some((id, entity.seat?))
                    .filter(|&(_, seat)| {
                        !is_friendly(seat) && seat_filter.is_none_or(|f| f == seat)
                    })
                })
                .min_by_key(|&(id, seat)| (seat, id))
                .map(|(_, seat)| seat)
        };
        let combat_proxy_opposing = expected
            .and_then(|seat| opposing_proxy(Some(seat)))
            .or_else(|| opposing_proxy(None));
        let active_friendly = || {
            if let Some(tm) = teammate {
                let tm_proxy = self.combat_proxy_hero(tm, round).is_some();
                let local_proxy = self.combat_proxy_hero(local, round).is_some();
                if (tm_proxy && !local_proxy)
                    || (self.board(local).is_empty() && !self.board(tm).is_empty())
                {
                    return tm;
                }
            }
            local
        };
        let first_opposing = || {
            combat_proxy_opposing
                .or_else(|| {
                    self.seats
                        .keys()
                        .copied()
                        .find(|&seat| !is_friendly(seat) && !self.board(seat).is_empty())
                })
                .or_else(|| self.seats.keys().copied().find(|&seat| !is_friendly(seat)))
        };
        match seat_of(source) {
            Some(seat) if is_friendly(seat) => {
                let opposing = seat_of(target)
                    .filter(|&seat| !is_friendly(seat))
                    .or_else(first_opposing)?;
                Some((seat, opposing))
            }
            Some(seat) => {
                let friendly = seat_of(target)
                    .filter(|&target_seat| is_friendly(target_seat))
                    .unwrap_or_else(active_friendly);
                Some((friendly, seat))
            }
            None => Some((active_friendly(), first_opposing()?)),
        }
    }

    fn matching_immediate_trigger(&self, source: Option<u32>) -> Option<ImmediateAttackTrigger> {
        let attacker = source.and_then(|id| self.entities.get(&id));
        let attacker_card = attacker.and_then(|entity| entity.card.as_deref());
        let attacker_seat = attacker.and_then(|entity| entity.seat);
        self.immediate_triggers
            .iter()
            .rev()
            .copied()
            .find(|trigger| match trigger.kind {
                ImmediateTriggerKind::Wingmen => true,
                ImmediateTriggerKind::TycoonAvenge => {
                    matches!(attacker_card, Some("BG25_008" | "BG25_008_G"))
                        && attacker_seat.is_some()
                        && trigger.seat == attacker_seat
                }
                ImmediateTriggerKind::Direct => trigger
                    .seat
                    .zip(attacker_seat)
                    .is_none_or(|(trigger_seat, seat)| trigger_seat == seat),
            })
    }

    fn record_combat_attack(
        &mut self,
        clock: &str,
        source: Option<u32>,
        target: Option<u32>,
        outer: bool,
    ) -> Option<Change> {
        let active_immediate = self.matching_immediate_trigger(source);
        let can_open_wave = outer || target == Some(0) || active_immediate.is_some();
        let round = self.round();
        let attacking_minion = source
            .and_then(|id| self.entities.get(&id))
            .is_some_and(|entity| entity.is_minion);
        let need_primary =
            can_open_wave && self.fights.last().is_none_or(|fight| fight.round != round);
        let is_duos = self.mode.contains("DUO");
        if (need_primary || (can_open_wave && is_duos))
            && let Some((friendly_seat, opposing_seat)) = self.resolve_combat_seats(source, target)
        {
            // Local change: both partners fight in one seat, so waves differ by the real fighters.
            let friendly_fighter = self.duos_fighter(friendly_seat);
            let opposing_fighter = self.duos_fighter(opposing_seat);
            let need_duos_wave = can_open_wave
                && is_duos
                && (!self.duos_fights.iter().any(|wave| wave.round == round) || attacking_minion)
                && self.duos_fights.iter().all(|wave| {
                    !(wave.round == round
                        && wave.friendly_seat == friendly_fighter
                        && wave.opposing_seat == opposing_fighter)
                });
            let opening_round_wave = self.duos_fights.iter().all(|wave| wave.round != round)
                && self.fights.last().is_none_or(|fight| fight.round != round);
            if need_primary || need_duos_wave {
                if opening_round_wave
                    && !self
                        .combat_starts
                        .iter()
                        .any(|(start_round, _, _)| *start_round == round)
                    && self.awaiting_combat_start.take().is_some()
                {
                    self.capture_start(clock);
                }
                if let Some((mut combat, heroes)) = self.capture_fight_for_seats(
                    clock,
                    friendly_seat,
                    opposing_seat,
                    source,
                    active_immediate,
                ) {
                    if opening_round_wave {
                        combat.start = std::mem::take(&mut self.combat_starts)
                            .into_iter()
                            .find(|(start_round, start_friendly, start)| {
                                *start_round == combat.round
                                    && *start_friendly == friendly_seat
                                    && start.snapshot.as_ref().is_none_or(|snapshot| {
                                        snapshot.opposing.seat == opposing_seat
                                    })
                            })
                            .map(|(_, _, start)| start)
                            // Local change: a partner may step in before the first attack.
                            .filter(|_| {
                                !is_duos
                                    || [
                                        (friendly_seat, friendly_fighter),
                                        (opposing_seat, opposing_fighter),
                                    ]
                                    .iter()
                                    .all(|fighter| self.start_fighters.contains(fighter))
                            });
                        self.awaiting_combat_start = None;
                    }
                    if need_duos_wave {
                        let wave = u8::try_from(
                            self.duos_fights
                                .iter()
                                .filter(|entry| entry.round == round)
                                .count()
                                + 1,
                        )
                        .unwrap_or(u8::MAX);
                        let local = self.local_seat();
                        self.duos_fights.push(DuosCombat {
                            round,
                            wave,
                            friendly_seat: friendly_fighter,
                            opposing_seat: opposing_fighter,
                            friendly_is_teammate: local
                                .is_some_and(|seat| seat != friendly_fighter),
                            combat: combat.clone(),
                        });
                        // Local change: the last fighters decide the round.
                        self.combat_heroes = heroes;
                    }
                    if need_primary {
                        self.fights.push(combat);
                        self.combat_heroes = heroes;
                        self.backfill_combat_for_round(round);
                    }
                    self.refresh_combat_watch_set(round);
                    self.observe_hero_strike(source, target);
                    return Some(Change::Combat);
                }
            }
        }
        self.observe_hero_strike(source, target);
        None
    }

    /// Local change: in Duos a board that fights again goes on where it stopped attacking.
    fn remember_attacker(&mut self, source: Option<u32>) {
        let attacker = source.and_then(|id| self.entities.get(&id));
        let attacker = attacker.filter(|entity| entity.is_minion);
        // Attacks out of turn do not change the order.
        if !self.mode.contains("DUO") || self.matching_immediate_trigger(source).is_some() {
            return;
        }
        if let Some((seat, id)) = attacker.and_then(|entity| entity.seat).zip(source) {
            let board = self.board(seat).into_iter().map(|minion| minion.entity_id);
            let mut left: Vec<u32> = board.take_while(|&other| other != id).collect();
            left.push(id);
            let known = (self.round(), self.duos_fighter(seat), left);
            self.attacked.insert(seat, known);
        }
    }

    /// Local change: how many minions of this board had their turn earlier in this round.
    fn attacked_before(&self, seat: u8, board: &[Minion]) -> u8 {
        let known = self.attacked.get(&seat).filter(|(round, fighter, _)| {
            (*round, *fighter) == (self.round(), self.duos_fighter(seat))
        });
        let last = known.and_then(|(.., left)| {
            board
                .iter()
                .rposition(|minion| left.contains(&minion.entity_id))
        });
        // After the last one it is the turn of the first again.
        let count = last.map_or(0, |last| (last + 1) % board.len());
        u8::try_from(count).unwrap_or(0)
    }

    /// Local change: who really fights in this seat, which may be the partner.
    fn duos_fighter(&self, seat: u8) -> u8 {
        let player = self.seats.get(&seat).and_then(|id| self.entities.get(id));
        player.and_then(|player| player.combat_seat).unwrap_or(seat)
    }

    fn capture_fight_for_seats(
        &self,
        clock: &str,
        friendly_seat: u8,
        opposing_seat: u8,
        source: Option<u32>,
        immediate: Option<ImmediateAttackTrigger>,
    ) -> Option<(Combat, Option<[u32; 2]>)> {
        let round = self.round();
        let opposing_player = self
            .seats
            .get(&opposing_seat)
            .and_then(|id| self.entities.get(id));
        let proxy = self.combat_proxy_hero(opposing_seat, round);
        let opposing_hero = proxy.map(|(_, hero)| hero);
        let friendly_pair = self
            .hero_with_id(friendly_seat)
            .or_else(|| self.combat_proxy_hero(friendly_seat, round));
        let friendly_id = friendly_pair.map(|(id, _)| id);
        let friendly_hero = friendly_pair.map(|(_, hero)| hero);
        let heroes = friendly_id
            .zip(proxy.map(|(id, _)| id))
            .map(|(local, enemy)| [local, enemy]);
        let game = self.game_entity.and_then(|id| self.entities.get(&id));
        let attacking_minion = source
            .and_then(|id| self.entities.get(&id))
            .filter(|entity| entity.is_minion);
        let first_attacker = attacking_minion.and_then(|entry| match entry.seat {
            Some(seat) if seat == friendly_seat => Some(CombatSide::Friendly),
            Some(seat) if seat == opposing_seat => Some(CombatSide::Opposing),
            _ => None,
        });
        let first_attack_wingmen_source = attacking_minion.and(
            immediate
                .filter(|trigger| trigger.kind == ImmediateTriggerKind::Wingmen)
                .map(|trigger| trigger.source_id),
        );
        let first_attacker_is_immediate = first_attack_wingmen_source.is_some()
            || (attacking_minion.is_some() && immediate.is_some());
        let is_kel_thuzad = opposing_hero.is_some_and(Entity::is_kel_thuzad)
            || opposing_player.is_some_and(Entity::is_kel_thuzad);
        let observed_ghost = match game.and_then(|entity| entity.ghostly) {
            Some(true) => Some(true),
            _ if is_kel_thuzad => Some(true),
            other => other,
        };
        let (friendly, opposing) = (self.board(friendly_seat), self.board(opposing_seat));
        let setup = CombatSetup {
            attacked: [
                self.attacked_before(friendly_seat, &friendly),
                self.attacked_before(opposing_seat, &opposing),
            ],
            hs_build: self.hs_build,
            friendly: self.fighter_for_seat(friendly_seat, friendly_hero, true),
            opposing: self.fighter_for_seat(opposing_seat, opposing_hero, false),
            damage_cap: game.and_then(|entity| match entity.damage_cap_enabled? {
                true => entity.damage_cap.map(DamageCap::Capped),
                false => Some(DamageCap::Uncapped),
            }),
            first_attacker,
            first_attacker_position: first_attacker
                .and(attacking_minion.and_then(|entry| entry.position))
                .filter(|position| (1..=7).contains(position)),
            first_attack_wingmen_source,
            first_attacker_is_immediate,
        };
        Some((
            Combat {
                round,
                clock: clock.into(),
                expected_opponent_seat: self.expected_opponent(),
                observed_opponent_seat: opposing_hero
                    .and_then(|hero| hero.combat_seat)
                    .or_else(|| opposing_player.and_then(|player| player.combat_seat)),
                observed_opponent_hero: opposing_hero.and_then(|hero| hero.card.clone()),
                observed_ghost,
                friendly,
                opposing,
                setup,
                observed_damage: None,
                start: None,
                snapshot: Some(Arc::new(self.combat_snapshot(
                    friendly_seat,
                    opposing_seat,
                    friendly_id,
                    proxy.map(|(id, _)| id),
                ))),
                combat_resolved: false,
                lookahead_revision: 0,
                estimated_combat_secs: None,
            },
            heroes,
        ))
    }

    fn entity_state(&self, id: u32, entity: &Entity) -> EntityState {
        EntityState {
            entity_id: id,
            card_id: entity.card.clone(),
            card_type: entity.card_type.as_deref().map(str::to_owned),
            zone: entity.zone.as_deref().map(str::to_owned),
            tags: entity
                .tags
                .iter()
                .map(|(name, value)| (name.to_string(), value.to_string()))
                .collect(),
            enchantments: Vec::new(),
        }
    }

    fn entity_is_live(entity: &Entity, zones: &[&str]) -> bool {
        !entity.hidden
            && entity
                .zone
                .as_deref()
                .is_some_and(|zone| zones.contains(&zone))
    }

    fn entity_card_type(entity: &Entity) -> Option<&str> {
        entity.card_type.as_deref()
    }

    fn secret_state(&self, id: u32, entity: &Entity) -> EntityState {
        let mut state = self.entity_state(id, entity);
        if entity.hidden {
            // A previously logged identity is not proof of the current secret.
            state.card_id = None;
        }
        state
    }

    fn hand_state(&self, id: u32, entity: &Entity) -> EntityState {
        let mut state = self.entity_state(id, entity);
        if entity.hidden {
            // A previously logged identity is not proof of a currently hidden hand card.
            state.card_id = None;
        }
        state
    }

    fn collect_attached_enchantments(&self, ids: &[u32]) -> HashMap<u32, Vec<EntityState>> {
        let mut attached: HashMap<u32, Vec<EntityState>> = HashMap::new();
        for &id in ids {
            let entity = &self.entities[&id];
            if Self::entity_card_type(entity) == Some("ENCHANTMENT")
                && Self::entity_is_live(entity, &["PLAY", "SETASIDE"])
                && let Some(owner) = entity.attached
            {
                attached
                    .entry(owner)
                    .or_default()
                    .push(self.entity_state(id, entity));
            }
        }
        attached
    }

    fn attach_entity_enchantments(
        attached: &mut HashMap<u32, Vec<EntityState>>,
        state: &mut EntityState,
    ) {
        if let Some(enchantments) = attached.remove(&state.entity_id) {
            state.enchantments = enchantments;
            // Keep descendants with the combat carrier. Their raw ATTACHED tags
            // preserve the edges without requiring a recursive snapshot.
            let mut index = 0;
            while index < state.enchantments.len() {
                let id = state.enchantments[index].entity_id;
                if let Some(children) = attached.remove(&id) {
                    state.enchantments.extend(children);
                }
                index += 1;
            }
        }
    }

    fn attach_side_enchantments(
        side: &mut SideSnapshot,
        attached: &mut HashMap<u32, Vec<EntityState>>,
    ) {
        side.player
            .iter_mut()
            .chain(side.hero.iter_mut())
            .chain(side.hero_powers.iter_mut())
            .chain(side.trinkets.iter_mut())
            .chain(side.quests.iter_mut())
            .chain(side.minions.iter_mut())
            .chain(side.hand.iter_mut())
            .chain(side.other.iter_mut())
            .for_each(|state| Self::attach_entity_enchantments(attached, state));
    }

    fn collect_side_base(
        &self,
        ids: &[u32],
        seat: u8,
        hero_id: Option<u32>,
        attached: &HashMap<u32, Vec<EntityState>>,
    ) -> SideSnapshot {
        let mut side = SideSnapshot {
            seat,
            ..SideSnapshot::default()
        };
        let player_id = self.seats.get(&seat).copied();
        side.player = player_id.and_then(|id| Some(self.entity_state(id, self.entities.get(&id)?)));
        side.hero = hero_id.and_then(|id| Some(self.entity_state(id, self.entities.get(&id)?)));
        for &id in ids {
            let entity = &self.entities[&id];
            if entity.seat != Some(seat) || Some(id) == hero_id || Some(id) == player_id {
                continue;
            }
            let kind = Self::entity_card_type(entity);
            if entity.zone.as_deref() == Some("SECRET") {
                side.other.push(self.secret_state(id, entity));
                continue;
            }
            if entity.zone.as_deref() == Some("HAND") && kind != Some("ENCHANTMENT") {
                side.hand.push(self.hand_state(id, entity));
                continue;
            }
            if !Self::entity_is_live(entity, &["PLAY", "SECRET"]) {
                continue;
            }
            let quest = entity
                .tags
                .get("QUEST")
                .is_some_and(|value| &**value == "1")
                || entity
                    .tags
                    .get("BACON_IS_HEROPOWER_QUESTREWARD")
                    .is_some_and(|value| &**value == "1");
            let state = || self.entity_state(id, entity);
            match kind {
                Some("ENCHANTMENT" | "MOVE_MINION_HOVER_TARGET" | "GAME_MODE_BUTTON") => {}
                Some("BATTLEGROUND_ANOMALY") => {}
                Some("BATTLEGROUND_QUEST_REWARD") => side.quests.push(state()),
                _ if quest => side.quests.push(state()),
                Some("HERO_POWER") => {
                    // Old combat proxies can leave their powers in play. Keep the
                    // powers created for, or attached to, the hero in this combat.
                    let owner = entity
                        .tags
                        .get("CREATOR")
                        .or_else(|| entity.tags.get("ATTACHED"))
                        .and_then(|value| value.parse::<u32>().ok());
                    let proxy_power = owner.is_some_and(|owner| {
                        self.entities.get(&owner).is_some_and(|creator| {
                            creator.is_hero
                                && creator.combat_proxy_round.is_some()
                                && Some(owner) != hero_id
                        })
                    });
                    if !proxy_power {
                        side.hero_powers.push(state());
                    }
                }
                Some("BATTLEGROUND_TRINKET") => side.trinkets.push(state()),
                Some("HERO") => {}
                _ if entity.is_board_minion(seat) => side.minions.push(state()),
                _ if entity.card.is_none() && kind.is_none() => {}
                _ => side.other.push(state()),
            }
        }
        side.minions
            .sort_unstable_by_key(|minion| (minion.tag_i64("ZONE_POSITION"), minion.entity_id));

        // Preserve non-hidden script targets (e.g. Lock and Load's removed Tavern minion).
        let mut present: std::collections::BTreeSet<u32> = side
            .captured_entities()
            .map(|state| state.entity_id)
            .collect();
        let mut referenced = std::collections::BTreeSet::new();
        for state in side.captured_entities() {
            for idx in [1, 2] {
                if let Some(target_id) = state.script_entity(idx) {
                    referenced.insert(target_id);
                }
            }
            let mut queue = vec![state.entity_id];
            let mut seen_owners = std::collections::BTreeSet::new();
            while let Some(owner_id) = queue.pop() {
                if !seen_owners.insert(owner_id) {
                    continue;
                }
                if let Some(children) = attached.get(&owner_id) {
                    for child in children {
                        for idx in [1, 2] {
                            if let Some(target_id) = child.script_entity(idx) {
                                referenced.insert(target_id);
                            }
                        }
                        queue.push(child.entity_id);
                    }
                }
            }
        }
        for ref_id in referenced {
            if present.contains(&ref_id)
                || Some(ref_id) == self.game_entity
                || self.seats.values().any(|&player| player == ref_id)
            {
                continue;
            }
            if let Some(entity) = self.entities.get(&ref_id)
                && !entity.hidden
                && entity.card.is_some()
                && Self::entity_card_type(entity) != Some("HERO")
            {
                present.insert(ref_id);
                side.other.push(self.entity_state(ref_id, entity));
            }
        }
        side
    }

    fn append_unattached_side_enchantments(
        &self,
        ids: &[u32],
        seat: u8,
        side: &mut SideSnapshot,
        attached: &HashMap<u32, Vec<EntityState>>,
    ) {
        for &id in ids {
            let entity = &self.entities[&id];
            if entity.seat == Some(seat)
                && Self::entity_card_type(entity) == Some("ENCHANTMENT")
                && Self::entity_is_live(entity, &["PLAY"])
                && entity.attached.is_none_or(|owner| {
                    attached.contains_key(&owner)
                        && self
                            .entities
                            .get(&owner)
                            .is_none_or(|target| !target.is_minion)
                })
            {
                side.other.push(self.entity_state(id, entity));
            }
        }
    }

    fn side_snapshot_only(&self, seat: u8, hero_id: Option<u32>) -> SideSnapshot {
        let mut ids: Vec<_> = self.entities.keys().copied().collect();
        ids.sort_unstable();
        let mut attached = self.collect_attached_enchantments(&ids);
        let mut side = self.collect_side_base(&ids, seat, hero_id, &attached);
        Self::attach_side_enchantments(&mut side, &mut attached);
        self.append_unattached_side_enchantments(&ids, seat, &mut side, &attached);
        side
    }

    fn combat_snapshot(
        &self,
        local: u8,
        opponent: u8,
        friendly_hero: Option<u32>,
        opposing_hero: Option<u32>,
    ) -> CombatSnapshot {
        let mut ids: Vec<_> = self.entities.keys().copied().collect();
        ids.sort_unstable();
        let mut attached = self.collect_attached_enchantments(&ids);
        let mut snapshot = CombatSnapshot {
            game: self
                .game_entity
                .and_then(|id| Some(self.entity_state(id, self.entities.get(&id)?))),
            anomalies: ids
                .iter()
                .copied()
                .filter(|id| {
                    let entity = &self.entities[id];
                    Self::entity_card_type(entity) == Some("BATTLEGROUND_ANOMALY")
                        && Self::entity_is_live(entity, &["PLAY", "SECRET"])
                })
                .map(|id| self.entity_state(id, &self.entities[&id]))
                .collect(),
            friendly: self.collect_side_base(&ids, local, friendly_hero, &attached),
            opposing: self.collect_side_base(&ids, opponent, opposing_hero, &attached),
            ..CombatSnapshot::default()
        };
        Self::attach_side_enchantments(&mut snapshot.friendly, &mut attached);
        Self::attach_side_enchantments(&mut snapshot.opposing, &mut attached);
        snapshot
            .game
            .iter_mut()
            .chain(snapshot.anomalies.iter_mut())
            .for_each(|state| Self::attach_entity_enchantments(&mut attached, state));
        self.append_unattached_side_enchantments(&ids, local, &mut snapshot.friendly, &attached);
        self.append_unattached_side_enchantments(&ids, opponent, &mut snapshot.opposing, &attached);
        for &id in &ids {
            let entity = &self.entities[&id];
            if entity.seat.is_none() && entity.zone.as_deref() == Some("SECRET") {
                snapshot
                    .unassigned_effects
                    .push(self.secret_state(id, entity));
                continue;
            }
            if entity.seat.is_none()
                && Self::entity_is_live(entity, &["PLAY", "SECRET"])
                && match Self::entity_card_type(entity) {
                    Some("ENCHANTMENT") => entity
                        .attached
                        .is_none_or(|owner| attached.contains_key(&owner)),
                    Some("HERO_POWER" | "BATTLEGROUND_TRINKET" | "BATTLEGROUND_QUEST_REWARD") => {
                        true
                    }
                    _ => false,
                }
            {
                snapshot
                    .unassigned_effects
                    .push(self.entity_state(id, entity));
            }
        }
        snapshot
    }

    /// Local change: the heroes in front, after a partner without minions may have stepped in.
    fn duos_heroes(&self) -> Option<[u32; 2]> {
        let (friendly_seat, opposing_seat) = self.resolve_combat_seats(None, None)?;
        let (friendly, _) = self.hero_with_id(friendly_seat)?;
        let (opposing, _) = self.combat_proxy_hero(opposing_seat, self.round())?;
        Some([friendly, opposing])
    }

    fn observe_hero_strike(&mut self, source: Option<u32>, target: Option<u32>) {
        if self.mode.contains("DUO")
            && let Some(heroes) = self.duos_heroes()
            && source.is_some_and(|id| heroes.contains(&id))
        {
            self.combat_heroes = Some(heroes);
        }
        if self.hero_strike.is_some()
            || self
                .fights
                .last()
                .is_none_or(|fight| fight.observed_damage.is_some() || fight.round != self.round())
        {
            return;
        }
        let Some([local, opponent]) = self.combat_heroes else {
            return;
        };
        let (side, defender) = match source {
            Some(id) if id == local => (CombatSide::Friendly, opponent),
            Some(id) if id == opponent => (CombatSide::Opposing, local),
            _ => return,
        };
        self.combat_hero_attacked = true;
        if target.is_some_and(|id| id != 0 && id != defender) {
            return;
        }
        if let Some(before) = self
            .entities
            .get(&defender)
            .and_then(Entity::effective_health)
        {
            self.hero_strike = Some(HeroStrike {
                depth: self.block_depth,
                side,
                defender,
                before,
                confirmed: target == Some(defender),
            });
        }
    }

    /// Game, player, Bob and lobby-enchantment triggers that set up the combat boards.
    fn is_system_source(&self, source: Option<u32>) -> bool {
        let Some(id) = source else {
            return true;
        };
        Some(id) == self.game_entity
            || self.seats.values().any(|&player| player == id)
            || self.entities.get(&id).is_some_and(|entity| {
                entity.card.as_deref().is_some_and(|card| {
                    card == "TB_BaconShop_8P_PlayerE" || card.starts_with("TB_BaconShopBob")
                }) || (entity.card.is_none()
                    && entity
                        .tags
                        .get("CARDTYPE")
                        .is_none_or(|kind| &**kind == "INVALID"))
            })
    }

    fn capture_start(&mut self, clock: &str) {
        self.combat_starts.clear();
        let Some((default_friendly, opposing_seat)) = self.resolve_combat_seats(None, None) else {
            return;
        };
        let seats = self.seats.keys();
        self.start_fighters = seats.map(|&seat| (seat, self.duos_fighter(seat))).collect();
        let mut friendly_candidates = vec![default_friendly];
        if let Some(local) = self.local_seat() {
            if !friendly_candidates.contains(&local) {
                friendly_candidates.push(local);
            }
            if let Some(teammate) = self.teammate_seat(local)
                && !friendly_candidates.contains(&teammate)
            {
                friendly_candidates.push(teammate);
            }
        }
        for friendly_seat in friendly_candidates {
            if let Some((combat, _)) =
                self.capture_fight_for_seats(clock, friendly_seat, opposing_seat, None, None)
            {
                self.combat_starts.push((
                    combat.round,
                    friendly_seat,
                    Arc::new(CombatStart {
                        clock: combat.clock,
                        friendly: combat.friendly,
                        opposing: combat.opposing,
                        setup: combat.setup,
                        snapshot: combat.snapshot,
                    }),
                ));
            }
        }
    }

    fn collect_reveal_enchantments(&self, target_id: u32) -> HashMap<u32, Vec<EntityState>> {
        let mut kept = HashMap::new();
        let mut queue = vec![target_id];
        let mut child_ids = Vec::new();
        while let Some(owner) = queue.pop() {
            if kept.contains_key(&owner) {
                continue;
            }
            let Some(children) = self.attached_children.get(&owner) else {
                continue;
            };
            child_ids.clear();
            for &id in children {
                if let Some(entity) = self.entities.get(&id)
                    && entity.attached == Some(owner)
                    && Self::entity_card_type(entity) == Some("ENCHANTMENT")
                    && Self::entity_is_live(entity, &["PLAY", "SETASIDE", "HAND"])
                {
                    child_ids.push(id);
                }
            }
            if child_ids.is_empty() {
                continue;
            }
            child_ids.sort_unstable();
            let mut entries = Vec::with_capacity(child_ids.len());
            for &id in &child_ids {
                entries.push(self.entity_state(id, &self.entities[&id]));
                queue.push(id);
            }
            kept.insert(owner, entries);
        }
        kept
    }

    fn record_combat_reveal_state(
        &mut self,
        id: u32,
        refresh: bool,
    ) -> Option<(Option<u32>, bool)> {
        let entity = self.entities.get(&id)?;
        if entity.hidden || entity.card.as_deref().is_none_or(str::is_empty) {
            return None;
        }
        let attached_host = (Self::entity_card_type(entity) == Some("ENCHANTMENT"))
            .then_some(entity.attached)
            .flatten()
            .filter(|host| {
                self.combat_lookahead
                    .active_summons
                    .iter()
                    .any(|&(eid, _)| eid == *host)
            });
        let mut state = self.entity_state(id, entity);
        let mut attached = self.collect_reveal_enchantments(id);
        Self::attach_entity_enchantments(&mut attached, &mut state);
        if state.enchantments.is_empty()
            && let Some(copied_id) = state.copied_from_entity_id()
        {
            let mut copied_attached = self.collect_reveal_enchantments(copied_id);
            let mut holder = EntityState {
                entity_id: copied_id,
                ..EntityState::default()
            };
            Self::attach_entity_enchantments(&mut copied_attached, &mut holder);
            if !holder.enchantments.is_empty() {
                state.enchantments = holder.enchantments;
            }
        }
        let watched = self
            .combat_lookahead
            .record_revealed_state(id, state, refresh);
        Some((attached_host, watched))
    }

    fn refresh_active_combat_reveal(&mut self, id: u32) -> bool {
        let Some((_, watched)) = self.record_combat_reveal_state(id, true) else {
            return false;
        };
        watched && self.backfill_active_combat()
    }

    fn finalize_pending_combat_reveal(&mut self) -> bool {
        let Some(id) = self.combat_lookahead.pending_reveal.take() else {
            return false;
        };
        if self.phase != Phase::Combat {
            return false;
        }
        let Some((attached_host, mut watched)) = self.record_combat_reveal_state(id, true) else {
            return false;
        };
        let is_active_zone = self.entities.get(&id).is_some_and(|entity| {
            !matches!(
                entity.zone.as_deref(),
                Some("GRAVEYARD" | "REMOVEDFROMGAME")
            )
        });
        if self.block_depth > 0
            && is_active_zone
            && !self
                .combat_lookahead
                .active_summons
                .iter()
                .any(|&(eid, _)| eid == id)
        {
            self.combat_lookahead
                .active_summons
                .push((id, self.block_depth));
            if self.combat_lookahead.seen_main_start
                && self
                    .entities
                    .get(&id)
                    .is_some_and(|e| e.is_minion && e.in_play == Some(true))
            {
                self.combat_lookahead.anim_mid_summons =
                    self.combat_lookahead.anim_mid_summons.saturating_add(1);
            }
        }
        if let Some(host_id) = attached_host
            && let Some((_, host_watched)) = self.record_combat_reveal_state(host_id, true)
        {
            watched |= host_watched;
        }
        watched && self.backfill_active_combat()
    }

    fn refresh_combat_watch_set(&mut self, round: u32) {
        self.combat_lookahead.refresh_watch_set(
            round,
            &self.fights,
            &self.duos_fights,
            self.game_entity,
            &self.seats,
        );
    }

    fn backfill_active_combat(&mut self) -> bool {
        self.backfill_combat_for_round(self.round())
    }

    fn backfill_combat_for_round(&mut self, round: u32) -> bool {
        let mut backfilled = false;
        if let Some(fight) = self.fights.last_mut().filter(|fight| fight.round == round) {
            backfilled |=
                self.combat_lookahead
                    .backfill_combat(fight, self.game_entity, &self.seats);
        }
        for wave in self
            .duos_fights
            .iter_mut()
            .rev()
            .take_while(|wave| wave.round == round)
        {
            backfilled |= self.combat_lookahead.backfill_combat(
                &mut wave.combat,
                self.game_entity,
                &self.seats,
            );
        }
        if backfilled {
            self.refresh_combat_watch_set(round);
        }
        backfilled
    }

    /// A captured fight that ends without either hero attacking is a tie.
    fn finish_combat(&mut self, round: u32) {
        self.finalize_pending_combat_reveal();
        let _ = self.backfill_combat_for_round(round);
        if let Some(fight) = self.fights.last_mut().filter(|fight| fight.round == round) {
            if !self.combat_hero_attacked
                && self.combat_heroes.is_some()
                && fight.observed_damage.is_none()
            {
                fight.observed_damage = Some(0);
            }
            fight.combat_resolved = true;
            let had_strike = fight.observed_damage.is_some_and(|d| d != 0);
            fight.estimated_combat_secs =
                Some(self.combat_lookahead.estimated_combat_secs(had_strike));
        }
        for wave in self
            .duos_fights
            .iter_mut()
            .rev()
            .take_while(|wave| wave.round == round)
        {
            wave.combat.combat_resolved = true;
        }
    }

    fn finish_hero_strike(&mut self) -> bool {
        let mut notify = self.finalize_pending_combat_reveal();
        let round = self.round();
        if let Some(strike) = self.hero_strike.take().filter(|strike| strike.confirmed)
            && let Some(after) = self
                .entities
                .get(&strike.defender)
                .and_then(Entity::effective_health)
            && let Ok(damage @ 1..) = i16::try_from(strike.before.saturating_sub(after))
            && let Some(fight) = self.fights.last_mut().filter(|fight| fight.round == round)
        {
            fight.observed_damage = Some(match strike.side {
                CombatSide::Friendly => damage,
                CombatSide::Opposing => -damage,
            });
            if !fight.combat_resolved {
                fight.combat_resolved = true;
                notify = true;
            }
            fight.estimated_combat_secs = Some(self.combat_lookahead.estimated_combat_secs(true));
        }
        if self.backfill_combat_for_round(round) {
            notify = true;
        }
        notify
    }
}

const KEYWORDS: [&str; 13] = [
    "TAUNT",
    "DIVINE_SHIELD",
    "REBORN",
    "VENOMOUS",
    "POISONOUS",
    "WINDFURY",
    "STEALTH",
    "CLEAVE",
    "DEATHRATTLE",
    "AURA",
    "AVENGE",
    "BACON_RALLY",
    "RESILIENT",
];

#[inline]
fn keyword_index(tag: &str) -> Option<usize> {
    match tag {
        "TAUNT" => Some(0),
        "DIVINE_SHIELD" => Some(1),
        "REBORN" => Some(2),
        "VENOMOUS" => Some(3),
        "POISONOUS" => Some(4),
        "WINDFURY" => Some(5),
        "STEALTH" => Some(6),
        "CLEAVE" => Some(7),
        "DEATHRATTLE" => Some(8),
        "AURA" => Some(9),
        "AVENGE" => Some(10),
        "BACON_RALLY" => Some(11),
        "RESILIENT" | "BACON_RESILIENT" | "KEYWORD_RESILIENT" | "4983" => Some(12),
        _ => None,
    }
}

#[inline]
fn scaling_tag_name(tag: &str) -> Option<&'static str> {
    match tag {
        "BACON_BLOODGEMBUFFATKVALUE" => Some("BACON_BLOODGEMBUFFATKVALUE"),
        "1844" => Some("1844"),
        "BACON_BLOODGEMBUFFHEALTHVALUE" => Some("BACON_BLOODGEMBUFFHEALTHVALUE"),
        "2827" => Some("2827"),
        "TAVERN_SPELL_ATTACK_INCREASE" => Some("TAVERN_SPELL_ATTACK_INCREASE"),
        "3989" => Some("3989"),
        "TAVERN_SPELL_HEALTH_INCREASE" => Some("TAVERN_SPELL_HEALTH_INCREASE"),
        "3990" => Some("3990"),
        "BACON_ELEMENTAL_BUFFATKVALUE" => Some("BACON_ELEMENTAL_BUFFATKVALUE"),
        "4002" => Some("4002"),
        "BACON_ELEMENTAL_BUFFHEALTHVALUE" => Some("BACON_ELEMENTAL_BUFFHEALTHVALUE"),
        "4001" => Some("4001"),
        "BACON_FREE_REFRESH_COUNT" => Some("BACON_FREE_REFRESH_COUNT"),
        "4536" => Some("4536"),
        "BACON_PLAYER_EXTRA_GOLD_NEXT_TURN" => Some("BACON_PLAYER_EXTRA_GOLD_NEXT_TURN"),
        "4286" => Some("4286"),
        "BACON_FODDERS_IN_REFRESH" => Some("BACON_FODDERS_IN_REFRESH"),
        "4664" => Some("4664"),
        "BACON_GLOBAL_OLD_GOD_DBID" => Some("BACON_GLOBAL_OLD_GOD_DBID"),
        "4902" => Some("4902"),
        "BACON_OLD_GOD_ATTACK" => Some("BACON_OLD_GOD_ATTACK"),
        "4914" => Some("4914"),
        "BACON_OLD_GOD_HEALTH" => Some("BACON_OLD_GOD_HEALTH"),
        "4915" => Some("4915"),
        "BACON_EVOLUTION_CARD_ID" => Some("BACON_EVOLUTION_CARD_ID"),
        "2519" => Some("2519"),
        "NUM_SPELLS_PLAYED_THIS_GAME" => Some("NUM_SPELLS_PLAYED_THIS_GAME"),
        "3088" => Some("3088"),
        "3809" => Some("3809"),
        "4768" => Some("4768"),
        "4799" => Some("4799"),
        "4837" => Some("4837"),
        "CARDRACE" => Some("CARDRACE"),
        _ => None,
    }
}

#[inline]
fn intern_card_type(value: &str) -> Cow<'static, str> {
    match value {
        "MINION" => Cow::Borrowed("MINION"),
        "HERO" => Cow::Borrowed("HERO"),
        "ENCHANTMENT" => Cow::Borrowed("ENCHANTMENT"),
        "HERO_POWER" => Cow::Borrowed("HERO_POWER"),
        "BATTLEGROUND_TRINKET" => Cow::Borrowed("BATTLEGROUND_TRINKET"),
        "BATTLEGROUND_QUEST_REWARD" => Cow::Borrowed("BATTLEGROUND_QUEST_REWARD"),
        "BATTLEGROUND_ANOMALY" => Cow::Borrowed("BATTLEGROUND_ANOMALY"),
        "BATTLEGROUND_TIMEWARP" => Cow::Borrowed("BATTLEGROUND_TIMEWARP"),
        "BATTLEGROUND_TIMEWARP_PASSIVE" => Cow::Borrowed("BATTLEGROUND_TIMEWARP_PASSIVE"),
        "BATTLEGROUND_SPELL" => Cow::Borrowed("BATTLEGROUND_SPELL"),
        "SPELL" => Cow::Borrowed("SPELL"),
        "GAME_MODE_BUTTON" => Cow::Borrowed("GAME_MODE_BUTTON"),
        "MOVE_MINION_HOVER_TARGET" => Cow::Borrowed("MOVE_MINION_HOVER_TARGET"),
        "INVALID" => Cow::Borrowed("INVALID"),
        "PLAYER" => Cow::Borrowed("PLAYER"),
        "GAME" => Cow::Borrowed("GAME"),
        other => Cow::Owned(other.to_owned()),
    }
}

#[inline]
fn intern_zone(value: &str) -> Cow<'static, str> {
    match value {
        "PLAY" => Cow::Borrowed("PLAY"),
        "HAND" => Cow::Borrowed("HAND"),
        "DECK" => Cow::Borrowed("DECK"),
        "GRAVEYARD" => Cow::Borrowed("GRAVEYARD"),
        "REMOVEDFROMGAME" => Cow::Borrowed("REMOVEDFROMGAME"),
        "SETASIDE" => Cow::Borrowed("SETASIDE"),
        "SECRET" => Cow::Borrowed("SECRET"),
        other => Cow::Owned(other.to_owned()),
    }
}

#[inline]
fn is_live_local_sim_tag(tag: &str) -> bool {
    matches!(
        tag,
        "ZONE"
            | "ZONE_POSITION"
            | "CONTROLLER"
            | "ATK"
            | "HEALTH"
            | "DAMAGE"
            | "ARMOR"
            | "PREMIUM"
            | "PLAYER_TECH_LEVEL"
            | "TECH_LEVEL"
            | "ATTACHED"
            | "TAG_SCRIPT_DATA_NUM_1"
            | "TAG_SCRIPT_DATA_NUM_2"
            | "CARDRACE"
            | "200"
            | "BACON_COMBAT_DAMAGE_CAP"
            | "BACON_COMBAT_DAMAGE_CAP_ENABLED"
            | "HERO_ENTITY"
            | "CARDTYPE"
            | "NUM_SPELLS_PLAYED_THIS_GAME"
            | "3809"
            | "3088"
            | "4768"
    ) || keyword_index(tag).is_some()
        || scaling_tag_name(tag).is_some()
}

fn clock_ms(clock: &str) -> Option<u32> {
    let (hours, parts) = clock.split_once(':')?;
    let (minutes, seconds) = parts.split_once(':')?;
    let (seconds, fraction) = seconds.split_once('.').unwrap_or((seconds, ""));
    let (hours, minutes, seconds) = (
        hours.parse::<u32>().ok()?,
        minutes.parse::<u32>().ok()?,
        seconds.parse::<u32>().ok()?,
    );
    if hours > 23 || minutes > 59 || seconds > 59 {
        return None;
    }
    let mut milliseconds = 0;
    for (digit, factor) in fraction.bytes().take(3).zip([100, 10, 1]) {
        milliseconds += u32::from(digit.checked_sub(b'0').filter(|&digit| digit <= 9)?) * factor;
    }
    Some(((hours * 60 + minutes) * 60 + seconds) * 1000 + milliseconds)
}

fn immediate_trigger_kind(
    entity: &Entity,
    trigger_keyword: Option<&str>,
) -> Option<ImmediateTriggerKind> {
    let card = entity.card.as_deref()?;
    if card == "TB_BaconShop_HP_069" {
        Some(ImmediateTriggerKind::Wingmen)
    } else if trigger_keyword == Some("AVENGE") && matches!(card, "BG34_403" | "BG34_403_G") {
        Some(ImmediateTriggerKind::TycoonAvenge)
    } else if matches!(
        card,
        "BG22_HERO_000p_Alt"
            | "BG22_HERO_305p"
            | "BG28_641"
            | "BG30_MagicItem_407"
            | "BG32_201"
            | "BG32_201_G"
            | "BG33_370"
            | "BG33_370_G"
            | "BG33_371"
            | "BG33_371_G"
            | "BG33_Reward_003"
            | "BG34_630"
            | "BG34_630_G"
            | "BG35_MagicItem_714"
            | "BG36_849"
            | "BG36_849_G"
            | "BGS_061"
            | "TB_BaconUps_141"
    ) {
        Some(ImmediateTriggerKind::Direct)
    } else {
        None
    }
}

#[derive(Default)]
pub(crate) struct Entity {
    pub(crate) timeout: Option<u16>,
    pub(crate) card: Option<String>,
    pub(crate) card_type: Option<Cow<'static, str>>,
    pub(crate) zone: Option<Cow<'static, str>>,
    pub(crate) seat: Option<u8>,
    pub(crate) player_id: Option<u8>,
    pub(crate) in_play: Option<bool>,
    pub(crate) set_aside: bool,
    pub(crate) attached: Option<u32>,
    pub(crate) counter: Option<u32>,
    pub(crate) counter2: Option<u32>,
    pub(crate) position: Option<u8>,
    pub(crate) attack: Option<i32>,
    pub(crate) health: Option<i32>,
    pub(crate) damage: Option<i32>,
    pub(crate) armor: Option<i32>,
    pub(crate) damage_cap: Option<u8>,
    pub(crate) damage_cap_enabled: Option<bool>,
    pub(crate) is_minion: bool,
    pub(crate) is_hero: bool,
    pub(crate) is_hp_quest_reward: bool,
    pub(crate) is_timewarp: bool,
    pub(crate) is_timewarp_passive: bool,
    pub(crate) race: Option<&'static str>,
    pub(crate) hidden: bool,
    pub(crate) keywords: u16,
    pub(crate) golden: Option<bool>,
    pub(crate) hero_id: Option<u32>,
    pub(crate) tier: Option<u8>,
    pub(crate) leaderboard_place: Option<u8>,
    pub(crate) next_opponent: Option<u8>,
    pub(crate) triples: Option<u16>,
    pub(crate) ghostly: Option<bool>,
    pub(crate) play_state: Option<bool>,
    pub(crate) combat_proxy_round: Option<u32>,
    pub(crate) discover_option: bool,
    pub(crate) combat_seat: Option<u8>,
    pub(crate) team_id: Option<u8>,
    pub(crate) gold: Option<i32>,
    pub(crate) gold_spent: Option<i32>,
    pub(crate) temp_gold: Option<i32>,
    pub(crate) scaling: BTreeMap<&'static str, i32>,
    pub(crate) tags: BTreeMap<Box<str>, Box<str>>,
}

impl Entity {
    fn is_kel_thuzad(&self) -> bool {
        self.card.as_deref() == Some("TB_BaconShop_HERO_KelThuzad")
            || self
                .tags
                .get("BACON_IS_KEL_THUZAD")
                .is_some_and(|value| &**value == "1")
    }

    fn blood_gem(&self) -> Option<BloodGem> {
        // Real logs report 0-based bonus offsets on BACON_BLOODGEMBUFF* (including trinket auras)
        // and omit zero tags, so BG26_159pe takes priority in fighter_for_seat while this
        // helper preserves legacy fixture fallback behavior.
        let get = |tag| u32::try_from(*self.scaling.get(tag)?).ok();
        let attack = get("BACON_BLOODGEMBUFFATKVALUE")?;
        let health = get("BACON_BLOODGEMBUFFHEALTHVALUE")?;
        // The client can clear both display tags to zero when changing combat views.
        (attack > 0 && health > 0).then_some(BloodGem { attack, health })
    }

    fn is_board_minion(&self, seat: u8) -> bool {
        self.position
            .is_some_and(|position| (1..=7).contains(&position))
            && self.is_minion
            && self.seat == Some(seat)
            && self.in_play == Some(true)
            && !self.hidden
    }
    fn remaining_health(&self) -> Option<i32> {
        self.health
            .map(|health| health.saturating_sub(self.damage.unwrap_or_default()))
    }

    fn effective_health(&self) -> Option<i32> {
        self.remaining_health()
            .map(|health| health.saturating_add(self.armor.unwrap_or_default()))
    }

    fn positive_effective_health(&self) -> Option<u16> {
        self.effective_health()
            .and_then(|health| u16::try_from(health).ok())
            .filter(|&health| health > 0)
    }
}

fn canonical_tribe(value: &str) -> Option<&'static str> {
    match value {
        "ABERRATION" => Some("ABERRATION"),
        "BEAST" => Some("BEAST"),
        "DEMON" => Some("DEMON"),
        "DRAGON" => Some("DRAGON"),
        "ELEMENTAL" => Some("ELEMENTAL"),
        "MECHANICAL" => Some("MECHANICAL"),
        "MURLOC" => Some("MURLOC"),
        "NAGA" => Some("NAGA"),
        "PIRATE" => Some("PIRATE"),
        "QUILBOAR" => Some("QUILBOAR"),
        "UNDEAD" => Some("UNDEAD"),
        _ => None,
    }
}

fn is_tier7_anomaly(card_id: &str) -> bool {
    matches!(card_id, "BG27_Anomaly_504" | "BG27_Anomaly_717")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ingest_lines(tracker: &mut Tracker, lines: &str) {
        for line in lines.lines() {
            let (method, line) = match line.split_once(':') {
                Some(("game", value)) => ("DebugPrintGame", value),
                _ => ("DebugPrintPower", line),
            };
            tracker.ingest(format!("D 10:01:01.000000 GameState.{method}() - {line}").as_bytes());
        }
    }

    #[test]
    fn collects_sorted_canonical_active_tribes_and_tier7_flags() {
        let mut tracker = Tracker::default();
        ingest_lines(
            &mut tracker,
            "CREATE_GAME
GameEntity EntityID=1
Player EntityID=2 PlayerID=1
Player EntityID=3 PlayerID=2
game:GameType=GT_BATTLEGROUNDS
game:PlayerID=1, PlayerName=Local#1
FULL_ENTITY - Creating ID=10 CardID=BG27_Anomaly_504
FULL_ENTITY - Creating ID=11 CardID=BG_MINION_1
tag=CARDRACE value=UNDEAD
tag=CARDTYPE value=MINION
FULL_ENTITY - Creating ID=12 CardID=BG_MINION_2
tag=CARDTYPE value=MINION
tag=CARDRACE value=BEAST
FULL_ENTITY - Creating ID=13 CardID=BG_AMALGAM
tag=CARDTYPE value=MINION
tag=CARDRACE value=ALL
FULL_ENTITY - Creating ID=14 CardID=BG_BAD
tag=CARDTYPE value=MINION
tag=CARDRACE value=INVALID
FULL_ENTITY - Creating ID=15 CardID=BG_SPELL
tag=CARDTYPE value=BATTLEGROUND_SPELL
tag=CARDRACE value=DEMON",
        );

        let snap = tracker.snapshot().unwrap();
        assert_eq!(snap.active_tribes, vec!["BEAST", "UNDEAD"]);
        assert!(snap.tier7_active);

        let mut max_tier_tracker = Tracker::default();
        ingest_lines(
            &mut max_tier_tracker,
            "CREATE_GAME
GameEntity EntityID=1
Player EntityID=2 PlayerID=1
game:GameType=GT_BATTLEGROUNDS
game:PlayerID=1, PlayerName=Local#1
TAG_CHANGE Entity=2 tag=BACON_MAX_PLAYER_TECH_LEVEL value=7",
        );
        assert!(max_tier_tracker.snapshot().unwrap().tier7_active);
    }

    #[test]
    fn hero_upgrades_and_triples_ignore_zero_to_one_and_combat_proxies() {
        let mut tracker = Tracker::default();
        ingest_lines(
            &mut tracker,
            "CREATE_GAME
GameEntity EntityID=1
Player EntityID=2 PlayerID=1
Player EntityID=3 PlayerID=2
game:GameType=GT_BATTLEGROUNDS
game:PlayerID=1, PlayerName=Local#1
FULL_ENTITY - Creating ID=40 CardID=BG_HERO_SCABBS_PREVIEW
tag=CARDTYPE value=HERO
tag=PLAYER_TECH_LEVEL value=0
TAG_CHANGE Entity=40 tag=PLAYER_TECH_LEVEL value=1
FULL_ENTITY - Creating ID=50 CardID=BG_HERO_RIVAL
tag=CARDTYPE value=HERO
tag=PLAYER_LEADERBOARD_PLACE value=2
tag=PLAYER_TECH_LEVEL value=1
tag=PLAYER_TRIPLES value=0
TAG_CHANGE Entity=GameEntity tag=TURN value=2
FULL_ENTITY - Creating ID=250 CardID=BG_HERO_RIVAL
tag=CARDTYPE value=HERO
tag=PLAYER_TECH_LEVEL value=1
tag=BACON_COMBAT_PHASE_HERO value=1
TAG_CHANGE Entity=250 tag=PLAYER_TECH_LEVEL value=2
TAG_CHANGE Entity=250 tag=PLAYER_TRIPLES value=1
TAG_CHANGE Entity=50 tag=PLAYER_TECH_LEVEL value=2
TAG_CHANGE Entity=50 tag=PLAYER_TRIPLES value=1",
        );

        let snap = tracker.snapshot().unwrap();
        assert_eq!(snap.upgrades.len(), 1);
        assert_eq!(snap.upgrades[0].entity_id, 50);
        assert_eq!(snap.upgrades[0].from_tier, Some(1));
        assert_eq!(snap.upgrades[0].to_tier, 2);
        assert_eq!(snap.triples.len(), 1);
        assert_eq!(snap.triples[0].entity_id, 50);
        assert_eq!(snap.lobby_heroes.len(), 1);
        assert_eq!(snap.lobby_heroes[0].tavern_tier, Some(2));
        assert_eq!(snap.lobby_heroes[0].triples, Some(1));
    }

    #[test]
    fn lookahead_backfills_opponent_lock_and_load_target_and_marks_resolved() {
        let mut log = String::from(
            "CREATE_GAME
GameEntity EntityID=1
Player EntityID=2 PlayerID=1
tag=HERO_ENTITY value=10
Player EntityID=3 PlayerID=9
game:GameType=GT_BATTLEGROUNDS
game:PlayerID=1, PlayerName=Local#1
FULL_ENTITY - Creating ID=10 CardID=BG_HERO_LOCAL
tag=CARDTYPE value=HERO
tag=CONTROLLER value=1
tag=ZONE value=PLAY
tag=HEALTH value=30
FULL_ENTITY - Creating ID=11 CardID=BG22_HERO_000
tag=CARDTYPE value=HERO
tag=CONTROLLER value=9
tag=ZONE value=PLAY
tag=HEALTH value=30
tag=BACON_COMBAT_PHASE_HERO value=1
FULL_ENTITY - Creating ID=13 CardID=BG22_HERO_000p_Alt
tag=CARDTYPE value=HERO_POWER
tag=CONTROLLER value=9
tag=ZONE value=PLAY
tag=CREATOR value=11
tag=TAG_SCRIPT_DATA_NUM_1 value=1
tag=TAG_SCRIPT_DATA_ENT_1 value=900
FULL_ENTITY - Creating ID=20 CardID=BG_FRIEND_1
tag=CARDTYPE value=MINION
tag=CONTROLLER value=1
tag=ZONE value=PLAY
tag=ZONE_POSITION value=1
tag=ATK value=10
tag=HEALTH value=10
",
        );
        for slot in 1..=7 {
            let id = 30 + slot;
            log.push_str(&format!(
                "FULL_ENTITY - Creating ID={id} CardID=BG_OPP_{slot}
tag=CARDTYPE value=MINION
tag=CONTROLLER value=9
tag=ZONE value=PLAY
tag=ZONE_POSITION value={slot}
tag=ATK value=2
tag=HEALTH value=2
"
            ));
        }
        log.push_str(
            "TAG_CHANGE Entity=GameEntity tag=TURN value=1
TAG_CHANGE Entity=GameEntity tag=TURN value=2
TAG_CHANGE Entity=11 tag=BACON_COMBAT_PHASE_HERO value=1
TAG_CHANGE Entity=GameEntity tag=STEP value=MAIN_START
BLOCK_START BlockType=ATTACK Entity=20 EffectCardId= Target=31 SubOption=-1
BLOCK_END
BLOCK_START BlockType=TRIGGER Entity=13 EffectCardId= Target=0 SubOption=-1
FULL_ENTITY - Creating ID=50 CardID=BG36_116
tag=CARDTYPE value=MINION
tag=CONTROLLER value=9
tag=ZONE value=PLAY
tag=ZONE_POSITION value=1
tag=ATK value=8
tag=HEALTH value=9
tag=DIVINE_SHIELD value=1
tag=CREATOR value=13
tag=COPIED_FROM_ENTITY_ID value=900
FULL_ENTITY - Creating ID=51 CardID=BG_BUFF_ENCHANT
tag=CARDTYPE value=ENCHANTMENT
tag=CONTROLLER value=9
tag=ZONE value=PLAY
tag=ATTACHED value=50
TAG_CHANGE Entity=50 tag=DAMAGE value=9
BLOCK_END
TAG_CHANGE Entity=GameEntity tag=TURN value=3",
        );

        let mut tracker = Tracker::default();
        ingest_lines(&mut tracker, &log);
        let fight = &tracker.fights()[0];
        assert!(fight.combat_resolved);
        assert!(fight.lookahead_revision >= 1);
        let start_opp = &fight
            .start
            .as_ref()
            .unwrap()
            .snapshot
            .as_ref()
            .unwrap()
            .opposing;
        let saved = start_opp.entity_by_id(900).unwrap();
        assert_eq!(saved.card_id.as_deref(), Some("BG36_116"));
        assert_eq!(saved.zone.as_deref(), Some("SETASIDE"));
        assert_eq!(saved.tag_i64("ATK"), Some(8));
        assert_eq!(saved.tag_i64("HEALTH"), Some(9));
        assert_eq!(saved.tag_i64("DIVINE_SHIELD"), Some(1));
        assert!(saved.tag_i64("DAMAGE").is_none());
    }

    #[test]
    fn lookahead_backfills_revealed_hand_and_secret_while_keeping_unrevealed_hidden() {
        let log = "CREATE_GAME
GameEntity EntityID=1
Player EntityID=2 PlayerID=1
tag=HERO_ENTITY value=10
Player EntityID=3 PlayerID=9
game:GameType=GT_BATTLEGROUNDS
game:PlayerID=1, PlayerName=Local#1
FULL_ENTITY - Creating ID=10 CardID=BG_HERO_LOCAL
tag=CARDTYPE value=HERO
tag=CONTROLLER value=1
tag=ZONE value=PLAY
tag=HEALTH value=30
FULL_ENTITY - Creating ID=11 CardID=BG_HERO_OPP
tag=CARDTYPE value=HERO
tag=CONTROLLER value=9
tag=ZONE value=PLAY
tag=HEALTH value=30
tag=BACON_COMBAT_PHASE_HERO value=1
FULL_ENTITY - Creating ID=20 CardID=BG_FRIEND_1
tag=CARDTYPE value=MINION
tag=CONTROLLER value=1
tag=ZONE value=PLAY
tag=ZONE_POSITION value=1
tag=ATK value=10
tag=HEALTH value=10
FULL_ENTITY - Creating ID=31 CardID=BG26_050
tag=CARDTYPE value=MINION
tag=CONTROLLER value=9
tag=ZONE value=PLAY
tag=ZONE_POSITION value=1
tag=ATK value=3
tag=HEALTH value=3
FULL_ENTITY - Creating ID=91 CardID=
tag=CONTROLLER value=9
tag=ZONE value=HAND
FULL_ENTITY - Creating ID=92 CardID=
tag=CONTROLLER value=9
tag=ZONE value=HAND
FULL_ENTITY - Creating ID=95 CardID=DEMO_SECRET
tag=CARDTYPE value=SPELL
tag=CONTROLLER value=9
tag=ZONE value=HAND
HIDE_ENTITY - Entity=95 tag=ZONE value=SECRET
FULL_ENTITY - Creating ID=96 CardID=DEMO_SECRET_2
tag=CARDTYPE value=SPELL
tag=CONTROLLER value=9
tag=ZONE value=HAND
HIDE_ENTITY - Entity=96 tag=ZONE value=SECRET
TAG_CHANGE Entity=GameEntity tag=TURN value=1
TAG_CHANGE Entity=GameEntity tag=TURN value=2
TAG_CHANGE Entity=11 tag=BACON_COMBAT_PHASE_HERO value=1
TAG_CHANGE Entity=GameEntity tag=STEP value=MAIN_START
BLOCK_START BlockType=ATTACK Entity=20 EffectCardId= Target=31 SubOption=-1
BLOCK_END
BLOCK_START BlockType=TRIGGER Entity=31 EffectCardId= Target=0 SubOption=-1
SHOW_ENTITY - Updating Entity=91 CardID=BG26_055
tag=CARDTYPE value=MINION
tag=CONTROLLER value=9
tag=ZONE value=PLAY
tag=ATK value=7
tag=HEALTH value=8
SHOW_ENTITY - Updating Entity=95 CardID=TB_Bacon_Secrets_07
tag=CARDTYPE value=SPELL
tag=CONTROLLER value=9
tag=ZONE value=GRAVEYARD
BLOCK_END
BLOCK_START BlockType=ATTACK Entity=10 EffectCardId= Target=11 SubOption=-1
TAG_CHANGE Entity=GameEntity tag=PROPOSED_DEFENDER value=11
TAG_CHANGE Entity=11 tag=DAMAGE value=5
BLOCK_END";

        let mut tracker = Tracker::default();
        ingest_lines(&mut tracker, log);
        let fight = &tracker.fights()[0];
        assert!(fight.combat_resolved);
        assert_eq!(fight.observed_damage, Some(5));
        assert!(fight.lookahead_revision >= 1);

        let start_opp = &fight
            .start
            .as_ref()
            .unwrap()
            .snapshot
            .as_ref()
            .unwrap()
            .opposing;
        let revealed_hand = start_opp.entity_by_id(91).unwrap();
        assert_eq!(revealed_hand.card_id.as_deref(), Some("BG26_055"));
        assert_eq!(revealed_hand.zone.as_deref(), Some("HAND"));
        assert_eq!(revealed_hand.tag_i64("ATK"), Some(7));

        let unrevealed_hand = start_opp.entity_by_id(92).unwrap();
        assert_eq!(unrevealed_hand.card_id, None);
        assert_eq!(unrevealed_hand.zone.as_deref(), Some("HAND"));

        let triggered_secret = start_opp.entity_by_id(95).unwrap();
        assert_eq!(
            triggered_secret.card_id.as_deref(),
            Some("TB_Bacon_Secrets_07")
        );
        assert_eq!(triggered_secret.zone.as_deref(), Some("SECRET"));

        let untriggered_secret = start_opp.entity_by_id(96).unwrap();
        assert_eq!(untriggered_secret.card_id, None);
        assert_eq!(untriggered_secret.zone.as_deref(), Some("SECRET"));
    }

    #[test]
    fn lookahead_updates_revealed_hand_stats_before_block_end_and_ignores_combat_damage() {
        let log = "CREATE_GAME
GameEntity EntityID=1
Player EntityID=2 PlayerID=1
tag=HERO_ENTITY value=10
Player EntityID=3 PlayerID=9
game:GameType=GT_BATTLEGROUNDS
game:PlayerID=1, PlayerName=Local#1
FULL_ENTITY - Creating ID=10 CardID=BG_HERO_LOCAL
tag=CARDTYPE value=HERO
tag=CONTROLLER value=1
tag=ZONE value=PLAY
tag=HEALTH value=30
FULL_ENTITY - Creating ID=11 CardID=BG_HERO_OPP
tag=CARDTYPE value=HERO
tag=CONTROLLER value=9
tag=ZONE value=PLAY
tag=HEALTH value=30
FULL_ENTITY - Creating ID=20 CardID=BG_LOCAL_M
tag=CARDTYPE value=MINION
tag=CONTROLLER value=1
tag=ZONE value=PLAY
tag=ZONE_POSITION value=1
tag=ATK value=4
tag=HEALTH value=4
FULL_ENTITY - Creating ID=31 CardID=BG27_556
tag=CARDTYPE value=MINION
tag=CONTROLLER value=9
tag=ZONE value=PLAY
tag=ZONE_POSITION value=1
tag=ATK value=14
tag=HEALTH value=15
FULL_ENTITY - Creating ID=21988 CardID=
tag=CONTROLLER value=9
tag=ZONE value=HAND
TAG_CHANGE Entity=GameEntity tag=TURN value=1
TAG_CHANGE Entity=GameEntity tag=TURN value=2
TAG_CHANGE Entity=11 tag=BACON_COMBAT_PHASE_HERO value=1
TAG_CHANGE Entity=GameEntity tag=STEP value=MAIN_START
BLOCK_START BlockType=ATTACK Entity=20 EffectCardId= Target=31 SubOption=-1
BLOCK_END
BLOCK_START BlockType=TRIGGER Entity=31 EffectCardId= Target=0 SubOption=-1
FULL_ENTITY - Creating ID=23058 CardID=
tag=ZONE value=SETASIDE
tag=CONTROLLER value=9
SHOW_ENTITY - Updating Entity=23058 CardID=BG33_318_G
tag=CONTROLLER value=9
tag=CARDTYPE value=MINION
tag=ZONE value=PLAY
tag=ATK value=2
tag=HEALTH value=20
tag=COPIED_FROM_ENTITY_ID value=21988
tag=VENOMOUS value=1
SHOW_ENTITY - Updating Entity=23059 CardID=BG28_888e
tag=CONTROLLER value=9
tag=CARDTYPE value=ENCHANTMENT
tag=ATTACHED value=23058
tag=ZONE value=PLAY
TAG_CHANGE Entity=23058 tag=ATK value=90
TAG_CHANGE Entity=23058 tag=HEALTH value=87
BLOCK_END
BLOCK_START BlockType=ATTACK Entity=23058 EffectCardId= Target=20 SubOption=-1
TAG_CHANGE Entity=23058 tag=ATK value=0
TAG_CHANGE Entity=23058 tag=HEALTH value=1
TAG_CHANGE Entity=23058 tag=DAMAGE value=87
BLOCK_END";

        let mut tracker = Tracker::default();
        ingest_lines(&mut tracker, log);
        let fight = &tracker.fights()[0];
        let start_opp = &fight
            .start
            .as_ref()
            .unwrap()
            .snapshot
            .as_ref()
            .unwrap()
            .opposing;
        let hand_ent = start_opp.entity_by_id(21988).expect("hand entity 21988");
        assert_eq!(hand_ent.card_id.as_deref(), Some("BG33_318_G"));
        assert_eq!(hand_ent.zone.as_deref(), Some("HAND"));
        assert_eq!(hand_ent.tag_i64("ATK"), Some(90));
        assert_eq!(hand_ent.tag_i64("HEALTH"), Some(87));
        assert_eq!(hand_ent.tag_i64("VENOMOUS"), Some(1));
    }

    #[test]
    fn power_task_list_tracks_visual_phase_lag_behind_game_state() {
        let mut tracker = Tracker::default();
        let setup = [
            "D 15:34:30.0000000 GameState.DebugPrintPower() - CREATE_GAME",
            "D 15:34:30.0000001 GameState.DebugPrintPower() - GameEntity EntityID=1",
            "D 15:34:30.0000002 GameState.DebugPrintPower() - Player EntityID=2 PlayerID=1",
            "D 15:34:30.0000003 GameState.DebugPrintGame() - GameType=GT_BATTLEGROUNDS",
            "D 15:34:37.9148358 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=12",
            "D 15:34:37.9420266 PowerTaskList.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=12",
            "D 15:34:39.0832467 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=13",
            "D 15:34:39.4005189 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=STEP value=MAIN_ACTION",
        ];
        for line in setup {
            tracker.ingest(line.as_bytes());
        }
        let snap1 = tracker.snapshot().expect("snapshot during animation lag");
        assert_eq!(snap1.phase, Phase::Recruit);
        assert_eq!(snap1.visual_phase, Some(Phase::Combat));

        // Non-GameEntity PowerTaskList lines still do not affect state or phase.
        assert_eq!(
            tracker.ingest(
                b"D 15:34:40.0000000 PowerTaskList.DebugPrintPower() - TAG_CHANGE Entity=2 tag=ATK value=99"
            ),
            Change::None
        );

        // Once visual animation catches up in PowerTaskList, visual_phase switches to Recruit.
        assert_eq!(
            tracker.ingest(
                b"D 15:35:07.2973995 PowerTaskList.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=13"
            ),
            Change::Phase
        );
        let snap2 = tracker.snapshot().expect("snapshot after animation");
        assert_eq!(snap2.visual_phase, Some(Phase::Recruit));
    }

    #[test]
    fn visual_leaderboard_preserves_pre_combat_order_until_power_task_list_catches_up() {
        let mut tracker = Tracker::default();
        let setup = [
            "D 21:14:00.0000000 GameState.DebugPrintPower() - CREATE_GAME",
            "D 21:14:00.0000001 GameState.DebugPrintPower() - GameEntity EntityID=1",
            "D 21:14:00.0000002 GameState.DebugPrintPower() - Player EntityID=2 PlayerID=1",
            "D 21:14:00.0000003 GameState.DebugPrintPower() - Player EntityID=3 PlayerID=2",
            "D 21:14:00.0000004 GameState.DebugPrintGame() - GameType=GT_BATTLEGROUNDS",
            "D 21:14:00.0000005 GameState.DebugPrintGame() - PlayerID=1, PlayerName=Local",
            "D 21:14:01.0000000 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=17",
            "D 21:14:01.0000001 PowerTaskList.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=17",
            "D 21:14:01.0000010 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=101 CardID=TB_BaconShop_HERO_42",
            "D 21:14:01.0000011 GameState.DebugPrintPower() -     tag=CARDTYPE value=HERO",
            "D 21:14:01.0000012 GameState.DebugPrintPower() -     tag=CONTROLLER value=1",
            "D 21:14:01.0000013 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 21:14:01.0000014 GameState.DebugPrintPower() -     tag=PLAYER_LEADERBOARD_PLACE value=2",
            "D 21:14:01.0000015 GameState.DebugPrintPower() - TAG_CHANGE Entity=2 tag=HERO_ENTITY value=101",
            "D 21:14:01.0000020 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=102 CardID=BG31_HERO_802",
            "D 21:14:01.0000021 GameState.DebugPrintPower() -     tag=CARDTYPE value=HERO",
            "D 21:14:01.0000022 GameState.DebugPrintPower() -     tag=CONTROLLER value=2",
            "D 21:14:01.0000023 GameState.DebugPrintPower() -     tag=ZONE value=SETASIDE",
            "D 21:14:01.0000024 GameState.DebugPrintPower() -     tag=PLAYER_LEADERBOARD_PLACE value=4",
            "D 21:14:01.0000025 GameState.DebugPrintPower() - TAG_CHANGE Entity=3 tag=HERO_ENTITY value=102",
            // Combat starts (TURN=18) -> GameState quickly reorders places post-combat and moves to TURN=19.
            "D 21:14:48.7625546 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=18",
            "D 21:14:50.9385427 PowerTaskList.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=18",
            "D 21:14:51.7747051 GameState.DebugPrintPower() - TAG_CHANGE Entity=101 tag=PLAYER_LEADERBOARD_PLACE value=4",
            "D 21:14:51.7818073 GameState.DebugPrintPower() - TAG_CHANGE Entity=102 tag=PLAYER_LEADERBOARD_PLACE value=2",
            "D 21:14:52.3301631 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=19",
        ];
        for line in setup {
            tracker.ingest(line.as_bytes());
        }
        let during_anim = tracker.snapshot().expect("snapshot during combat lag");
        assert_eq!(during_anim.phase, Phase::Recruit);
        assert_eq!(during_anim.visual_phase, Some(Phase::Combat));
        let h101 = during_anim
            .lobby_heroes
            .iter()
            .find(|h| h.entity_id == 101)
            .unwrap();
        let h102 = during_anim
            .lobby_heroes
            .iter()
            .find(|h| h.entity_id == 102)
            .unwrap();
        assert_eq!(h101.leaderboard_place, 4);
        assert_eq!(h101.visual_leaderboard_place, Some(2));
        assert_eq!(h102.leaderboard_place, 2);
        assert_eq!(h102.visual_leaderboard_place, Some(4));

        // PowerTaskList catches up to TURN=19 -> visual_leaderboard_place clears.
        assert_eq!(
            tracker.ingest(
                b"D 21:15:33.4642725 PowerTaskList.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=19"
            ),
            Change::Phase
        );
        let caught_up = tracker.snapshot().expect("snapshot after visual recruit");
        assert!(
            caught_up
                .lobby_heroes
                .iter()
                .all(|h| h.visual_leaderboard_place.is_none())
        );

        // Next combat: GameState finishes TURN=20, reorders places, and jumps to TURN=21 BEFORE PowerTaskList emits TURN=20.
        for line in [
            "D 21:17:22.5711369 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=20",
            "D 21:17:25.3592982 GameState.DebugPrintPower() - TAG_CHANGE Entity=101 tag=PLAYER_LEADERBOARD_PLACE value=2",
            "D 21:17:25.3709747 GameState.DebugPrintPower() - TAG_CHANGE Entity=102 tag=PLAYER_LEADERBOARD_PLACE value=4",
            "D 21:17:25.7672088 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=21",
        ] {
            tracker.ingest(line.as_bytes());
        }
        let fast_lag = tracker
            .snapshot()
            .expect("snapshot when GameState outran PowerTaskList TURN=20");
        assert_eq!(fast_lag.phase, Phase::Recruit);
        let h101_lag = fast_lag
            .lobby_heroes
            .iter()
            .find(|h| h.entity_id == 101)
            .unwrap();
        let h102_lag = fast_lag
            .lobby_heroes
            .iter()
            .find(|h| h.entity_id == 102)
            .unwrap();
        assert_eq!(h101_lag.leaderboard_place, 2);
        assert_eq!(h101_lag.visual_leaderboard_place, Some(4));
        assert_eq!(h102_lag.leaderboard_place, 4);
        assert_eq!(h102_lag.visual_leaderboard_place, Some(2));

        // Even if visual_phase stays Recruit, PowerTaskList TURN=21 catching up returns Change::Phase and clears visual_leaderboard_place.
        assert_eq!(
            tracker.ingest(
                b"D 21:18:09.2363588 PowerTaskList.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=21"
            ),
            Change::Phase
        );
        let resolved = tracker.snapshot().expect("snapshot after PTL TURN=21");
        assert!(
            resolved
                .lobby_heroes
                .iter()
                .all(|h| h.visual_leaderboard_place.is_none())
        );
    }

    #[test]
    fn indented_power_task_list_tracks_visual_combat_and_complete() {
        let mut tracker = Tracker::default();
        let setup = [
            "D 19:59:10.0000000 GameState.DebugPrintPower() - CREATE_GAME",
            "D 19:59:10.0000001 GameState.DebugPrintPower() - GameEntity EntityID=1",
            "D 19:59:10.0000002 GameState.DebugPrintPower() - Player EntityID=2 PlayerID=1",
            "D 19:59:10.0000003 GameState.DebugPrintGame() - GameType=GT_BATTLEGROUNDS",
            "D 19:59:13.4787362 GameState.DebugPrintPower() -     TAG_CHANGE Entity=GameEntity tag=TURN value=14",
            "D 19:59:14.3120446 PowerTaskList.DebugPrintPower() -     TAG_CHANGE Entity=GameEntity tag=TURN value=14",
            "D 19:59:15.2216618 GameState.DebugPrintPower() -     TAG_CHANGE Entity=GameEntity tag=TURN value=15",
            "D 19:59:15.2354007 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=STEP value=MAIN_START_TRIGGERS",
        ];
        for line in setup {
            tracker.ingest(line.as_bytes());
        }
        let snap1 = tracker
            .snapshot()
            .expect("snapshot during indented combat lag");
        assert_eq!(snap1.phase, Phase::Recruit);
        assert_eq!(snap1.visual_phase, Some(Phase::Combat));

        assert_eq!(
            tracker.ingest(
                b"D 19:59:59.6684093 PowerTaskList.DebugPrintPower() -     TAG_CHANGE Entity=GameEntity tag=TURN value=15"
            ),
            Change::Phase
        );
        let snap2 = tracker
            .snapshot()
            .expect("snapshot after indented visual recruit");
        assert_eq!(snap2.visual_phase, Some(Phase::Recruit));

        assert_eq!(
            tracker.ingest(
                b"D 19:59:59.9999999 PowerTaskList.DebugPrintPower() -     TAG_CHANGE Entity=GameEntity tag=STATE value=COMPLETE"
            ),
            Change::Phase
        );
        let snap3 = tracker
            .snapshot()
            .expect("snapshot after indented visual complete");
        assert_eq!(snap3.visual_phase, Some(Phase::GameOver));
    }

    #[test]
    fn discover_hero_clones_are_excluded_from_lobby_heroes_upgrades_and_triples() {
        let mut tracker = Tracker::default();
        let setup = [
            "D 20:20:00.0000000 GameState.DebugPrintPower() - CREATE_GAME",
            "D 20:20:00.0000001 GameState.DebugPrintPower() - GameEntity EntityID=1",
            "D 20:20:00.0000002 GameState.DebugPrintPower() - Player EntityID=2 PlayerID=1",
            "D 20:20:00.0000003 GameState.DebugPrintGame() - GameType=GT_BATTLEGROUNDS",
            "D 20:20:00.0000004 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=3",
            "D 20:20:00.0000005 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=93 CardID=BG20_HERO_202_SKIN_A",
            "D 20:20:00.0000006 GameState.DebugPrintPower() - tag=CARDTYPE value=HERO",
            "D 20:20:00.0000007 GameState.DebugPrintPower() - tag=PLAYER_LEADERBOARD_PLACE value=1",
            "D 20:20:00.0000008 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=171 CardID=BG31_HERO_003",
            "D 20:20:00.0000009 GameState.DebugPrintPower() - tag=CARDTYPE value=HERO",
            "D 20:20:00.0000010 GameState.DebugPrintPower() - tag=PLAYER_LEADERBOARD_PLACE value=2",
            "D 20:20:00.0000011 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=187 CardID=TB_BaconShop_HERO_42",
            "D 20:20:00.0000012 GameState.DebugPrintPower() - tag=CARDTYPE value=HERO",
            "D 20:20:00.0000013 GameState.DebugPrintPower() - tag=PLAYER_LEADERBOARD_PLACE value=3",
            "D 20:20:00.0000014 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=126 CardID=BG33_HERO_001",
            "D 20:20:00.0000015 GameState.DebugPrintPower() - tag=CARDTYPE value=HERO",
            "D 20:20:00.0000016 GameState.DebugPrintPower() - tag=PLAYER_LEADERBOARD_PLACE value=4",
            "D 20:20:00.0000017 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=139 CardID=TB_BaconShop_HERO_41_SKIN_E",
            "D 20:20:00.0000018 GameState.DebugPrintPower() - tag=CARDTYPE value=HERO",
            "D 20:20:00.0000019 GameState.DebugPrintPower() - tag=PLAYER_LEADERBOARD_PLACE value=5",
            // Discover clone from Turn 2 copying place 3 and place 1 before moving to GRAVEYARD.
            "D 20:22:49.0049916 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=1957 CardID=TB_BaconShop_HERO_67",
            "D 20:22:49.0049916 GameState.DebugPrintPower() - tag=CARDTYPE value=HERO",
            "D 20:22:49.0049916 GameState.DebugPrintPower() - tag=ZONE value=SETASIDE",
            "D 20:22:49.0049916 GameState.DebugPrintPower() - TAG_CHANGE Entity=1957 tag=PLAYER_LEADERBOARD_PLACE value=3",
            "D 20:22:49.0049916 GameState.DebugPrintPower() - TAG_CHANGE Entity=1957 tag=PLAYER_TECH_LEVEL value=2",
            "D 20:22:49.0049916 GameState.DebugPrintPower() - TAG_CHANGE Entity=1957 tag=PLAYER_TRIPLES value=1",
            "D 20:22:49.0049916 GameState.DebugPrintPower() - TAG_CHANGE Entity=1957 tag=COPIED_FROM_ENTITY_ID value=156",
            "D 20:22:49.0049916 GameState.DebugPrintPower() - TAG_CHANGE Entity=1957 tag=WAS_DISCOVER_OPTION value=1",
            "D 20:22:55.0000000 GameState.DebugPrintPower() - TAG_CHANGE Entity=1957 tag=ZONE value=GRAVEYARD",
            // Second copied clone without WAS_DISCOVER_OPTION moving to GRAVEYARD.
            "D 20:22:49.0050000 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=1958 CardID=BG33_HERO_001",
            "D 20:22:49.0050000 GameState.DebugPrintPower() - tag=CARDTYPE value=HERO",
            "D 20:22:49.0050000 GameState.DebugPrintPower() - tag=PLAYER_LEADERBOARD_PLACE value=1",
            "D 20:22:49.0050000 GameState.DebugPrintPower() - TAG_CHANGE Entity=1958 tag=COPIED_FROM_ENTITY_ID value=126",
            "D 20:22:55.0000001 GameState.DebugPrintPower() - TAG_CHANGE Entity=1958 tag=ZONE value=GRAVEYARD",
        ];
        for line in setup {
            tracker.ingest(line.as_bytes());
        }
        let snap = tracker.snapshot().expect("snapshot with discover clones");
        let places: Vec<(u8, u32, Option<&str>)> = snap
            .lobby_heroes
            .iter()
            .map(|h| (h.leaderboard_place, h.entity_id, h.card_id.as_deref()))
            .collect();
        assert_eq!(
            places,
            vec![
                (1, 93, Some("BG20_HERO_202_SKIN_A")),
                (2, 171, Some("BG31_HERO_003")),
                (3, 187, Some("TB_BaconShop_HERO_42")),
                (4, 126, Some("BG33_HERO_001")),
                (5, 139, Some("TB_BaconShop_HERO_41_SKIN_E")),
            ]
        );
        assert!(
            snap.upgrades.is_empty(),
            "discover clone must not log upgrade"
        );
        assert!(
            snap.triples.is_empty(),
            "discover clone must not log triple"
        );
    }

    #[test]
    fn recruit_local_reorder_and_stat_edits_bump_local_state_seq_and_snapshot() {
        let mut tracker = Tracker::default();
        let setup = [
            "D 15:34:30.0000000 GameState.DebugPrintPower() - CREATE_GAME",
            "D 15:34:30.0000001 GameState.DebugPrintPower() - GameEntity EntityID=1",
            "D 15:34:30.0000002 GameState.DebugPrintPower() - Player EntityID=2 PlayerID=1",
            "D 15:34:30.0000003 GameState.DebugPrintPower() - Player EntityID=3 PlayerID=2",
            "D 15:34:30.0000004 GameState.DebugPrintGame() - PlayerID=1, PlayerName=Hero#1234",
            "D 15:34:30.0000005 GameState.DebugPrintGame() - GameType=GT_BATTLEGROUNDS",
            "D 15:34:30.0000006 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=10 CardID=TB_BaconShop_HERO_18",
            "D 15:34:30.0000007 GameState.DebugPrintPower() - tag=CARDTYPE value=HERO",
            "D 15:34:30.0000008 GameState.DebugPrintPower() - tag=CONTROLLER value=1",
            "D 15:34:30.0000009 GameState.DebugPrintPower() - tag=ZONE value=PLAY",
            "D 15:34:30.0000010 GameState.DebugPrintPower() - tag=HEALTH value=40",
            "D 15:34:30.0000011 GameState.DebugPrintPower() - TAG_CHANGE Entity=2 tag=HERO_ENTITY value=10",
            "D 15:34:30.0000012 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=3",
            "D 15:34:30.0000013 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=20 CardID=BG21_015",
            "D 15:34:30.0000014 GameState.DebugPrintPower() - tag=CARDTYPE value=MINION",
            "D 15:34:30.0000015 GameState.DebugPrintPower() - tag=CONTROLLER value=1",
            "D 15:34:30.0000016 GameState.DebugPrintPower() - tag=ZONE value=PLAY",
            "D 15:34:30.0000017 GameState.DebugPrintPower() - tag=ZONE_POSITION value=1",
            "D 15:34:30.0000018 GameState.DebugPrintPower() - tag=ATK value=4",
            "D 15:34:30.0000019 GameState.DebugPrintPower() - tag=HEALTH value=5",
            "D 15:34:30.0000020 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=21 CardID=BG26_817",
            "D 15:34:30.0000021 GameState.DebugPrintPower() - tag=CARDTYPE value=MINION",
            "D 15:34:30.0000022 GameState.DebugPrintPower() - tag=CONTROLLER value=1",
            "D 15:34:30.0000023 GameState.DebugPrintPower() - tag=ZONE value=PLAY",
            "D 15:34:30.0000024 GameState.DebugPrintPower() - tag=ZONE_POSITION value=2",
            "D 15:34:30.0000025 GameState.DebugPrintPower() - tag=ATK value=6",
            "D 15:34:30.0000026 GameState.DebugPrintPower() - tag=HEALTH value=7",
        ];
        for line in setup {
            tracker.ingest(line.as_bytes());
        }

        let seq0 = tracker.local_state_seq();
        assert!(seq0 > 0);
        let live0 = tracker
            .live_friendly_state()
            .expect("live friendly state during Recruit");
        assert!(live0.side_snapshot.logged_entities.is_empty());
        assert_eq!(live0.board.len(), 2);
        assert_eq!(live0.board[0].entity_id, 20);
        assert_eq!(live0.board[0].attack, Some(4));

        // Reorder and buff first minion via Recruit TAG_CHANGE (returns Change::None, bumps seq)
        assert_eq!(
            tracker.ingest(
                b"D 15:34:35.0000001 GameState.DebugPrintPower() - TAG_CHANGE Entity=21 tag=ZONE_POSITION value=1"
            ),
            Change::None
        );
        assert_eq!(
            tracker.ingest(
                b"D 15:34:35.0000002 GameState.DebugPrintPower() - TAG_CHANGE Entity=20 tag=ZONE_POSITION value=2"
            ),
            Change::None
        );
        assert_eq!(
            tracker.ingest(
                b"D 15:34:35.0000003 GameState.DebugPrintPower() - TAG_CHANGE Entity=20 tag=ATK value=18"
            ),
            Change::None
        );
        assert_eq!(
            tracker.ingest(
                b"D 15:34:35.0000004 GameState.DebugPrintPower() - TAG_CHANGE Entity=20 tag=HEALTH value=22"
            ),
            Change::None
        );

        let seq1 = tracker.local_state_seq();
        assert!(seq1 > seq0);
        let live1 = tracker
            .live_friendly_state()
            .expect("updated live friendly state");
        assert!(live1.side_snapshot.logged_entities.is_empty());
        assert_eq!(live1.board[0].entity_id, 21);
        assert_eq!(live1.board[1].entity_id, 20);
        assert_eq!(live1.board[1].attack, Some(18));
        assert_eq!(live1.board[1].health, Some(22));
    }

    #[test]
    fn live_bg_counters_tracks_tags_enchantments_overconfidence_and_accordotron_combat_freeze() {
        let mut tracker = Tracker::default();
        let setup = [
            "D 15:34:00.0000001 GameState.DebugPrintPower() - CREATE_GAME",
            "D 15:34:00.0000002 GameState.DebugPrintPower() - GameEntity EntityID=1",
            "D 15:34:00.0000003 GameState.DebugPrintPower() - tag=4902 value=123456",
            "D 15:34:00.0000004 GameState.DebugPrintPower() - Player EntityID=2 PlayerID=1",
            "D 15:34:00.0000005 GameState.DebugPrintPower() - Player EntityID=3 PlayerID=2",
            "D 15:34:00.0000006 GameState.DebugPrintGame() - PlayerID=1, PlayerName=Local#1111",
            "D 15:34:00.0000007 GameState.DebugPrintGame() - GameType=GT_BATTLEGROUNDS",
            "D 15:34:00.0000008 GameState.DebugPrintPower() - TAG_CHANGE Entity=1 tag=TURN value=3",
            "D 15:34:00.0000009 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=10 CardID=TB_BaconShop_HERO_18",
            "D 15:34:00.0000010 GameState.DebugPrintPower() - tag=CONTROLLER value=1",
            "D 15:34:00.0000011 GameState.DebugPrintPower() - tag=CARDTYPE value=HERO",
            "D 15:34:00.0000012 GameState.DebugPrintPower() - TAG_CHANGE Entity=2 tag=HERO_ENTITY value=10",
            "D 15:34:00.0000013 GameState.DebugPrintPower() - TAG_CHANGE Entity=2 tag=TAVERN_SPELL_ATTACK_INCREASE value=8",
            "D 15:34:00.0000014 GameState.DebugPrintPower() - TAG_CHANGE Entity=2 tag=3990 value=8",
            "D 15:34:00.0000015 GameState.DebugPrintPower() - TAG_CHANGE Entity=2 tag=BACON_BLOODGEMBUFFATKVALUE value=3",
            "D 15:34:00.0000016 GameState.DebugPrintPower() - TAG_CHANGE Entity=2 tag=2827 value=3",
            "D 15:34:00.0000017 GameState.DebugPrintPower() - TAG_CHANGE Entity=2 tag=BACON_PLAYER_EXTRA_GOLD_NEXT_TURN value=0",
            "D 15:34:00.0000018 GameState.DebugPrintPower() - TAG_CHANGE Entity=2 tag=BACON_FREE_REFRESH_COUNT value=2",
            "D 15:34:00.0000019 GameState.DebugPrintPower() - TAG_CHANGE Entity=2 tag=4664 value=3",
            "D 15:34:00.0000020 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=30 CardID=BG28_884e",
            "D 15:34:00.0000021 GameState.DebugPrintPower() - tag=CONTROLLER value=1",
            "D 15:34:00.0000022 GameState.DebugPrintPower() - tag=ZONE value=PLAY",
            "D 15:34:00.0000023 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=31 CardID=BG26_147",
            "D 15:34:00.0000024 GameState.DebugPrintPower() - tag=CONTROLLER value=1",
            "D 15:34:00.0000025 GameState.DebugPrintPower() - tag=ZONE value=PLAY",
            "D 15:34:00.0000026 GameState.DebugPrintPower() - tag=CARDTYPE value=MINION",
            "D 15:34:00.0000027 GameState.DebugPrintPower() - tag=ZONE_POSITION value=1",
        ];
        for line in setup {
            tracker.ingest(line.as_bytes());
        }

        let counters = tracker.live_bg_counters();
        assert!(counters.in_bg_match);
        assert_eq!(counters.tavern_spells_buff, (8, 8));
        assert_eq!(counters.blood_gem_bonus, (3, 3));
        assert_eq!(counters.overconfidence_count, 1);
        assert_eq!(counters.accordotron_gold, 1);
        assert_eq!(counters.free_refreshes, 2);
        assert_eq!(counters.demon_fodder_next_refresh, 3);
        assert_eq!(counters.deity_dbf_id, Some(123456));

        // Transition to Combat: Accord-o-Tron count freezes even if replicated entities enter/exit play.
        tracker.ingest(
            b"D 15:34:10.0000001 GameState.DebugPrintPower() - TAG_CHANGE Entity=1 tag=TURN value=4",
        );
        tracker.ingest(
            b"D 15:34:10.0000002 GameState.DebugPrintPower() - TAG_CHANGE Entity=31 tag=ZONE value=SETASIDE",
        );
        assert_eq!(tracker.live_bg_counters().accordotron_gold, 1);
    }

    #[test]
    fn compact_completed_match_releases_entity_history_after_game_over() {
        let mut tracker = Tracker::default();
        let setup = [
            "D 15:34:00.0000001 GameState.DebugPrintPower() - CREATE_GAME",
            "D 15:34:00.0000002 GameState.DebugPrintPower() - GameEntity EntityID=1",
            "D 15:34:00.0000003 GameState.DebugPrintPower() - Player EntityID=2 PlayerID=1",
            "D 15:34:00.0000004 GameState.DebugPrintGame() - PlayerID=1, PlayerName=Hero#1234",
            "D 15:34:00.0000005 GameState.DebugPrintGame() - GameType=GT_BATTLEGROUNDS",
            "D 15:34:00.0000006 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=10 CardID=TB_BaconShop_HERO_18",
            "D 15:34:00.0000007 GameState.DebugPrintPower() - tag=CARDTYPE value=HERO",
            "D 15:34:00.0000008 GameState.DebugPrintPower() - tag=CONTROLLER value=1",
            "D 15:34:00.0000009 GameState.DebugPrintPower() - tag=ZONE value=PLAY",
            "D 15:34:00.0000010 GameState.DebugPrintPower() - TAG_CHANGE Entity=2 tag=HERO_ENTITY value=10",
            "D 15:34:00.0000011 GameState.DebugPrintPower() - TAG_CHANGE Entity=1 tag=TURN value=3",
        ];
        for line in setup {
            tracker.ingest(line.as_bytes());
        }
        assert!(!tracker.entities.is_empty());

        // Must be a no-op during active Recruit/Combat.
        tracker.compact_completed_match();
        assert!(!tracker.entities.is_empty());
        assert_eq!(tracker.match_number(), 1);
        assert_eq!(tracker.mode(), "GT_BATTLEGROUNDS");

        tracker.ingest(
            b"D 15:34:30.0000001 GameState.DebugPrintPower() - TAG_CHANGE Entity=1 tag=STATE value=COMPLETE",
        );
        tracker.compact_completed_match();
        assert!(tracker.entities.is_empty());
        assert_eq!(tracker.entities.capacity(), 0);
        assert!(tracker.fights().is_empty());
        assert_eq!(tracker.match_number(), 1);
        assert_eq!(tracker.mode(), "GT_BATTLEGROUNDS");
    }

    #[test]
    fn lookahead_normalizes_golden_flighty_scout_and_ignores_removed_teardown_stat_strip() {
        let log = "CREATE_GAME
GameEntity EntityID=1
Player EntityID=2 PlayerID=1
tag=HERO_ENTITY value=10
Player EntityID=3 PlayerID=9
game:GameType=GT_BATTLEGROUNDS
game:PlayerID=1, PlayerName=Local#1
FULL_ENTITY - Creating ID=10 CardID=BG_HERO_LOCAL
tag=CARDTYPE value=HERO
tag=CONTROLLER value=1
tag=ZONE value=PLAY
tag=HEALTH value=30
FULL_ENTITY - Creating ID=11 CardID=BG_HERO_OPP
tag=CARDTYPE value=HERO
tag=CONTROLLER value=9
tag=ZONE value=PLAY
tag=HEALTH value=30
FULL_ENTITY - Creating ID=20 CardID=BG_LOCAL_M
tag=CARDTYPE value=MINION
tag=CONTROLLER value=1
tag=ZONE value=PLAY
tag=ZONE_POSITION value=1
tag=ATK value=5
tag=HEALTH value=5
FULL_ENTITY - Creating ID=31 CardID=BG27_023_G
tag=CARDTYPE value=MINION
tag=CONTROLLER value=9
tag=ZONE value=PLAY
tag=ZONE_POSITION value=1
tag=ATK value=12
tag=HEALTH value=8
FULL_ENTITY - Creating ID=6104 CardID=
tag=CONTROLLER value=9
tag=ZONE value=HAND
TAG_CHANGE Entity=GameEntity tag=TURN value=14
TAG_CHANGE Entity=11 tag=BACON_COMBAT_PHASE_HERO value=1
TAG_CHANGE Entity=GameEntity tag=STEP value=MAIN_START
BLOCK_START BlockType=TRIGGER Entity=6104 EffectCardId= Target=0 SubOption=-1
FULL_ENTITY - Creating ID=6635 CardID=
tag=ZONE value=SETASIDE
tag=CONTROLLER value=9
SHOW_ENTITY - Updating Entity=6635 CardID=BG32_330_G
tag=CONTROLLER value=9
tag=CARDTYPE value=MINION
tag=ZONE value=PLAY
tag=ZONE_POSITION value=2
tag=ATK value=78
tag=HEALTH value=78
tag=PREMIUM value=1
tag=TECH_LEVEL value=1
tag=COPIED_FROM_ENTITY_ID value=6104
SHOW_ENTITY - Updating Entity=6643 CardID=BG32_330_Ge
tag=CONTROLLER value=9
tag=CARDTYPE value=ENCHANTMENT
tag=ATTACHED value=6635
tag=ZONE value=PLAY
tag=TAG_SCRIPT_DATA_NUM_1 value=78
tag=TAG_SCRIPT_DATA_NUM_2 value=78
BLOCK_END
BLOCK_START BlockType=ATTACK Entity=31 EffectCardId= Target=20 SubOption=-1
BLOCK_END
BLOCK_START BlockType=TRIGGER Entity=31 EffectCardId= Target=0 SubOption=-1
SHOW_ENTITY - Updating Entity=6104 CardID=BG32_330_G
tag=CONTROLLER value=9
tag=CARDTYPE value=MINION
tag=ATK value=39
tag=HEALTH value=39
tag=PREMIUM value=1
tag=TECH_LEVEL value=1
tag=ZONE value=REMOVEDFROMGAME
TAG_CHANGE Entity=6104 tag=ATK value=6
TAG_CHANGE Entity=6104 tag=HEALTH value=6
TAG_CHANGE Entity=6104 tag=TECH_LEVEL value=0
BLOCK_END";

        let mut tracker = Tracker::default();
        ingest_lines(&mut tracker, log);
        let fight = &tracker.fights()[0];
        let start_opp = &fight
            .start
            .as_ref()
            .unwrap()
            .snapshot
            .as_ref()
            .unwrap()
            .opposing;
        let hand_ent = start_opp.entity_by_id(6104).expect("hand entity 6104");
        assert_eq!(hand_ent.card_id.as_deref(), Some("BG32_330_G"));
        assert_eq!(hand_ent.zone.as_deref(), Some("HAND"));
        assert_eq!(hand_ent.tag_i64("ATK"), Some(39));
        assert_eq!(hand_ent.tag_i64("HEALTH"), Some(39));
        assert_eq!(hand_ent.tag_i64("TECH_LEVEL"), Some(1));
        assert!(
            hand_ent
                .enchantments
                .iter()
                .all(|ench| ench.card_id.as_deref() != Some("BG32_330_Ge")),
            "BG32_330_Ge must not remain attached to hand entity 6104"
        );
    }

    #[test]
    fn live_bg_counters_tracks_open_choice_modal_and_clears_on_submit_or_combat() {
        let mut tracker = Tracker::default();
        let setup = [
            "D 15:34:00.0000001 GameState.DebugPrintPower() - CREATE_GAME",
            "D 15:34:00.0000002 GameState.DebugPrintPower() - GameEntity EntityID=1",
            "D 15:34:00.0000003 GameState.DebugPrintPower() - Player EntityID=2 PlayerID=1",
            "D 15:34:00.0000004 GameState.DebugPrintPower() - Player EntityID=3 PlayerID=2",
            "D 15:34:00.0000005 GameState.DebugPrintGame() - PlayerID=1, PlayerName=Local#1111",
            "D 15:34:00.0000006 GameState.DebugPrintGame() - PlayerID=2, PlayerName=Opp#2222",
            "D 15:34:00.0000007 GameState.DebugPrintGame() - GameType=GT_BATTLEGROUNDS",
            "D 15:34:00.0000008 GameState.DebugPrintPower() - TAG_CHANGE Entity=1 tag=TURN value=3",
        ];
        for line in setup {
            tracker.ingest(line.as_bytes());
        }

        assert!(!tracker.live_bg_counters().choice_open);
        let seq0 = tracker.local_state_seq();

        // Another known seat's choice does not set local choice_open.
        tracker.ingest(
            b"D 15:34:01.0000000 GameState.DebugPrintEntityChoices() - id=99 Player=Opp#2222 TaskList=10 ChoiceType=GENERAL CountMin=1 CountMax=1",
        );
        assert!(!tracker.live_bg_counters().choice_open);
        assert_eq!(tracker.local_state_seq(), seq0);

        // Opening local Discover / Trinket choice sets choice_open and bumps seq.
        tracker.ingest(
            b"D 15:34:02.0000000 GameState.DebugPrintEntityChoices() - id=4 Player=Local#1111 TaskList=12 ChoiceType=GENERAL CountMin=1 CountMax=1",
        );
        assert!(tracker.live_bg_counters().choice_open);
        let seq1 = tracker.local_state_seq();
        assert!(seq1 > seq0);

        // Submitting choice clears choice_open and bumps seq.
        tracker.ingest(b"D 15:34:03.0000000 GameState.SendChoices() - id=4 ChoiceType=GENERAL");
        assert!(!tracker.live_bg_counters().choice_open);
        let seq2 = tracker.local_state_seq();
        assert!(seq2 > seq1);

        // Opening choice again, then clearing via DebugPrintEntitiesChosen.
        tracker.ingest(
            b"D 15:34:04.0000000 GameState.DebugPrintEntityChoices() - id=5 Player=Local#1111 TaskList=15 ChoiceType=GENERAL CountMin=1 CountMax=1",
        );
        assert!(tracker.live_bg_counters().choice_open);
        tracker.ingest(
            b"D 15:34:05.0000000 GameState.DebugPrintEntitiesChosen() - id=5 Player=Local#1111 EntitiesCount=1",
        );
        assert!(!tracker.live_bg_counters().choice_open);

        // If a modal is still open when transitioning to Combat, choice_open clears safely.
        tracker.ingest(
            b"D 15:34:06.0000000 GameState.DebugPrintEntityChoices() - id=6 Player=Local#1111 TaskList=18 ChoiceType=GENERAL CountMin=1 CountMax=1",
        );
        assert!(tracker.live_bg_counters().choice_open);
        tracker.ingest(
            b"D 15:34:10.0000000 GameState.DebugPrintPower() - TAG_CHANGE Entity=1 tag=TURN value=4",
        );
        assert!(!tracker.live_bg_counters().choice_open);
    }

    #[test]
    fn set_match_number_matches_sequential_multi_match_replay() {
        let match1 = [
            "D 15:00:00.0000001 GameState.DebugPrintPower() - CREATE_GAME",
            "D 15:00:00.0000002 GameState.DebugPrintPower() - GameEntity EntityID=1",
            "D 15:00:00.0000003 GameState.DebugPrintPower() - Player EntityID=2 PlayerID=1",
            "D 15:00:00.0000004 GameState.DebugPrintGame() - PlayerID=1, PlayerName=Local#1111",
            "D 15:00:00.0000005 GameState.DebugPrintGame() - GameType=GT_BATTLEGROUNDS",
            "D 15:00:05.0000001 GameState.DebugPrintPower() - TAG_CHANGE Entity=1 tag=STATE value=COMPLETE",
        ];
        let match2 = [
            "D 15:34:00.0000001 GameState.DebugPrintPower() - CREATE_GAME",
            "D 15:34:00.0000002 GameState.DebugPrintPower() - GameEntity EntityID=1",
            "D 15:34:00.0000003 GameState.DebugPrintPower() - Player EntityID=2 PlayerID=1",
            "D 15:34:00.0000004 GameState.DebugPrintGame() - PlayerID=1, PlayerName=Local#1111",
            "D 15:34:00.0000005 GameState.DebugPrintGame() - GameType=GT_BATTLEGROUNDS",
            "D 15:34:00.0000006 GameState.DebugPrintPower() - TAG_CHANGE Entity=1 tag=TURN value=3",
        ];

        let mut full = Tracker::default();
        for line in match1.iter().chain(match2.iter()) {
            full.ingest(line.as_bytes());
        }
        let mut attached = Tracker::default();
        attached.set_match_number(1);
        for line in &match2 {
            attached.ingest(line.as_bytes());
        }

        let snap_full = full.snapshot().expect("full snapshot");
        let snap_attached = attached.snapshot().expect("attached snapshot");
        assert_eq!(snap_full.match_number, 2);
        assert_eq!(snap_attached.match_number, snap_full.match_number);
        assert_eq!(snap_attached.phase, snap_full.phase);
        assert_eq!(snap_attached.round, snap_full.round);
    }

    #[test]
    fn live_bg_counters_tracks_hero_power_shop_and_discover_offer_card_ids() {
        let mut tracker = Tracker::default();
        let setup = [
            "D 15:34:00.0000001 GameState.DebugPrintPower() - CREATE_GAME",
            "D 15:34:00.0000002 GameState.DebugPrintPower() - GameEntity EntityID=1",
            "D 15:34:00.0000003 GameState.DebugPrintPower() - tag=4902 value=123456",
            "D 15:34:00.0000004 GameState.DebugPrintPower() - Player EntityID=2 PlayerID=1",
            "D 15:34:00.0000005 GameState.DebugPrintPower() - Player EntityID=3 PlayerID=2",
            "D 15:34:00.0000006 GameState.DebugPrintGame() - PlayerID=1, PlayerName=Local#1111",
            "D 15:34:00.0000007 GameState.DebugPrintGame() - PlayerID=2, PlayerName=Bartender#0001",
            "D 15:34:00.0000008 GameState.DebugPrintGame() - GameType=GT_BATTLEGROUNDS",
            "D 15:34:00.0000009 GameState.DebugPrintPower() - TAG_CHANGE Entity=1 tag=TURN value=3",
            // Local Tess Hero Power
            "D 15:34:01.0000001 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=15 CardID=TB_BaconShop_HP_077",
            "D 15:34:01.0000002 GameState.DebugPrintPower() - tag=CARDTYPE value=HERO_POWER",
            "D 15:34:01.0000003 GameState.DebugPrintPower() - tag=CONTROLLER value=1",
            "D 15:34:01.0000004 GameState.DebugPrintPower() - tag=ZONE value=PLAY",
            // Tavern Shop offering: Cry Foul
            "D 15:34:01.0000005 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=30 CardID=BG30_800",
            "D 15:34:01.0000006 GameState.DebugPrintPower() - tag=CARDTYPE value=BATTLEGROUND_SPELL",
            "D 15:34:01.0000007 GameState.DebugPrintPower() - tag=CONTROLLER value=2",
            "D 15:34:01.0000008 GameState.DebugPrintPower() - tag=ZONE value=PLAY",
        ];
        for line in &setup {
            tracker.ingest(line.as_bytes());
        }
        let counters = tracker.live_bg_counters();
        assert_eq!(
            counters.local_hero_power_card_id.as_deref(),
            Some("TB_BaconShop_HP_077")
        );
        assert!(counters.shop_card_ids.iter().any(|c| c == "BG30_800"));

        // Discover offer includes Murozond
        let seq_before_offer = tracker.local_state_seq();
        tracker.ingest(
            b"D 15:34:02.0000000 GameState.DebugPrintEntityChoices() - id=7 Player=Local#1111 TaskList=20 ChoiceType=GENERAL CountMin=1 CountMax=1",
        );
        tracker.ingest(
            b"D 15:34:02.0000001 GameState.DebugPrintEntityChoices() - Entities[0]=[entityName=Murozond id=41 zone=SETASIDE zonePos=0 cardId=BGS_043 player=1]",
        );
        let seq_after_offer = tracker.local_state_seq();
        assert!(seq_after_offer > seq_before_offer);
        let with_choice = tracker.live_bg_counters();
        assert!(with_choice.choice_card_ids.iter().any(|c| c == "BGS_043"));
    }

    #[test]
    fn combat_lookahead_estimates_short_and_long_combat_durations() {
        let short = CombatLookahead {
            seen_main_start: true,
            anim_minion_attacks: 2,
            anim_minion_triggers: 1,
            anim_mid_summons: 1,
            ..Default::default()
        };
        let short_tie = short.estimated_combat_secs(false);
        let short_strike = short.estimated_combat_secs(true);
        assert!((8..=12).contains(&short_tie), "short_tie={short_tie}");
        assert!(
            (15..=19).contains(&short_strike),
            "short_strike={short_strike}"
        );
        assert!(short_strike > short_tie);

        let with_secret = CombatLookahead {
            anim_secret_triggers: 1,
            ..short
        };
        assert!(
            with_secret.estimated_combat_secs(true) >= short_strike + 4,
            "secret reveal must add ~4s to combat estimate"
        );

        let heavy = CombatLookahead {
            seen_main_start: true,
            anim_minion_attacks: 16,
            anim_minion_triggers: 30,
            anim_deathrattle_triggers: 4,
            anim_mid_summons: 15,
            ..Default::default()
        };
        let heavy_secs = heavy.estimated_combat_secs(true);
        assert!(
            (46..=56).contains(&heavy_secs),
            "expected heavy combat ~50s, got {heavy_secs}s"
        );
        assert!(heavy_secs > short_strike);
    }

    #[test]
    fn mid_recruit_armor_swap_preserves_frozen_visual_leaderboard_order_through_shop_and_next_combat()
     {
        let mut tracker = Tracker::default();
        let recruit_start = [
            "D 18:08:30.0000000 GameState.DebugPrintPower() - CREATE_GAME",
            "D 18:08:30.0000001 GameState.DebugPrintPower() - GameEntity EntityID=1",
            "D 18:08:30.0000002 GameState.DebugPrintPower() - Player EntityID=2 PlayerID=6",
            "D 18:08:30.0000003 GameState.DebugPrintPower() - Player EntityID=3 PlayerID=14",
            "D 18:08:30.0000004 GameState.DebugPrintGame() - GameType=GT_BATTLEGROUNDS",
            "D 18:08:30.0000005 GameState.DebugPrintGame() - PlayerID=6, PlayerName=Local",
            "D 18:08:36.6932686 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=25",
            "D 18:08:36.6932687 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=91 CardID=BG36_HERO_105",
            "D 18:08:36.6932688 GameState.DebugPrintPower() -     tag=CARDTYPE value=HERO",
            "D 18:08:36.6932689 GameState.DebugPrintPower() -     tag=CONTROLLER value=6",
            "D 18:08:36.6932690 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 18:08:36.6932691 GameState.DebugPrintPower() -     tag=PLAYER_LEADERBOARD_PLACE value=1",
            "D 18:08:36.6932692 GameState.DebugPrintPower() - TAG_CHANGE Entity=2 tag=HERO_ENTITY value=91",
            "D 18:08:36.6932693 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=148 CardID=BG26_HERO_104",
            "D 18:08:36.6932694 GameState.DebugPrintPower() -     tag=CARDTYPE value=HERO",
            "D 18:08:36.6932695 GameState.DebugPrintPower() -     tag=CONTROLLER value=14",
            "D 18:08:36.6932696 GameState.DebugPrintPower() -     tag=ZONE value=SETASIDE",
            "D 18:08:36.6932697 GameState.DebugPrintPower() -     tag=PLAYER_LEADERBOARD_PLACE value=2",
            "D 18:08:36.6932698 GameState.DebugPrintPower() - TAG_CHANGE Entity=3 tag=HERO_ENTITY value=148",
            "D 18:08:36.9816817 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=STEP value=MAIN_ACTION",
            "D 18:09:23.1129840 PowerTaskList.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=25",
        ];
        for line in recruit_start {
            tracker.ingest(line.as_bytes());
        }

        // Mid-recruit armor spell swaps server PLAYER_LEADERBOARD_PLACE (Voone->1, Xavius->2),
        // while Hearthstone's visual sidebar keeps Xavius at #1 and Voone at #2.
        for line in [
            "D 18:09:28.2369085 GameState.DebugPrintPower() - TAG_CHANGE Entity=148 tag=ARMOR value=5",
            "D 18:09:28.2474286 GameState.DebugPrintPower() - TAG_CHANGE Entity=148 tag=PLAYER_LEADERBOARD_PLACE value=1",
            "D 18:09:28.2564093 GameState.DebugPrintPower() - TAG_CHANGE Entity=91 tag=PLAYER_LEADERBOARD_PLACE value=2",
        ] {
            tracker.ingest(line.as_bytes());
        }
        let during_shop = tracker.snapshot().expect("snapshot after mid-recruit swap");
        let xavius = during_shop
            .lobby_heroes
            .iter()
            .find(|h| h.entity_id == 91)
            .unwrap();
        let voone = during_shop
            .lobby_heroes
            .iter()
            .find(|h| h.entity_id == 148)
            .unwrap();
        assert_eq!(xavius.leaderboard_place, 2);
        assert_eq!(xavius.visual_leaderboard_place, Some(1));
        assert_eq!(voone.leaderboard_place, 1);
        assert_eq!(voone.visual_leaderboard_place, Some(2));

        // Next combat begins: pre_combat_leaderboard must inherit the frozen Recruit visual order
        // (Xavius #1, Voone #2), not the mid-recruit server swap, until PTL reaches TURN=27.
        for line in [
            "D 18:11:12.9272722 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=26",
            "D 18:11:12.9272723 PowerTaskList.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=26",
            "D 18:11:14.9616960 GameState.DebugPrintPower() - TAG_CHANGE Entity=91 tag=PLAYER_LEADERBOARD_PLACE value=2",
            "D 18:11:14.9616961 GameState.DebugPrintPower() - TAG_CHANGE Entity=148 tag=PLAYER_LEADERBOARD_PLACE value=1",
            "D 18:11:15.2837212 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=27",
            "D 18:11:15.4000000 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=STEP value=MAIN_ACTION",
        ] {
            tracker.ingest(line.as_bytes());
        }
        let during_combat_lag = tracker.snapshot().expect("snapshot during combat 13 lag");
        assert_eq!(
            during_combat_lag
                .lobby_heroes
                .iter()
                .find(|h| h.entity_id == 91)
                .unwrap()
                .visual_leaderboard_place,
            Some(1)
        );
        assert_eq!(
            during_combat_lag
                .lobby_heroes
                .iter()
                .find(|h| h.entity_id == 148)
                .unwrap()
                .visual_leaderboard_place,
            Some(2)
        );

        // Once PTL reaches TURN=27, the new post-combat Recruit order takes effect.
        tracker.ingest(
            b"D 18:11:53.4601450 PowerTaskList.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=27",
        );
        let next_recruit = tracker.snapshot().expect("snapshot on turn 14 recruit");
        let xavius_next = next_recruit
            .lobby_heroes
            .iter()
            .find(|h| h.entity_id == 91)
            .unwrap();
        let voone_next = next_recruit
            .lobby_heroes
            .iter()
            .find(|h| h.entity_id == 148)
            .unwrap();
        assert_eq!(
            xavius_next
                .visual_leaderboard_place
                .unwrap_or(xavius_next.leaderboard_place),
            2
        );
        assert_eq!(
            voone_next
                .visual_leaderboard_place
                .unwrap_or(voone_next.leaderboard_place),
            1
        );
    }

    #[test]
    fn lobby_hero_seat_uses_player_id_not_bob_controller() {
        let mut tracker = Tracker::default();
        for line in [
            "D 04:22:00.0000001 GameState.DebugPrintPower() - CREATE_GAME",
            "D 04:22:00.0000002 GameState.DebugPrintPower() - GameEntity EntityID=1",
            "D 04:22:00.0000003 GameState.DebugPrintPower() - Player EntityID=2 PlayerID=4",
            "D 04:22:00.0000004 GameState.DebugPrintPower() - Player EntityID=3 PlayerID=12",
            "D 04:22:00.0000005 GameState.DebugPrintGame() - GameType=GT_BATTLEGROUNDS",
            "D 04:22:00.0000006 GameState.DebugPrintGame() - PlayerID=4, PlayerName=Local#1234",
            "D 04:22:00.0000007 GameState.DebugPrintGame() - PlayerID=12, PlayerName=Bob",
            "D 04:22:00.0000010 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=3",
            "D 04:22:00.0000011 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=94 CardID=TB_BaconShop_HERO_94",
            "D 04:22:00.0000012 GameState.DebugPrintPower() -     tag=CONTROLLER value=4",
            "D 04:22:00.0000013 GameState.DebugPrintPower() -     tag=CARDTYPE value=HERO",
            "D 04:22:00.0000014 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
            "D 04:22:00.0000015 GameState.DebugPrintPower() -     tag=PLAYER_LEADERBOARD_PLACE value=2",
            "D 04:22:00.0000016 GameState.DebugPrintPower() - TAG_CHANGE Entity=2 tag=HERO_ENTITY value=94",
            "D 04:22:00.0000020 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=111 CardID=BG20_HERO_202",
            "D 04:22:00.0000021 GameState.DebugPrintPower() -     tag=CONTROLLER value=12",
            "D 04:22:00.0000022 GameState.DebugPrintPower() -     tag=CARDTYPE value=HERO",
            "D 04:22:00.0000023 GameState.DebugPrintPower() -     tag=PLAYER_ID value=3",
            "D 04:22:00.0000024 GameState.DebugPrintPower() -     tag=PLAYER_LEADERBOARD_PLACE value=1",
            "D 04:22:00.0000025 GameState.DebugPrintPower() -     tag=PLAYER_TECH_LEVEL value=1",
            "D 04:22:00.0000026 GameState.DebugPrintPower() -     tag=PLAYER_TRIPLES value=0",
            "D 04:22:00.0000030 GameState.DebugPrintPower() - TAG_CHANGE Entity=111 tag=PLAYER_TECH_LEVEL value=2",
            "D 04:22:00.0000031 GameState.DebugPrintPower() - TAG_CHANGE Entity=111 tag=PLAYER_TRIPLES value=1",
        ] {
            tracker.ingest(line.as_bytes());
        }

        let snap = tracker.snapshot().expect("snapshot");
        let rival = snap
            .lobby_heroes
            .iter()
            .find(|h| h.entity_id == 111)
            .expect("rival hero");
        assert_eq!(
            rival.seat,
            Some(3),
            "must use PLAYER_ID=3, not Bob CONTROLLER=12"
        );
        let local = snap
            .lobby_heroes
            .iter()
            .find(|h| h.entity_id == 94)
            .expect("local hero");
        assert_eq!(local.seat, Some(4));
        assert_eq!(snap.upgrades.len(), 1);
        assert_eq!(snap.upgrades[0].seat, Some(3));
        assert_eq!(snap.triples.len(), 1);
        assert_eq!(snap.triples[0].seat, Some(3));
    }
}
