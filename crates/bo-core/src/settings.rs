//! User settings, stored as TOML in `%APPDATA%\BeneduceOverlay\settings.toml`.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Accent colour as `#RRGGBB`.
    pub accent: String,
    /// Size of every panel relative to the game window. 1.0 is normal.
    pub scale: f32,
    pub hide_in_background: bool,
    pub close_with_game: bool,
    /// Asks GitHub once a day whether there is a new version.
    pub check_updates: bool,
    /// Statistics come from the best N percent of players. 100 is everyone.
    pub bracket: u8,
    /// Whether the lobby's minion types may be read from the game's memory.
    /// `None` until the user has answered.
    pub read_memory: Option<bool>,
    /// The same for the player's rating and the names in the lobby.
    pub read_rating: Option<bool>,
    pub panels: Panels,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Panels {
    pub turn: bool,
    pub apm: bool,
    pub heroes: bool,
    pub comps: bool,
    pub odds: bool,
    pub luck: bool,
    /// Tavern tier and main type beside every opponent on the leaderboard.
    pub opponent_labels: bool,
    /// Last seen board while the mouse is on an opponent.
    pub opponents: bool,
    /// Ratings of everyone in the lobby, at the start of a match.
    pub ratings: bool,
    /// Matches of this session, on the Battlegrounds screen.
    pub session: bool,
    /// Numbers about the match that just ended.
    pub recap: bool,
    /// What stood out in the match that just ended, below its numbers.
    pub feedback: bool,
    /// Saves a picture of the last board after every match.
    pub picture: bool,
    /// Buttons that open every minion and spell of a tier.
    pub browser: bool,
    /// Ctrl+F opens a card search during a match.
    pub search: bool,
    /// Large attack and health below the player's own minions.
    pub minion_stats: bool,
    pub buffs: bool,
    /// The player's deity, and when the next Timewarped Tavern opens.
    pub deity: bool,
}

/// Accent colours to choose from. All are light enough for dark text on top of them.
pub const ACCENTS: [(&str, &str); 14] = [
    ("Tavern gold", "#E0A83C"),
    ("Sunflower", "#F2D24B"),
    ("Orange", "#F08A3C"),
    ("Coral", "#F2705E"),
    ("Ruby", "#E8506A"),
    ("Pink", "#F083B8"),
    ("Orchid", "#C678E8"),
    ("Violet", "#9B85F5"),
    ("Blue", "#5C9DF5"),
    ("Ice", "#74CBF2"),
    ("Teal", "#3FC8B4"),
    ("Emerald", "#4FC97A"),
    ("Lime", "#A8D64C"),
    ("Silver", "#C3CBD6"),
];

/// Name of a switch and where it is stored.
pub type Switch = (&'static str, fn(&mut Panels) -> &mut bool);

impl Panels {
    pub const SWITCHES: [Switch; 18] = [
        ("Hero statistics", |panels| &mut panels.heroes),
        ("Comp statistics", |panels| &mut panels.comps),
        ("Fight odds", |panels| &mut panels.odds),
        ("Luck", |panels| &mut panels.luck),
        ("Opponents' tier and type", |panels| {
            &mut panels.opponent_labels
        }),
        ("Opponents' last board", |panels| &mut panels.opponents),
        ("Lobby ratings", |panels| &mut panels.ratings),
        ("Minion browser", |panels| &mut panels.browser),
        ("Card search (Ctrl+F)", |panels| &mut panels.search),
        ("Large minion stats", |panels| &mut panels.minion_stats),
        ("Buff counters", |panels| &mut panels.buffs),
        ("Deity and timewarps", |panels| &mut panels.deity),
        ("Session recap", |panels| &mut panels.session),
        ("End-of-game stats", |panels| &mut panels.recap),
        ("End-of-game feedback", |panels| &mut panels.feedback),
        ("Save final board to Pictures", |panels| &mut panels.picture),
        ("Turn counter", |panels| &mut panels.turn),
        ("Actions per minute", |panels| &mut panels.apm),
    ];
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            accent: ACCENTS[0].1.into(),
            scale: 1.0,
            hide_in_background: true,
            close_with_game: true,
            check_updates: true,
            bracket: 100,
            read_memory: None,
            read_rating: None,
            panels: Panels::default(),
        }
    }
}

impl Default for Panels {
    fn default() -> Self {
        Self {
            turn: true,
            apm: true,
            heroes: true,
            comps: true,
            odds: true,
            luck: true,
            opponent_labels: true,
            opponents: true,
            ratings: true,
            session: true,
            recap: true,
            feedback: true,
            picture: true,
            browser: true,
            search: true,
            minion_stats: true,
            buffs: true,
            deity: true,
        }
    }
}

pub fn default_path() -> Option<PathBuf> {
    std::env::var_os("APPDATA")
        .map(|root| PathBuf::from(root).join("BeneduceOverlay/settings.toml"))
}

impl Settings {
    /// A missing file gives the defaults; a broken one is an error so it is never overwritten.
    pub fn load(path: &Path) -> Result<Self> {
        match fs::read_to_string(path) {
            Ok(text) => {
                let mut settings: Self = toml::from_str(&text)
                    .with_context(|| format!("{} is not valid", path.display()))?;
                settings.scale = if settings.scale.is_finite() {
                    settings.scale.clamp(0.5, 2.5)
                } else {
                    1.0
                };
                Ok(settings)
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error).with_context(|| format!("cannot read {}", path.display())),
        }
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let temporary = path.with_extension("toml.new");
        fs::write(&temporary, toml::to_string_pretty(self)?)?;
        fs::rename(&temporary, path)?;
        Ok(())
    }

    /// Accent colour as red, green and blue from 0 to 1.
    pub fn accent_rgb(&self) -> [f32; 3] {
        parse_rgb(&self.accent).unwrap_or([0.878, 0.659, 0.235])
    }
}

/// `#RRGGBB` as red, green and blue from 0 to 1.
pub fn parse_rgb(text: &str) -> Option<[f32; 3]> {
    let hex = text.trim().strip_prefix('#')?;
    if hex.len() != 6 || !hex.is_ascii() {
        return None;
    }
    let value = u32::from_str_radix(hex, 16).ok()?;
    Some([16, 8, 0].map(|shift| ((value >> shift) & 0xFF) as f32 / 255.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_panel_has_its_own_switch() {
        let mut panels = Panels::default();
        for (_, switch) in Panels::SWITCHES {
            *switch(&mut panels) ^= true;
        }
        let text = toml::to_string(&panels).unwrap();
        assert_eq!(text.matches("false").count(), Panels::SWITCHES.len());
        assert!(!text.contains("true"));
    }

    #[test]
    fn round_trips_and_fills_missing_fields() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested/settings.toml");
        assert_eq!(Settings::load(&path).unwrap(), Settings::default());
        let mut settings = Settings::default();
        settings.panels.apm = false;
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path).unwrap().read_memory, None);
        settings.read_memory = Some(true);
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path).unwrap(), settings);
        fs::write(&path, "scale = 99.0\n[panels]\nturn = false\n").unwrap();
        let partial = Settings::load(&path).unwrap();
        assert_eq!(partial.scale, 2.5);
        assert!(!partial.panels.turn && partial.panels.apm);
    }

    #[test]
    fn broken_file_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        fs::write(&path, "scale = [").unwrap();
        assert!(Settings::load(&path).is_err());
    }

    #[test]
    fn every_accent_can_carry_dark_text() {
        for (name, hex) in ACCENTS {
            let linear = parse_rgb(hex).unwrap().map(|part| part.powf(2.2));
            let light = 0.2126 * linear[0] + 0.7152 * linear[1] + 0.0722 * linear[2];
            // Contrast with the panels' background.
            assert!((light + 0.05) / 0.058 > 4.5, "{name}");
            let same = ACCENTS.iter().filter(|other| other.1 == hex).count();
            assert_eq!(same, 1, "{name}");
        }
    }

    #[test]
    fn accent_falls_back_when_invalid() {
        assert_eq!(parse_rgb("#FF0080"), Some([1.0, 0.0, 128.0 / 255.0]));
        for bad in ["", "red", "#12345", "#ÅÅÅ", "#GGGGGG"] {
            assert_eq!(parse_rgb(bad), None, "{bad}");
        }
    }
}
