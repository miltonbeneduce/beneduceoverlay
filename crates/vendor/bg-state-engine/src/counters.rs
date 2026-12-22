use serde::{Deserialize, Serialize};

/// Live Battlegrounds counter values extracted passively from `Power.log`.
///
/// Mirrors the full Hearthstone Deck Tracker BG counter catalog (all 17 counters)
/// and stays strictly in live runtime memory (never persisted to SQLite).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveBgCounterState {
    pub in_bg_match: bool,
    pub choice_open: bool,
    /// Blood Gem bonus (0-based offsets on top of base `+1/+1`; display uses `max(1, v + 1)`).
    pub blood_gem_bonus: (i32, i32),
    pub blood_gem_barrage: (i32, i32),
    pub tavern_spells_buff: (i32, i32),
    pub elemental_tavern_buff: (i32, i32),
    pub elemental_extra_stats: (i32, i32),
    pub random_tavern_minion_buff: (i32, i32),
    pub undead_buff: (i32, i32),
    pub beetle_bonus: (i32, i32),
    pub automaton_summons: i32,
    pub eternal_knight_deaths: i32,
    pub deity_stats: (i32, i32),
    pub deity_dbf_id: Option<u32>,
    pub gold_next_turn_sure: i32,
    pub overconfidence_count: u32,
    pub accordotron_gold: u32,
    pub free_refreshes: i32,
    pub demon_fodder_next_refresh: i32,
    pub naga_spells_played: i32,
    pub volumizer_buff: (i32, i32),
    pub whelp_buff: (i32, i32),
    /// In-play local minion/trinket/attached-enchantment card IDs for visibility checks.
    pub board_entities: Vec<BoardCounterEntity>,
    /// Card IDs currently in the local player's hand.
    pub hand_card_ids: Vec<String>,
    /// Card ID of the local player's active in-play Hero Power.
    #[serde(default)]
    pub local_hero_power_card_id: Option<String>,
    /// Card IDs currently offered in Bob's Tavern shop (Recruit phase only).
    #[serde(default)]
    pub shop_card_ids: Vec<String>,
    /// Card IDs currently offered in an active local Discover / Choice modal.
    #[serde(default)]
    pub choice_card_ids: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardCounterEntity {
    pub card_id: String,
    pub is_minion: bool,
    pub live_race: Option<String>,
}
