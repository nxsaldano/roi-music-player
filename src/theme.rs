use eframe::egui::{self, Color32, FontFamily, FontId, Id, TextStyle};

// The colors of the app (inspired by Tidal: near-black with a cyan accent)
pub const BACKGROUND: Color32 = Color32::from_rgb(10, 10, 12); // the middle area
pub const SIDEBAR: Color32 = Color32::from_rgb(18, 18, 21); // the library
pub const HOVER: Color32 = Color32::from_rgba_premultiplied(22, 22, 22, 22); // a veil of light over whatever is behind
pub const TRACK: Color32 = Color32::from_rgb(58, 58, 66); // empty part of a bar
pub const DEFAULT_ACCENT: Color32 = Color32::from_rgb(51, 255, 238); // used when there is no cover
pub const TEXT: Color32 = Color32::from_rgb(240, 240, 245);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(150, 150, 162);

// The "tinted glass" of the panels: black with some transparency,
// so the blurred cover behind them shows through
pub const BACKDROP_DIM: Color32 = Color32::from_black_alpha(150); // darkens the cover itself
pub const GLASS_SIDEBAR: Color32 = Color32::from_black_alpha(90);
pub const GLASS_BAR: Color32 = Color32::from_black_alpha(140);
pub const GLASS_MAIN: Color32 = Color32::from_black_alpha(30);

// ---- The accent color: it comes from the album cover and fades to the next one ----

const ACCENT_FADE_SECONDS: f64 = 0.9;

#[derive(Clone, Copy)]
struct AccentFade {
    from: Color32,
    to: Color32,
    start: f64,
}

fn fade_id() -> Id {
    Id::NULL.with("roi_accent_fade")
}

// Changes the accent; it fades smoothly from the current one
pub fn set_accent(ctx: &egui::Context, color: Color32) {
    let target = ctx
        .data(|d| d.get_temp::<AccentFade>(fade_id()))
        .map_or(DEFAULT_ACCENT, |fade| fade.to);
    if target == color {
        return;
    }
    let from = accent(ctx);
    let start = ctx.input(|i| i.time);
    ctx.data_mut(|d| {
        d.insert_temp(
            fade_id(),
            AccentFade {
                from,
                to: color,
                start,
            },
        )
    });
}

// The accent color right now
pub fn accent(ctx: &egui::Context) -> Color32 {
    let Some(fade) = ctx.data(|d| d.get_temp::<AccentFade>(fade_id())) else {
        return DEFAULT_ACCENT;
    };
    let now = ctx.input(|i| i.time);
    let progress = ((now - fade.start) / ACCENT_FADE_SECONDS).clamp(0.0, 1.0) as f32;
    if progress < 1.0 {
        ctx.request_repaint(); // keep fading
    }
    fade.from.lerp_to_gamma(fade.to, progress)
}

// A dark version of the accent, for highlighted rows
pub fn selected(ctx: &egui::Context) -> Color32 {
    Color32::from_rgb(14, 14, 18).lerp_to_gamma(accent(ctx), 0.3)
}

// Sets the colors, text sizes and spacing for the whole app.
pub fn apply(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);

    ctx.global_style_mut(|style| {
        // Text sizes
        style.text_styles.insert(
            TextStyle::Heading,
            FontId::new(30.0, FontFamily::Proportional),
        );
        style
            .text_styles
            .insert(TextStyle::Body, FontId::new(14.5, FontFamily::Proportional));
        style.text_styles.insert(
            TextStyle::Button,
            FontId::new(14.5, FontFamily::Proportional),
        );
        style.text_styles.insert(
            TextStyle::Small,
            FontId::new(12.0, FontFamily::Proportional),
        );

        // Spacing: roomier rows and buttons
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(12.0, 6.0);
        style.spacing.interact_size.y = 28.0;

        let visuals = &mut style.visuals;
        visuals.panel_fill = BACKGROUND;
        visuals.window_fill = SIDEBAR;
        visuals.extreme_bg_color = BACKGROUND;
        visuals.override_text_color = Some(TEXT);

        // Flat widgets: no borders, rounded, a soft highlight on hover
        let radius = egui::CornerRadius::same(6);
        for widget in [
            &mut visuals.widgets.noninteractive,
            &mut visuals.widgets.inactive,
            &mut visuals.widgets.hovered,
            &mut visuals.widgets.active,
        ] {
            widget.corner_radius = radius;
            widget.bg_stroke = egui::Stroke::NONE;
        }
        visuals.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
        visuals.widgets.hovered.weak_bg_fill = HOVER;
        visuals.widgets.active.weak_bg_fill = HOVER;
        visuals.widgets.hovered.bg_fill = HOVER;
        visuals.widgets.active.bg_fill = HOVER;

        // The highlighted (selected) row
        visuals.selection.bg_fill = Color32::from_rgb(34, 66, 74);
        visuals.selection.stroke = egui::Stroke::new(1.0, TEXT);
    });
}
