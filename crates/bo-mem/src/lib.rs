//! Read-only access to the few values Hearthstone does not write to its log.
//!
//! The game process is opened with query and read rights only. Nothing here can write to the game,
//! inject code or hook functions. The layout of the Mono runtime follows the MIT-licensed
//! <https://github.com/hackf5/unityspy>.

mod mono;
#[cfg(any(windows, target_os = "macos"))]
#[cfg_attr(target_os = "macos", path = "mac.rs")]
mod process;

#[cfg(any(windows, target_os = "macos"))]
pub use process::GameProcess;
#[cfg(target_os = "macos")]
pub use process::{ask_again, open_game};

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
    /// The user has not allowed this program to look into others. Only on a Mac.
    NotAllowed,
    /// The system refused the read.
    Unreadable(u64),
    /// The game's memory does not look as expected, most likely after an update.
    Layout(&'static str),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotRunning => write!(f, "Hearthstone is not running"),
            Self::NotAllowed => write!(f, "macOS does not allow reading the game's memory"),
            Self::Unreadable(address) => write!(f, "cannot read game memory at {address:#x}"),
            Self::Layout(what) => write!(f, "unexpected game memory layout: {what}"),
        }
    }
}

impl std::error::Error for Error {}

/// Reads values from one running game.
pub struct Reader<M> {
    memory: M,
    runtime: Runtime,
    game_state: Class,
}

impl<M: Memory> Reader<M> {
    /// `mono_base` is where the Mono runtime is loaded in the game process.
    pub fn new(memory: M, mono_base: u64) -> Result<Self, Error> {
        let runtime = Runtime::attach(&memory, mono_base)?;
        let game_state = runtime.class(&memory, "Assembly-CSharp", "", "GameState")?;
        Ok(Self {
            memory,
            runtime,
            game_state,
        })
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

    /// The player's own rating in Solo or Duos. `None` while the game has not received it yet.
    pub fn rating(&self, duos: bool) -> Result<Option<i32>, Error> {
        let name = if duos {
            "<DuosRating>k__BackingField"
        } else {
            "<Rating>k__BackingField"
        };
        let memory = &self.memory;
        let manager = self.runtime.class(
            memory,
            "Blizzard.T5.ServiceLocator",
            "Blizzard.T5.Services",
            "ServiceManager",
        )?;
        let locator = manager.static_pointer(memory, "s_runtimeServices")?;
        if locator == 0 {
            return Ok(None);
        }
        let services = self.runtime.object_field(memory, locator, "m_services")?;
        for info in mono::dictionary_values(memory, services)? {
            let service = self
                .runtime
                .object_field(memory, info, "<Service>k__BackingField")?;
            if service == 0
                || !self
                    .runtime
                    .class_of(memory, service)?
                    .is(memory, "NetCache")?
            {
                continue;
            }
            let cache = self.runtime.object_field(memory, service, "m_netCache")?;
            for item in mono::map_values(memory, cache)? {
                let class = self.runtime.class_of(memory, item)?;
                if class.is(memory, "NetCacheBaconRatingInfo")? {
                    let field = class.field(memory, name)?;
                    let rating = mono::int(memory, item + u64::from(field.offset))?;
                    return Ok(i32::try_from(rating).ok());
                }
            }
        }
        Ok(None)
    }

    /// Seat and name of everyone in the lobby, as the game shows them on the leaderboard.
    pub fn players(&self) -> Result<Vec<(u8, String)>, Error> {
        let memory = &self.memory;
        let state = self.game_state.static_pointer(memory, "s_instance")?;
        if state == 0 {
            return Ok(Vec::new());
        }
        let map = self
            .runtime
            .object_field(memory, state, "m_playerInfoMap")?;
        if map == 0 {
            return Ok(Vec::new());
        }
        let mut players = Vec::new();
        for (seat, info) in mono::int_map(memory, map)? {
            let name = mono::text(memory, self.runtime.object_field(memory, info, "m_name")?)?;
            if let Ok(seat) = u8::try_from(seat)
                && !name.is_empty()
            {
                players.push((seat, name));
            }
        }
        Ok(players)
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

    /// The same game as [`game`], but as it looks on a Mac: another module format, and other
    /// places in the runtime's own structures.
    fn mac_game(races: &[i32], code: &[u8]) -> Fake {
        let mut fake = game(races);
        for offset in 0..0x600 {
            fake.0.remove(&(BASE + offset));
        }
        // The module asks to be loaded at 0x4000. Its last segment is at 0x5000 in memory, and at
        // 0x200 in the file.
        fake.int(BASE, 0xFEED_FACF);
        fake.int(BASE + 0x10, 3);
        for (at, name, address, offset) in [
            (0x20, "__TEXT", 0x4000, 0),
            (0x68, "__LINKEDIT", 0x5000, 0x200),
        ] {
            fake.int(BASE + at, 0x19);
            fake.int(BASE + at + 4, 0x48);
            fake.put(BASE + at + 8, &[0; 16]);
            fake.put(BASE + at + 8, name.as_bytes());
            fake.pointer(BASE + at + 0x18, address);
            fake.pointer(BASE + at + 0x28, offset);
        }
        for (index, value) in [2, 0x18, 0x240, 3, 0x300, 64].into_iter().enumerate() {
            fake.int(BASE + 0xB0 + index as u64 * 4, value);
        }
        fake.put(BASE + 0x1100, &[0; 64]);
        fake.put(
            BASE + 0x1101,
            b"_mono_get_root_domain_x\0_mono_get_root_domain\0",
        );
        for (index, (name, address)) in [(1, 0x4900), (25, 0), (25, 0x4500)].into_iter().enumerate()
        {
            fake.pointer(BASE + 0x1040 + index as u64 * 16, name);
            fake.pointer(BASE + 0x1048 + index as u64 * 16, address);
        }
        fake.put(BASE + 0x500, code);
        fake.pointer(BASE + 0x518, 0x2000);
        fake.pointer(0x2000 + 0xB0, 0x3000);
        for (class, name, next) in [(0x7000, "GameStateX", 0x8000), (0x8000, "GameState", 0)] {
            for offset in 0x48..0x110 {
                fake.0.remove(&(class + offset));
            }
            fake.pointer(class + 0x40, class + 0x200);
            fake.text(class + 0x200, name);
            fake.pointer(class + 0x48, class + 0x300);
            fake.pointer(class + 0x100, next);
        }
        fake.pointer(0x8000 + 0x90, 0x9000);
        fake.int(0x8000 + 0xF8, 2);
        fake.int(0x8000 + 0x54, 3);
        fake.pointer(0x8000 + 0xC8, 0xA000);
        fake
    }

    #[test]
    fn reads_the_lobby_on_a_mac() {
        // push rbp; mov rbp, rsp; mov rax, [rip + 13]; pop rbp; ret
        let framed = [
            0x55, 0x48, 0x89, 0xE5, 0x48, 0x8B, 0x05, 13, 0, 0, 0, 0x5D, 0xC3,
        ];
        let plain = [0x48, 0x8B, 0x05, 0x11, 0, 0, 0, 0xC3, 0, 0, 0, 0];
        // adrp x8, 0; ldr x0, [x8, 0x518]; ret
        let apple = [0x9000_0008_u32, 0xF942_8D00, 0xD65F_03C0].map(u32::to_le_bytes);
        for code in [&framed[..], &plain, apple.as_flattened()] {
            let fake = mac_game(&[15, 24], code);
            assert_eq!(races(fake.clone()), Ok(Some(vec![15, 24])));
            for address in fake.0.keys() {
                let mut fake = fake.clone();
                fake.0.remove(address);
                let _ = races(fake);
            }
        }
        let other = mac_game(&[15], &[0x90; 12]);
        assert_eq!(races(other), Err(Error::Layout("mono_get_root_domain")));
    }

    /// Adds a class to the made-up game, with fields at the given offsets.
    fn class(fake: &mut Fake, class: u64, name: &str, fields: &[(&str, u32)]) {
        fake.pointer(class + 0x48, class + 0x200);
        fake.text(class + 0x200, name);
        fake.pointer(class + 0x98, class + 0x400);
        fake.int(class + 0x100, fields.len() as u32);
        for (index, (name, offset)) in fields.iter().enumerate() {
            let (field, text) = (index as u64 * 0x20, index as u64 * 0x80);
            fake.pointer(class + 0x408 + field, class + 0x800 + text);
            fake.text(class + 0x800 + text, name);
            fake.int(class + 0x418 + field, *offset);
        }
    }

    /// Adds an object, whose first pointer leads to its class.
    fn object(fake: &mut Fake, object: u64, class: u64) {
        fake.pointer(object, class + 0xF00);
        fake.pointer(class + 0xF00, class);
    }

    fn array(fake: &mut Fake, array: u64, length: u64, data: &[u8]) {
        fake.pointer(array + 0x18, length);
        fake.put(array + 0x20, data);
    }

    fn bytes(values: &[u64]) -> Vec<u8> {
        values
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect()
    }

    /// The made-up game, with a rating and two named players.
    fn profile() -> Fake {
        let mut fake = game(&[15]);
        // A second assembly with the service manager.
        fake.pointer(0x3008, 0x3100);
        fake.pointer(0x3100, 0x4400);
        fake.pointer(0x3108, 0);
        fake.pointer(0x4410, 0x4500);
        fake.text(0x4500, "Blizzard.T5.ServiceLocator");
        fake.pointer(0x4460, 0x5800);
        fake.int(0x5800 + 0x4D0 + 0x18, 1);
        fake.pointer(0x5800 + 0x4D0 + 0x20, 0x6100);
        fake.pointer(0x6100, 0x2_0000);
        class(
            &mut fake,
            0x2_0000,
            "ServiceManager",
            &[("s_runtimeServices", 0)],
        );
        fake.pointer(0x2_0050, 0x2_0300);
        fake.text(0x2_0300, "Blizzard.T5.Services");
        fake.pointer(0x2_0108, 0);
        fake.int(0x2_005C, 0);
        fake.pointer(0x2_00D0, 0x2_0F40);
        fake.pointer(0x2_0F48, 0x2_0F60);
        fake.pointer(0x2_0F60 + 0x48, 0x2_0FC0);
        fake.pointer(0x2_0FC0, 0x9_0000);
        // The locator with two services; the second is the wanted one.
        class(
            &mut fake,
            0x3_0000,
            "ServiceLocator",
            &[("m_services", 0x10)],
        );
        object(&mut fake, 0x9_0000, 0x3_0000);
        fake.pointer(0x9_0010, 0x9_0100);
        fake.pointer(0x9_0118, 0x9_0200);
        let entries = [0, 1, 0x9_0300, 0, 0, 0, 0, 1, 0x9_0400];
        array(&mut fake, 0x9_0200, 3, &bytes(&entries));
        class(
            &mut fake,
            0x4_0000,
            "ServiceInfo",
            &[("<Service>k__BackingField", 0x20)],
        );
        class(&mut fake, 0x5_0000, "Other", &[]);
        class(&mut fake, 0x6_0000, "NetCache", &[("m_netCache", 0x10)]);
        for (info, service, service_class) in [
            (0x9_0300, 0x9_0500, 0x5_0000),
            (0x9_0400, 0x9_0600, 0x6_0000),
        ] {
            object(&mut fake, info, 0x4_0000);
            fake.pointer(info + 0x20, service);
            object(&mut fake, service, service_class);
        }
        fake.pointer(0x9_0610, 0x9_0700);
        fake.pointer(0x9_0728, 0x9_0800);
        array(&mut fake, 0x9_0800, 3, &bytes(&[0x9_0500, 0, 0x9_0900]));
        class(
            &mut fake,
            0x7_0000,
            "NetCacheBaconRatingInfo",
            &[
                ("<Rating>k__BackingField", 0x10),
                ("<DuosRating>k__BackingField", 0x14),
            ],
        );
        object(&mut fake, 0x9_0900, 0x7_0000);
        fake.int(0x9_0910, 4568);
        fake.int(0x9_0914, 6120);
        // The players of the current match.
        fake.int(0x8000 + 0x100, 3);
        fake.pointer(0x9000 + 0x48, 0x9C00);
        fake.text(0x9C00, "m_playerInfoMap");
        fake.int(0x9000 + 0x58, 0x130);
        object(&mut fake, 0xC000, 0x8000);
        fake.pointer(0xC130, 0x9_1000);
        fake.pointer(0x9_1020, 0x9_1100);
        fake.pointer(0x9_1028, 0x9_1200);
        array(
            &mut fake,
            0x9_1100,
            3,
            &[3, 0, 0, 0, 0, 0, 0, 0, 8, 0, 0, 0],
        );
        array(&mut fake, 0x9_1200, 3, &bytes(&[0x9_1300, 0, 0x9_1400]));
        class(&mut fake, 0xA_0000, "SharedPlayerInfo", &[("m_name", 0x18)]);
        for (info, text, name) in [(0x9_1300, 0x9_1500, "Ann"), (0x9_1400, 0x9_1600, "Žofie")] {
            object(&mut fake, info, 0xA_0000);
            fake.pointer(info + 0x18, text);
            let units: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
            fake.int(text + 0x10, units.len() as u32 / 2);
            fake.put(text + 0x14, &units);
        }
        fake
    }

    #[test]
    fn reads_rating_and_players() {
        let reader = Reader::new(profile(), BASE).unwrap();
        assert_eq!(reader.rating(false), Ok(Some(4568)));
        assert_eq!(reader.rating(true), Ok(Some(6120)));
        let players = vec![(3, "Ann".to_owned()), (8, "Žofie".to_owned())];
        assert_eq!(reader.players(), Ok(players));
        assert_eq!(reader.lobby_races(), Ok(Some(vec![15])));
        // Nothing is known before the game has logged in or outside a match.
        let mut fake = profile();
        fake.pointer(0x2_0FC0, 0);
        fake.pointer(INSTANCE_SLOT, 0);
        let reader = Reader::new(fake, BASE).unwrap();
        assert_eq!(reader.rating(false), Ok(None));
        assert_eq!(reader.players(), Ok(Vec::new()));
    }

    #[test]
    #[cfg(any(windows, target_os = "macos"))]
    #[ignore = "needs a running game"]
    fn reads_both_ratings_of_the_running_game() {
        let reader = GameProcess::attach(GameProcess::id().unwrap()).unwrap();
        for duos in [false, true] {
            println!("duos {duos}: {:?}", reader.rating(duos));
        }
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
        let complete = profile();
        for address in complete.0.keys() {
            let mut fake = complete.clone();
            fake.0.remove(address);
            if let Ok(reader) = Reader::new(fake, BASE) {
                let _ = (reader.rating(false), reader.rating(true), reader.players());
            }
        }
    }
}
