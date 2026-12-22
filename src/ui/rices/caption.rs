//! Taskotto's own window frame for the Windows 10, XP Luna and macOS looks.
//!
//! These looks draw their caption, window buttons and border themselves, as
//! their originals do, and ask the compositor for no decorations. Every other
//! look keeps the compositor's frame. The choice follows the active look, so a
//! live rice switch swaps the frame too.
use super::*;
use egui::{
    Align2, CornerRadius, CursorIcon, FontId, Frame, Id, LayerId, Order, Pos2, Rect, UiBuilder,
    ViewportCommand, pos2, vec2, viewport::ResizeDirection,
};

/// Window-frame state that must survive between frames.
#[derive(Default)]
pub(crate) struct FrameState {
    /// The look the compositor was last told about (own frame, theme).
    applied: Option<(bool, Theme)>,
    /// The compositor took the pointer for a move or resize and swallows
    /// the release; synthesize one on the next frame.
    pub(crate) release_primary: bool,
}

/// Whether `theme` draws its own caption and window buttons.
pub(crate) fn own_frame(theme: Theme) -> bool {
    matches!(
        theme,
        Theme::Windows10 | Theme::XpLuna | Theme::Macos | Theme::Phantom
    )
}

/// The window title the look's original would show.
pub(crate) fn window_title(theme: Theme) -> &'static str {
    match theme {
        Theme::Windows10 | Theme::XpLuna | Theme::Windows7 | Theme::Windows98 | Theme::Phantom => {
            t("Task Manager")
        }
        Theme::Macos => t("Activity Monitor"),
        _ => "Taskotto",
    }
}

/// Whether the corners of the look are rounded (the window is transparent there).
pub(crate) fn rounded(theme: Theme) -> bool {
    matches!(theme, Theme::XpLuna | Theme::Macos)
}

pub(crate) const MAC_RADIUS: u8 = 10;
const XP_RADIUS: f32 = 8.0;

pub(super) fn maximized(ctx: &egui::Context) -> bool {
    ctx.input(|input| input.viewport().maximized.unwrap_or(false))
}

/// Tell the compositor about a changed look: decorations and title.
pub(crate) fn sync(app: &mut TaskottoApp, ctx: &egui::Context) {
    let theme = app.settings.theme;
    let own = own_frame(theme);
    if app.frame.applied == Some((own, theme)) {
        return;
    }
    if app.frame.applied.map(|(was, _)| was) != Some(own) {
        ctx.send_viewport_cmd(ViewportCommand::Decorations(!own));
    }
    ctx.send_viewport_cmd(ViewportCommand::Title(window_title(theme).to_owned()));
    app.frame.applied = Some((own, theme));
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Button {
    Minimize,
    Maximize,
    Close,
}

pub(super) fn act(ctx: &egui::Context, button: Button) {
    ctx.send_viewport_cmd(match button {
        Button::Minimize => ViewportCommand::Minimized(true),
        Button::Maximize => ViewportCommand::Maximized(!maximized(ctx)),
        Button::Close => ViewportCommand::Close,
    });
}

/// Drag, double-click and window menu of a title area. Call it before the
/// buttons inside the area so they stay on top.
pub(crate) fn title_area(app: &mut TaskottoApp, ui: &mut egui::Ui, rect: Rect) {
    let response = ui.interact(
        rect,
        Id::new("taskotto-title-area"),
        Sense::click_and_drag(),
    );
    if response.drag_started_by(egui::PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
        app.frame.release_primary = true;
    }
    if response.double_clicked() {
        act(ui.ctx(), Button::Maximize);
    }
    response.context_menu(|ui| {
        let large = maximized(ui.ctx());
        for (label, button, enabled) in [
            (t("Restore"), Button::Maximize, large),
            (t("Minimize"), Button::Minimize, true),
            (t("Maximize"), Button::Maximize, !large),
            (t("Close"), Button::Close, true),
        ] {
            if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
                act(ui.ctx(), button);
                ui.close();
            }
        }
    });
}

/// The caption panel of the Windows 10 and XP looks; macOS puts its title
/// and buttons into the toolbar instead.
pub(super) fn caption(app: &mut TaskottoApp, ctx: &egui::Context) {
    let theme = app.settings.theme;
    if !matches!(theme, Theme::Windows10 | Theme::XpLuna) {
        return;
    }
    let xp = theme == Theme::XpLuna;
    let dark = ThemeStyle::from_settings(&app.settings).dark;
    let height = if xp { 30.0 } else { 32.0 };
    egui::TopBottomPanel::top("rice-caption")
        .exact_height(height)
        .frame(Frame::NONE)
        .show_separator_line(false)
        .show(ctx, |ui| {
            let rect = ui.max_rect();
            let painter = ui.painter().clone();
            if xp {
                paint_xp_caption(&painter, rect, maximized(ctx));
            } else {
                painter.rect_filled(
                    rect,
                    0.0,
                    if dark {
                        Color32::from_rgb(32, 32, 32)
                    } else {
                        Color32::WHITE
                    },
                );
            }
            title_area(app, ui, rect);
            let ink = if xp || dark {
                Color32::WHITE
            } else {
                Color32::BLACK
            };
            // A small monitor mark stands in for the program icon.
            let icon = Rect::from_center_size(
                rect.left_center() + vec2(if xp { 14.0 } else { 16.0 }, 0.0),
                vec2(16.0, 13.0),
            );
            monitor_mark(&painter, icon, xp);
            let title = window_title(theme);
            let font = FontId::proportional(if xp { 13.0 } else { 12.0 });
            let at = rect.left_center() + vec2(if xp { 28.0 } else { 32.0 }, 0.0);
            if xp {
                painter.text(
                    at + vec2(1.0, 1.0),
                    Align2::LEFT_CENTER,
                    title,
                    font.clone(),
                    Color32::from_rgb(10, 24, 131),
                );
            }
            painter.text(at, Align2::LEFT_CENTER, title, font, ink);
            let buttons = [Button::Close, Button::Maximize, Button::Minimize];
            let mut right = rect.right() - if xp { 5.0 } else { 0.0 };
            for button in buttons {
                let size = if xp {
                    vec2(21.0, 21.0)
                } else {
                    vec2(46.0, height)
                };
                let spot =
                    Rect::from_min_size(pos2(right - size.x, rect.center().y - size.y / 2.0), size);
                right = spot.left() - if xp { 2.0 } else { 0.0 };
                let response = ui.interact(
                    spot,
                    Id::new(("taskotto-caption-button", button as u8)),
                    Sense::click(),
                );
                if xp {
                    paint_xp_button(
                        &painter,
                        spot,
                        button,
                        response.hovered(),
                        response.is_pointer_button_down_on(),
                        maximized(ctx),
                    );
                } else {
                    paint_ten_button(
                        &painter,
                        spot,
                        button,
                        response.hovered(),
                        response.is_pointer_button_down_on(),
                        dark,
                        maximized(ctx),
                    );
                }
                if response.clicked() {
                    act(ctx, button);
                }
            }
        });
}

fn monitor_mark(painter: &egui::Painter, rect: Rect, xp: bool) {
    let screen = Rect::from_min_max(rect.min, pos2(rect.max.x, rect.max.y - 3.0));
    painter.rect_filled(screen, 1.0, Color32::from_rgb(40, 52, 68));
    painter.rect_stroke(
        screen,
        1.0,
        Stroke::new(
            1.0_f32,
            if xp {
                Color32::WHITE
            } else {
                Color32::from_rgb(90, 100, 112)
            },
        ),
        egui::StrokeKind::Inside,
    );
    let inner = screen.shrink(2.0);
    let points = [0.0, 0.55, 0.35, 0.8, 0.2, 0.6, 0.45]
        .iter()
        .enumerate()
        .map(|(i, v)| {
            pos2(
                inner.left() + inner.width() * i as f32 / 6.0,
                inner.bottom() - inner.height() * v,
            )
        })
        .collect::<Vec<Pos2>>();
    painter.add(egui::Shape::line(
        points,
        Stroke::new(1.2_f32, Color32::from_rgb(80, 220, 110)),
    ));
    painter.rect_filled(
        Rect::from_min_max(
            pos2(rect.center().x - 3.0, rect.max.y - 2.0),
            pos2(rect.center().x + 3.0, rect.max.y),
        ),
        0.0,
        if xp {
            Color32::WHITE
        } else {
            Color32::from_rgb(90, 100, 112)
        },
    );
}

/// The Luna caption: blue bands with a light top edge and rounded top corners.
fn paint_xp_caption(painter: &egui::Painter, rect: Rect, square: bool) {
    const STOPS: [(f32, [u8; 3]); 6] = [
        (0.0, [9, 151, 255]),
        (0.08, [0, 83, 238]),
        (0.4, [0, 84, 227]),
        (0.75, [0, 85, 235]),
        (0.92, [0, 72, 220]),
        (1.0, [0, 55, 190]),
    ];
    let rows = rect.height().round() as usize;
    for row in 0..rows {
        let t = (row as f32 + 0.5) / rect.height();
        let color = gradient_at(&STOPS, t);
        let inset = if square {
            0.0
        } else {
            corner_inset(XP_RADIUS, row as f32)
        };
        let y = rect.top() + row as f32;
        painter.rect_filled(
            Rect::from_min_max(
                pos2(rect.left() + inset, y),
                pos2(rect.right() - inset, y + 1.0),
            ),
            0.0,
            color,
        );
    }
}

/// How far row `y` of a rounded top corner of `radius` is cut in.
fn corner_inset(radius: f32, y: f32) -> f32 {
    if y >= radius {
        return 0.0;
    }
    let dy = radius - y - 0.5;
    (radius - (radius * radius - dy * dy).max(0.0).sqrt()).max(0.0)
}

fn gradient_at(stops: &[(f32, [u8; 3])], t: f32) -> Color32 {
    let rgb = |c: [u8; 3]| Color32::from_rgb(c[0], c[1], c[2]);
    for pair in stops.windows(2) {
        let ((from, a), (to, b)) = (pair[0], pair[1]);
        if t <= to {
            let f = ((t - from) / (to - from).max(f32::EPSILON)).clamp(0.0, 1.0);
            return rgb(a).lerp_to_gamma(rgb(b), f);
        }
    }
    rgb(stops[stops.len() - 1].1)
}

fn paint_xp_button(
    painter: &egui::Painter,
    rect: Rect,
    button: Button,
    hover: bool,
    down: bool,
    large: bool,
) {
    let (top, bottom) = match (button, hover || down) {
        (Button::Close, false) => ([232, 110, 76], [200, 60, 32]),
        (Button::Close, true) => ([246, 140, 104], [216, 74, 44]),
        (_, false) => ([92, 150, 250], [40, 100, 230]),
        (_, true) => ([126, 176, 255], [62, 122, 244]),
    };
    let rgb = |c: [u8; 3]| Color32::from_rgb(c[0], c[1], c[2]);
    let fill = if down {
        rgb(bottom)
    } else {
        rgb(top).lerp_to_gamma(rgb(bottom), 0.5)
    };
    painter.rect_filled(rect, 3.0, fill);
    painter.rect_filled(
        Rect::from_min_max(
            rect.min + vec2(2.0, 2.0),
            pos2(rect.max.x - 2.0, rect.center().y),
        ),
        2.0,
        rgb(top).gamma_multiply(0.6),
    );
    painter.rect_stroke(
        rect,
        3.0,
        Stroke::new(1.0_f32, Color32::WHITE),
        egui::StrokeKind::Inside,
    );
    let ink = Stroke::new(2.0_f32, Color32::WHITE);
    let c = rect.center();
    match button {
        Button::Minimize => {
            painter.rect_filled(
                Rect::from_min_max(pos2(c.x - 4.0, c.y + 3.0), pos2(c.x + 2.0, c.y + 5.0)),
                0.0,
                Color32::WHITE,
            );
        }
        Button::Maximize if large => {
            painter.rect_stroke(
                Rect::from_min_max(pos2(c.x - 2.0, c.y - 5.0), pos2(c.x + 5.0, c.y + 2.0)),
                0.0,
                Stroke::new(1.0_f32, Color32::WHITE),
                egui::StrokeKind::Inside,
            );
            painter.rect_stroke(
                Rect::from_min_max(pos2(c.x - 5.0, c.y - 2.0), pos2(c.x + 2.0, c.y + 5.0)),
                0.0,
                Stroke::new(1.0_f32, Color32::WHITE),
                egui::StrokeKind::Inside,
            );
        }
        Button::Maximize => {
            let square = Rect::from_center_size(c, vec2(10.0, 10.0));
            painter.rect_stroke(
                square,
                0.0,
                Stroke::new(1.0_f32, Color32::WHITE),
                egui::StrokeKind::Inside,
            );
            painter.rect_filled(
                Rect::from_min_max(square.min, pos2(square.max.x, square.min.y + 3.0)),
                0.0,
                Color32::WHITE,
            );
        }
        Button::Close => {
            painter.line_segment([c + vec2(-4.0, -4.0), c + vec2(4.0, 4.0)], ink);
            painter.line_segment([c + vec2(4.0, -4.0), c + vec2(-4.0, 4.0)], ink);
        }
    }
}

fn paint_ten_button(
    painter: &egui::Painter,
    rect: Rect,
    button: Button,
    hover: bool,
    down: bool,
    dark: bool,
    large: bool,
) {
    let close = button == Button::Close;
    if hover || down {
        let fill = match (close, down, dark) {
            (true, false, _) => Color32::from_rgb(232, 17, 35),
            (true, true, _) => Color32::from_rgb(241, 112, 122),
            (false, false, false) => Color32::from_rgb(229, 229, 229),
            (false, true, false) => Color32::from_rgb(204, 204, 204),
            (false, false, true) => Color32::from_rgb(55, 55, 55),
            (false, true, true) => Color32::from_rgb(75, 75, 75),
        };
        painter.rect_filled(rect, 0.0, fill);
    }
    let ink = if (close && hover) || dark {
        Color32::WHITE
    } else {
        Color32::BLACK
    };
    let line = Stroke::new(1.0_f32, ink);
    let c = rect.center();
    match button {
        Button::Minimize => {
            painter.line_segment(
                [pos2(c.x - 5.0, c.y + 0.5), pos2(c.x + 5.0, c.y + 0.5)],
                line,
            );
        }
        Button::Maximize if large => {
            painter.rect_stroke(
                Rect::from_min_max(pos2(c.x - 5.0, c.y - 3.0), pos2(c.x + 3.0, c.y + 5.0)),
                0.0,
                line,
                egui::StrokeKind::Inside,
            );
            painter.line_segment(
                [pos2(c.x - 3.0, c.y - 5.0), pos2(c.x + 5.0, c.y - 5.0)],
                line,
            );
            painter.line_segment(
                [pos2(c.x + 5.0, c.y - 5.0), pos2(c.x + 5.0, c.y + 3.0)],
                line,
            );
        }
        Button::Maximize => {
            painter.rect_stroke(
                Rect::from_center_size(c, vec2(10.0, 10.0)),
                0.0,
                line,
                egui::StrokeKind::Inside,
            );
        }
        Button::Close => {
            painter.line_segment([c + vec2(-5.0, -5.0), c + vec2(5.0, 5.0)], line);
            painter.line_segment([c + vec2(5.0, -5.0), c + vec2(-5.0, 5.0)], line);
        }
    }
}

/// The three macOS window buttons, right-aligned and ending at `right`
/// (close outermost, as RiceBowl places them); returns their left edge.
pub(crate) fn mac_buttons(ui: &mut egui::Ui, right: f32, center_y: f32) -> f32 {
    let ctx = ui.ctx().clone();
    let group = Rect::from_min_max(
        pos2(right - 3.0 * 20.0, center_y - 8.0),
        pos2(right, center_y + 8.0),
    );
    let group_hover = ui.rect_contains_pointer(group);
    let mut x = right;
    for (button, fill) in [
        (Button::Close, Color32::from_rgb(255, 95, 87)),
        (Button::Minimize, Color32::from_rgb(254, 188, 46)),
        (Button::Maximize, Color32::from_rgb(40, 200, 64)),
    ] {
        let spot = Rect::from_center_size(pos2(x - 7.0, center_y), vec2(12.0, 12.0));
        x -= 20.0;
        let response = ui.interact(
            spot.expand(3.0),
            Id::new(("taskotto-mac-button", button as u8)),
            Sense::click(),
        );
        let painter = ui.painter();
        let fill = if response.is_pointer_button_down_on() {
            fill.gamma_multiply(0.8)
        } else {
            fill
        };
        painter.circle_filled(spot.center(), 6.0, fill);
        painter.circle_stroke(
            spot.center(),
            6.0,
            Stroke::new(0.5_f32, Color32::from_black_alpha(40)),
        );
        if group_hover {
            let ink = Stroke::new(1.2_f32, Color32::from_black_alpha(150));
            let c = spot.center();
            match button {
                Button::Close => {
                    painter.line_segment([c + vec2(-2.5, -2.5), c + vec2(2.5, 2.5)], ink);
                    painter.line_segment([c + vec2(2.5, -2.5), c + vec2(-2.5, 2.5)], ink);
                }
                Button::Minimize => {
                    painter.line_segment([c + vec2(-3.0, 0.0), c + vec2(3.0, 0.0)], ink);
                }
                Button::Maximize => {
                    painter.add(egui::Shape::convex_polygon(
                        vec![
                            c + vec2(-3.0, -3.0),
                            c + vec2(1.0, -3.0),
                            c + vec2(-3.0, 1.0),
                        ],
                        Color32::from_black_alpha(150),
                        Stroke::NONE,
                    ));
                    painter.add(egui::Shape::convex_polygon(
                        vec![c + vec2(3.0, 3.0), c + vec2(-1.0, 3.0), c + vec2(3.0, -1.0)],
                        Color32::from_black_alpha(150),
                        Stroke::NONE,
                    ));
                }
            }
        }
        if response.clicked() {
            act(&ctx, button);
        }
    }
    x + 6.0
}

/// Window border and resize edges, drawn above every panel.
pub(super) fn frame_edges(app: &mut TaskottoApp, ctx: &egui::Context) {
    let theme = app.settings.theme;
    if !own_frame(theme) {
        return;
    }
    let full = ctx.content_rect();
    let layer = LayerId::new(Order::Foreground, Id::new("taskotto-frame"));
    let ui = egui::Ui::new(
        ctx.clone(),
        Id::new("taskotto-frame"),
        UiBuilder::new().layer_id(layer).max_rect(full),
    );
    let large = maximized(ctx);
    let painter = ui.painter().clone();
    match theme {
        Theme::XpLuna if !large => {
            // Luna's blue side and bottom frame below the caption.
            let blue = Color32::from_rgb(0, 72, 222);
            let edge = 3.0;
            for rect in [
                Rect::from_min_max(
                    pos2(full.left(), full.top() + 30.0),
                    pos2(full.left() + edge, full.bottom()),
                ),
                Rect::from_min_max(
                    pos2(full.right() - edge, full.top() + 30.0),
                    full.right_bottom(),
                ),
                Rect::from_min_max(pos2(full.left(), full.bottom() - edge), full.right_bottom()),
            ] {
                painter.rect_filled(rect, 0.0, blue);
            }
        }
        Theme::Windows10 if !large => {
            let accent = ThemeStyle::from_settings(&app.settings).accent;
            painter.rect_stroke(
                full,
                0.0,
                Stroke::new(1.0_f32, accent),
                egui::StrokeKind::Inside,
            );
        }
        Theme::Phantom if !large => {
            // Thick black window frame with a thin white line just inside it.
            painter.rect_stroke(
                full,
                0.0,
                Stroke::new(6.0_f32, Color32::from_rgb(10, 10, 12)),
                egui::StrokeKind::Inside,
            );
            painter.rect_stroke(
                full.shrink(3.5),
                0.0,
                Stroke::new(1.5_f32, Color32::WHITE),
                egui::StrokeKind::Inside,
            );
        }
        Theme::Macos if !large => {
            painter.rect_stroke(
                full,
                CornerRadius::same(MAC_RADIUS),
                Stroke::new(1.0_f32, Color32::from_black_alpha(46)),
                egui::StrokeKind::Inside,
            );
        }
        _ => {}
    }
    if large {
        return;
    }
    let (edge, corner) = (4.0, 12.0);
    let strip = |x0: f32, y0: f32, x1: f32, y1: f32| Rect::from_min_max(pos2(x0, y0), pos2(x1, y1));
    let (l, t, r, b) = (full.left(), full.top(), full.right(), full.bottom());
    for (index, (rect, cursor, direction)) in [
        (
            strip(l, t, r, t + edge),
            CursorIcon::ResizeNorth,
            ResizeDirection::North,
        ),
        (
            strip(l, b - edge, r, b),
            CursorIcon::ResizeSouth,
            ResizeDirection::South,
        ),
        (
            strip(l, t, l + edge, b),
            CursorIcon::ResizeWest,
            ResizeDirection::West,
        ),
        (
            strip(r - edge, t, r, b),
            CursorIcon::ResizeEast,
            ResizeDirection::East,
        ),
        (
            strip(l, t, l + corner, t + corner),
            CursorIcon::ResizeNorthWest,
            ResizeDirection::NorthWest,
        ),
        (
            strip(r - corner, t, r, t + corner),
            CursorIcon::ResizeNorthEast,
            ResizeDirection::NorthEast,
        ),
        (
            strip(l, b - corner, l + corner, b),
            CursorIcon::ResizeSouthWest,
            ResizeDirection::SouthWest,
        ),
        (
            strip(r - corner, b - corner, r, b),
            CursorIcon::ResizeSouthEast,
            ResizeDirection::SouthEast,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let response = ui.interact(rect, Id::new(("taskotto-edge", index)), Sense::drag());
        if response.hovered() {
            ctx.set_cursor_icon(cursor);
        }
        if response.drag_started_by(egui::PointerButton::Primary) {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(direction));
            app.frame.release_primary = true;
        }
    }
}

/// Rounded top corners for the topmost panel of a rounded look.
pub(crate) fn top_corners(theme: Theme, ctx: &egui::Context) -> CornerRadius {
    if theme == Theme::Macos && !maximized(ctx) {
        CornerRadius {
            nw: MAC_RADIUS,
            ne: MAC_RADIUS,
            sw: 0,
            se: 0,
        }
    } else {
        CornerRadius::ZERO
    }
}

/// Rounded bottom corners for the lowest panel of a rounded look.
pub(crate) fn bottom_corners(theme: Theme, ctx: &egui::Context) -> CornerRadius {
    if theme == Theme::Macos && !maximized(ctx) {
        CornerRadius {
            nw: 0,
            ne: 0,
            sw: MAC_RADIUS,
            se: MAC_RADIUS,
        }
    } else {
        CornerRadius::ZERO
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_three_originals_draw_their_own_frame() {
        assert!(own_frame(Theme::Windows10));
        assert!(own_frame(Theme::XpLuna));
        assert!(own_frame(Theme::Macos));
        for theme in [
            Theme::System,
            Theme::Windows98,
            Theme::Windows7,
            Theme::FrutigerAero,
            Theme::Chromeos,
        ] {
            assert!(!own_frame(theme), "{theme:?}");
        }
        assert_eq!(window_title(Theme::Macos), "Activity Monitor");
        assert_eq!(window_title(Theme::Windows10), "Task Manager");
    }

    #[test]
    fn rounded_corner_inset_is_full_at_the_top_and_zero_below() {
        assert!(corner_inset(XP_RADIUS, 0.0) > 4.0);
        assert!(corner_inset(XP_RADIUS, 4.0) < corner_inset(XP_RADIUS, 1.0));
        assert_eq!(corner_inset(XP_RADIUS, XP_RADIUS), 0.0);
    }

    #[test]
    fn luna_gradient_starts_light_and_ends_dark() {
        let top = gradient_at(&[(0.0, [9, 151, 255]), (1.0, [0, 55, 190])], 0.0);
        let bottom = gradient_at(&[(0.0, [9, 151, 255]), (1.0, [0, 55, 190])], 1.0);
        assert!(top.g() > bottom.g());
    }
}
