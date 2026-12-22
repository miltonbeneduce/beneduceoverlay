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
    }
}
