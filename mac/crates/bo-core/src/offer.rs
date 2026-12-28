//! The heroes offered at the start of a match, in the order they are on screen.

/// Follows the hero choice in the log.
#[derive(Debug, Default)]
pub struct HeroOffer {
    choice: Option<String>,
    /// Entity id and card id of each offered hero.
    heroes: Vec<(String, String)>,
}

impl HeroOffer {
    /// Card ids from left to right. Empty before the offer and after the pick.
    pub fn heroes(&self) -> impl Iterator<Item = &str> {
        self.heroes.iter().map(|(_, card)| card.as_str())
    }

    /// Feeds one log line. Returns `true` when the offer changed.
    ///
    /// The log lists the heroes from left to right. The `zonePos` written next to them is still the
    /// old position in the hand and does not match the screen.
    pub fn ingest(&mut self, line: &str) -> bool {
        let Some((_, message)) = line.split_once(" GameState.") else {
            return false;
        };
        if let Some(rest) = message.strip_prefix("DebugPrintEntityChoices() - ") {
            if let Some(id) = value(rest, "id=").filter(|_| rest.starts_with("id=")) {
                let mulligan = value(rest, "ChoiceType=") == Some("MULLIGAN");
                self.choice = mulligan.then(|| id.to_owned());
                return mulligan && !std::mem::take(&mut self.heroes).is_empty();
            }
            if self.choice.is_some()
                && rest.trim_start().starts_with("Entities[")
                && let Some((entity, card)) = entity(rest)
            {
                self.heroes.push((entity.to_owned(), card.to_owned()));
                return true;
            }
            return false;
        }
        if self.heroes.is_empty() {
            return false;
        }
        if let Some(rest) = message.strip_prefix("SendChoices() - ") {
            return self.finish(value(rest, "id="));
        }
        if let Some(rest) = message.strip_prefix("DebugPrintEntitiesChosen() - ") {
            return self.finish(value(rest, "id="));
        }
        // A rerolled hero keeps its place and becomes another card.
        if message.starts_with("DebugPrintPower() - ")
            && (message.contains("CHANGE_ENTITY - ") || message.contains("SHOW_ENTITY - "))
            && let Some(card) = value(message, " CardID=").filter(|card| card.contains("HERO"))
        {
            let target = value(message, " id=").or_else(|| value(message, "Entity="));
            for (entity, current) in &mut self.heroes {
                if Some(entity.as_str()) == target && current != card {
                    *current = card.to_owned();
                    return true;
                }
            }
        }
        false
    }

    fn finish(&mut self, id: Option<&str>) -> bool {
        let done = id.is_some() && id == self.choice.as_deref();
        if done {
            *self = Self::default();
        }
        done
    }
}

/// The word after `key`.
fn value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let rest = &text[text.find(key)? + key.len()..];
    let end = rest.find([' ', ']']).unwrap_or(rest.len());
    (end > 0).then(|| &rest[..end])
}

fn entity(text: &str) -> Option<(&str, &str)> {
    // Hero names may contain anything, so look behind the name.
    let fields = &text[text.rfind(" zone=")?..];
    let before = &text[..text.len() - fields.len()];
    let id = before.rsplit_once(" id=")?.1;
    Some((id, value(fields, "cardId=")?))
}

#[cfg(test)]
mod tests {
    use super::*;

    const OFFER: [&str; 5] = [
        "D 13:34:16.8 GameState.DebugPrintEntityChoices() - id=1 Player=Somebody#1234 TaskList=7 ChoiceType=MULLIGAN CountMin=1 CountMax=1",
        "D 13:34:16.8 GameState.DebugPrintEntityChoices() -   Source=GameEntity",
        "D 13:34:16.8 GameState.DebugPrintEntityChoices() -   Entities[0]=[entityName=Murozond, Unbounded id=100 zone=HAND zonePos=4 cardId=BG34_HERO_000 player=6]",
        "D 13:34:16.8 GameState.DebugPrintEntityChoices() -   Entities[1]=[entityName=Xyrella id=99 zone=HAND zonePos=3 cardId=BG20_HERO_101 player=6]",
        "D 13:34:16.8 GameState.DebugPrintEntityChoices() -   Entities[2]=[entityName=Galakrond id=97 zone=HAND zonePos=1 cardId=TB_BaconShop_HERO_02 player=6]",
    ];

    fn offered() -> HeroOffer {
        let mut offer = HeroOffer::default();
        for line in OFFER {
            offer.ingest(line);
        }
        offer
    }

    fn heroes(offer: &HeroOffer) -> Vec<&str> {
        offer.heroes().collect()
    }

    #[test]
    fn keeps_the_listed_order_until_the_pick() {
        let mut offer = offered();
        let expected = ["BG34_HERO_000", "BG20_HERO_101", "TB_BaconShop_HERO_02"];
        assert_eq!(heroes(&offer), expected);
        assert!(!offer.ingest("D 13:34:50.9 GameState.SendChoices() - id=2 ChoiceType=GENERAL"));
        assert_eq!(heroes(&offer), expected);
        assert!(offer.ingest("D 13:34:50.9 GameState.SendChoices() - id=1 ChoiceType=MULLIGAN"));
        assert!(heroes(&offer).is_empty());
    }

    #[test]
    fn follows_rerolls() {
        let mut offer = offered();
        assert!(offer.ingest("D 13:34:20.0 GameState.DebugPrintPower() -     CHANGE_ENTITY - Updating Entity=[entityName=Xyrella id=99 zone=HAND zonePos=2 cardId=BG20_HERO_101 player=6] CardID=BG24_HERO_100"));
        assert!(offer.ingest("D 13:34:20.0 GameState.DebugPrintPower() -     SHOW_ENTITY - Updating Entity=100 CardID=BG24_HERO_204"));
        assert_eq!(
            heroes(&offer),
            ["BG24_HERO_204", "BG24_HERO_100", "TB_BaconShop_HERO_02"]
        );
        // A completely new offer replaces the old one.
        for line in OFFER {
            offer.ingest(line);
        }
        assert_eq!(heroes(&offer).len(), 3);
    }

    #[test]
    fn ignores_other_choices() {
        let mut offer = HeroOffer::default();
        for line in OFFER {
            offer.ingest(&line.replace("MULLIGAN", "GENERAL"));
        }
        assert!(heroes(&offer).is_empty());
    }
}
