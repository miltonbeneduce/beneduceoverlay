use memchr::memmem;
use std::sync::OnceLock;

fn game_state_finder() -> &'static memmem::Finder<'static> {
    static FINDER: OnceLock<memmem::Finder<'static>> = OnceLock::new();
    FINDER.get_or_init(|| memmem::Finder::new(b" GameState."))
}

const PTL_MARKER: &[u8] = b" PowerTaskList.DebugPrintPower() - ";
const PTL_TAG_PREFIX: &str = "TAG_CHANGE Entity=GameEntity tag=";

fn ptl_game_entity_tag_finder() -> &'static memmem::Finder<'static> {
    static FINDER: OnceLock<memmem::Finder<'static>> = OnceLock::new();
    FINDER.get_or_init(|| memmem::Finder::new(PTL_TAG_PREFIX.as_bytes()))
}

#[derive(Debug, PartialEq, Eq)]
pub enum Reference<'a> {
    Game,
    Id(u32),
    Description(Description<'a>),
    Name(&'a str),
}

#[derive(Debug, PartialEq, Eq)]
pub struct Description<'a> {
    pub id: u32,
    pub name: &'a str,
    pub card: &'a str,
    pub zone: &'a str,
    pub position: u8,
    pub player: u8,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Event<'a> {
    Create,
    GameEntity(u32),
    Player {
        id: u32,
        seat: u8,
    },
    GameType(&'a str),
    PlayerName {
        seat: u8,
        name: &'a str,
    },
    Entity {
        entity: Reference<'a>,
        card: &'a str,
        created: bool,
        replace: bool,
    },
    Hide {
        entity: Reference<'a>,
        zone: &'a str,
    },
    Tag {
        entity: Option<Reference<'a>>,
        tag: &'a str,
        value: &'a str,
    },
    BlockStart {
        kind: &'a str,
        source: Option<Reference<'a>>,
        target: Option<Reference<'a>>,
        trigger_keyword: Option<&'a str>,
    },
    BlockEnd,
    Options(&'a str),
    SubmitOption(&'a str),
    SubmitChoice(&'a str),
    EntityChoices(&'a str),
    ChosenEntities(&'a str),
    BuildVersion(u32),
    VisualTurn(u32),
    VisualStep(&'a str),
    VisualComplete,
    Other,
}

pub fn parse(line: &[u8]) -> Option<(&str, Event<'_>)> {
    if let Some(first_space) = memchr::memchr(b' ', line) {
        let after_first = first_space + 1;
        if let Some(rel_second) = memchr::memchr(b' ', line.get(after_first..)?) {
            let second_space = after_first + rel_second;
            let time_bytes = &line[after_first..second_space];
            if is_valid_timestamp(time_bytes) {
                let rest = &line[second_space + 1..];
                if rest.starts_with(b"GameState.") {
                    let time = std::str::from_utf8(time_bytes).ok()?;
                    let line_str = std::str::from_utf8(rest).ok()?;
                    return parse_game_state(time, line_str);
                }
                if let Some(after_ptl) = rest.strip_prefix(b"PowerTaskList.DebugPrintPower() - ") {
                    let mut trimmed = after_ptl;
                    while let Some((&b, tail)) = trimmed.split_first() {
                        if b.is_ascii_whitespace() {
                            trimmed = tail;
                        } else {
                            break;
                        }
                    }
                    let after_prefix = trimmed.strip_prefix(PTL_TAG_PREFIX.as_bytes())?;
                    let time = std::str::from_utf8(time_bytes).ok()?;
                    let rest_str = std::str::from_utf8(after_prefix).ok()?.trim();
                    return parse_ptl_game_entity_tag(time, rest_str);
                }
                return None;
            }
        }
    }

    let Some(method_start) = game_state_finder().find(line) else {
        let tag_start = ptl_game_entity_tag_finder().find(line)?;
        let prefix = line.get(..tag_start)?;
        let ptl_start = memmem::find(prefix, PTL_MARKER)?;
        if !prefix[ptl_start + PTL_MARKER.len()..]
            .iter()
            .all(u8::is_ascii_whitespace)
        {
            return None;
        }
        let first = memchr::memchr(b' ', line)? + 1;
        let time_bytes = line.get(first..ptl_start)?;
        if !is_valid_timestamp(time_bytes) {
            return None;
        }
        let time = std::str::from_utf8(time_bytes).ok()?;
        let rest = std::str::from_utf8(line.get(tag_start + PTL_TAG_PREFIX.len()..)?)
            .ok()?
            .trim();
        return parse_ptl_game_entity_tag(time, rest);
    };
    let first = memchr::memchr(b' ', line)? + 1;
    let time_bytes = line.get(first..method_start)?;
    if !is_valid_timestamp(time_bytes) {
        return None;
    }
    let time = std::str::from_utf8(time_bytes).ok()?;
    let line = std::str::from_utf8(line.get(method_start + 1..)?).ok()?;
    parse_game_state(time, line)
}

#[inline]
fn is_valid_timestamp(bytes: &[u8]) -> bool {
    bytes.len() >= 8
        && bytes
            .iter()
            .all(|&b| b.is_ascii_digit() || matches!(b, b':' | b'.'))
}

#[inline]
fn parse_ptl_game_entity_tag<'a>(time: &'a str, rest: &'a str) -> Option<(&'a str, Event<'a>)> {
    let (tag, value) = rest.split_once(" value=")?;
    let value = word(value);
    match tag {
        "TURN" => Some((time, Event::VisualTurn(value.parse().ok()?))),
        "STEP" => Some((time, Event::VisualStep(value))),
        "STATE" if value == "COMPLETE" => Some((time, Event::VisualComplete)),
        _ => None,
    }
}

#[inline]
fn parse_game_state<'a>(time: &'a str, line: &'a str) -> Option<(&'a str, Event<'a>)> {
    let (method, message) = line.split_once("() - ")?;
    let message = message.trim();
    let event = match method {
        "GameState.DebugPrintGame" => {
            if let Some(mode) = message.strip_prefix("GameType=") {
                Event::GameType(mode)
            } else if let Some((seat, name)) = message
                .strip_prefix("PlayerID=")
                .and_then(|v| v.split_once(", PlayerName="))
            {
                Event::PlayerName {
                    seat: seat.parse().ok()?,
                    name,
                }
            } else {
                let build = crate::decisions::parse_power_log_build(message)?;
                Event::BuildVersion(build)
            }
        }
        "GameState.DebugPrintPower" => parse_power(message).unwrap_or(Event::Other),
        "GameState.DebugPrintOptions" => Event::Options(message),
        "GameState.SendOption" => Event::SubmitOption(message),
        "GameState.SendChoices" => Event::SubmitChoice(message),
        "GameState.DebugPrintEntityChoices" => Event::EntityChoices(message),
        "GameState.DebugPrintEntitiesChosen" | "GameState.DebugPrintChoices" => {
            Event::ChosenEntities(message)
        }
        _ => return None,
    };
    Some((time, event))
}

fn parse_power(line: &str) -> Option<Event<'_>> {
    if line == "CREATE_GAME" {
        Some(Event::Create)
    } else if let Some(id) = line.strip_prefix("GameEntity EntityID=") {
        Some(Event::GameEntity(id.parse().ok()?))
    } else if let Some(player) = line.strip_prefix("Player EntityID=") {
        let (id, seat) = player.split_once(" PlayerID=")?;
        Some(Event::Player {
            id: id.parse().ok()?,
            seat: word(seat).parse().ok()?,
        })
    } else if let Some(tag) = line.strip_prefix("tag=") {
        let (tag, value) = tag.split_once(" value=")?;
        Some(Event::Tag {
            entity: None,
            tag,
            value,
        })
    } else if let Some(change) = line.strip_prefix("TAG_CHANGE Entity=") {
        let (entity, tag) = change.rsplit_once(" tag=")?;
        let (tag, value) = tag.split_once(" value=")?;
        Some(Event::Tag {
            entity: Some(reference(entity)?),
            tag,
            value,
        })
    } else if let Some(full) = line.strip_prefix("FULL_ENTITY - Creating ID=") {
        let (id, card) = full
            .split_once(" CardID=")
            .or_else(|| full.strip_suffix(" CardID").map(|id| (id, "")))?;
        Some(Event::Entity {
            entity: Reference::Id(id.parse().ok()?),
            card,
            created: true,
            replace: false,
        })
    } else if let Some(update) = line
        .strip_prefix("SHOW_ENTITY - Updating ")
        .or_else(|| line.strip_prefix("CHANGE_ENTITY - Updating "))
        .or_else(|| line.strip_prefix("FULL_ENTITY - Updating "))
    {
        let update = update.strip_prefix("Entity=").unwrap_or(update);
        let (entity, card) = update.rsplit_once(" CardID=")?;
        Some(Event::Entity {
            entity: reference(entity)?,
            card,
            created: false,
            replace: line.starts_with("CHANGE_ENTITY"),
        })
    } else if let Some(hidden) = line.strip_prefix("HIDE_ENTITY - Entity=") {
        let (entity, zone) = hidden.rsplit_once(" tag=ZONE value=")?;
        Some(Event::Hide {
            entity: reference(entity)?,
            zone,
        })
    } else if let Some(block) = line.strip_prefix("BLOCK_START BlockType=") {
        let (kind, remainder) = block.split_once(" Entity=")?;
        let source = remainder
            .split_once(" EffectCardId=")
            .and_then(|(source, _)| reference(source));
        let target = remainder.rsplit_once(" Target=").and_then(|(_, target)| {
            reference(
                target
                    .split_once(" SubOption=")
                    .map_or(target, |(entity, _)| entity),
            )
        });
        Some(Event::BlockStart {
            kind,
            source,
            target,
            trigger_keyword: remainder
                .split_once(" TriggerKeyword=")
                .and_then(|(_, value)| value.split_whitespace().next()),
        })
    } else if line == "BLOCK_END" {
        Some(Event::BlockEnd)
    } else {
        None
    }
}

pub(crate) fn reference(value: &str) -> Option<Reference<'_>> {
    let value = value.trim();
    if value == "GameEntity" {
        Some(Reference::Game)
    } else if let Ok(id) = value.parse::<u32>() {
        Some(Reference::Id(id))
    } else if let Some(description) = value
        .strip_prefix("[entityName=")
        .and_then(|v| v.strip_suffix(']'))
    {
        let (name, rest) = description.rsplit_once(" id=")?;
        let (id, rest) = rest.split_once(" zone=")?;
        let (zone, rest) = rest.split_once(" zonePos=")?;
        let (position, rest) = rest.split_once(" cardId=")?;
        let (card, player) = rest.split_once(" player=")?;
        Some(Reference::Description(Description {
            id: id.parse().ok()?,
            name,
            card,
            zone,
            position: position.parse().ok()?,
            player: player.parse().ok()?,
        }))
    } else {
        Some(Reference::Name(value))
    }
}

fn word(text: &str) -> &str {
    text.split_ascii_whitespace().next().unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_utf8_names_internal_and_filters_delayed_duplicate_stream() {
        let body = "TAG_CHANGE Entity=[entityName=Тигр id=3 zone=PLAY zonePos=2 cardId=BG42 player=7] tag=ATK value=12";
        let line = format!("D 17:01:06.8873694 GameState.DebugPrintPower() - {body}");
        let (
            _,
            Event::Tag {
                entity: Some(Reference::Description(entity)),
                value,
                ..
            },
        ) = parse(line.as_bytes()).unwrap()
        else {
            panic!("expected described tag change");
        };
        assert_eq!(
            (entity.id, entity.card, entity.player, value),
            (3, "BG42", 7, "12")
        );
        let duplicate = line.replace("GameState.", "PowerTaskList.");
        assert!(parse(duplicate.as_bytes()).is_none());
    }

    #[test]
    fn parses_ptl_game_entity_visual_tags_and_skips_other_ptl_lines() {
        assert_eq!(
            parse(b"D 17:01:06.8873694 PowerTaskList.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=TURN value=4"),
            Some(("17:01:06.8873694", Event::VisualTurn(4)))
        );
        assert_eq!(
            parse(b"D 17:01:06.8873694 PowerTaskList.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=STEP value=BEGIN_MULLIGAN"),
            Some(("17:01:06.8873694", Event::VisualStep("BEGIN_MULLIGAN")))
        );
        assert_eq!(
            parse(b"D 17:01:06.8873694 PowerTaskList.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=STATE value=COMPLETE"),
            Some(("17:01:06.8873694", Event::VisualComplete))
        );
        assert!(parse(b"D 17:01:06.8873694 PowerTaskList.DebugPrintPower() - TAG_CHANGE Entity=12 tag=ATK value=99").is_none());
    }
}
