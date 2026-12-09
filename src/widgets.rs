use eframe::egui::{self, Color32, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, Vec2};

use crate::theme;

#[derive(Clone, Copy)]
pub enum Icon {
    Previous,
    Next,
    Play,
    Pause,
}

// A button with an icon drawn from simple shapes (no icon font needed).
// With `filled` it is a white circle, like Tidal's play button.
pub fn icon_button(ui: &mut Ui, icon: Icon, size: f32, filled: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());

    if ui.is_rect_visible(rect) {
        let hovered = response.hovered();
        let center = rect.center();

        let color = if filled {
            let circle = if hovered {
                theme::ACCENT
            } else {
                Color32::WHITE
            };
            ui.painter().circle_filled(center, size / 2.0, circle);
            Color32::BLACK
        } else if hovered {
            Color32::WHITE
        } else {
            theme::TEXT_MUTED
        };

        let half = size * if filled { 0.21 } else { 0.28 }; // half the icon's size
        paint_icon(ui.painter(), icon, center, half, color);
    }

    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn paint_icon(painter: &egui::Painter, icon: Icon, c: Pos2, s: f32, color: Color32) {
    let triangle = |points: [Pos2; 3]| Shape::convex_polygon(points.to_vec(), color, Stroke::NONE);
    let bar = |center: Pos2, width: f32| {
        Shape::rect_filled(
            Rect::from_center_size(center, Vec2::new(width, s * 2.0)),
            1.0,
            color,
        )
    };

    match icon {
        Icon::Play => {
            let x = c.x + s * 0.15; // looks centered when nudged right a little
            painter.add(triangle([
                Pos2::new(x - s * 0.8, c.y - s),
                Pos2::new(x - s * 0.8, c.y + s),
                Pos2::new(x + s * 1.0, c.y),
            ]));
        }
        Icon::Pause => {
            painter.add(bar(Pos2::new(c.x - s * 0.5, c.y), s * 0.6));
            painter.add(bar(Pos2::new(c.x + s * 0.5, c.y), s * 0.6));
        }
        Icon::Next => {
            painter.add(triangle([
                Pos2::new(c.x - s, c.y - s),
                Pos2::new(c.x - s, c.y + s),
                Pos2::new(c.x + s * 0.6, c.y),
            ]));
            painter.add(bar(Pos2::new(c.x + s * 0.9, c.y), s * 0.3));
        }
        Icon::Previous => {
            painter.add(triangle([
                Pos2::new(c.x + s, c.y - s),
                Pos2::new(c.x + s, c.y + s),
                Pos2::new(c.x - s * 0.6, c.y),
            ]));
            painter.add(bar(Pos2::new(c.x - s * 0.9, c.y), s * 0.3));
        }
    }
}

// A thin bar to show and change a value between 0 and `max`
// (the song's progress, the volume).
// Returns the value under the mouse while it is being clicked or dragged.
pub fn thin_bar(
    ui: &mut Ui,
    value: f32,
    max: f32,
    width: f32,
    enabled: bool,
) -> (Response, Option<f32>) {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 18.0), Sense::click_and_drag());

    // Where the mouse is, as a value
    let mut new_value = None;
    if enabled && (response.dragged() || response.clicked()) {
        if let Some(pointer) = response.interact_pointer_pos() {
            let fraction = ((pointer.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
            new_value = Some(fraction * max);
        }
    }

    if ui.is_rect_visible(rect) {
        // What is drawn follows the mouse while it is used
        let shown = new_value.unwrap_or(value);
        let fraction = if max > 0.0 {
            (shown / max).clamp(0.0, 1.0)
        } else {
            0.0
        };

        let line = Rect::from_center_size(rect.center(), Vec2::new(rect.width(), 4.0));
        let filled = Rect::from_min_max(
            line.min,
            Pos2::new(line.left() + line.width() * fraction, line.max.y),
        );
        let active = enabled && (response.hovered() || response.dragged());

        ui.painter().rect_filled(line, 2.0, theme::TRACK);
        let fill_color = if active {
            theme::ACCENT
        } else {
            Color32::WHITE
        };
        ui.painter()
            .rect_filled(filled, 2.0, if enabled { fill_color } else { theme::TRACK });
        if active {
            ui.painter().circle_filled(
                Pos2::new(filled.right(), line.center().y),
                6.0,
                Color32::WHITE,
            );
        }
    }

    if enabled {
        (
            response.on_hover_cursor(egui::CursorIcon::PointingHand),
            new_value,
        )
    } else {
        (response, new_value)
    }
}
