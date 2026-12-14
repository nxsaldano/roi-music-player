use eframe::egui::{
    self, Align2, Color32, CornerRadius, Id, Mesh, Pos2, Rect, Response, Sense, Shape, Stroke,
    StrokeKind, TextStyle, Ui, Vec2,
};

use crate::theme;

#[derive(Clone, Copy)]
pub enum Icon {
    Previous,
    Next,
    Play,
    Pause,
    Shuffle,
    Repeat,
    RepeatOne,
}

// A button with an icon drawn from simple shapes (no icon font needed).
// With `filled` it is a white circle, like Tidal's play button.
pub fn icon_button(ui: &mut Ui, icon: Icon, size: f32, filled: bool) -> Response {
    draw_icon_button(ui, icon, size, filled, false)
}

// A toggleable icon button (e.g. Shuffle / Repeat): highlights in the accent
// color with a small indicator dot underneath while active.
pub fn toggle_icon_button(ui: &mut Ui, icon: Icon, size: f32, active: bool) -> Response {
    draw_icon_button(ui, icon, size, false, active)
}

fn draw_icon_button(ui: &mut Ui, icon: Icon, size: f32, filled: bool, active: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());

    if ui.is_rect_visible(rect) {
        // 0.0 = not hovered, 1.0 = hovered, changing smoothly in between
        let hover = ui
            .ctx()
            .animate_bool_with_time(response.id, response.hovered(), 0.15);
        let active_anim = ui
            .ctx()
            .animate_bool_with_time(response.id.with("active"), active, 0.18);
        let center = rect.center();
        let accent = theme::accent(ui.ctx());

        let color = if filled {
            let circle = Color32::WHITE.lerp_to_gamma(accent, hover);
            ui.painter().circle_filled(center, size / 2.0, circle);
            Color32::BLACK
        } else {
            let base = theme::TEXT_MUTED.lerp_to_gamma(accent, active_anim);
            base.lerp_to_gamma(Color32::WHITE, hover * (1.0 - active_anim * 0.75))
        };

        let half = size * if filled { 0.21 } else { 0.28 }; // half the icon's size
        paint_icon(ui.painter(), icon, center, half, color);

        if !filled && active_anim > 0.0 {
            ui.painter().circle_filled(
                Pos2::new(center.x, rect.bottom() - 2.0),
                1.6,
                accent.gamma_multiply(active_anim),
            );
        }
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
    let line_stroke = Stroke::new((s * 0.22).max(1.5), color);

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
        Icon::Shuffle => {
            let y = s * 0.6;
            painter.add(Shape::line(
                vec![
                    Pos2::new(c.x - s, c.y - y),
                    Pos2::new(c.x - s * 0.35, c.y - y),
                    Pos2::new(c.x + s * 0.35, c.y + y),
                    Pos2::new(c.x + s * 0.72, c.y + y),
                ],
                line_stroke,
            ));
            painter.add(Shape::line(
                vec![
                    Pos2::new(c.x - s, c.y + y),
                    Pos2::new(c.x - s * 0.35, c.y + y),
                    Pos2::new(c.x + s * 0.35, c.y - y),
                    Pos2::new(c.x + s * 0.72, c.y - y),
                ],
                line_stroke,
            ));
            for sign in [-1.0_f32, 1.0] {
                let tip_y = c.y + sign * y;
                painter.add(triangle([
                    Pos2::new(c.x + s, tip_y),
                    Pos2::new(c.x + s * 0.56, tip_y - s * 0.32),
                    Pos2::new(c.x + s * 0.56, tip_y + s * 0.32),
                ]));
            }
        }
        Icon::Repeat | Icon::RepeatOne => {
            let w = s * 0.92;
            let h = s * 0.62;
            painter.add(Shape::line(
                vec![
                    Pos2::new(c.x - w, c.y - h * 0.1),
                    Pos2::new(c.x - w, c.y - h),
                    Pos2::new(c.x + w * 0.65, c.y - h),
                ],
                line_stroke,
            ));
            painter.add(triangle([
                Pos2::new(c.x + w, c.y - h),
                Pos2::new(c.x + w - s * 0.42, c.y - h - s * 0.32),
                Pos2::new(c.x + w - s * 0.42, c.y - h + s * 0.32),
            ]));

            painter.add(Shape::line(
                vec![
                    Pos2::new(c.x + w, c.y + h * 0.1),
                    Pos2::new(c.x + w, c.y + h),
                    Pos2::new(c.x - w * 0.65, c.y + h),
                ],
                line_stroke,
            ));
            painter.add(triangle([
                Pos2::new(c.x - w, c.y + h),
                Pos2::new(c.x - w + s * 0.42, c.y + h - s * 0.32),
                Pos2::new(c.x - w + s * 0.42, c.y + h + s * 0.32),
            ]));

            if matches!(icon, Icon::RepeatOne) {
                let one_stroke = Stroke::new((s * 0.2).max(1.4), color);
                painter.line_segment(
                    [
                        Pos2::new(c.x + s * 0.04, c.y - s * 0.36),
                        Pos2::new(c.x + s * 0.04, c.y + s * 0.36),
                    ],
                    one_stroke,
                );
                painter.line_segment(
                    [
                        Pos2::new(c.x - s * 0.18, c.y - s * 0.16),
                        Pos2::new(c.x + s * 0.04, c.y - s * 0.36),
                    ],
                    one_stroke,
                );
            }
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
        let glow = ui.ctx().animate_bool_with_time(response.id, active, 0.15);

        ui.painter().rect_filled(line, 2.0, theme::TRACK);
        let fill_color = Color32::WHITE.lerp_to_gamma(theme::accent(ui.ctx()), glow);
        ui.painter()
            .rect_filled(filled, 2.0, if enabled { fill_color } else { theme::TRACK });
        if glow > 0.0 {
            let handle = Color32::WHITE.gamma_multiply(glow);
            ui.painter()
                .circle_filled(Pos2::new(filled.right(), line.center().y), 6.0, handle);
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

// ---------------------------------------------------------------------
// Color waves: a color that spreads from the point you clicked, in a
// circle with a soft edge. It is drawn inside the widget's own rounded
// shape, so nothing spills over the corners.
// ---------------------------------------------------------------------

const WAVE_SECONDS: f64 = 0.45;
const SOFT_EDGE: f32 = 60.0; // width of the blurry rim, in pixels

// The outline of a rounded rectangle, as a list of points
fn outline(rect: Rect, radius: f32) -> Vec<Pos2> {
    use std::f32::consts::{FRAC_PI_2, PI};
    const STEPS: usize = 6;
    let r = radius.min(rect.height() / 2.0).min(rect.width() / 2.0);
    // (middle of each corner's arc, angle where the arc starts)
    let corners = [
        (Pos2::new(rect.right() - r, rect.top() + r), -FRAC_PI_2),
        (Pos2::new(rect.right() - r, rect.bottom() - r), 0.0),
        (Pos2::new(rect.left() + r, rect.bottom() - r), FRAC_PI_2),
        (Pos2::new(rect.left() + r, rect.top() + r), PI),
    ];
    let mut points = Vec::new();
    for (center, start) in corners {
        for i in 0..=STEPS {
            let angle = start + FRAC_PI_2 * i as f32 / STEPS as f32;
            points.push(center + Vec2::angled(angle) * r);
        }
    }
    points
}

// How far a ray from `origin` goes before it leaves the outline
fn distance_to_edge(origin: Pos2, direction: Vec2, outline: &[Pos2]) -> f32 {
    let cross = |a: Vec2, b: Vec2| a.x * b.y - a.y * b.x;
    let mut best = f32::MAX;
    for i in 0..outline.len() {
        let p = outline[i];
        let edge = outline[(i + 1) % outline.len()] - p;
        let denominator = cross(direction, edge);
        if denominator.abs() < 1e-6 {
            continue; // parallel
        }
        let to_p = p - origin;
        let t = cross(to_p, edge) / denominator; // distance along the ray
        let u = cross(to_p, direction) / denominator; // position along the edge
        if t > 0.0 && (0.0..=1.0).contains(&u) {
            best = best.min(t);
        }
    }
    if best == f32::MAX { 0.0 } else { best }
}

// Intersections between segment `p -> q` and the circle `(origin, radius)`.
// Returns parameters `t` strictly inside `(0, 1)` along the segment.
fn segment_circle_intersections(p: Pos2, q: Pos2, origin: Pos2, radius: f32) -> [Option<f32>; 2] {
    let d = q - p;
    let f = p - origin;
    let a = d.length_sq();
    if a < 1e-6 {
        return [None, None];
    }
    let b = 2.0 * f.dot(d);
    let c = f.length_sq() - radius * radius;
    let disc = b * b - 4.0 * a * c;
    if disc <= 0.0 {
        return [None, None];
    }
    let sqrt_disc = disc.sqrt();
    let t1 = (-b - sqrt_disc) / (2.0 * a);
    let t2 = (-b + sqrt_disc) / (2.0 * a);
    let keep = |t: f32| (t > 1e-4 && t < 1.0 - 1e-4).then_some(t);
    [keep(t1), keep(t2)]
}

// A circle with a fading edge, cut to the rounded rectangle.
// Built from triangles: rays go out from the click point through evenly
// spaced angles PLUS every outline corner and circle-edge intersection, so
// wide thin widgets (like song rows) never get diagonal triangle wedges.
fn paint_wave(
    painter: &egui::Painter,
    rect: Rect,
    corner: f32,
    origin: Pos2,
    radius: f32,
    color: Color32,
) {
    if radius < 1.0 || rect.width() <= 0.5 || rect.height() <= 0.5 {
        return;
    }
    const RAYS: usize = 72;
    let tau = std::f32::consts::TAU;
    let safe_rect = if rect.width() > 1.0 && rect.height() > 1.0 {
        rect.shrink(0.1)
    } else {
        rect
    };
    let origin = safe_rect.clamp(origin);
    let outline = outline(rect, corner);
    let soft = radius.min(SOFT_EDGE);
    let inner = radius - soft;
    let strength = |distance: f32| {
        if distance <= inner {
            1.0
        } else {
            (1.0 - (distance - inner) / soft).max(0.0)
        }
    };

    let mut angles = Vec::with_capacity(RAYS + outline.len() * 3);
    for i in 0..RAYS {
        angles.push(i as f32 / RAYS as f32 * tau);
    }
    for i in 0..outline.len() {
        let p = outline[i];
        let q = outline[(i + 1) % outline.len()];
        if (p - origin).length_sq() > 1e-4 {
            angles.push((p - origin).angle().rem_euclid(tau));
        }
        for r in [inner, radius] {
            if r > 1.0 {
                for t in segment_circle_intersections(p, q, origin, r)
                    .into_iter()
                    .flatten()
                {
                    let hit = p + (q - p) * t;
                    angles.push((hit - origin).angle().rem_euclid(tau));
                }
            }
        }
    }
    angles.sort_by(f32::total_cmp);
    angles.dedup_by(|a, b| (*a - *b).abs() < 1e-4);

    let mut mesh = Mesh::default();
    mesh.colored_vertex(origin, color); // vertex 0: the click point
    for &angle in &angles {
        let direction = Vec2::angled(angle);
        let edge = distance_to_edge(origin, direction, &outline);
        let (a, b) = (inner.min(edge), radius.min(edge));
        mesh.colored_vertex(origin + direction * a, color.gamma_multiply(strength(a)));
        mesh.colored_vertex(origin + direction * b, color.gamma_multiply(strength(b)));
    }
    let count = angles.len();
    for i in 0..count {
        let next = (i + 1) % count;
        let (inner_a, outer_a) = (1 + i as u32 * 2, 2 + i as u32 * 2);
        let (inner_b, outer_b) = (1 + next as u32 * 2, 2 + next as u32 * 2);
        mesh.add_triangle(0, inner_a, inner_b);
        mesh.add_triangle(inner_a, outer_a, outer_b);
        mesh.add_triangle(inner_a, outer_b, inner_b);
    }
    painter.add(Shape::mesh(mesh));
}

// 0.0 -> 1.0, fast at first and slowing down
fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

// How far the circle must grow to cover the whole rectangle
fn reach(origin: Pos2, rect: Rect) -> f32 {
    [
        rect.left_top(),
        rect.right_top(),
        rect.left_bottom(),
        rect.right_bottom(),
    ]
    .iter()
    .map(|corner| corner.distance(origin))
    .fold(0.0, f32::max)
        + SOFT_EDGE
}

#[derive(Clone, Copy)]
struct FillState {
    active: bool,
    start: f64,
    origin: Pos2,
}

// Paints `color` over `rect` while `active`. When `active` turns on, the
// color spreads from where the user clicked; when it turns off, it fades.
fn animated_fill(ui: &Ui, id: Id, rect: Rect, active: bool, color: Color32) {
    let now = ui.input(|i| i.time);
    let click_id = id.with("click");

    let mut state = ui
        .data(|d| d.get_temp::<FillState>(id))
        // First time we see it: no animation, it just is how it is
        .unwrap_or(FillState {
            active,
            start: f64::MIN,
            origin: rect.center(),
        });

    if state.active != active {
        state.active = active;
        state.start = now;
        // Spread from the last click on this widget, if there was one
        state.origin = ui
            .data_mut(|d| d.remove_temp::<Pos2>(click_id))
            .unwrap_or(rect.center());
    }
    ui.data_mut(|d| d.insert_temp(id, state));

    let progress = ((now - state.start) / WAVE_SECONDS).clamp(0.0, 1.0) as f32;
    let radius = 3.0;

    if active {
        if progress >= 1.0 {
            ui.painter()
                .rect_filled(rect, CornerRadius::same(radius as u8), color);
        } else {
            paint_wave(
                ui.painter(),
                rect,
                radius,
                state.origin,
                ease_out(progress) * reach(state.origin, rect),
                color,
            );
        }
    } else if progress < 1.0 {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(radius as u8),
            color.gamma_multiply(1.0 - progress),
        );
    }

    if progress < 1.0 {
        ui.ctx().request_repaint(); // keep animating; when idle nothing is redrawn
    }
}

// A row in a list. The selected row's background spreads from the click
// point, the hover highlight fades in, and the text color changes smoothly.
// `detail` is a short text kept on the right edge (a song's length).
pub fn row(ui: &mut Ui, text: &str, detail: &str, selected: bool, highlighted: bool) -> Response {
    let height = ui.spacing().interact_size.y;
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::click());
    let id = response.id;

    if response.clicked() {
        if let Some(position) = response.interact_pointer_pos() {
            ui.data_mut(|d| d.insert_temp(id.with("fill").with("click"), position));
        }
    }

    if ui.is_rect_visible(rect) {
        let hover = ui
            .ctx()
            .animate_bool_with_time(id.with("hover"), response.hovered(), 0.12);
        if hover > 0.0 {
            ui.painter().rect_filled(
                rect,
                CornerRadius::same(3),
                theme::HOVER.gamma_multiply(hover),
            );
        }

        animated_fill(
            ui,
            id.with("fill"),
            rect,
            selected,
            theme::selected(ui.ctx()),
        );

        let accent = ui
            .ctx()
            .animate_bool_with_time(id.with("accent"), highlighted, 0.25);
        let color = theme::TEXT.lerp_to_gamma(theme::accent(ui.ctx()), accent);
        let font = TextStyle::Body.resolve(ui.style());

        // The detail on the right; the main text is cut before it
        let detail_galley =
            ui.painter()
                .layout_no_wrap(detail.to_string(), font.clone(), theme::TEXT_MUTED);
        let detail_width = detail_galley.size().x;
        if !detail.is_empty() {
            let top_left = Pos2::new(
                rect.right() - 10.0 - detail_width,
                rect.center().y - detail_galley.size().y / 2.0,
            );
            ui.painter()
                .galley(top_left, detail_galley, theme::TEXT_MUTED);
        }
        let text_area = Rect::from_min_max(
            rect.min,
            Pos2::new(rect.right() - detail_width - 20.0, rect.bottom()),
        );
        ui.painter().with_clip_rect(text_area).text(
            Pos2::new(rect.left() + 10.0, rect.center().y),
            Align2::LEFT_CENTER,
            text,
            font,
            color,
        );
    }

    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

#[derive(Clone, Copy, PartialEq)]
pub enum ButtonStyle {
    Accent, // a pill in the accent color
    Flat,   // no background until hovered
}

#[derive(Clone, Copy)]
struct RippleState {
    start: f64,
    origin: Pos2,
}

// A button. On click, a soft circle of light spreads from the click point.
pub fn button(ui: &mut Ui, text: &str, style: ButtonStyle) -> Response {
    let font = TextStyle::Button.resolve(ui.style());
    let text_color = if style == ButtonStyle::Accent {
        Color32::BLACK
    } else {
        theme::TEXT
    };
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), font, text_color);

    let (min_width, height, radius) = match style {
        ButtonStyle::Accent => (110.0, 36.0, 18),
        ButtonStyle::Flat => (0.0, 30.0, 6),
    };
    let size = Vec2::new((galley.size().x + 28.0).max(min_width), height);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let id = response.id;

    if response.clicked() {
        let origin = response.interact_pointer_pos().unwrap_or(rect.center());
        let start = ui.input(|i| i.time);
        ui.data_mut(|d| d.insert_temp(id.with("ripple"), RippleState { start, origin }));
    }

    if ui.is_rect_visible(rect) {
        let hover = ui
            .ctx()
            .animate_bool_with_time(id.with("hover"), response.hovered(), 0.15);
        let accent = theme::accent(ui.ctx());

        let (background, wave) = match style {
            ButtonStyle::Accent => (
                accent.lerp_to_gamma(Color32::WHITE, hover * 0.25),
                Color32::WHITE,
            ),
            ButtonStyle::Flat => (theme::HOVER.gamma_multiply(hover), accent),
        };
        ui.painter()
            .rect_filled(rect, CornerRadius::same(radius), background);

        // The click wave: spreads out while fading away
        if let Some(ripple) = ui.data(|d| d.get_temp::<RippleState>(id.with("ripple"))) {
            let now = ui.input(|i| i.time);
            let progress = ((now - ripple.start) / WAVE_SECONDS).clamp(0.0, 1.0) as f32;
            if progress < 1.0 {
                let color = wave.gamma_multiply(0.45 * (1.0 - progress));
                let spread = ease_out(progress) * reach(ripple.origin, rect);
                paint_wave(
                    ui.painter(),
                    rect,
                    radius as f32,
                    ripple.origin,
                    spread,
                    color,
                );
                ui.ctx().request_repaint();
            }
        }

        let center = rect.center();
        ui.painter()
            .galley(center - galley.size() / 2.0, galley, text_color);
    }

    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

// A tile of the library grid: a cover (drawn by `paint_cover`) with a title
// and a smaller line under it.
pub fn tile(
    ui: &mut Ui,
    width: f32,
    selected: bool,
    title: &str,
    subtitle: &str,
    paint_cover: impl FnOnce(&Ui, Rect),
) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, width + 40.0), Sense::click());
    let id = response.id;

    if ui.is_rect_visible(rect) {
        let cover = Rect::from_min_size(rect.min, Vec2::splat(width));
        paint_cover(ui, cover);

        let hover = ui
            .ctx()
            .animate_bool_with_time(id.with("hover"), response.hovered(), 0.15);
        if hover > 0.0 {
            ui.painter().rect_filled(
                cover,
                CornerRadius::same(8),
                Color32::from_white_alpha((30.0 * hover) as u8),
            );
        }
        let outline = ui
            .ctx()
            .animate_bool_with_time(id.with("selected"), selected, 0.2);
        if outline > 0.0 {
            let color = theme::accent(ui.ctx()).gamma_multiply(outline);
            ui.painter().rect_stroke(
                cover.shrink(1.0),
                CornerRadius::same(8),
                Stroke::new(2.5, color),
                StrokeKind::Inside,
            );
        }

        // One line each; too long text ends with "..."
        let line = |text: &str, font: egui::FontId, color: Color32| {
            let mut job = egui::text::LayoutJob::simple(text.to_string(), font, color, width);
            job.wrap.max_rows = 1;
            job.wrap.break_anywhere = true;
            ui.painter().layout_job(job)
        };
        let title_galley = line(title, TextStyle::Body.resolve(ui.style()), theme::TEXT);
        let sub_galley = line(
            subtitle,
            TextStyle::Small.resolve(ui.style()),
            theme::TEXT_MUTED,
        );
        let top = cover.bottom() + 6.0;
        let sub_top = top + title_galley.size().y + 1.0;
        ui.painter()
            .galley(Pos2::new(rect.left(), top), title_galley, theme::TEXT);
        ui.painter().galley(
            Pos2::new(rect.left(), sub_top),
            sub_galley,
            theme::TEXT_MUTED,
        );
    }

    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ray_stops_at_the_rectangle_edge() {
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(100.0, 40.0));
        let outline = outline(rect, 3.0);
        let origin = Pos2::new(50.0, 20.0);
        let right = distance_to_edge(origin, Vec2::new(1.0, 0.0), &outline);
        let up = distance_to_edge(origin, Vec2::new(0.0, -1.0), &outline);
        assert!((right - 50.0).abs() < 0.5, "{right}");
        assert!((up - 20.0).abs() < 0.5, "{up}");
    }

    #[test]
    fn tiles_and_waves_draw_without_panicking() {
        let ctx = egui::Context::default();
        for frame in 0..3 {
            let mut input = egui::RawInput::default();
            input.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 300.0)));
            input.time = Some(frame as f64 * 0.1);
            let mut output = ctx.run_ui(input, |ui| {
                toggle_icon_button(ui, Icon::Shuffle, 28.0, frame == 1);
                toggle_icon_button(ui, Icon::Repeat, 28.0, frame == 1);
                toggle_icon_button(ui, Icon::RepeatOne, 28.0, true);
                tile(
                    ui,
                    140.0,
                    frame == 1,
                    "A very long album name that does not fit in the tile",
                    "12 songs",
                    |ui, rect| {
                        crate::covers::paint(ui, rect, &crate::covers::Art::Folder);
                    },
                );
                let rect = Rect::from_min_size(Pos2::new(10.0, 200.0), Vec2::new(110.0, 36.0));
                paint_wave(
                    ui.painter(),
                    rect,
                    18.0,
                    Pos2::new(30.0, 210.0),
                    40.0,
                    Color32::WHITE,
                );
                let row_rect = Rect::from_min_size(Pos2::new(10.0, 240.0), Vec2::new(600.0, 28.0));
                paint_wave(
                    ui.painter(),
                    row_rect,
                    3.0,
                    Pos2::new(50.0, 254.0),
                    300.0,
                    Color32::WHITE,
                );
            });
            output.textures_delta.clear();
        }
    }

    #[test]
    fn segment_circle_intersections_finds_both_crossings_on_row_edge() {
        let hits = segment_circle_intersections(
            Pos2::new(0.0, 0.0),
            Pos2::new(600.0, 0.0),
            Pos2::new(200.0, 14.0),
            100.0,
        );
        assert!(hits[0].is_some());
        assert!(hits[1].is_some());
    }
}
