//! The settings file, shared with the overlay.

use crate::theme::{self, LINE, TEXT, muted, strong};
use anyhow::Result;
use bo_core::settings::{ACCENTS, Panels, Settings, default_path, parse_rgb};
use bo_data::Bracket;
use eframe::egui::{self, CornerRadius, Sense, Slider, Stroke, StrokeKind, Ui, vec2};
use std::{
    fs,
    path::PathBuf,
    time::{Instant, SystemTime},
};

pub struct File {
    path: Option<PathBuf>,
    pub now: Settings,
    changed: Option<SystemTime>,
    checked: Instant,
    problem: Option<String>,
}

impl File {
    pub fn open(path: Option<PathBuf>) -> Self {
        let mut file = Self {
            path,
            now: Settings::default(),
            changed: None,
            checked: Instant::now(),
            problem: None,
        };
        file.load();
        file
    }

    pub fn standard() -> Self {
        Self::open(default_path())
    }

    fn modified(&self) -> Option<SystemTime> {
        fs::metadata(self.path.as_ref()?).ok()?.modified().ok()
    }

    fn load(&mut self) {
        let Some(path) = &self.path else {
            self.problem = Some("There is no place for the settings.".into());
            return;
        };
        match Settings::load(path) {
            Ok(settings) => (self.now, self.problem) = (settings, None),
            Err(error) => self.problem = Some(format!("{error:#}")),
        }
        self.changed = self.modified();
    }

    /// Takes over what was changed in the tray menu meanwhile.
    pub fn follow(&mut self) {
        if self.checked.elapsed().as_millis() > 700 {
            self.checked = Instant::now();
            if self.modified() != self.changed {
                self.load();
            }
        }
    }

    /// What may be read from memory is only decided in the tray menu, which explains the risk. So
    /// the file always wins there.
    fn save(&mut self) -> Result<()> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        let current = Settings::load(path)?;
        self.now.read_memory = current.read_memory;
        self.now.read_rating = current.read_rating;
        self.now.save(path)?;
        self.changed = self.modified();
        Ok(())
    }

    pub fn show(&mut self, ui: &mut Ui) {
        if let Some(problem) = &self.problem {
            ui.label(format!("The settings cannot be changed. {problem}"));
            return;
        }
        let before = self.now.clone();
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.columns(2, |columns| {
                theme::card().show(&mut columns[0], |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(strong("Panels", 14.0));
                    for (name, switch) in Panels::SWITCHES {
                        ui.checkbox(switch(&mut self.now.panels), name);
                    }
                });
                let ui = &mut columns[1];
                theme::card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    self.look(ui);
                });
                ui.add_space(6.0);
                theme::card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    self.behaviour(ui);
                });
                ui.add_space(6.0);
                theme::card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    self.memory(ui);
                });
            });
        });
        if self.now != before
            && let Err(error) = self.save()
        {
            self.problem = Some(format!("{error:#}"));
        }
    }

    fn look(&mut self, ui: &mut Ui) {
        ui.label(strong("Look", 14.0));
        ui.horizontal(|ui| {
            ui.label("Size of the panels");
            let mut percent = (self.now.scale * 100.0).round() as i32;
            // While dragging, only the end counts.
            let slider = Slider::new(&mut percent, 50..=250).suffix("%").step_by(5.0);
            ui.add(slider);
            self.now.scale = percent as f32 / 100.0;
        });
        ui.horizontal(|ui| {
            ui.label("Accent colour");
            let old = theme::color(self.now.accent_rgb());
            let mut color = [old.r(), old.g(), old.b()];
            if ui.color_edit_button_srgb(&mut color).changed() {
                let [r, g, b] = color;
                self.now.accent = format!("#{r:02X}{g:02X}{b:02X}");
            }
            ui.label(muted("any colour, or one of these:"));
        });
        ui.horizontal_wrapped(|ui| {
            for (name, hex) in ACCENTS {
                let color = theme::color(parse_rgb(hex).unwrap_or_default());
                let chosen = self.now.accent.eq_ignore_ascii_case(hex);
                if swatch(ui, color, chosen).on_hover_text(name).clicked() {
                    self.now.accent = hex.into();
                }
            }
        });
    }

    fn behaviour(&mut self, ui: &mut Ui) {
        ui.label(strong("Behaviour", 14.0));
        ui.checkbox(
            &mut self.now.hide_in_background,
            "Hide when Hearthstone is in the background",
        );
        ui.checkbox(
            &mut self.now.close_with_game,
            "Close together with Hearthstone",
        );
        ui.checkbox(
            &mut self.now.check_updates,
            "Look for a new version on GitHub once a day",
        );
        ui.horizontal(|ui| {
            ui.label("Statistics from");
            let current = Bracket::valid(self.now.bracket);
            egui::ComboBox::from_id_salt("bracket")
                .selected_text(current.label())
                .show_ui(ui, |ui| {
                    for bracket in Bracket::ALL {
                        ui.selectable_value(&mut self.now.bracket, bracket.0, bracket.label());
                    }
                });
        });
    }

    fn memory(&self, ui: &mut Ui) {
        ui.label(strong("Reading from the game's memory", 14.0));
        for (name, allowed) in [
            ("Lobby types", self.now.read_memory),
            ("Ratings and names", self.now.read_rating),
        ] {
            let state = if allowed == Some(true) { "on" } else { "off" };
            ui.label(format!("{name}: {state}"));
        }
        ui.label(muted(format!(
            "Change this in the overlay's {}, which also explains the risk.",
            crate::os::MENU
        )));
    }
}

/// A square of one colour that can be clicked.
fn swatch(ui: &mut Ui, color: egui::Color32, chosen: bool) -> egui::Response {
    let (area, response) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
    let painter = ui.painter();
    painter.rect_filled(area.shrink(4.0), CornerRadius::same(5), color);
    if chosen || response.hovered() {
        let stroke = Stroke::new(2.0, if chosen { TEXT } else { LINE });
        painter.rect_stroke(area, CornerRadius::same(7), stroke, StrokeKind::Inside);
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_overrules_the_choice_about_memory() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("settings.toml");
        let mut tray = Settings {
            read_memory: Some(true),
            read_rating: Some(true),
            ..Default::default()
        };
        tray.save(&path).unwrap();
        let mut file = File::open(Some(path.clone()));
        // The user says no in the tray, and changes something here before this window noticed.
        tray.read_rating = Some(false);
        tray.save(&path).unwrap();
        file.now.scale = 1.5;
        file.save().unwrap();
        let saved = Settings::load(&path).unwrap();
        assert_eq!((saved.scale, saved.read_rating), (1.5, Some(false)));
        assert_eq!(saved.read_memory, Some(true));
    }

    #[test]
    fn a_broken_file_is_left_alone() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("settings.toml");
        fs::write(&path, "scale = \"big").unwrap();
        let mut file = File::open(Some(path.clone()));
        assert!(file.problem.is_some());
        assert!(file.save().is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "scale = \"big");
    }
}
