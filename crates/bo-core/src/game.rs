//! Follows one Battlegrounds match and exposes what the overlay may show.
//!
//! Hearthstone writes combat results to the log before it animates them. Everything here follows the
//! *visual* phase, so the overlay never reveals a result the player has not seen yet.

use crate::{
    apm::Apm,
    clock::{elapsed_ms, line_clock_ms},
    offer::HeroOffer,
    table::{self, Deity, Table},
    totals::Totals,
};
use anyhow::Result;
use bg_state_engine::{Change, Combat, DuosCombat, Minion, Phase, Snapshot, Tracker};
use flate2::{Compression, read::DeflateDecoder, write::DeflateEncoder};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::BufReader,
    sync::Arc,
    time::Duration,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Stage {
    /// No supported match is running.
    #[default]
    Idle,
    HeroPick,
    Shop,
    Combat,
    GameOver,
}

/// A match that is over, for the history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finished {
    /// The game's own number for this match, the same whenever its log is read.
    pub key: String,
    pub hero: String,
    /// From 1 to 8, or to 4 in Duos, where partners share it.
    pub place: u8,
    pub duos: bool,
    /// The partner's hero in Duos.
    pub partner: Option<String>,
    /// Every fight in order. Duos has up to three in one round.
    pub rounds: Vec<Round>,
    /// The player's deity as it was at the end.
    pub deity: Option<Deity>,
    pub totals: Totals,
}

impl Finished {
    /// The player's own last board that was not empty, as it entered the round.
    pub fn last_board(&self) -> &[SeenMinion] {
        let mut last = &[][..];
        let mut before = 0;
        for round in self.rounds.iter().filter(|round| !round.partner) {
            // In Duos the survivors of one fight stay for the next.
            if round.round != before && !round.board.is_empty() {
                last = &round.board;
            }
            before = round.round;
        }
        last
    }

    pub fn turns(&self) -> u32 {
        self.rounds.last().map_or(0, |round| round.round)
    }
}

/// Round, and which of its fights. Solo has one in each round, Duos up to three: whoever loses is
/// replaced by their partner.
pub type FightId = (u32, u8);

/// One fight of a finished match, with both boards as they entered it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Round {
    pub round: u32,
    /// 1 in Solo.
    pub part: u8,
    /// The partner's board fought, not the player's.
    pub partner: bool,
    /// 1 if it was won, 0 for a tie and -1 if it was lost.
    pub result: Option<i8>,
    /// What the round did to the loser. In Duos only its last fight has it.
    pub damage: Option<i16>,
    pub opponent: Option<String>,
    pub tier: Option<u8>,
    pub opponent_tier: Option<u8>,
    pub board: Vec<SeenMinion>,
    pub opposing: Vec<SeenMinion>,
    /// Everything the simulator needs, from [`Fight::pack`]. Empty if it is not known.
    pub fight: Vec<u8>,
}

/// A fight exactly as it was first logged. Later the log fills in cards that were still hidden when
/// the fight began, and those must not be used for anything shown to the player.
#[derive(Debug, Clone)]
pub struct Fight(pub Arc<Combat>);

impl PartialEq for Fight {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for Fight {}

impl Fight {
    /// The start of the fight in a few kilobytes, to simulate it again later.
    pub fn pack(&self) -> Result<Vec<u8>> {
        let start = Combat {
            // The boards at the first attack, which nothing needs that begins at the start.
            snapshot: None,
            ..(*self.0).clone()
        };
        let mut packed = DeflateEncoder::new(Vec::new(), Compression::default());
        serde_json::to_writer(&mut packed, &start)?;
        Ok(packed.finish()?)
    }

    pub fn unpack(packed: &[u8]) -> Result<Self> {
        let fight = serde_json::from_reader(BufReader::new(DeflateDecoder::new(packed)))?;
        Ok(Self(Arc::new(fight)))
    }
}

/// The result of a fight the player has finished watching.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Outcome {
    pub fight: FightId,
    /// 1 if it was won, 0 for a tie and -1 if it was lost.
    pub result: i8,
    /// Damage dealt by the round, or taken if negative. In Duos only the last fight has it.
    pub damage: Option<i16>,
}

/// Seats of the two players whose boards meet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fighters {
    pub friendly: u8,
    pub opposing: u8,
}

/// A fight that was logged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoggedFight {
    pub id: FightId,
    pub fight: Fight,
    /// `None` in Solo, where it is always the player.
    pub fighters: Option<Fighters>,
    /// The partner's board fights, not the player's.
    pub partner: bool,
    /// Nobody is left to step in, so this fight decides the round. Always so in Solo.
    pub deciding: bool,
}

/// Another player, as far as the game shows them to everyone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opponent {
    pub seat: u8,
    pub hero: String,
    pub place: u8,
    pub tier: Option<u8>,
    pub triples: u16,
    pub health: i32,
    pub next: bool,
    /// The board from the last fight against them.
    pub seen: Option<Arc<SeenBoard>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeenBoard {
    pub round: u32,
    pub minions: Vec<SeenMinion>,
    /// Attack and health of their deity, in lobbies with Aberrations.
    pub deity: Option<(i32, i32)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeenMinion {
    pub card: String,
    pub attack: i32,
    pub health: i32,
    pub golden: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MatchView {
    /// Different for every match since the program started.
    pub id: u64,
    pub stage: Stage,
    pub turn: u32,
    pub apm: Apm,
    /// The log says the match is over, although the last fight may still be playing on screen.
    pub log_complete: bool,
    /// The player's own seat.
    pub seat: Option<u8>,
    pub duos: bool,
    /// The partner's seat in Duos.
    pub partner: Option<u8>,
    /// Counts matches, so data from outside the log can be tied to one of them.
    pub match_number: u32,
    /// Offered heroes from left to right, until one is picked.
    pub offered: Arc<Vec<String>>,
    /// Every card seen in Bob's shop during this match.
    pub shop_seen: Arc<BTreeSet<String>>,
    /// The fights of the latest round in the log. The screen may not have reached them yet: see
    /// [`Self::current_fight`].
    pub fights: Arc<Vec<LoggedFight>>,
    /// Whose boards are on screen in Duos.
    pub on_screen: Option<Fighters>,
    /// Results of the fights the player has watched.
    pub outcomes: Arc<Vec<Outcome>>,
    /// Living and defeated opponents by place, without the partner. Updated in the shop only, so it reveals nothing.
    pub opponents: Arc<Vec<Opponent>>,
    /// The player's own side. Updated in the shop only.
    pub table: Arc<Table>,
    /// This match has the Timewarped Tavern.
    pub timewarps: bool,
    /// Set as soon as the log says the match is over, which may be before the player has seen it.
    pub finished: Option<Arc<Finished>>,
}

impl MatchView {
    /// The fight on screen.
    pub fn current_fight(&self) -> Option<&LoggedFight> {
        let mut fights = self.fights.iter();
        fights.find(|fight| {
            let shown =
                !self.duos || (fight.fighters.is_some() && fight.fighters == self.on_screen);
            self.stage == Stage::Combat && fight.id.0 == self.turn && shown
        })
    }

    /// How many places a match of this kind has.
    pub fn places(&self) -> u8 {
        places(self.duos)
    }
}

/// Duos ranks teams, so partners share a place.
pub fn places(duos: bool) -> u8 {
    if duos { 4 } else { 8 }
}

/// Whether this place counts as a win: the better half.
pub fn is_top(place: u8, duos: bool) -> bool {
    place <= places(duos) / 2
}

/// Leaving a match skips the last animations, so their end is never logged.
const LEFT_MATCH_AFTER: Duration = Duration::from_secs(10);
/// Belongs to the game itself while the Timewarped Tavern is part of a match.
const TIMEWARP_CARD: &[u8] = b"CardID=BG34_BlackMarket";
/// How often the opponents are looked at in the shop.
const OPPONENTS_EVERY_MS: u32 = 3_000;

impl MatchView {
    /// The stage to display, given how long the log has been quiet.
    pub fn stage_after(&self, quiet: Duration) -> Stage {
        if self.log_complete && quiet >= LEFT_MATCH_AFTER {
            Stage::GameOver
        } else {
            self.stage
        }
    }
}

#[derive(Default)]
pub struct Game {
    tracker: Tracker,
    offer: HeroOffer,
    view: MatchView,
    match_number: u32,
    counted_actions: usize,
    /// Where the log is, which may be ahead of the screen.
    log_phase: Option<Phase>,
    matches: u64,
    opponents_at: Option<u32>,
    boards: BTreeMap<u8, Arc<SeenBoard>>,
    /// The latest size of the player's deity in the log, which forgets it when the match ends. It
    /// may be ahead of the screen, so it is only for the history.
    deity: Option<Deity>,
    /// Attack and health of the current opponent's deity, and of all by round. Also ahead.
    rival: (i32, i32),
    rivals: BTreeMap<FightId, (i32, i32)>,
    /// The fight that is being logged.
    fighting: Option<FightId>,
    /// Every fight of this match as it was first logged.
    packed: BTreeMap<FightId, Vec<u8>>,
    /// The partner's seat. The log gives it before anything else about the match.
    partner: Option<u8>,
    /// The round the log is in.
    log_round: u32,
    /// Whose boards met in each round of Duos, in order and as logged, so ahead of the screen.
    chains: BTreeMap<u32, Vec<Fighters>>,
    /// Friendly and opposing seat in the log and on screen, while they fight.
    fighters: [Option<u8>; 2],
    on_screen: [Option<u8>; 2],
    /// The game's own turn on screen, which counts the shop and the fight separately.
    shown_turn: Option<u8>,
    /// The last line of the log put someone else in front.
    switched: bool,
    /// Log time when the match began.
    began: Option<u32>,
}

impl Game {
    /// Starts over for a new log file. `preceding` is the number of matches skipped in that file.
    pub fn reset(&mut self, preceding: u32) {
        let matches = self.matches + 1;
        *self = Self::default();
        self.matches = matches;
        self.view.id = matches;
        self.tracker.set_match_number(preceding);
        self.match_number = preceding;
    }

    pub fn view(&self) -> &MatchView {
        &self.view
    }

    pub fn snapshot(&self) -> Option<Snapshot> {
        self.tracker.snapshot()
    }

    /// Frees the finished match's data. The view stays; [`Self::snapshot`] becomes mostly empty.
    pub fn release_finished(&mut self) {
        if self.view.stage == Stage::GameOver {
            self.tracker.compact_completed_match();
            self.packed.clear();
        }
    }

    /// Feeds one log line. Returns `true` when the view changed.
    pub fn ingest(&mut self, line: &[u8]) -> bool {
        // Before the tracker, which looks at the boards as soon as the fight goes on.
        let switched = self.fighter_changed(line);
        if let Some((b"TURN", turn)) = last_tag(line)
            && contains(line, b"PowerTaskList.")
            && contains(line, b"Entity=GameEntity ")
        {
            self.shown_turn = Some(turn);
        }
        // Only the log itself, not its repetition while the screen follows.
        let about_deity = table::changes_deity(line) && contains(line, b"GameState.");
        let own_deity = about_deity.then(|| self.tracker.live_bg_counters().deity_stats);
        let changed = match self.tracker.ingest(line) {
            Change::Match | Change::Phase => self.phase_changed(line) | self.look_at_shop(),
            Change::Action => self.action_logged() | self.look_at_shop(),
            Change::Combat => self.fight_logged(),
            Change::None | Change::Triple => false,
        } | self.look_at_opponents(line);
        if let Some(before) = own_deity {
            self.deity_logged(line, before);
        }
        // Set up at the start of the first turn.
        let timewarps =
            self.view.turn <= 1 && !self.view.timewarps && contains(line, TIMEWARP_CARD);
        self.view.timewarps |= timewarps;
        // Heroes are only offered before the first turn.
        let picking = self.view.turn == 0
            && std::str::from_utf8(line).is_ok_and(|line| self.offer.ingest(line));
        if picking {
            self.view.offered = Arc::new(self.offer.heroes().map(str::to_owned).collect());
        }
        changed || picking || timewarps || switched
    }

    /// Follows who is in front in Duos. Returns `true` when the view changed.
    fn fighter_changed(&mut self, line: &[u8]) -> bool {
        if line.ends_with(b"CREATE_GAME") && contains(line, b"GameState.") {
            self.partner = None;
        }
        let tag = last_tag(line);
        if let Some((b"BACON_DUO_TEAMMATE_PLAYER_ID", seat)) = tag {
            self.partner = Some(seat).filter(|&seat| seat != 0);
        }
        if !self.view.duos {
            return false;
        }
        let logged = line
            .get(19..)
            .is_some_and(|rest| rest.starts_with(b"GameState."));
        let Some((b"BACON_CURRENT_COMBAT_PLAYER_ID", seat)) = tag else {
            if logged {
                self.switched = false;
            }
            return false;
        };
        let friendly = Some(seat) == self.view.seat || Some(seat) == self.partner;
        let shown = if logged {
            &mut self.fighters
        } else {
            &mut self.on_screen
        };
        if seat == 0 {
            // After the fight. The screen keeps the last one until the shop opens.
            if logged {
                *shown = [None; 2];
            }
            return false;
        }
        shown[usize::from(!friendly)] = Some(seat);
        let [Some(friendly), Some(opposing)] = *shown else {
            self.switched |= logged;
            return false;
        };
        let now = Fighters { friendly, opposing };
        if logged {
            let chain = self.chains.entry(self.log_round).or_default();
            // If both sides fall together, both partners step in one after the other.
            if self.switched {
                chain.pop();
            }
            chain.push(now);
            self.switched = true;
            return false;
        }
        let changed = self.view.on_screen != Some(now);
        self.view.on_screen = Some(now);
        changed
    }

    /// Looks at the player's own side. Call it when no more lines are waiting, because one action
    /// takes many lines. Returns `true` when the view changed.
    pub fn look_at_table(&mut self) -> bool {
        if self.view.stage != Stage::Shop || self.log_phase != Some(Phase::Recruit) {
            return false;
        }
        let raw = self.tracker.live_bg_counters();
        let board = self.tracker.live_friendly_state().map(|own| own.board);
        let table = Table {
            board: minions(&board.unwrap_or_default()),
            buffs: table::buffs(&raw),
            deity: table::deity(&raw),
        };
        let changed = *self.view.table != table;
        if changed {
            self.view.table = Arc::new(table);
        }
        changed
    }

    /// The log names an opponent's deity after the opponent, whom the tracker does not know by
    /// name. A change that leaves the player's own deity as it was belongs to the opponent.
    fn deity_logged(&mut self, line: &[u8], before: (i32, i32)) {
        let raw = self.tracker.live_bg_counters();
        if raw.deity_stats != before {
            // In a fight of Duos the player has the deity of whoever is in front.
            let own = !self.view.duos || self.log_phase == Some(Phase::Recruit);
            // One of them is set to zero before the other.
            if own
                && let Some(deity) = table::deity(&raw)
                && deity.attack > 0
                && deity.health > 0
            {
                self.deity = Some(deity);
            }
        } else if let Some((is_attack, value)) = table::deity_change(line) {
            if is_attack {
                self.rival.0 = value;
            } else {
                self.rival.1 = value;
            }
            // Their partner is about to step in, whose deity belongs to the next fight.
            if self.view.duos && value == 0 {
                self.fighting = None;
            }
            self.remember_rival();
        }
    }

    fn remember_rival(&mut self) {
        // Both are zero again after the fight.
        if let Some(fight) = self.fighting
            && self.rival.0 > 0
            && self.rival.1 > 0
        {
            self.rivals.insert(fight, self.rival);
        }
    }

    fn phase_changed(&mut self, line: &[u8]) -> bool {
        let Some(snapshot) = self.tracker.snapshot() else {
            return false;
        };
        self.log_phase = Some(snapshot.phase);
        let before = self.view.clone();
        if snapshot.match_number != self.match_number {
            self.match_number = snapshot.match_number;
            self.matches += 1;
            self.opponents_at = None;
            self.boards.clear();
            self.deity = None;
            self.rivals.clear();
            self.packed.clear();
            self.chains.clear();
            self.shown_turn = None;
            (self.fighters, self.on_screen) = Default::default();
            self.began = line_clock_ms(line);
            self.view = MatchView {
                id: self.matches,
                match_number: snapshot.match_number,
                ..Default::default()
            };
            self.offer = HeroOffer::default();
            self.counted_actions = 0;
        }
        if snapshot.phase != Phase::Combat {
            (self.fighting, self.rival) = (None, (0, 0));
        }
        self.log_round = snapshot.round;
        self.view.seat = snapshot.local_seat;
        self.view.duos = snapshot.mode.contains("DUO");
        self.view.partner = self.partner.filter(|_| self.view.duos);
        let stage = stage(snapshot.visual_phase, snapshot.phase);
        if stage != self.view.stage
            && let Some(now) = line_clock_ms(line)
        {
            if stage == Stage::Shop {
                self.view.apm.shop_opened(now);
            } else if self.view.stage == Stage::Shop {
                self.view.apm.shop_closed(now);
            }
        }
        if stage != Stage::Combat {
            (self.on_screen, self.view.on_screen) = ([None; 2], None);
        }
        self.view.stage = stage;
        self.view.log_complete = snapshot.phase == Phase::GameOver;
        if self.view.log_complete && self.view.finished.is_none() {
            let now = line_clock_ms(line);
            let length = self.began.zip(now).map(|(from, to)| elapsed_ms(from, to));
            // The place may arrive a little later, so this may take another attempt.
            self.view.finished = self.finished(&snapshot, length).map(Arc::new);
        }
        if matches!(stage, Stage::Shop | Stage::Combat) {
            self.view.turn = visible_turn(stage, snapshot.phase, snapshot.round, self.shown_turn);
        }
        self.collect_outcomes();
        self.view != before
    }

    fn fight_logged(&mut self) -> bool {
        let last = self.view.fights.last().map_or((0, 0), |fight| fight.id);
        let new: Vec<LoggedFight> = if self.view.duos {
            let waves = self.tracker.duos_fights().iter();
            waves
                .filter(|wave| (wave.round, wave.wave) > last)
                .map(|wave| {
                    let fighters = fighters(wave);
                    LoggedFight {
                        id: (wave.round, wave.wave),
                        fight: Fight(Arc::new(wave.combat.clone())),
                        fighters: Some(fighters),
                        partner: wave.friendly_is_teammate,
                        deciding: self.is_deciding(wave.round, fighters),
                    }
                })
                .collect()
        } else {
            let fight = self.tracker.fights().last();
            fight
                .filter(|fight| fight.round > last.0)
                .map(|fight| LoggedFight {
                    id: (fight.round, 1),
                    fight: Fight(Arc::new(fight.clone())),
                    fighters: None,
                    partner: false,
                    deciding: true,
                })
                .into_iter()
                .collect()
        };
        let any = !new.is_empty();
        for fight in new {
            match fight.fight.pack() {
                Ok(packed) => drop(self.packed.insert(fight.id, packed)),
                Err(error) => eprintln!("the fight cannot be kept: {error:#}"),
            }
            self.fighting = Some(fight.id);
            self.remember_rival();
            let fights = Arc::make_mut(&mut self.view.fights);
            fights.retain(|known| known.id.0 == fight.id.0);
            fights.push(fight);
        }
        self.collect_outcomes() | any
    }

    /// Whether both sides have already sent their second player.
    fn is_deciding(&self, round: u32, now: Fighters) -> bool {
        let chain = self.chains.get(&round).map_or(&[][..], Vec::as_slice);
        chain.iter().any(|before| before.friendly != now.friendly)
            && chain.iter().any(|before| before.opposing != now.opposing)
    }

    /// Who won this fight of Duos. The loser is the one whose partner steps in.
    fn result(&self, round: u32, now: Fighters, damage: Option<i16>) -> Option<i8> {
        let chain = self.chains.get(&round)?;
        let at = chain.iter().position(|&fighters| fighters == now)?;
        let Some(next) = chain.get(at + 1) else {
            return damage.map(sign);
        };
        let (side, last): (i8, _) =
            match (next.friendly == now.friendly, next.opposing == now.opposing) {
                (true, false) => (1, chain.iter().any(|old| old.friendly != now.friendly)),
                (false, true) => (-1, chain.iter().any(|old| old.opposing != now.opposing)),
                _ => return Some(0),
            };
        // Who has no partner left stays in front even without minions. Then nothing attacks any
        // more, and the round goes to the other side.
        let waves = self.tracker.duos_fights_for_round(round);
        if last && waves.iter().all(|wave| fighters(wave) != *next) {
            return damage.map(|damage| if sign(damage) == side { side } else { 0 });
        }
        Some(side)
    }

    /// Adds results once the player has seen the fight end.
    fn collect_outcomes(&mut self) -> bool {
        let watched = match self.view.stage {
            Stage::Shop | Stage::Combat => self.view.turn.saturating_sub(1),
            Stage::GameOver => u32::MAX,
            Stage::Idle | Stage::HeroPick => return false,
        };
        let last = self
            .view
            .outcomes
            .last()
            .map_or(0, |outcome| outcome.fight.0);
        let rounds = self.tracker.fights().iter();
        let new: Vec<Outcome> = rounds
            .filter(|fight| fight.round > last && fight.round <= watched)
            .filter_map(|fight| Some((fight.round, fight.observed_damage?)))
            .flat_map(|(round, damage)| self.outcomes(round, damage))
            .collect();
        if new.is_empty() {
            return false;
        }
        Arc::make_mut(&mut self.view.outcomes).extend(new);
        true
    }

    /// The results of all fights in a round that ended with this damage.
    fn outcomes(&self, round: u32, damage: i16) -> Vec<Outcome> {
        if !self.view.duos {
            return vec![Outcome {
                fight: (round, 1),
                result: sign(damage),
                damage: Some(damage),
            }];
        }
        let waves = self.tracker.duos_fights_for_round(round);
        let count = waves.len();
        let outcomes = waves.iter().enumerate().filter_map(|(index, wave)| {
            Some(Outcome {
                fight: (round, wave.wave),
                result: self.result(round, fighters(wave), Some(damage))?,
                damage: (index + 1 == count).then_some(damage),
            })
        });
        outcomes.collect()
    }

    /// Looks at the other players every few seconds while the log and the screen are in the shop.
    fn look_at_opponents(&mut self, line: &[u8]) -> bool {
        if self.view.stage != Stage::Shop {
            self.opponents_at = None;
            return false;
        }
        let Some(now) = line_clock_ms(line) else {
            return false;
        };
        if self
            .opponents_at
            .is_some_and(|last| elapsed_ms(last, now) < OPPONENTS_EVERY_MS)
        {
            return false;
        }
        self.opponents_at = Some(now);
        let Some(snapshot) = self.tracker.snapshot() else {
            return false;
        };
        if snapshot.phase != Phase::Recruit {
            return false;
        }
        for wave in self.tracker.duos_fights() {
            let (seat, id) = (wave.opposing_seat, (wave.round, wave.wave));
            // Who stays for the next fight of a round has lost minions, so the first one counts.
            if wave.combat.observed_ghost != Some(true)
                && self.boards.get(&seat).is_none_or(|b| b.round < wave.round)
            {
                let board = SeenBoard {
                    deity: self.rivals.get(&id).copied(),
                    ..seen_board(&wave.combat)
                };
                self.boards.insert(seat, Arc::new(board));
            }
        }
        let solo = if self.view.duos {
            &[][..]
        } else {
            &snapshot.fights
        };
        for fight in solo {
            // The ghost of a defeated player fights under another hero, and is of no interest.
            let hero = fight.observed_opponent_hero.as_deref();
            let seat = fight.observed_opponent_seat.or_else(|| {
                let same = |other: &&bg_state_engine::Hero| other.card_id.as_deref() == hero;
                snapshot.lobby_heroes.iter().find(same)?.seat
            });
            if let (Some(_), Some(seat)) = (hero, seat)
                && self.boards.get(&seat).is_none_or(|b| b.round < fight.round)
            {
                let deity = self.rivals.get(&(fight.round, 1)).copied();
                let board = SeenBoard {
                    deity,
                    ..seen_board(fight)
                };
                self.boards.insert(seat, Arc::new(board));
            }
        }
        let opponents: Vec<Opponent> = snapshot
            .lobby_heroes
            .iter()
            .filter(|hero| hero.seat.is_some() && hero.seat != snapshot.local_seat)
            .filter(|hero| hero.seat != self.view.partner)
            .filter_map(|hero| {
                let seat = hero.seat?;
                Some(Opponent {
                    seat,
                    hero: hero.card_id.clone()?,
                    place: hero
                        .visual_leaderboard_place
                        .unwrap_or(hero.leaderboard_place),
                    tier: hero.tavern_tier,
                    triples: hero.triples.unwrap_or(0),
                    health: hero.health.unwrap_or(0),
                    next: snapshot.next_opponent_seat == Some(seat),
                    seen: self.boards.get(&seat).cloned(),
                })
            })
            .collect();
        let changed = *self.view.opponents != opponents;
        if changed {
            self.view.opponents = Arc::new(opponents);
        }
        changed
    }

    /// Remembers the cards in Bob's shop. Returns `true` if there was a new one.
    fn look_at_shop(&mut self) -> bool {
        if self.view.stage != Stage::Shop {
            return false;
        }
        let before = self.view.shop_seen.len();
        for card in self.tracker.live_bg_counters().shop_card_ids {
            if !self.view.shop_seen.contains(&card) {
                Arc::make_mut(&mut self.view.shop_seen).insert(card);
            }
        }
        self.view.shop_seen.len() > before
    }

    fn action_logged(&mut self) -> bool {
        let Some(total) = self.tracker.observation().map(|o| o.action_count as usize) else {
            return false;
        };
        let new = total.saturating_sub(self.counted_actions);
        self.counted_actions = total;
        for _ in 0..new {
            self.view.apm.action();
        }
        new > 0 && self.view.stage == Stage::Shop
    }

    /// `None` for a match without a known place, such as one that was left while it ran.
    fn finished(&self, snapshot: &Snapshot, length_ms: Option<u32>) -> Option<Finished> {
        let round = |id: FightId, fight: &Combat| Round {
            round: id.0,
            part: id.1,
            partner: false,
            result: fight.observed_damage.map(sign),
            damage: fight.observed_damage,
            opponent: fight.observed_opponent_hero.clone(),
            tier: fight.setup.friendly.tavern_tier,
            opponent_tier: fight.setup.opposing.tavern_tier,
            board: minions(
                fight
                    .start
                    .as_ref()
                    .map_or(&fight.friendly, |start| &start.friendly),
            ),
            opposing: seen_board(fight).minions,
            fight: self.packed.get(&id).cloned().unwrap_or_default(),
        };
        let duos = snapshot.mode.contains("DUO");
        let rounds: Vec<Round> = if duos {
            let waves = self.tracker.duos_fights();
            let damage = |round| {
                let mut fights = snapshot.fights.iter();
                fights.find(|fight| fight.round == round)?.observed_damage
            };
            let is_last = |index: usize| {
                let next = waves.get(index + 1);
                next.is_none_or(|next| next.round != waves[index].round)
            };
            let rounds = waves.iter().enumerate().map(|(index, wave)| {
                let damage = damage(wave.round);
                Round {
                    partner: wave.friendly_is_teammate,
                    result: self.result(wave.round, fighters(wave), damage),
                    damage: damage.filter(|_| is_last(index)),
                    ..round((wave.round, wave.wave), &wave.combat)
                }
            });
            rounds.collect()
        } else {
            let rounds = snapshot.fights.iter();
            rounds.map(|fight| round((fight.round, 1), fight)).collect()
        };
        let partner = self.partner.filter(|_| duos).and_then(|seat| {
            let mut heroes = snapshot.lobby_heroes.iter();
            heroes.find(|hero| hero.seat == Some(seat))?.card_id.clone()
        });
        Some(Finished {
            key: snapshot.game_seed?.to_string(),
            hero: snapshot.local_hero.clone()?,
            place: snapshot.observed_placement?,
            duos,
            partner,
            totals: Totals::new(snapshot, &rounds, length_ms.unwrap_or(0) / 1000),
            rounds,
            deity: self.deity,
        })
    }
}

fn fighters(wave: &DuosCombat) -> Fighters {
    Fighters {
        friendly: wave.friendly_seat,
        opposing: wave.opposing_seat,
    }
}

fn sign(damage: i16) -> i8 {
    damage.signum() as i8
}

/// Name and small number of the tag at the end of a line.
fn last_tag(line: &[u8]) -> Option<(&[u8], u8)> {
    let mut words = line.trim_ascii_end().rsplitn(3, |&byte| byte == b' ');
    let value = words.next()?.strip_prefix(b"value=")?;
    let tag = words.next()?.strip_prefix(b"tag=")?;
    Some((tag, std::str::from_utf8(value).ok()?.parse().ok()?))
}

/// The opponent's board as it entered the fight.
fn seen_board(fight: &Combat) -> SeenBoard {
    let start = fight.start.as_ref();
    SeenBoard {
        round: fight.round,
        minions: minions(start.map_or(&fight.opposing, |start| &start.opposing)),
        deity: None,
    }
}

fn contains(line: &[u8], part: &[u8]) -> bool {
    line.windows(part.len()).any(|window| window == part)
}

fn minions(list: &[Minion]) -> Vec<SeenMinion> {
    let known = list.iter().filter_map(|minion| {
        Some(SeenMinion {
            card: minion.card_id.clone()?,
            attack: minion.attack.unwrap_or(0),
            health: minion.health.unwrap_or(0),
            golden: minion.golden == Some(true),
        })
    });
    known.collect()
}

fn stage(visual: Option<Phase>, logged: Phase) -> Stage {
    match visual.unwrap_or(logged) {
        Phase::Lobby => Stage::Idle,
        Phase::HeroSelect => Stage::HeroPick,
        Phase::Recruit => Stage::Shop,
        Phase::Combat => Stage::Combat,
        Phase::GameOver => Stage::GameOver,
    }
}

/// The log may already be in the next shop phase while the fight is still being animated, or even
/// before the fight appeared on the screen.
fn visible_turn(stage: Stage, logged: Phase, round: u32, shown: Option<u8>) -> u32 {
    let behind = shown.is_some_and(|shown| u32::from(shown).div_ceil(2) + 1 == round);
    if behind || (stage == Stage::Combat && logged == Phase::Recruit) {
        round.saturating_sub(1).max(1)
    } else {
        round.max(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(game: &mut Game, lines: &[&str]) {
        for line in lines {
            game.ingest(line.as_bytes());
        }
    }

    const START: [&str; 5] = [
        "D 18:00:00.0000000 GameState.DebugPrintPower() - CREATE_GAME",
        "D 18:00:00.0000000 GameState.DebugPrintPower() -     GameEntity EntityID=1",
        "D 18:00:00.0000000 GameState.DebugPrintGame() - GameType=GT_BATTLEGROUNDS",
        "D 18:00:40.0000000 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=1 ",
        "D 18:00:40.0000000 PowerTaskList.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=1 ",
    ];

    #[test]
    fn opens_the_shop_on_turn_one() {
        let mut game = Game::default();
        feed(&mut game, &START);
        assert_eq!(game.view().stage, Stage::Shop);
        assert_eq!(game.view().turn, 1);
    }

    #[test]
    fn keeps_showing_combat_until_the_animation_ends() {
        let mut game = Game::default();
        feed(&mut game, &START);
        feed(
            &mut game,
            &[
                "D 18:01:20.0000000 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=2 ",
                "D 18:01:20.0000000 PowerTaskList.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=2 ",
                "D 18:01:21.0000000 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=3 ",
            ],
        );
        assert_eq!((game.view().stage, game.view().turn), (Stage::Combat, 1));
        feed(
            &mut game,
            &[
                "D 18:01:35.0000000 PowerTaskList.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=3 ",
            ],
        );
        assert_eq!((game.view().stage, game.view().turn), (Stage::Shop, 2));
    }

    #[test]
    fn a_fight_that_was_not_shown_yet_stays_a_secret() {
        let mut game = Game::default();
        feed(&mut game, &START);
        // The log finished the whole fight while the screen still showed the shop.
        feed(
            &mut game,
            &[
                "D 18:01:20.0000000 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=2 ",
                "D 18:01:20.1000000 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=3 ",
            ],
        );
        assert_eq!((game.view().stage, game.view().turn), (Stage::Shop, 1));
        for (turn, expected) in [(2, (Stage::Combat, 1)), (3, (Stage::Shop, 2))] {
            let line = format!(
                "D 18:01:21.0000000 PowerTaskList.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value={turn} "
            );
            game.ingest(line.as_bytes());
            assert_eq!((game.view().stage, game.view().turn), expected);
        }
    }

    #[test]
    fn leaving_early_ends_the_match_once_the_log_is_quiet() {
        let mut game = Game::default();
        feed(&mut game, &START);
        feed(
            &mut game,
            &[
                "D 18:01:00.0000000 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=STATE value=COMPLETE ",
            ],
        );
        let view = game.view();
        assert!(view.log_complete);
        assert_eq!(view.stage_after(Duration::from_secs(1)), Stage::Shop);
        assert_eq!(view.stage_after(Duration::from_secs(10)), Stage::GameOver);
    }

    #[test]
    fn a_new_match_starts_clean_after_release() {
        let mut game = Game::default();
        feed(&mut game, &START);
        feed(
            &mut game,
            &[
                "D 18:01:00.0000000 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=STATE value=COMPLETE ",
                "D 18:01:05.0000000 PowerTaskList.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=STATE value=COMPLETE ",
            ],
        );
        assert_eq!(game.view().stage, Stage::GameOver);
        game.release_finished();
        feed(&mut game, &START);
        assert_eq!((game.view().stage, game.view().turn), (Stage::Shop, 1));
        assert!(!game.view().log_complete);
    }

    #[test]
    fn remembers_the_deity_after_the_match() {
        let mut game = Game::default();
        feed(
            &mut game,
            &[
                "D 18:00:00.0000000 GameState.DebugPrintPower() - CREATE_GAME",
                "D 18:00:00.0000000 GameState.DebugPrintPower() - GameEntity EntityID=1",
                "D 18:00:00.0000000 GameState.DebugPrintPower() - tag=BACON_GLOBAL_OLD_GOD_DBID value=130610",
                "D 18:00:00.0000000 GameState.DebugPrintPower() - Player EntityID=2 PlayerID=1",
                "D 18:00:00.0000000 GameState.DebugPrintPower() - Player EntityID=3 PlayerID=2",
                "D 18:00:00.0000000 GameState.DebugPrintGame() - PlayerID=1, PlayerName=Local#1111",
                "D 18:00:00.0000000 GameState.DebugPrintGame() - GameType=GT_BATTLEGROUNDS",
                "D 18:00:40.0000000 GameState.DebugPrintPower() - TAG_CHANGE Entity=1 tag=TURN value=1",
                "D 18:00:40.0000000 GameState.DebugPrintPower() - FULL_ENTITY - Creating ID=10 CardID=TB_BaconShop_HERO_18",
                "D 18:00:40.0000000 GameState.DebugPrintPower() - tag=CONTROLLER value=1",
                "D 18:00:40.0000000 GameState.DebugPrintPower() - tag=CARDTYPE value=HERO",
                "D 18:00:40.0000000 GameState.DebugPrintPower() - TAG_CHANGE Entity=2 tag=HERO_ENTITY value=10",
                "D 18:00:50.0000000 GameState.DebugPrintPower() - TAG_CHANGE Entity=2 tag=BACON_OLD_GOD_ATTACK value=7 ",
                "D 18:00:50.0000000 GameState.DebugPrintPower() - TAG_CHANGE Entity=2 tag=BACON_OLD_GOD_HEALTH value=4 ",
                "D 18:01:20.0000000 GameState.DebugPrintPower() - TAG_CHANGE Entity=1 tag=TURN value=2",
                "D 18:01:21.0000000 GameState.DebugPrintPower() - TAG_CHANGE Entity=2 tag=BACON_OLD_GOD_ATTACK value=12 ",
                "D 18:01:21.0000000 GameState.DebugPrintPower() - TAG_CHANGE Entity=2 tag=BACON_OLD_GOD_HEALTH value=9 ",
            ],
        );
        let last = Some(Deity {
            dbf: 130_610,
            attack: 12,
            health: 9,
        });
        assert_eq!(game.deity, last);
        feed(
            &mut game,
            &[
                "D 18:01:30.0000000 GameState.DebugPrintPower() - TAG_CHANGE Entity=2 tag=BACON_OLD_GOD_ATTACK value=0 ",
                "D 18:01:30.0000000 GameState.DebugPrintPower() - TAG_CHANGE Entity=2 tag=BACON_OLD_GOD_HEALTH value=0 ",
                "D 18:02:00.0000000 GameState.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=STATE value=COMPLETE ",
            ],
        );
        assert!(game.view().log_complete);
        assert_eq!(game.deity, last);
        feed(&mut game, &START);
        assert_eq!(game.deity, None);
    }

    #[test]
    fn tells_the_opponents_deity_from_the_players_own() {
        let mut game = Game::default();
        feed(&mut game, &START);
        let set = |name: &str, tag: &str, value: i32| {
            format!(
                "D 18:01:21.0000000 GameState.DebugPrintPower() - TAG_CHANGE Entity={name} tag=BACON_OLD_GOD_{tag} value={value} "
            )
        };
        // Logged before the first attack.
        for line in [set("Rival", "ATTACK", 466), set("Rival", "HEALTH", 397)] {
            game.ingest(line.as_bytes());
        }
        assert!(game.rivals.is_empty() && game.deity.is_none());
        game.fighting = Some((4, 1));
        game.remember_rival();
        for line in [
            set("Rival", "ATTACK", 471),
            set("Rival", "HEALTH", 402),
            // The screen follows with the older number.
            set("Rival", "ATTACK", 466).replace("GameState", "PowerTaskList"),
            set("Rival", "ATTACK", 0),
            set("Rival", "HEALTH", 0),
        ] {
            game.ingest(line.as_bytes());
        }
        assert_eq!(game.rivals, BTreeMap::from([((4, 1), (471, 402))]));
    }

    #[test]
    fn a_packed_fight_comes_back() {
        let fight = serde_json::json!({
            "round": 7, "clock": "", "expected_opponent_seat": 3,
            "observed_opponent_seat": 3, "observed_opponent_hero": "HERO",
            "observed_ghost": null, "friendly": [], "opposing": []
        });
        let fight = Fight(Arc::new(serde_json::from_value(fight).unwrap()));
        let back = Fight::unpack(&fight.pack().unwrap()).unwrap();
        assert_eq!((back.0.round, back.0.observed_opponent_seat), (7, Some(3)));
        assert!(Fight::unpack(b"nothing").is_err());
    }

    #[test]
    fn ignores_other_modes() {
        let mut lines = START.map(str::to_owned);
        lines[2] = lines[2].replace("GT_BATTLEGROUNDS", "GT_RANKED");
        let mut game = Game::default();
        feed(&mut game, &lines.each_ref().map(String::as_str));
        assert_eq!(game.view().stage, Stage::Idle);
    }

    /// A made-up match of Duos: the player is at seat 1 with a partner at 2, against 5 and 6.
    struct Duos(Game);

    impl Duos {
        fn new() -> Self {
            let mut duos = Self(Game::default());
            duos.log("CREATE_GAME");
            duos.log("GameEntity EntityID=1");
            duos.log("tag=GAME_SEED value=77");
            duos.log("Player EntityID=2 PlayerID=1");
            duos.log("tag=BACON_DUO_TEAMMATE_PLAYER_ID value=2");
            duos.log("Player EntityID=3 PlayerID=12");
            for line in [
                "PlayerID=1, PlayerName=Local#1111",
                "GameType=GT_BATTLEGROUNDS_DUO",
            ] {
                let line = format!("D 18:00:00.0000000 GameState.DebugPrintGame() - {line}");
                duos.0.ingest(line.as_bytes());
            }
            duos.turn(1);
            duos
        }

        fn log(&mut self, text: &str) {
            let line = format!("D 18:00:40.0000000 GameState.DebugPrintPower() - {text}");
            self.0.ingest(line.as_bytes());
        }

        fn screen(&mut self, text: &str) {
            let line = format!("D 18:00:41.0000000 PowerTaskList.DebugPrintPower() - {text}");
            self.0.ingest(line.as_bytes());
        }

        fn turn(&mut self, turn: u32) {
            self.log(&format!(
                "TAG_CHANGE Entity=GameEntity tag=TURN value={turn} "
            ));
        }

        fn create(&mut self, id: u32, card: &str, kind: &str, seat: u8, tags: &[(&str, i32)]) {
            self.log(&format!("FULL_ENTITY - Creating ID={id} CardID={card}"));
            self.log(&format!("tag=CONTROLLER value={seat}"));
            self.log(&format!("tag=CARDTYPE value={kind}"));
            self.log("tag=ZONE value=PLAY");
            for (tag, value) in tags {
                self.log(&format!("tag={tag} value={value}"));
            }
        }

        fn minion(&mut self, id: u32, seat: u8) {
            let tags = [("ZONE_POSITION", 1), ("ATK", 2), ("HEALTH", 3)];
            self.create(id, &format!("M{id}"), "MINION", seat, &tags);
        }

        /// Puts the hero of a player in front.
        fn hero(&mut self, id: u32, seat: u8) {
            let tags = [("HEALTH", 30), ("ARMOR", 5), ("BACON_COMBAT_PHASE_HERO", 1)];
            self.create(id, &format!("H{id}"), "HERO", seat, &tags);
            let player = if seat == 1 { 2 } else { 3 };
            self.log(&format!(
                "TAG_CHANGE Entity={player} tag=HERO_ENTITY value={id} "
            ));
        }

        /// Somebody steps in, whom the log calls by a name it never explained.
        fn fighter(&mut self, name: &str, seat: u8) {
            self.log(&fighter(name, seat));
        }

        fn dies(&mut self, id: u32) {
            self.log(&format!("TAG_CHANGE Entity={id} tag=ZONE value=GRAVEYARD "));
        }

        fn attack(&mut self, from: u32, to: u32) {
            self.log(&format!(
                "BLOCK_START BlockType=ATTACK Entity={from} EffectCardId= EffectIndex=0 Target={to} SubOption=-1"
            ));
            self.log("BLOCK_END");
        }

        fn results(&self) -> Vec<(FightId, i8, Option<i16>)> {
            let outcomes = self.0.view().outcomes.iter();
            outcomes
                .map(|outcome| (outcome.fight, outcome.result, outcome.damage))
                .collect()
        }
    }

    fn fighter(name: &str, seat: u8) -> String {
        format!("TAG_CHANGE Entity={name} tag=BACON_CURRENT_COMBAT_PLAYER_ID value={seat} ")
    }

    #[test]
    fn a_round_of_duos_is_a_chain_of_fights() {
        let mut duos = Duos::new();
        let view = duos.0.view();
        assert_eq!((view.stage, view.duos), (Stage::Shop, true));
        assert_eq!(
            (view.seat, view.partner, view.places()),
            (Some(1), Some(2), 4)
        );

        duos.turn(2);
        duos.screen("TAG_CHANGE Entity=GameEntity tag=TURN value=2 ");
        // The partner fights first and loses.
        duos.fighter("Local#1111", 2);
        duos.fighter("Rival Ann", 5);
        duos.hero(20, 1);
        duos.hero(50, 12);
        duos.minion(21, 1);
        duos.minion(51, 12);
        duos.attack(21, 51);
        duos.dies(21);
        duos.fighter("Local#1111", 1);
        duos.hero(10, 1);
        duos.minion(11, 1);
        duos.attack(51, 11);
        // The player beats the first opponent and then the second.
        duos.dies(51);
        duos.fighter("Rival Bob", 6);
        duos.hero(60, 12);
        duos.minion(61, 12);
        duos.attack(11, 61);
        duos.dies(61);
        duos.log("BLOCK_START BlockType=ATTACK Entity=10 EffectCardId= EffectIndex=0 Target=0 SubOption=-1");
        duos.log("TAG_CHANGE Entity=GameEntity tag=PROPOSED_DEFENDER value=60 ");
        duos.log("TAG_CHANGE Entity=60 tag=ARMOR value=1 ");
        duos.log("BLOCK_END");

        let fights: Vec<_> = duos.0.view().fights.iter().collect();
        let told = |fight: &&LoggedFight| (fight.id, fight.partner, fight.deciding);
        assert_eq!(
            fights.iter().map(told).collect::<Vec<_>>(),
            [
                ((1, 1), true, false),
                ((1, 2), false, false),
                ((1, 3), false, true)
            ]
        );
        assert_eq!(
            fights[2].fight.0.opposing[0].card_id.as_deref(),
            Some("M61")
        );

        // The screen follows, one fight after the other.
        let shown = |duos: &Duos| duos.0.view().current_fight().map(|fight| fight.id.1);
        assert_eq!(shown(&duos), None);
        for (name, seat, expected) in [
            ("Local#1111", 2, None),
            ("Rival Ann", 5, Some(1)),
            ("Local#1111", 1, Some(2)),
            ("Rival Bob", 6, Some(3)),
            ("Rival Bob", 0, Some(3)),
        ] {
            duos.screen(&fighter(name, seat));
            assert_eq!(shown(&duos), expected);
        }
        assert!(duos.results().is_empty());
        duos.turn(3);
        duos.screen("TAG_CHANGE Entity=GameEntity tag=TURN value=3 ");
        assert_eq!(shown(&duos), None);
        assert_eq!(
            duos.results(),
            [((1, 1), -1, None), ((1, 2), 1, None), ((1, 3), 1, Some(4))]
        );
    }

    #[test]
    fn a_board_that_fights_again_keeps_its_order_of_attack() {
        let mut duos = Duos::new();
        duos.turn(2);
        duos.fighter("Local#1111", 1);
        duos.fighter("Rival Ann", 5);
        duos.hero(10, 1);
        duos.hero(50, 12);
        for (id, seat, place) in [(11, 1, 1), (12, 1, 2), (13, 1, 3), (51, 12, 1)] {
            let tags = [("ZONE_POSITION", place), ("ATK", 2), ("HEALTH", 3)];
            duos.create(id, "M", "MINION", seat, &tags);
        }
        duos.attack(11, 51);
        duos.attack(51, 13);
        duos.attack(12, 51);
        duos.dies(51);
        duos.fighter("Rival Bob", 6);
        duos.hero(60, 12);
        duos.minion(61, 12);
        duos.attack(13, 61);
        let fights = duos.0.view().fights.iter();
        let attacked: Vec<_> = fights.map(|logged| logged.fight.0.setup.attacked).collect();
        // The first two of the player had their turn, and the second opponent is new.
        assert_eq!(attacked, [[0, 0], [2, 0]]);
    }

    #[test]
    fn both_boards_of_duos_may_fall_together() {
        let mut duos = Duos::new();
        let pair = |friendly, opposing| Fighters { friendly, opposing };
        for (name, seat) in [("Local#1111", 1), ("Rival", 5)] {
            duos.fighter(name, seat);
        }
        duos.log("BLOCK_END");
        for (name, seat) in [("Local#1111", 2), ("Rival", 6)] {
            duos.fighter(name, seat);
        }
        assert_eq!(duos.0.chains[&1], [pair(1, 5), pair(2, 6)]);
        assert_eq!(duos.0.result(1, pair(1, 5), Some(-3)), Some(0));
        assert_eq!(duos.0.result(1, pair(2, 6), Some(-3)), Some(-1));
        assert_eq!(duos.0.result(1, pair(1, 6), Some(-3)), None);

        // The partner has fought already, so nobody replaces the player.
        duos.0
            .chains
            .insert(2, vec![pair(2, 5), pair(1, 5), pair(1, 6)]);
        assert_eq!(duos.0.result(2, pair(1, 5), Some(-9)), Some(0));
        assert_eq!(duos.0.result(2, pair(1, 5), Some(9)), Some(1));
        assert_eq!(duos.0.result(2, pair(1, 5), None), None);
        // Somebody is still there to step in, so the player must have won.
        duos.0.chains.insert(3, vec![pair(1, 5), pair(1, 6)]);
        assert_eq!(duos.0.result(3, pair(1, 5), Some(-9)), Some(1));
    }

    #[test]
    fn the_last_own_board_is_the_one_that_entered_the_round() {
        let round = |round, partner, sizes: &[i32]| Round {
            round,
            part: 1,
            partner,
            result: None,
            damage: None,
            opponent: None,
            tier: None,
            opponent_tier: None,
            board: sizes
                .iter()
                .map(|&attack| SeenMinion {
                    card: String::new(),
                    attack,
                    health: 1,
                    golden: false,
                })
                .collect(),
            opposing: Vec::new(),
            fight: Vec::new(),
        };
        let game = Finished {
            key: String::new(),
            hero: String::new(),
            place: 1,
            duos: true,
            partner: None,
            rounds: vec![
                round(1, false, &[1]),
                round(2, true, &[9, 9, 9]),
                round(2, false, &[2, 2]),
                round(2, false, &[2]),
                round(3, true, &[9]),
                round(3, false, &[]),
            ],
            deity: None,
            totals: Totals::default(),
        };
        assert_eq!(game.last_board().len(), 2);
        assert_eq!(game.turns(), 3);
    }
}
