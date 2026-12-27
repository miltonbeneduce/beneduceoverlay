//! Card data and public statistics: downloading, shrinking, caching and interpreting them.

pub mod cards;
pub mod comps;
pub mod feedback;
pub mod heroes;
pub mod odds;
pub mod ranks;
pub mod release;
pub mod store;

use serde::{Deserialize, Serialize};

/// Which players the statistics are based on: the best N percent by rating.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Bracket(pub u8);

impl Bracket {
    pub const ALL: [Self; 5] = [Self(100), Self(50), Self(25), Self(10), Self(1)];

    /// The nearest bracket that exists, for hand-edited settings.
    pub fn valid(percent: u8) -> Self {
        Self::ALL
            .into_iter()
            .min_by_key(|bracket| bracket.0.abs_diff(percent))
            .unwrap_or(Self(100))
    }

    pub fn label(self) -> String {
        match self.0 {
            100 => "All players".into(),
            percent => format!("Top {percent}%"),
        }
    }
}
