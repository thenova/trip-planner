//! Look and feel: fonts, colours and the few building blocks every tab uses.

use eframe::egui::{
    self, Color32, CornerRadius, Frame, Margin, RichText, Stroke, TextStyle, Theme, Ui, vec2,
};

pub const ACCENT: Color32 = Color32::from_rgb(183, 55, 43);
pub const NAVY: Color32 = Color32::from_rgb(29, 42, 74);
pub const GOOD: Color32 = Color32::from_rgb(52, 140, 84);
pub const WARN: Color32 = Color32::from_rgb(196, 133, 20);

pub fn install(ctx: &egui::Context) {
    // Segoe UI in front; egui's own fonts and the system fallbacks (needed for
    // Japanese) stay behind it.
    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf") {
        ctx.add_font(egui::epaint::text::FontInsert::new(
            "segoe",
            egui::FontData::from_owned(bytes),
            vec![egui::epaint::text::InsertFontFamily {
                family: egui::FontFamily::Proportional,
                priority: egui::epaint::text::FontPriority::Highest,
            }],
        ));
    }
    // Japanese characters and symbols on Android. (Colour emoji fonts cannot
    // be drawn.)
    #[cfg(target_os = "android")]
    for name in [
        "NotoSansCJK-Regular.ttc",
        "NotoSansSymbols-Regular-Subsetted.ttf",
        "NotoSansSymbols-Regular-Subsetted2.ttf",
    ] {
        if let Ok(bytes) = std::fs::read(format!("/system/fonts/{name}")) {
            ctx.add_font(egui::epaint::text::FontInsert::new(
                name,
                egui::FontData::from_owned(bytes),
                vec![egui::epaint::text::InsertFontFamily {
                    family: egui::FontFamily::Proportional,
                    priority: egui::epaint::text::FontPriority::Lowest,
                }],
            ));
        }
    }
    for theme in [Theme::Light, Theme::Dark] {
        ctx.style_mut_of(theme, |style| apply(style, theme == Theme::Dark));
    }
}

fn apply(style: &mut egui::Style, dark: bool) {
    for (text, size) in [
        (TextStyle::Body, 14.5),
        (TextStyle::Button, 14.5),
        (TextStyle::Heading, 22.0),
        (TextStyle::Small, 12.0),
    ] {
        if let Some(font) = style.text_styles.get_mut(&text) {
            font.size = size;
        }
    }
    style.spacing.item_spacing = vec2(10.0, 8.0);
    style.spacing.button_padding = vec2(12.0, 5.0);
    // Fingers need bigger targets than a mouse.
    style.spacing.interact_size.y = if cfg!(target_os = "android") { 36.0 } else { 28.0 };

    let rgb = Color32::from_rgb;
    let (page, card, input, line, text, hover) = if dark {
        (rgb(19, 21, 27), rgb(28, 31, 40), rgb(18, 20, 26), rgb(52, 57, 70), rgb(226, 228, 235), rgb(48, 53, 68))
    } else {
        (rgb(244, 242, 237), rgb(255, 255, 255), rgb(255, 255, 255), rgb(214, 210, 201), rgb(28, 35, 51), rgb(238, 235, 228))
    };
    let v = &mut style.visuals;
    v.panel_fill = page;
    v.window_fill = card;
    v.faint_bg_color = if dark { rgb(34, 38, 48) } else { rgb(248, 246, 242) };
    v.extreme_bg_color = input;
    v.text_edit_bg_color = Some(input);
    v.selection.bg_fill = if dark { rgb(120, 52, 48) } else { rgb(247, 216, 212) };
    v.selection.stroke = Stroke::new(1.0, if dark { Color32::WHITE } else { ACCENT });
    v.hyperlink_color = ACCENT;

    let radius = CornerRadius::same(7);
    let w = &mut v.widgets;
    for state in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
        state.corner_radius = radius;
        state.fg_stroke.color = text;
    }
    w.noninteractive.bg_stroke = Stroke::new(1.0, line);
    w.inactive.bg_stroke = Stroke::new(1.0, line);
    w.inactive.weak_bg_fill = card;
    w.inactive.bg_fill = input;
    w.hovered.weak_bg_fill = hover;
    w.hovered.bg_fill = hover;
    w.hovered.bg_stroke = Stroke::new(1.0, ACCENT);
    w.active.weak_bg_fill = hover;
    w.active.bg_stroke = Stroke::new(1.0, ACCENT);
}

/// A phone, or anything as narrow.
pub fn compact(ctx: &egui::Context) -> bool {
    ctx.content_rect().width() < 700.0
}

/// Fields side by side, or one under the other on a narrow screen.
pub fn row<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    if compact(ui.ctx()) {
        ui.vertical(add).inner
    } else {
        ui.horizontal(add).inner
    }
}

/// The label of a delete button. Android's fonts lack the bin.
pub const BIN: &str = if cfg!(target_os = "android") { "✖" } else { "🗑" };

/// A panel with a border, as wide as the space it is in.
pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let visuals = ui.visuals();
    let frame = Frame::new()
        .fill(visuals.window_fill)
        .stroke(visuals.widgets.noninteractive.bg_stroke)
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(18));
    let result = frame
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner;
    ui.add_space(4.0);
    result
}

pub fn title(text: impl Into<String>) -> RichText {
    RichText::new(text).size(17.0).strong()
}

/// A small caption above its input.
pub fn labeled<R>(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 3.0;
        ui.label(RichText::new(label).small().weak());
        ui.horizontal(add).inner
    })
    .inner
}

/// The button for the main action of a page.
pub fn primary(text: &str) -> egui::Button<'_> {
    egui::Button::new(RichText::new(text).color(Color32::WHITE))
        .fill(ACCENT)
        .stroke(Stroke::NONE)
}

/// A row of equally wide figures.
pub fn stats(ui: &mut Ui, items: &[(String, &str)]) {
    let across = if compact(ui.ctx()) { 2 } else { items.len() };
    for items in items.chunks(across.max(1)) {
    ui.columns(across, |columns| {
        for (ui, (value, caption)) in columns.iter_mut().zip(items) {
            card(ui, |ui| {
                ui.label(RichText::new(value).size(22.0).strong());
                ui.label(RichText::new(*caption).small().weak());
            });
        }
    });
    }
}

/// What a list shows before anything has been added.
pub fn empty(ui: &mut Ui, headline: &str, hint: &str) {
    card(ui, |ui| {
        ui.vertical_centered(|ui| {
            ui.add_space(14.0);
            ui.label(title(headline));
            ui.label(RichText::new(hint).weak());
            ui.add_space(14.0);
        });
    });
}
