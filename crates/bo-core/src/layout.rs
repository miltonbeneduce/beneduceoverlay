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
        // Near the bottom it moves up to stay visible.
        assert_eq!(beside(game, panel, 1200, (300, 400), 1.0).y, 1082);
    }
}
