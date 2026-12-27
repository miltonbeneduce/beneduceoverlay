//! What stood out in the open match. It is worked out again when a match is opened, on a thread of
//! its own.

use crate::theme::{self, muted, strong};
use bo_data::{
    feedback::{Finding, Fought, review},
    store::Data,
};
use bo_store::{Game, Round, Store, default_path};
use eframe::egui::{Color32, Context, CursorIcon, Label, RichText, Sense, Ui};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError},
    thread,
};

/// `None` while it is worked out, `Some(None)` if the odds are not known.
type Answer = Option<Option<Arc<Vec<Finding>>>>;

/// By match.
#[derive(Default)]
pub struct Feedback(Arc<Mutex<HashMap<i64, Answer>>>);

impl Feedback {
    /// Returns the sentence that was clicked.
    pub fn show(
        &self,
        ui: &mut Ui,
        game: &Game,
        rounds: &[Round],
        data: &Arc<Data>,
        accent: Color32,
    ) -> Option<Finding> {
        let answer = self.answer(game.id, rounds, data, ui.ctx());
        if answer == Some(None) {
            return None;
        }
        let mut clicked = None;
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 3.0;
            let hindsight = "Orders are found with hindsight: in the match you could not know \
                exactly what you would face.";
            ui.label(strong("What stood out", 14.0))
                .on_hover_text(hindsight);
            match answer.flatten() {
                None => {
                    ui.label(muted("Looking at your fights…"));
                }
                Some(findings) if findings.is_empty() => {
                    ui.label(muted("Nothing. Your fights went about as expected."));
                }
                Some(findings) => {
                    for finding in findings.iter() {
                        if sentence(ui, finding, accent) {
                            clicked = Some(finding.clone());
                        }
                    }
                }
            }
        });
        ui.add_space(6.0);
        clicked
    }

    fn answer(&self, game: i64, rounds: &[Round], data: &Arc<Data>, ctx: &Context) -> Answer {
        // The cards may still be loading.
        if data.sim_cards.is_empty() {
            return None;
        }
        let mut answers = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(answer) = answers.get(&game) {
            return answer.clone();
        }
        answers.insert(game, None);
        let fights: Vec<_> = rounds.iter().map(Fought::from).collect();
        let (answers, data, ctx) = (self.0.clone(), data.clone(), ctx.clone());
        thread::spawn(move || {
            // The window's own connection cannot be shared with this thread.
            let store = default_path().and_then(|path| Store::open(&path).ok());
            let load = |fight| store.as_ref()?.fight(game, fight).ok().flatten();
            let findings = review(&fights, load, &data).map(Arc::new);
            let mut answers = answers.lock().unwrap_or_else(PoisonError::into_inner);
            answers.insert(game, Some(findings));
            ctx.request_repaint();
        });
        None
    }
}

/// Whether it was clicked.
fn sentence(ui: &mut Ui, finding: &Finding, accent: Color32) -> bool {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().interact_size.y = 18.0;
        let title = Label::new(strong(&finding.title, 13.0).color(accent));
        let title = ui.add(title.selectable(false).sense(Sense::click()));
        let text = Label::new(RichText::new(&finding.text).size(13.0));
        let text = ui.add(text.selectable(false).sense(Sense::click()));
        let hint = if finding.order.is_some() {
            "Show this fight in the better order"
        } else {
            "Show this fight"
        };
        let both = title | text;
        both.on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(hint)
            .clicked()
    })
    .inner
}
