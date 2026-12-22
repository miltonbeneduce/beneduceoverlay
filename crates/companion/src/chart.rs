//! A line chart with one series.

use crate::theme::{BACKGROUND, CARD, LINE, MUTED, TEXT, strong_font};
use eframe::egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Tooltip, Ui, pos2, vec2};

pub struct Point {
    pub value: i32,
    /// Lines for the tooltip.
    pub note: Vec<String>,
}

/// Round numbers around the values: lowest, highest and the distance between two lines.
fn scale(low: i32, high: i32) -> (i32, i32, i32) {
    let span = (high - low).max(10);
    let step = [
        5, 10, 20, 25, 50, 100, 200, 250, 500, 1000, 2000, 2500, 5000,
    ]
    .into_iter()
    .find(|step| span / step <= 4)
    .unwrap_or(10_000);
    let low = low.div_euclid(step) * step;
    let high = (high + step - 1).div_euclid(step) * step;
    (low, high.max(low + step), step)
}

pub fn line(ui: &mut Ui, points: &[Point], height: f32, accent: Color32) {
    let size = vec2(ui.available_width(), height);
    let (response, painter) = ui.allocate_painter(size, Sense::hover());
    let values = || points.iter().map(|point| point.value);
    let (Some(low), Some(high)) = (values().min(), values().max()) else {
        return;
    };
    let (low, high, step) = scale(low, high);
    let area = Rect::from_min_max(
        response.rect.min + vec2(48.0, 10.0),
        response.rect.max - vec2(56.0, 10.0),
    );
    let small = FontId::proportional(12.0);
    let y = |value: i32| {
        let share = (value - low) as f32 / (high - low) as f32;
        area.bottom() - share * area.height()
    };
    let x = |index: usize| {
        let share = index as f32 / (points.len() - 1).max(1) as f32;
        area.left() + share * area.width()
    };
    for value in (low..=high).step_by(step as usize) {
        painter.hline(area.x_range(), y(value), Stroke::new(1.0, LINE));
        let at = pos2(area.left() - 8.0, y(value));
        let label = value.to_string();
        painter.text(at, Align2::RIGHT_CENTER, label, small.clone(), MUTED);
    }
    let place = |(index, point): (usize, &Point)| pos2(x(index), y(point.value));
    let line: Vec<Pos2> = points.iter().enumerate().map(place).collect();
    let end = line[line.len() - 1];
    let latest = points[points.len() - 1].value.to_string();
    painter.line(line.clone(), Stroke::new(2.0, accent));
    let dot = |at: Pos2| painter.circle(at, 4.0, accent, Stroke::new(2.0, CARD));
    dot(end);
    let at = end + vec2(10.0, 0.0);
    painter.text(at, Align2::LEFT_CENTER, latest, strong_font(13.0), TEXT);

    if let Some(mouse) = response.hover_pos() {
        let width = area.width() / (points.len() - 1).max(1) as f32;
        let index = ((mouse.x - area.left()) / width).round().max(0.0) as usize;
        let index = index.min(points.len() - 1);
        painter.vline(line[index].x, area.y_range(), Stroke::new(1.0, MUTED));
        painter.circle(line[index], 5.0, accent, Stroke::new(2.0, BACKGROUND));
        Tooltip::always_open(
            ui.ctx().clone(),
            ui.layer_id(),
            ui.scope_id().with("chart"),
            line[index] + vec2(12.0, -12.0),
        )
        .show(|ui| {
            for line in &points[index].note {
                ui.label(line);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn axis_uses_round_numbers() {
        assert_eq!(scale(4432, 4610), (4400, 4650, 50));
        assert_eq!(scale(4500, 4500), (4500, 4505, 5));
        assert_eq!(scale(0, 9000), (0, 10_000, 2000));
        assert_eq!(scale(-30, 12), (-30, 20, 10));
    }
}
