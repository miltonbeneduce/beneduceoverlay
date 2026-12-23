//! Colours and fonts, the same as in the overlay.

use bo_data::odds::Luck;
use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontFamily, FontId, RichText, Stroke, TextStyle,
};
use std::sync::Arc;

pub const BACKGROUND: Color32 = Color32::from_rgb(19, 21, 24);
pub const CARD: Color32 = Color32::from_rgb(29, 31, 35);
pub const LINE: Color32 = Color32::from_rgb(48, 51, 56);
pub const TEXT: Color32 = Color32::from_rgb(237, 237, 235);
pub const MUTED: Color32 = Color32::from_rgb(158, 163, 171);
pub const UP: Color32 = Color32::from_rgb(115, 199, 143);
pub const DOWN: Color32 = Color32::from_rgb(230, 122, 115);
pub const EVEN: Color32 = Color32::from_rgb(120, 125, 133);

/// Uses Windows' own font, with egui's as a fallback.
pub fn fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let windows = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
    let mut add = |name: &str, file: &str, family: FontFamily| {
        if let Ok(bytes) = std::fs::read(format!("{windows}\\Fonts\\{file}")) {
            let font = Arc::new(FontData::from_owned(bytes));
            fonts.font_data.insert(name.to_owned(), font);
            let list = fonts.families.entry(family).or_default();
            list.insert(0, name.to_owned());
        }
    };
    add("segoe", "segoeui.ttf", FontFamily::Proportional);
    add("segoe-bold", "segoeuib.ttf", bold());
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    fonts.families.entry(bold()).or_default().extend(fallback);
    ctx.set_fonts(fonts);
}

fn bold() -> FontFamily {
    FontFamily::Name("bold".into())
}

pub fn style(ctx: &egui::Context, accent: Color32) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|style| {
        style.text_styles = [
            (TextStyle::Heading, FontId::new(20.0, bold())),
            (TextStyle::Body, FontId::proportional(14.0)),
            (TextStyle::Button, FontId::proportional(14.0)),
            (TextStyle::Small, FontId::proportional(12.0)),
            (TextStyle::Monospace, FontId::monospace(13.0)),
        ]
        .into();
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(10.0, 5.0);
        style.spacing.interact_size.y = 29.0;
        let visuals = &mut style.visuals;
        *visuals = egui::Visuals::dark();
        visuals.panel_fill = BACKGROUND;
        visuals.window_fill = CARD;
        visuals.extreme_bg_color = BACKGROUND;
        visuals.window_stroke = Stroke::new(1.0, LINE);
        visuals.selection.bg_fill = accent.gamma_multiply(0.35);
        visuals.selection.stroke = Stroke::new(1.0, TEXT);
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
        for widget in [
            &mut visuals.widgets.inactive,
            &mut visuals.widgets.hovered,
            &mut visuals.widgets.active,
            &mut visuals.widgets.open,
        ] {
            widget.fg_stroke = Stroke::new(1.5, TEXT);
            widget.corner_radius = CornerRadius::same(6);
        }
    });
}

pub fn color([r, g, b]: [f32; 3]) -> Color32 {
    let byte = |part: f32| (part * 255.0).round() as u8;
    Color32::from_rgb(byte(r), byte(g), byte(b))
}

pub fn strong(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(FontId::new(size, bold()))
}

pub fn strong_font(size: f32) -> FontId {
    FontId::new(size, bold())
}

pub fn muted(text: impl Into<String>) -> RichText {
    RichText::new(text).small().color(MUTED)
}

/// Green above zero, red below.
pub fn sign(value: f32) -> Color32 {
    match value {
        value if value > 0.0 => UP,
        value if value < 0.0 => DOWN,
        _ => MUTED,
    }
}

/// What is behind the luck in fights.
pub const LUCK: &str = "Before every fight, the simulator works out your chance to win it. Added \
    up, these chances are the wins you could expect. If you won clearly more fights than that, you \
    were lucky. The more fights there are, the bigger the difference has to be. Fights that can \
    only be guessed do not count.";

/// The colour for good and bad luck.
pub fn luck(luck: &Luck) -> Color32 {
    match luck.level() {
        0 => TEXT,
        level => sign(f32::from(level)),
    }
}

/// A box that groups content.
pub fn card() -> egui::Frame {
    egui::Frame::new()
        .fill(CARD)
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::same(12))
}

/// The place in a coloured square. The top four count as a win.
pub fn place(ui: &mut egui::Ui, place: u8, accent: Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(22.0, 20.0), egui::Sense::hover());
    let (fill, ink) = if place <= 4 {
        (accent, BACKGROUND)
    } else {
        (LINE, TEXT)
    };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(4), fill);
    let (center, font) = (egui::Align2::CENTER_CENTER, strong_font(13.0));
    painter.text(rect.center(), center, place.to_string(), font, ink);
}
