//! Read-only access to the few values Hearthstone does not write to its log.
//!
//! The game process is opened with query and read rights only. Nothing here can write to the game,
//! inject code or hook functions. The layout of the Mono runtime follows the MIT-licensed
//! <https://github.com/hackf5/unityspy>.

mod mono;
mod process;

pub use process::GameProcess;

use mono::{Class, Runtime};
use std::fmt;

/// Something that can be read like the game's memory. Tests use a fake.
pub trait Memory {
    fn read(&self, address: u64, buffer: &mut [u8]) -> Result<(), Error>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The game is not running, or it closed.
    NotRunning,
    /// Windows refused the read.
    Unreadable(u64),
    /// The game's memory does not look as expected, most likely after an update.
    Layout(&'static str),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotRunning => write!(f, "Hearthstone is not running"),
            Self::Unreadable(address) => write!(f, "cannot read game memory at {address:#x}"),
            Self::Layout(what) => write!(f, "unexpected game memory layout: {what}"),
        }
    }
}

impl std::error::Error for Error {}

/// Reads values from one running game.
pub struct Reader<M> {
    memory: M,
    game_state: Class,
}

impl<M: Memory> Reader<M> {
    /// `mono_base` is where the Mono runtime is loaded in the game process.
    pub fn new(memory: M, mono_base: u64) -> Result<Self, Error> {
        let game_state =
            Runtime::attach(&memory, mono_base)?.class(&memory, "Assembly-CSharp", "GameState")?;
        Ok(Self { memory, game_state })
    }

    /// The minion types in this lobby as Hearthstone's own race numbers.
    /// `None` when no match is running or the game has not received them yet.
    pub fn lobby_races(&self) -> Result<Option<Vec<i32>>, Error> {
        let state = self.game_state.static_pointer(&self.memory, "s_instance")?;
        if state == 0 {
            return Ok(None);
        }
        let field = self.game_state.field(
            &self.memory,
            "m_availableRacesInBattlegroundsExcludingAmalgam",
        )?;
        let list = mono::pointer(&self.memory, state + u64::from(field.offset))?;
        if list == 0 {
            return Ok(None);
        }
        let races = mono::int_list(&self.memory, list)?;
        Ok((!races.is_empty()).then_some(races))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// A tiny made-up game process. Reading anything not written before fails.
    #[derive(Default, Clone)]
    struct Fake(HashMap<u64, u8>);

    impl Fake {
        fn put(&mut self, address: u64, bytes: &[u8]) {
            for (offset, byte) in bytes.iter().enumerate() {
                self.0.insert(address + offset as u64, *byte);
            }
        }
        fn pointer(&mut self, address: u64, value: u64) {
            self.put(address, &value.to_le_bytes());
        }
        fn int(&mut self, address: u64, value: u32) {
            self.put(address, &value.to_le_bytes());
        }
        fn text(&mut self, address: u64, value: &str) {
            self.put(address, value.as_bytes());
            self.put(address + value.len() as u64, &[0; 64]);
        }
    }

    impl Memory for Fake {
        fn read(&self, address: u64, buffer: &mut [u8]) -> Result<(), Error> {
            for (offset, byte) in buffer.iter_mut().enumerate() {
                let address = address + offset as u64;
                *byte = *self.0.get(&address).ok_or(Error::Unreadable(address))?;
            }
            Ok(())
        }
    }

    const BASE: u64 = 0x1_0000;
    const INSTANCE_SLOT: u64 = 0xB000 + 0x10;
    const LIST_SLOT: u64 = 0xC000 + 0x120;
    const LIST: u64 = 0xD000;

    fn game(races: &[i32]) -> Fake {
        let mut fake = Fake::default();
        // Module with one exported function.
        fake.int(BASE + 0x3C, 0x100);
        fake.put(BASE + 0x100, b"PE\0\0");
        fake.int(BASE + 0x188, 0x200);
        fake.int(BASE + 0x218, 1);
        fake.int(BASE + 0x21C, 0x300);
        fake.int(BASE + 0x220, 0x310);
        fake.int(BASE + 0x224, 0x320);
        fake.int(BASE + 0x310, 0x330);
        fake.put(BASE + 0x320, &[0, 0]);
        fake.text(BASE + 0x330, "mono_get_root_domain");
        fake.int(BASE + 0x300, 0x500);
        fake.put(BASE + 0x500, &[0x48, 0x8B, 0x05, 0x10, 0, 0, 0, 0xC3]);
        fake.pointer(BASE + 0x517, 0x2000);
        // Domain, assembly list, image and class cache.
        fake.pointer(0x2000 + 0xA0, 0x3000);
        fake.pointer(0x3000, 0x4000);
        fake.pointer(0x3008, 0);
        fake.pointer(0x4010, 0x4100);
        fake.text(0x4100, "Assembly-CSharp");
        fake.pointer(0x4060, 0x5000);
        fake.int(0x5000 + 0x4D0 + 0x18, 2);
        fake.pointer(0x5000 + 0x4D0 + 0x20, 0x6000);
        fake.pointer(0x6000, 0);
        fake.pointer(0x6008, 0x7000);
        // Two classes in one chain; the second is the wanted one.
        for (class, name, next) in [(0x7000, "GameStateX", 0x8000), (0x8000, "GameState", 0)] {
            fake.pointer(class + 0x48, class + 0x200);
            fake.text(class + 0x200, name);
            fake.pointer(class + 0x50, class + 0x300);
            fake.text(class + 0x300, "");
            fake.pointer(class + 0x108, next);
        }
        fake.pointer(0x8000 + 0x98, 0x9000);
        fake.int(0x8000 + 0x100, 2);
        fake.int(0x8000 + 0x5C, 3);
        fake.pointer(0x8000 + 0xD0, 0xA000);
        fake.pointer(0xA008, 0xA100);
        fake.pointer(0xA100 + 0x48 + 3 * 8, 0xB000);
        let fields = [
            ("s_instance", 0x10),
            ("m_availableRacesInBattlegroundsExcludingAmalgam", 0x120),
        ];
        for (index, (name, offset)) in fields.into_iter().enumerate() {
            let field = 0x9000 + index as u64 * 0x20;
            let text = 0x9800 + index as u64 * 0x100;
            fake.pointer(field + 8, text);
            fake.text(text, name);
            fake.int(field + 0x18, offset);
        }
        // The game state with its list.
        fake.pointer(INSTANCE_SLOT, 0xC000);
        fake.pointer(LIST_SLOT, LIST);
        fake.pointer(LIST + 0x10, 0xE000);
        fake.int(LIST + 0x18, races.len() as u32);
        fake.pointer(0xE018, 8);
        for (index, race) in races.iter().enumerate() {
            fake.put(0xE020 + index as u64 * 4, &race.to_le_bytes());
        }
        fake
    }

    fn races(fake: Fake) -> Result<Option<Vec<i32>>, Error> {
        Reader::new(fake, BASE)?.lobby_races()
    }

    #[test]
    fn reads_the_lobby() {
        assert_eq!(races(game(&[15, 24, 18])), Ok(Some(vec![15, 24, 18])));
    }

    #[test]
    fn nothing_to_read_outside_a_match() {
        assert_eq!(races(game(&[])), Ok(None));
        for slot in [INSTANCE_SLOT, LIST_SLOT] {
            let mut fake = game(&[15]);
            fake.pointer(slot, 0);
            assert_eq!(races(fake), Ok(None));
        }
    }

    #[test]
    fn a_changed_layout_is_an_error_and_never_hangs() {
        let mut fake = game(&[15]);
        fake.int(LIST + 0x18, 5_000_000);
        assert_eq!(races(fake), Err(Error::Layout("list")));
        let mut fake = game(&[15]);
        fake.pointer(0x8000 + 0x108, 0x7000);
        fake.text(0x8200, "Renamed");
        assert_eq!(races(fake), Err(Error::Layout("class not found")));
        let mut fake = game(&[15]);
        fake.put(BASE + 0x500, &[0xCC]);
        assert!(races(fake).is_err());
        assert!(races(Fake::default()).is_err());
        // Whatever single byte is missing, reading ends with an answer or an error.
        let complete = game(&[15, 24]);
        for address in complete.0.keys() {
            let mut fake = complete.clone();
            fake.0.remove(address);
            let _ = races(fake);
        }
    }
}
