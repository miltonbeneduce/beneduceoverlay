//! The turn and actions-per-minute panel.

use crate::canvas::{BORDER, Bitmap, MUTED, Painter, TEXT, Text};
use anyhow::Result;
use bo_core::{
    game::{MatchView, Stage},
    layout::Rect,
    settings::Settings,
};

/// What the panel shows. Redrawing is skipped while this stays equal.
#[derive(Debug, Clone, PartialEq)]
pub struct Counters {
    turn: Option<u32>,
    apm: Option<(u32, u32)>,
    accent: [f32; 3],
    scale: f32,
}

impl Counters {
    /// `None` means the panel should be hidden.
    pub fn new(
        view: &MatchView,
        stage: Stage,
        settings: &Settings,
        now: u32,
        scale: f32,
    ) -> Option<Self> {
        if !matches!(stage, Stage::Shop | Stage::Combat) {
            return None;
        }
        let turn = settings.panels.turn.then_some(view.turn);
        let apm = settings
            .panels
            .apm
            .then(|| Some((view.apm.turn(now)?, view.apm.average(now)?)))
            .flatten();
        (turn.is_some() || apm.is_some()).then(|| Self {
            turn,
            apm,
            accent: settings.accent_rgb(),
            scale,
        })
    }

    pub fn draw(&self, painter: &Painter) -> Result<Bitmap> {
        let px = |units: f32| units * self.scale;
        let [r, g, b] = self.accent;
        let label = |text: &str| Text {
            text: text.into(),
            size: px(12.0),
            weight: 600,
            color: MUTED,
        };
        let value = |number: u32, color| Text {
            text: number.to_string(),
            size: px(20.0),
            weight: 700,
            color,
        };
        // Groups are separated by a thin line.
        let mut groups = Vec::new();
        if let Some(turn) = self.turn {
            groups.push(vec![label("TURN"), value(turn, [r, g, b, 1.0])]);
        }
        if let Some((now, average)) = self.apm {
            groups.push(vec![
                label("APM"),
                value(now, TEXT),
                label(&format!("avg {average}")),
            ]);
        }

        let (padding, gap, height) = (px(12.0), px(6.0), px(36.0).round());
        let mut placed = Vec::new();
        let mut lines = Vec::new();
        let mut x = padding;
        for (index, group) in groups.into_iter().enumerate() {
            if index > 0 {
                x += padding - gap;
                lines.push(x);
                x += padding;
            }
            for text in group {
                let width = painter.measure(&text)?;
                placed.push((x, text));
                x += width + gap;
            }
        }
        let width = (x - gap + padding).ceil();

        let bitmap = Bitmap::new(width as i32, height as i32)?;
        painter.paint(&bitmap, |painter| {
            let area = Rect {
                x: 0,
                y: 0,
                width: bitmap.width,
                height: bitmap.height,
            };
            painter.panel(area, px(8.0))?;
            for x in &lines {
                let line = px(1.0).max(1.0);
                painter.fill(
                    x.round(),
                    px(9.0),
                    x.round() + line,
                    height - px(9.0),
                    BORDER,
                )?;
            }
            for (x, text) in &placed {
                painter.text(text, *x, 0.0, height)?;
            }
            Ok(())
        })?;
        Ok(bitmap)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::Picture;

    fn view() -> MatchView {
        let mut view = MatchView {
            stage: Stage::Shop,
            turn: 7,
            ..Default::default()
        };
        view.apm.shop_opened(0);
        for _ in 0..20 {
            view.apm.action();
        }
        view
    }

    #[test]
    fn hidden_outside_play_and_when_switched_off() {
        let (view, mut settings) = (view(), Settings::default());
        for stage in [Stage::Idle, Stage::HeroPick, Stage::GameOver] {
            assert!(Counters::new(&view, stage, &settings, 60_000, 1.0).is_none());
        }
        assert!(Counters::new(&view, Stage::Combat, &settings, 60_000, 1.0).is_some());
        settings.panels.turn = false;
        settings.panels.apm = false;
        assert!(Counters::new(&view, Stage::Shop, &settings, 60_000, 1.0).is_none());
    }

    #[test]
    fn draws_visible_transparent_pixels() {
        let painter = Painter::new().unwrap();
        let counters =
            Counters::new(&view(), Stage::Shop, &Settings::default(), 60_000, 1.0).unwrap();
        let bitmap = counters.draw(&painter).unwrap();
        let alpha = |x: i32, y: i32| bitmap.pixels()[((y * bitmap.width + x) * 4 + 3) as usize];
        assert_eq!(alpha(0, 0), 0, "corners are transparent");
        assert!(alpha(bitmap.width / 2, bitmap.height / 2) > 200);
        assert_eq!(bitmap.height, 36);
        let larger = Counters {
            scale: 2.0,
            ..counters
        };
        assert_eq!(larger.draw(&painter).unwrap().height, 72);
    }

    /// Writes `target/preview/counters.bmp`: every variant over a wood-like background.
    #[test]
    #[ignore = "writes a picture for looking at"]
    fn preview() {
        let painter = Painter::new().unwrap();
        let mut picture = Picture::new(420, 330);
        let mut top = 12;
        let variants = [
            (true, true, 1.0),
            (true, false, 1.0),
            (false, true, 1.0),
            (true, true, 4.0 / 3.0),
            (true, true, 2.0),
        ];
        for (turn, apm, scale) in variants {
            let mut settings = Settings::default();
            settings.panels.turn = turn;
            settings.panels.apm = apm;
            let bitmap = Counters::new(&view(), Stage::Shop, &settings, 60_000, scale)
                .unwrap()
                .draw(&painter)
                .unwrap();
            picture.add(&bitmap, 12, top);
            top += bitmap.height + 12;
        }
        picture.save("counters");
    }

    #[test]
    #[ignore = "measures memory, so run it alone"]
    fn counters_do_not_leak() {
        let painter = Painter::new().unwrap();
        let mut counters =
            Counters::new(&view(), Stage::Shop, &Settings::default(), 60_000, 1.0).unwrap();
        crate::canvas::assert_no_leak(|number| {
            counters.apm = Some((number % 300, number % 97));
            counters.draw(&painter).unwrap();
        });
    }
}
