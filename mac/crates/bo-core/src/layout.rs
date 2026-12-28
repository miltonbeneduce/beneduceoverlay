//! Fixed panel positions, relative to the game's client area.
//!
//! Hearthstone scales its board with the window height, so 1080 pixels is the reference size.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// Pixels per layout unit for this window.
pub fn scale(game: Rect, user_scale: f32) -> f32 {
    (game.height as f32 / 1080.0 * user_scale).max(0.4)
}

/// Places a panel of `size` pixels in the top left corner of the game.
pub fn counters(game: Rect, size: (i32, i32), scale: f32) -> Rect {
    let margin = (12.0 * scale).round() as i32;
    Rect {
        x: game.x + margin,
        y: game.y + margin,
        width: size.0,
        height: size.1,
    }
}

/// Distance between two heroes on the pick screen.
pub const HERO_PITCH: f32 = 300.0;

/// Places the hero statistics in the middle, along the top edge.
pub fn heroes(game: Rect, size: (i32, i32), scale: f32) -> Rect {
    Rect {
        x: game.x + (game.width - size.0) / 2,
        y: game.y + (12.0 * scale).round() as i32,
        width: size.0,
        height: size.1,
    }
}

/// Pixels between the top of the comp list and the bottom of the game that it may fill.
pub fn comps_room(game: Rect, scale: f32) -> i32 {
    game.height - (150.0 * scale).round() as i32
}

/// Places the comp list along the right edge, beside the board on a 16:9 screen.
pub fn comps(game: Rect, size: (i32, i32), scale: f32) -> Rect {
    Rect {
        x: game.x + game.width - size.0 - (6.0 * scale).round() as i32,
        y: game.y + (90.0 * scale).round() as i32,
        width: size.0,
        height: size.1,
    }
}

/// Places something to the left of `panel`, `down` pixels below its top but always on screen.
pub fn beside(game: Rect, panel: Rect, down: i32, size: (i32, i32), scale: f32) -> Rect {
    let margin = (8.0 * scale).round() as i32;
    let lowest = game.y + game.height - size.1 - margin;
    Rect {
        x: panel.x - size.0 - margin,
        y: (panel.y + down).min(lowest).max(game.y),
        width: size.0,
        height: size.1,
    }
}

/// Places the odds in the middle, along the top edge.
pub fn odds(game: Rect, size: (i32, i32), scale: f32) -> Rect {
    Rect {
        y: game.y + (6.0 * scale).round() as i32,
        ..heroes(game, size, scale)
    }
}

/// Places something below `above`, or at the same place if that is hidden.
pub fn below(above: Rect, hidden: bool, size: (i32, i32), scale: f32) -> Rect {
    let down = above.height + (6.0 * scale).round() as i32;
    Rect {
        y: above.y + if hidden { 0 } else { down },
        width: size.0,
        height: size.1,
        ..above
    }
}

/// Places the buttons of the minion browser along the right edge, above the comps.
pub fn bar(game: Rect, size: (i32, i32), scale: f32) -> Rect {
    Rect {
        y: game.y + (50.0 * scale).round() as i32,
        ..comps(game, size, scale)
    }
}

/// Distance between two minions on the board at 1080 pixels.
pub const MINION_PITCH: f32 = 138.0;

/// Places the large stats between the player's minions and hero.
pub fn minion_stats(game: Rect, size: (i32, i32)) -> Rect {
    Rect {
        x: game.x + (game.width - size.0) / 2,
        y: game.y + (712.0 * board_scale(game)).round() as i32,
        width: size.0,
        height: size.1,
    }
}

/// Places the buffs right of the hero power.
pub fn buffs(game: Rect, size: (i32, i32)) -> Rect {
    let scale = board_scale(game);
    Rect {
        x: game.x + game.width / 2 + (255.0 * scale).round() as i32,
        y: game.y + (746.0 * scale).round() as i32,
        width: size.0,
        height: size.1,
    }
}

/// Whether the mouse is where the game opens a large card over the stats and buffs: on the
/// player's minions, hero or hand.
pub fn near_own_cards(game: Rect, mouse: (i32, i32)) -> bool {
    let scale = board_scale(game);
    let x = ((mouse.0 - game.x) as f32 - game.width as f32 / 2.0) / scale;
    let y = (mouse.1 - game.y) as f32 / scale;
    let minions = x.abs() < 490.0 && (518.0..712.0).contains(&y);
    let hero = (-96.0..253.0).contains(&x) && (734.0..961.0).contains(&y);
    let hand = (-422.0..538.0).contains(&x) && (918.0..1080.0).contains(&y);
    minions || hero || hand
}

/// Players in a lobby.
pub const SEATS: u8 = 8;
/// Distance between two portraits on the leaderboard, and the height of one, at 1080 pixels.
pub const LEADERBOARD_PITCH: f32 = 96.7;
pub const LEADERBOARD_TILE: f32 = 88.6;
const LEADERBOARD_TOP: f32 = 164.0;
/// Edges of the portraits, left of the middle of the screen.
const LEADERBOARD_LEFT: f32 = 737.0;
const LEADERBOARD_RIGHT: f32 = 607.0;

/// Pixels per unit of the game's own picture, whatever scale the user chose.
pub fn board_scale(game: Rect) -> f32 {
    game.height as f32 / 1080.0
}

/// The portrait on the leaderboard under the mouse, from 1 to 8.
pub fn leaderboard_portrait(game: Rect, mouse: (i32, i32)) -> Option<u8> {
    let scale = board_scale(game);
    let x = ((mouse.0 - game.x) as f32 - game.width as f32 / 2.0) / scale;
    let y = ((mouse.1 - game.y) as f32 / scale - LEADERBOARD_TOP) / LEADERBOARD_PITCH;
    let inside = (-LEADERBOARD_LEFT..-LEADERBOARD_RIGHT).contains(&x);
    (inside && (0.0..f32::from(SEATS)).contains(&y)).then_some(y as u8 + 1)
}

/// Places the labels left of the leaderboard. `None` if the window is too narrow for them.
pub fn labels(game: Rect, size: (i32, i32)) -> Option<Rect> {
    let scale = board_scale(game);
    let right = game.width as f32 / 2.0 - (LEADERBOARD_LEFT + 4.0) * scale;
    let left = right.round() as i32 - size.0;
    (left >= 0).then_some(Rect {
        x: game.x + left,
        y: game.y + (LEADERBOARD_TOP * scale).round() as i32,
        width: size.0,
        height: size.1,
    })
}

/// Places the details of the opponent with this portrait right of the leaderboard.
pub fn opponent(game: Rect, portrait: u8, size: (i32, i32)) -> Rect {
    let scale = board_scale(game);
    let left = game.width as f32 / 2.0 - (LEADERBOARD_RIGHT - 30.0) * scale;
    let tile = LEADERBOARD_TOP + LEADERBOARD_PITCH * f32::from(portrait.saturating_sub(1));
    let lowest = game.height - size.1 - (8.0 * scale).round() as i32;
    Rect {
        x: game.x + left.round() as i32,
        y: game.y + ((tile * scale).round() as i32).min(lowest).max(0),
        width: size.0,
        height: size.1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_window_size_and_position() {
        let game = Rect {
            x: 100,
            y: 50,
            width: 2560,
            height: 1440,
        };
        let scale = scale(game, 1.0);
        assert!((scale - 4.0 / 3.0).abs() < 0.001);
        let panel = counters(game, (200, 40), scale);
        assert_eq!((panel.x, panel.y), (116, 66));
        let panel = heroes(game, (1000, 200), scale);
        assert_eq!((panel.x, panel.y), (880, 66));
        let panel = comps(game, (300, 600), scale);
        assert_eq!((panel.x, panel.y), (2352, 170));
        assert_eq!(beside(game, panel, 100, (300, 400), 1.0).x, 2044);
        assert_eq!(beside(game, panel, 100, (300, 400), 1.0).y, 270);
        assert_eq!(odds(game, (400, 90), scale).y, 58);
        let counters = counters(game, (200, 40), 1.0);
        assert_eq!(below(counters, false, (300, 30), 1.0).y, counters.y + 46);
        assert_eq!(below(counters, true, (300, 30), 1.0).y, counters.y);
        // Near the bottom it moves up to stay visible.
        assert_eq!(beside(game, panel, 1200, (300, 400), 1.0).y, 1082);
    }

    #[test]
    fn makes_way_for_the_games_own_cards() {
        let game = Rect {
            x: 1920,
            y: 0,
            width: 3840,
            height: 2160,
        };
        assert_eq!(minion_stats(game, (840, 52)).x, 1920 + 1500);
        assert_eq!(bar(game, (600, 60), 2.0).y, 100);
        let near = |x, y| near_own_cards(game, (1920 + x, y));
        assert!(near(1920, 1200) && near(1900, 1600) && near(1500, 2100));
        assert!(!near(1920, 600) && !near(400, 1200) && !near(3500, 1700));
        assert!(buffs(game, (300, 200)).y > minion_stats(game, (840, 52)).y + 52);
    }

    #[test]
    fn finds_the_portrait_under_the_mouse() {
        let game = |x, width, height| Rect {
            x,
            y: 0,
            width,
            height,
        };
        let full = game(0, 1920, 1080);
        assert_eq!(leaderboard_portrait(full, (290, 200)), Some(1));
        assert_eq!(leaderboard_portrait(full, (290, 900)), Some(8));
        for outside in [(290, 100), (290, 1000), (100, 200), (500, 200)] {
            assert_eq!(leaderboard_portrait(full, outside), None);
        }
        // Twice the size on a second screen.
        let second = game(1920, 3840, 2160);
        assert_eq!(leaderboard_portrait(second, (1920 + 580, 400)), Some(1));

        let (left, size) = (labels(full, (112, 774)).unwrap(), (800, 300));
        assert!(left.x > 0 && left.x + left.width < 224);
        assert_eq!(labels(game(0, 1440, 1080), (112, 774)), None);
        assert_eq!(opponent(full, 1, size).y, 164);
        assert_eq!(opponent(full, 8, size).y, 1080 - 300 - 8);
    }
}
