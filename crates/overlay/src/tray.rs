//! What the tray menu says and does. Showing it is up to each system.

use bo_core::{
    settings::{Panels, Settings},
    tribe::Tribe,
};
use bo_data::Bracket;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// Index in [`Panels::SWITCHES`].
    Panel(usize),
    Bracket(Bracket),
    Tribe(Tribe),
    DetectTribes,
    ReadMemory(bool),
    ReadRating(bool),
    ToggleBackground,
    /// History, game review and all settings in a window.
    Companion,
    Download,
    OpenSettings,
    Quit,
}

/// Everything the menu shows.
pub struct Menu {
    pub settings: Settings,
    pub status: &'static str,
    /// A version that can be downloaded.
    pub newer: Option<String>,
    pub lobby_status: String,
    /// Lobby types picked by hand.
    pub manual: Vec<Tribe>,
    /// Lobby types that can be picked.
    pub choices: Vec<Tribe>,
}

/// One row of the menu.
#[derive(Debug, PartialEq, Eq)]
pub enum Item {
    /// Text that cannot be clicked.
    Note(String),
    Line,
    Action {
        label: String,
        checked: bool,
        command: Command,
    },
    Submenu(String, Vec<Item>),
}

fn action(label: impl Into<String>, checked: bool, command: Command) -> Item {
    Item::Action {
        label: label.into(),
        checked,
        command,
    }
}

impl Menu {
    pub fn items(&self) -> Vec<Item> {
        let mut root = vec![Item::Note(self.status.into()), Item::Line];
        if let Some(version) = &self.newer {
            let label = format!("Download version {version}");
            root.push(action(label, false, Command::Download));
        }
        root.push(action(
            "History, game review and settings…",
            false,
            Command::Companion,
        ));
        root.push(Item::Line);
        let mut panels = self.settings.panels.clone();
        for (index, (name, switch)) in Panels::SWITCHES.iter().enumerate() {
            root.push(action(*name, *switch(&mut panels), Command::Panel(index)));
        }
        root.push(Item::Line);

        let current = Bracket::valid(self.settings.bracket);
        let brackets = Bracket::ALL.into_iter().map(|bracket| {
            let command = Command::Bracket(bracket);
            action(bracket.label(), bracket == current, command)
        });
        root.push(Item::Submenu("Statistics from".into(), brackets.collect()));

        let mut lobby = vec![
            Item::Note(self.lobby_status.clone()),
            Item::Line,
            action(
                "Detect automatically",
                self.manual.is_empty(),
                Command::DetectTribes,
            ),
        ];
        lobby.extend(self.choices.iter().map(|&tribe| {
            let picked = self.manual.contains(&tribe);
            action(tribe.name(), picked, Command::Tribe(tribe))
        }));
        lobby.push(Item::Line);
        let reads = self.settings.read_memory == Some(true);
        let command = Command::ReadMemory(!reads);
        lobby.push(action("Read from the game's memory", reads, command));
        root.push(Item::Submenu("Lobby types".into(), lobby));

        let reads = self.settings.read_rating == Some(true);
        let command = Command::ReadRating(!reads);
        root.push(action(
            "Read ratings from the game's memory",
            reads,
            command,
        ));

        root.push(action(
            "Hide when Hearthstone is in the background",
            self.settings.hide_in_background,
            Command::ToggleBackground,
        ));
        root.push(Item::Line);
        root.push(action("Open settings folder", false, Command::OpenSettings));
        root.push(action("Quit", false, Command::Quit));
        root
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_shows_what_is_switched_on() {
        let mut settings = Settings::default();
        settings.panels.apm = false;
        settings.read_memory = Some(true);
        let menu = Menu {
            settings,
            status: "Waiting",
            newer: Some("9.0.0".into()),
            lobby_status: "Not known yet".into(),
            manual: vec![Tribe::Demon],
            choices: vec![Tribe::Demon, Tribe::Naga],
        };
        let items = menu.items();
        assert_eq!(items[0], Item::Note("Waiting".into()));
        assert_eq!(
            items[2],
            action("Download version 9.0.0", false, Command::Download)
        );
        let off = |item: &&Item| {
            matches!(
                item,
                Item::Action {
                    checked: false,
                    command: Command::Panel(_),
                    ..
                }
            )
        };
        assert_eq!(items.iter().filter(off).count(), 1);
        let lobby = items.iter().find_map(|item| match item {
            Item::Submenu(name, items) if name == "Lobby types" => Some(items),
            _ => None,
        });
        let lobby = lobby.unwrap();
        for expected in [
            action("Detect automatically", false, Command::DetectTribes),
            action(Tribe::Demon.name(), true, Command::Tribe(Tribe::Demon)),
            action(Tribe::Naga.name(), false, Command::Tribe(Tribe::Naga)),
            action(
                "Read from the game's memory",
                true,
                Command::ReadMemory(false),
            ),
        ] {
            assert!(lobby.contains(&expected), "{expected:?}");
        }
        assert_eq!(items.last(), Some(&action("Quit", false, Command::Quit)));
    }
}
