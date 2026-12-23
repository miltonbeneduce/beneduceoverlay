//! The player's own side of the table while shopping: minions, collected buffs and the deity.

use crate::game::SeenMinion;
use bg_state_engine::LiveBgCounterState;
use serde::{Deserialize, Serialize};

/// Turns on which the Timewarped Tavern opens.
const TIMEWARPS: [u32; 2] = [6, 9];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Table {
    /// The player's own minions from left to right.
    pub board: Vec<SeenMinion>,
    pub buffs: Vec<Buff>,
    pub deity: Option<Deity>,
}

/// Something the player has collected that the game does not keep on screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Buff {
    pub name: &'static str,
    pub value: String,
}

/// Only known once the game has given the player their deity, which happens in lobbies with
/// Aberrations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Deity {
    pub dbf: u32,
    pub attack: i32,
    pub health: i32,
}

/// Turns until the next Timewarped Tavern, zero while it is open.
pub fn next_timewarp(turn: u32) -> Option<u32> {
    let next = TIMEWARPS.into_iter().find(|&at| at >= turn)?;
    Some(next - turn)
}

pub fn deity(raw: &LiveBgCounterState) -> Option<Deity> {
    let (attack, health) = raw.deity_stats;
    // Before the player has one, the log already names the lobby's deity, but without numbers.
    (attack > 0 || health > 0).then_some(Deity {
        dbf: raw.deity_dbf_id?,
        attack,
        health,
    })
}

/// Whether this log line may change the size of a deity.
pub fn changes_deity(line: &[u8]) -> bool {
    // Name and number are at the end, and most lines are much longer.
    let end = &line[line.len().saturating_sub(48)..];
    end.windows(9)
        .any(|part| [b"_OLD_GOD_", b"tag=4914 ", b"tag=4915 "].contains(&part.try_into().unwrap()))
}

/// What such a line changes: whether it is the attack (or else the health), and the new value.
pub fn deity_change(line: &[u8]) -> Option<(bool, i32)> {
    let (_, change) = std::str::from_utf8(line).ok()?.rsplit_once(" tag=")?;
    let (tag, value) = change.trim_end().split_once(" value=")?;
    let is_attack = match tag {
        "BACON_OLD_GOD_ATTACK" | "4914" => true,
        "BACON_OLD_GOD_HEALTH" | "4915" => false,
        _ => return None,
    };
    Some((is_attack, value.parse().ok()?))
}

/// Everything above its starting value. The rules for what counts follow cinder's.
pub fn buffs(raw: &LiveBgCounterState) -> Vec<Buff> {
    let mut list = Vec::new();
    let mut add = |name, value: String| list.push(Buff { name, value });
    // Golden minions have the same id with an ending, or are listed on their own.
    let has = |cards: &[&str]| {
        raw.board_entities
            .iter()
            .any(|own| cards.iter().any(|card| own.card_id.starts_with(card)))
    };
    let stats = |(attack, health): (i32, i32)| format!("+{attack}/+{health}");

    let (attack, health) = raw.blood_gem_bonus;
    if attack > 0 || health > 0 {
        add("Blood Gems", stats((attack + 1, health + 1)));
    }
    let undead = raw.undead_buff;
    for (name, buff) in [
        ("Gem Barrage", raw.blood_gem_barrage),
        ("Tavern spells", raw.tavern_spells_buff),
        ("Shop minions", raw.random_tavern_minion_buff),
        ("Shop Elementals", raw.elemental_tavern_buff),
        ("Elemental buffs", raw.elemental_extra_stats),
        ("Volumizers", raw.volumizer_buff),
        ("Whelps", raw.whelp_buff),
        ("Undead", undead),
    ] {
        if buff.0 > 0 || buff.1 > 0 {
            add(name, stats(buff));
        }
    }
    let (attack, health) = raw.beetle_bonus;
    if attack > 0 || health > 0 {
        add("Beetles", format!("{}/{}", attack + 1, health + 1));
    }
    let summoned = raw.automaton_summons;
    if summoned > 0 && has(&["BG30_MagicItem_303", "BG32_172"]) {
        let value = format!("{}/{}", 3 + summoned * 3, 4 + summoned * 2);
        add("Next Automaton", value);
    }
    let died = raw.eternal_knight_deaths;
    if died > 0 && has(&["BG25_008", "BG25_009", "TB_BaconUps_305"]) {
        add("Eternal Knights", format!("{}/{}", 4 + died, 2 + died));
    }
    let cast = raw.naga_spells_played;
    if cast > 1 && has(&["BG31_924", "BG31_928", "BG31_925", "BG31_035"]) {
        add("Naga spells", format!("×{} ({}/3)", 1 + cast / 3, cast % 3));
    }
    let sure = raw.gold_next_turn_sure.max(0) + raw.accordotron_gold as i32;
    match raw.overconfidence_count as i32 * 3 {
        0 if sure > 0 => add("Gold next turn", format!("+{sure}")),
        0 => {}
        bet => add(
            "Gold next turn",
            format!("+{sure}, +{} if you win", sure + bet),
        ),
    }
    if raw.free_refreshes > 0 {
        add("Free refreshes", raw.free_refreshes.to_string());
    }
    if raw.demon_fodder_next_refresh > 0 {
        add("Demon fodder", raw.demon_fodder_next_refresh.to_string());
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;
    use bg_state_engine::BoardCounterEntity;

    #[test]
    fn lists_only_what_was_collected() {
        let mut raw = LiveBgCounterState::default();
        assert!(buffs(&raw).is_empty());
        raw.blood_gem_bonus = (0, 2);
        raw.tavern_spells_buff = (21, 3);
        raw.naga_spells_played = 8;
        raw.gold_next_turn_sure = 2;
        raw.overconfidence_count = 1;
        let shown = |raw: &LiveBgCounterState| {
            let line = |buff: Buff| format!("{} {}", buff.name, buff.value);
            buffs(raw).into_iter().map(line).collect::<Vec<_>>()
        };
        let mut expected = vec![
            "Blood Gems +1/+3",
            "Tavern spells +21/+3",
            "Gold next turn +2, +5 if you win",
        ];
        assert_eq!(shown(&raw), expected);
        // Spells only count for certain Nagas, golden ones included.
        raw.board_entities.push(BoardCounterEntity {
            card_id: "BG31_924_G".into(),
            is_minion: true,
            live_race: None,
        });
        expected.insert(2, "Naga spells ×3 (2/3)");
        assert_eq!(shown(&raw), expected);
    }

    #[test]
    fn the_deity_stays_hidden_until_the_player_has_it() {
        let mut raw = LiveBgCounterState {
            deity_dbf_id: Some(130_610),
            ..Default::default()
        };
        assert_eq!(deity(&raw), None);
        raw.deity_stats = (7, 4);
        assert_eq!(deity(&raw).unwrap().attack, 7);
    }

    #[test]
    fn counts_down_to_the_timewarps() {
        assert_eq!(
            [1, 6, 7, 9, 10].map(next_timewarp),
            [Some(5), Some(0), Some(2), Some(0), None]
        );
    }
}
