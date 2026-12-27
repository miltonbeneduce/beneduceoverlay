//! Hero statistics, adjusted for the minion types in the lobby.

use bo_core::tribe::{PER_LOBBY, Tribe};
use serde::{Deserialize, Serialize};
use std::io::Read;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HeroStats {
    pub id: String,
    pub games: u32,
    pub offered: u32,
    pub picked: u32,
    pub average: f64,
    pub deviation: f64,
    /// Share of games finishing 1st to 8th, or to 4th in Duos. Sums to about 1.
    pub places: [f64; 8],
    /// Games and average placement when this tribe is in the lobby.
    pub tribes: Vec<(Tribe, u32, f64)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Tier {
    S,
    A,
    B,
    C,
    D,
}

/// What the panel shows for one hero.
#[derive(Debug, Clone, PartialEq)]
pub struct Rating {
    pub tier: Tier,
    /// Average placement, adjusted when the lobby's tribes are known.
    pub average: f64,
    pub pick_rate: f64,
    pub places: [f64; 8],
    pub games: u32,
}

/// All heroes rated for one lobby.
pub struct Ratings<'a> {
    /// Heroes with their adjusted average, best first.
    order: Vec<(&'a HeroStats, f64)>,
}

impl<'a> Ratings<'a> {
    /// `lobby` is empty while the tribes are unknown.
    pub fn new(heroes: &'a [HeroStats], lobby: &[Tribe]) -> Self {
        let signal = signal_variance(heroes);
        let mut order: Vec<_> = heroes
            .iter()
            .map(|hero| (hero, hero.average + adjustment(hero, lobby, signal)))
            .collect();
        order.sort_by(|a, b| a.1.total_cmp(&b.1));
        Self { order }
    }

    pub fn get(&self, hero: &str) -> Option<Rating> {
        let rank = self.order.iter().position(|(stats, _)| stats.id == hero)?;
        let (stats, average) = self.order[rank];
        Some(Rating {
            tier: tier(rank as f64 / self.order.len() as f64),
            average,
            pick_rate: f64::from(stats.picked) / f64::from(stats.offered.max(1)),
            places: stats.places,
            games: stats.games,
        })
    }
}

/// S is the best 10% of heroes in this lobby, A the next 20%, B 30%, C 25% and D the rest.
fn tier(better_than: f64) -> Tier {
    match better_than {
        x if x < 0.10 => Tier::S,
        x if x < 0.30 => Tier::A,
        x if x < 0.60 => Tier::B,
        x if x < 0.85 => Tier::C,
        _ => Tier::D,
    }
}

/// Difference between a hero's average with `tribe` and overall, with its sampling variance.
fn effect(hero: &HeroStats, games: u32, average: f64) -> Option<(f64, f64)> {
    (games > 0 && games < hero.games).then(|| {
        let noise = 1.0 / f64::from(games) - 1.0 / f64::from(hero.games);
        (average - hero.average, hero.deviation.powi(2) * noise)
    })
}

/// How much tribes really matter: the spread of all effects, minus what chance alone explains.
fn signal_variance(heroes: &[HeroStats]) -> f64 {
    let (mut sum, mut count) = (0.0, 0u32);
    for hero in heroes {
        for &(_, games, average) in &hero.tribes {
            if let Some((effect, noise)) = effect(hero, games, average) {
                sum += effect.powi(2) - noise;
                count += 1;
            }
        }
    }
    (sum / f64::from(count.max(1))).max(0.0)
}

/// Expected change in placement for this exact lobby.
///
/// A lobby with one tribe has fewer slots for the others, so the published effects are smaller than
/// the real ones. With `n` tribes and 5 per lobby, `(n - 1) / (n - 5)` corrects that exactly when
/// effects add up. Each effect is first shrunk towards zero by how much of it is likely noise.
fn adjustment(hero: &HeroStats, lobby: &[Tribe], signal: f64) -> f64 {
    let known = hero.tribes.len();
    if lobby.len() != PER_LOBBY || known <= PER_LOBBY {
        return 0.0;
    }
    let scale = (known - 1) as f64 / (known - PER_LOBBY) as f64;
    let sum: f64 = hero
        .tribes
        .iter()
        .filter(|(tribe, ..)| lobby.contains(tribe))
        .filter_map(|&(_, games, average)| effect(hero, games, average))
        .map(|(effect, noise)| {
            let total = signal + noise;
            if total > 0.0 {
                effect * signal / total
            } else {
                effect
            }
        })
        .sum();
    scale * sum
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawFile {
    hero_stats: Vec<RawHero>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawHero {
    hero_card_id: String,
    data_points: u32,
    total_offered: u32,
    total_picked: u32,
    average_position: f64,
    standard_deviation: f64,
    placement_distribution: Vec<RawPlace>,
    #[serde(default)]
    tribe_stats: Vec<RawTribe>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RawPlace {
    pub rank: usize,
    pub total_matches: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawTribe {
    tribe: i32,
    data_points: u32,
    average_position: Option<f64>,
}

/// Turns match counts per place into shares.
pub(crate) fn shares(places: &[RawPlace]) -> [f64; 8] {
    let total: u32 = places.iter().map(|place| place.total_matches).sum();
    let mut shares = [0.0; 8];
    for place in places {
        if let Some(share) = place.rank.checked_sub(1).and_then(|i| shares.get_mut(i)) {
            *share = f64::from(place.total_matches) / f64::from(total.max(1));
        }
    }
    shares
}

/// Reads Firestone's hero file.
pub fn parse(input: impl Read) -> serde_json::Result<Vec<HeroStats>> {
    let file: RawFile = serde_json::from_reader(input)?;
    Ok(file
        .hero_stats
        .into_iter()
        .filter(|hero| hero.data_points > 0)
        .map(|hero| HeroStats {
            places: shares(&hero.placement_distribution),
            tribes: hero
                .tribe_stats
                .iter()
                .filter_map(|raw| {
                    Some((
                        Tribe::from_race(raw.tribe)?,
                        raw.data_points,
                        raw.average_position?,
                    ))
                })
                .collect(),
            id: hero.hero_card_id,
            games: hero.data_points,
            offered: hero.total_offered,
            picked: hero.total_picked,
            average: hero.average_position,
            deviation: hero.standard_deviation,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRIBES: [Tribe; 10] = [
        Tribe::Aberration,
        Tribe::Beast,
        Tribe::Demon,
        Tribe::Dragon,
        Tribe::Elemental,
        Tribe::Mech,
        Tribe::Murloc,
        Tribe::Pirate,
        Tribe::Quilboar,
        Tribe::Undead,
    ];

    fn hero(id: &str, average: f64, effects: &[f64], games: u32) -> HeroStats {
        HeroStats {
            id: id.into(),
            games,
            offered: games * 4,
            picked: games,
            average,
            deviation: 2.1,
            places: [0.125; 8],
            tribes: TRIBES
                .into_iter()
                .zip(effects)
                .map(|(tribe, effect)| (tribe, games / 2, average + effect))
                .collect(),
        }
    }

    /// Builds the published effects from known true ones by going through all 252 lobbies.
    #[test]
    fn recovers_the_true_average_of_every_lobby() {
        let truth = [0.2, -0.1, 0.05, -0.15, 0.0, 0.1, -0.05, 0.02, -0.12, 0.05];
        let lobbies: Vec<Vec<usize>> = (0u32..1024)
            .filter(|bits| bits.count_ones() == 5)
            .map(|bits| (0..10).filter(|i| bits >> i & 1 == 1).collect())
            .collect();
        assert_eq!(lobbies.len(), 252);
        let placement = |lobby: &[usize]| 4.0 + lobby.iter().map(|&i| truth[i]).sum::<f64>();
        let mean = |values: Vec<f64>| values.iter().sum::<f64>() / values.len() as f64;
        let average = mean(lobbies.iter().map(|l| placement(l)).collect());
        let effects: Vec<f64> = (0..10)
            .map(|tribe| {
                let with = lobbies.iter().filter(|l| l.contains(&tribe));
                mean(with.map(|l| placement(l)).collect()) - average
            })
            .collect();
        // So many games that nothing is noise.
        let stats = hero("H", average, &effects, 1_000_000_000);
        for lobby in &lobbies {
            let tribes: Vec<Tribe> = lobby.iter().map(|&i| TRIBES[i]).collect();
            let estimate = average
                + adjustment(
                    &stats,
                    &tribes,
                    signal_variance(std::slice::from_ref(&stats)),
                );
            assert!((estimate - placement(lobby)).abs() < 1e-4);
        }
    }

    #[test]
    fn noise_hardly_moves_the_average() {
        // Effects no larger than chance explains with this few games.
        let small = hero(
            "H",
            4.0,
            &[
                0.05, -0.05, 0.05, -0.05, 0.05, -0.05, 0.05, -0.05, 0.05, -0.05,
            ],
            1000,
        );
        let heroes = [small];
        let lobby = [
            Tribe::Aberration,
            Tribe::Demon,
            Tribe::Elemental,
            Tribe::Murloc,
            Tribe::Quilboar,
        ];
        assert_eq!(Ratings::new(&heroes, &lobby).get("H").unwrap().average, 4.0);
    }

    #[test]
    fn tiers_follow_the_ranking_and_unknown_lobbies_are_unadjusted() {
        let heroes: Vec<_> = (0..20)
            .map(|i| {
                hero(
                    &format!("H{i}"),
                    3.5 + f64::from(i) * 0.05,
                    &[0.0; 10],
                    5000,
                )
            })
            .collect();
        let ratings = Ratings::new(&heroes, &[]);
        assert_eq!(ratings.get("H0").unwrap().tier, Tier::S);
        assert_eq!(ratings.get("H2").unwrap().tier, Tier::A);
        assert_eq!(ratings.get("H19").unwrap().tier, Tier::D);
        assert_eq!(ratings.get("H4").unwrap().average, 3.7);
        assert_eq!(ratings.get("H4").unwrap().pick_rate, 0.25);
        assert!(ratings.get("missing").is_none());
    }
}
