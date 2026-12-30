//! Native noir-comic layout of the Phantom look.
//!
//! Everything is drawn with painter primitives (polygons, lines, text); there
//! are no image assets. The content canvas is bright white, the chrome (header,
//! menu strip, table) is black and the performance cards are obsidian with a
//! hard black offset shadow. The dark colour scheme keeps exactly the same
//! look. Only real Taskotto tabs, menus, columns, actions and data are shown.
use super::*;
use egui::{
    Align, Align2, FontFamily, FontId, Frame, Layout, Margin, Mesh, Pos2, Rect, Shape, UiBuilder,
    pos2, vec2,
};
use std::sync::Arc;

pub(super) const BLACK: Color32 = Color32::from_rgb(10, 10, 12);
const OBSIDIAN: Color32 = Color32::from_rgb(20, 20, 24);
const WHITE: Color32 = Color32::WHITE;
const RED: Color32 = Color32::from_rgb(217, 4, 22);
const RED_HOVER: Color32 = Color32::from_rgb(255, 31, 51);
const MUTED_ON_BLACK: Color32 = Color32::from_rgb(184, 184, 192);
const MUTED_ON_WHITE: Color32 = Color32::from_rgb(74, 74, 82);
const SKEW: f32 = 8.0;

pub(super) fn active(app: &TaskottoApp) -> bool {
    app.settings.theme == Theme::Phantom
}

// ---------------------------------------------------------------------------
// Pure geometry and text helpers
// ---------------------------------------------------------------------------

/// Parallelogram leaning to the right: the top edge is shifted by `skew`.
pub(super) fn slant_quad(rect: Rect, skew: f32) -> Vec<Pos2> {
    vec![
        pos2(rect.left() + skew, rect.top()),
        pos2(rect.right(), rect.top()),
        pos2(rect.right() - skew, rect.bottom()),
        pos2(rect.left(), rect.bottom()),
    ]
}

/// The ten vertices of a five-point star, starting at the upper tip.
pub(super) fn star_points(center: Pos2, outer: f32) -> Vec<Pos2> {
    (0..10)
        .map(|i| {
            let angle = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
            let radius = if i % 2 == 0 { outer } else { outer * 0.42 };
            center + vec2(angle.cos(), angle.sin()) * radius
        })
        .collect()
}

/// A star is not convex: fill it as ten triangles fanned from the centre.
fn paint_star(painter: &egui::Painter, center: Pos2, outer: f32, fill: Color32, outline: Stroke) {
    let points = star_points(center, outer);
    let mut mesh = Mesh::default();
    mesh.colored_vertex(center, fill);
    for point in &points {
        mesh.colored_vertex(*point, fill);
    }
    for i in 0..10u32 {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % 10);
    }
    painter.add(Shape::mesh(mesh));
    painter.add(Shape::closed_line(points, outline));
}

pub(super) fn tab_label(name: &str) -> String {
    format!("[ {} ]", name.to_uppercase())
}

pub(super) fn page_name(page: Page) -> &'static str {
    match page {
        Page::Applications => "Applications",
        Page::Processes => "Processes",
        Page::Performance => "Performance",
        Page::AppHistory => "App history",
        Page::Startup => "Startup",
        Page::Networking => "Network",
        Page::Users => "Users",
        Page::Details => "Details",
        Page::Services => "Services",
        Page::MacEnergy => "Energy",
        Page::MacDisk => "Disk",
        Page::Preferences => "Preferences",
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Col {
    Pid,
    Name,
    Status,
    Cpu,
    Memory,
    Io,
    User,
}

impl Col {
    fn title(self) -> &'static str {
        match self {
            Col::Pid => "PID",
            Col::Name => t("PROCESS NAME"),
            Col::Status => t("STATUS"),
            Col::Cpu => "CPU",
            Col::Memory => t("MEMORY"),
            Col::Io => t("I/O RATE"),
            Col::User => t("USER"),
        }
    }

    fn right_aligned(self) -> bool {
        matches!(self, Col::Cpu | Col::Memory | Col::Io)
    }

    fn sort(self) -> Option<SortBy> {
        match self {
            Col::Pid => Some(SortBy::Pid),
            Col::Name => Some(SortBy::Name),
            Col::Cpu => Some(SortBy::Cpu),
            Col::Memory => Some(SortBy::Memory),
            Col::Io => Some(SortBy::Io),
            Col::Status | Col::User => None,
        }
    }
}

/// Column x offsets and widths for a table of `width` pixels. The name column
/// takes whatever the fixed columns leave and never gets narrower than 140.
fn columns(width: f32, show_io: bool, show_user: bool) -> Vec<(Col, f32, f32)> {
    let mut fixed = vec![
        (Col::Pid, 64.0),
        (Col::Name, 0.0),
        (Col::Status, 112.0),
        (Col::Cpu, 76.0),
        (Col::Memory, 100.0),
    ];
    if show_io {
        fixed.push((Col::Io, 108.0));
    }
    if show_user {
        fixed.push((Col::User, 112.0));
    }
    let used: f32 = fixed.iter().map(|(_, w)| w).sum();
    let name = (width - used).max(140.0);
    let mut x = 0.0;
    fixed
        .into_iter()
        .map(|(col, w)| {
            let w = if col == Col::Name { name } else { w };
            let entry = (col, x, w);
            x += w;
            entry
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Fonts
// ---------------------------------------------------------------------------

fn bold_family() -> FontFamily {
    FontFamily::Name("phantom-bold".into())
}

fn has_bold(ctx: &egui::Context) -> bool {
    ctx.fonts(|fonts| fonts.definitions().families.contains_key(&bold_family()))
}

/// Bold face when one could be loaded, the regular UI font otherwise.
fn bold(ctx: &egui::Context, size: f32) -> FontId {
    FontId::new(
        size,
        if has_bold(ctx) {
            bold_family()
        } else {
            FontFamily::Proportional
        },
    )
}

fn bold_font_bytes() -> Option<Vec<u8>> {
    const CANDIDATES: [&str; 10] = [
        "/usr/share/fonts/truetype/ricebowl-phantom/Anton-Regular.ttf",
        "/usr/lib/ricebowl-wayland/assets/fonts/phantom/Anton-Regular.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        "/usr/share/fonts/truetype/noto/NotoSans-Bold.ttf",
        "/usr/share/fonts/noto/NotoSans-Bold.ttf",
        "/usr/share/fonts/opentype/noto/NotoSans-Bold.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
        "/usr/share/fonts/opentype/inter/Inter-Bold.otf",
        "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf",
        "/usr/share/fonts/dejavu/DejaVuSans-Bold.ttf",
    ];
    CANDIDATES.iter().find_map(|path| std::fs::read(path).ok())
}

/// Registers the bold face once while this look is active.
pub(super) fn sync_fonts(app: &TaskottoApp, ctx: &egui::Context) {
    if !active(app) || has_bold(ctx) {
        return;
    }
    let tried = egui::Id::new("phantom-bold-tried");
    if ctx.data(|d| d.get_temp::<bool>(tried)).unwrap_or(false) {
        return;
    }
    ctx.data_mut(|d| d.insert_temp(tried, true));
    let Some(data) = bold_font_bytes() else {
        return;
    };
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "phantom-bold".to_owned(),
        Arc::new(egui::FontData::from_owned(data)),
    );
    // egui's built-in light face is too thin for white text on black.
    let body = [
        "/usr/share/fonts/opentype/inter/Inter-Medium.otf",
        "/usr/share/fonts/truetype/inter/Inter-Medium.ttf",
        "/usr/share/fonts/truetype/noto/NotoSans-Medium.ttf",
        "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    ];
    if let Some(data) = body.iter().find_map(|path| std::fs::read(path).ok()) {
        let key = "phantom-body".to_owned();
        let face = Arc::new(egui::FontData::from_owned(data));
        fonts.font_data.insert(key.clone(), face);
        if let Some(family) = fonts.families.get_mut(&FontFamily::Proportional) {
            family.insert(0, key);
        }
    }
    let mut chain = vec!["phantom-bold".to_owned()];
    if let Some(base) = fonts.families.get(&FontFamily::Proportional) {
        chain.extend(base.iter().cloned());
    }
    fonts.families.insert(bold_family(), chain);
    ctx.set_fonts(fonts);
}

/// One-line text that ends in an ellipsis instead of overflowing.
fn fitted(painter: &egui::Painter, text: &str, font: FontId, max_width: f32) -> Arc<egui::Galley> {
    let mut job =
        egui::text::LayoutJob::simple_singleline(text.to_owned(), font, Color32::PLACEHOLDER);
    job.wrap = egui::text::TextWrapping {
        max_width: max_width.max(8.0),
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    painter.layout_job(job)
}

fn paint_text(
    painter: &egui::Painter,
    text: &str,
    font: FontId,
    color: Color32,
    anchor: Align2,
    pos: Pos2,
    max_width: f32,
) {
    let galley = fitted(painter, text, font, max_width);
    let rect = anchor.anchor_size(pos, galley.size());
    painter.galley(rect.min, galley, color);
}

// ---------------------------------------------------------------------------
// Buttons
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum Tone {
    Primary,
    Secondary,
}

#[derive(Clone, Copy)]
struct Look {
    width: Option<f32>,
    height: f32,
    font: f32,
    spark: bool,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            width: None,
            height: 32.0,
            font: 13.0,
            spark: false,
        }
    }
}

/// Slanted comic button. `on_white` adds the hard offset shadow that lifts it
/// off the white canvas.
fn comic_button_ex(
    ui: &mut egui::Ui,
    label: &str,
    tone: Tone,
    enabled: bool,
    on_white: bool,
    look: Look,
) -> egui::Response {
    let font = bold(ui.ctx(), look.font);
    let text = label.to_uppercase();
    let natural = ui
        .painter()
        .layout_no_wrap(text.clone(), font.clone(), Color32::PLACEHOLDER);
    let spark = if look.spark { 16.0 } else { 0.0 };
    let width = look
        .width
        .unwrap_or(natural.size().x + 30.0 + SKEW + spark)
        .min(ui.available_width().max(70.0));
    let (rect, response) = ui.allocate_exact_size(
        vec2(width, look.height),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, text.clone()));
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let hovered = enabled && response.hovered();
    let (fill, ink) = if !enabled {
        (MUTED_ON_WHITE, MUTED_ON_BLACK)
    } else {
        let fill = match (tone, hovered || response.is_pointer_button_down_on()) {
            (Tone::Primary, false) => RED,
            (Tone::Primary, true) => RED_HOVER,
            (Tone::Secondary, false) => BLACK,
            (Tone::Secondary, true) => RED,
        };
        (fill, WHITE)
    };
    let body = Rect::from_min_size(rect.min, rect.size() - vec2(3.0 + spark, 3.0));
    let painter = ui.painter();
    if on_white {
        painter.add(Shape::convex_polygon(
            slant_quad(body.translate(vec2(3.0, 3.0)), SKEW),
            BLACK,
            Stroke::NONE,
        ));
    }
    painter.add(Shape::convex_polygon(
        slant_quad(body, SKEW),
        fill,
        Stroke::new(2.0_f32, WHITE),
    ));
    if look.spark && enabled {
        paint_spark(
            painter,
            pos2(body.right() - 2.0, body.center().y),
            body.height(),
        );
    }
    if response.has_focus() {
        painter.add(Shape::closed_line(
            slant_quad(body.expand(3.0), SKEW),
            Stroke::new(2.0_f32, RED_HOVER),
        ));
    }
    paint_text(
        painter,
        &text,
        font,
        ink,
        Align2::CENTER_CENTER,
        body.center(),
        body.width() - SKEW - 10.0,
    );
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

/// A small white lightning bolt with a black underlay.
fn paint_spark(painter: &egui::Painter, tip: Pos2, height: f32) {
    let h = height * 0.5;
    let points = vec![
        tip + vec2(-8.0, -h + 4.0),
        tip + vec2(6.0, -4.0),
        tip + vec2(-3.0, 2.0),
        tip + vec2(14.0, h - 2.0),
    ];
    painter.add(Shape::line(points.clone(), Stroke::new(7.0_f32, BLACK)));
    painter.add(Shape::line(points, Stroke::new(3.0_f32, WHITE)));
}

// ---------------------------------------------------------------------------
// Pure layout helpers
// ---------------------------------------------------------------------------

/// Characters of the title to box in red: the first letter of the second word
/// of each half (a single-word half boxes its first letter).
pub(super) fn title_runs(title: &str) -> Vec<(String, bool)> {
    let halves: Vec<&str> = title.split("//").collect();
    let mut runs: Vec<(String, bool)> = Vec::new();
    let mut push = |text: String, boxed: bool| {
        if text.is_empty() {
            return;
        }
        match runs.last_mut() {
            Some(last) if last.1 == boxed && !boxed => last.0.push_str(&text),
            _ => runs.push((text, boxed)),
        }
    };
    for (index, half) in halves.iter().enumerate() {
        if index > 0 {
            push("//".to_owned(), false);
        }
        let words = half.split_whitespace().count();
        let target = if words >= 2 { 1 } else { 0 };
        let mut word = 0usize;
        let mut in_word = false;
        for ch in half.chars() {
            if ch.is_whitespace() {
                in_word = false;
                push(ch.to_string(), false);
            } else if !in_word {
                in_word = true;
                let boxed = word == target;
                word += 1;
                push(ch.to_string(), boxed);
            } else {
                push(ch.to_string(), false);
            }
        }
    }
    runs
}

/// Whether to use the short tab labels and the scale applied to the font so
/// all tabs fit `avail` pixels. `extra` is the padding around every label.
fn tab_plan(long: &[f32], short: &[f32], extra: f32, avail: f32) -> (bool, f32) {
    let fit = |widths: &[f32]| {
        let total: f32 = widths.iter().sum();
        ((avail - extra * widths.len() as f32) / total.max(1.0)).min(1.0)
    };
    let long_scale = fit(long);
    if long_scale >= 0.8 {
        (false, long_scale)
    } else {
        (true, fit(short).max(0.7))
    }
}

/// Colour word for a CPU load, from the real percentage.
fn load_word(percent: f32) -> (&'static str, Color32) {
    if percent < 70.0 {
        ("NORMAL", Color32::from_rgb(61, 220, 132))
    } else if percent < 90.0 {
        ("HIGH", Color32::from_rgb(255, 212, 0))
    } else {
        ("CRITICAL", RED_HOVER)
    }
}

/// (used, total) bytes of a filesystem as `df` reports them.
fn storage_from(blocks: u64, bfree: u64, bavail: u64, frsize: u64) -> Option<(u64, u64)> {
    if blocks == 0 || frsize == 0 {
        return None;
    }
    let total = blocks.saturating_mul(frsize);
    let used = blocks.saturating_sub(bfree).saturating_mul(frsize);
    let usable = used.saturating_add(bavail.saturating_mul(frsize));
    Some((used.min(total), usable.max(used).min(total)))
}

fn read_storage() -> Option<(u64, u64)> {
    let path = std::ffi::CString::new("/").ok()?;
    // SAFETY: `stat` is plain old data and `path` is a valid C string.
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: both pointers are valid for the duration of the call.
    if unsafe { libc::statvfs(path.as_ptr(), &mut stat) } != 0 {
        return None;
    }
    storage_from(
        stat.f_blocks as u64,
        stat.f_bfree as u64,
        stat.f_bavail as u64,
        stat.f_frsize as u64,
    )
}

/// Root filesystem usage, re-read only when a new snapshot has arrived.
fn storage(ctx: &egui::Context, snapshot: &Arc<Snapshot>) -> Option<(u64, u64)> {
    let id = egui::Id::new("phantom-storage");
    let key = Arc::as_ptr(snapshot) as usize;
    if let Some((seen, value)) = ctx.data(|d| d.get_temp::<(usize, Option<(u64, u64)>)>(id))
        && seen == key
    {
        return value;
    }
    let value = read_storage();
    ctx.data_mut(|d| d.insert_temp(id, (key, value)));
    value
}

// ---------------------------------------------------------------------------
// Header, menu strip and tabs
// ---------------------------------------------------------------------------

pub(super) fn topbar(app: &mut TaskottoApp, ctx: &egui::Context) {
    egui::TopBottomPanel::top("phantom-header")
        .exact_height(58.0)
        .frame(Frame::NONE.fill(WHITE))
        .show(ctx, |ui| {
            let full = ui.max_rect();
            caption::title_area(app, ui, full);
            let painter = ui.painter().clone();
            let title = format!("TASK MANAGER // {}", page_name(app.page).to_uppercase());
            let runs = title_runs(&title);
            let measure = |size: f32| -> f32 {
                let font = bold(ctx, size);
                runs.iter()
                    .map(|(text, boxed)| {
                        painter
                            .layout_no_wrap(text.clone(), font.clone(), Color32::PLACEHOLDER)
                            .size()
                            .x
                            + if *boxed { 8.0 } else { 0.0 }
                    })
                    .sum()
            };
            let max_text = (full.width() - 70.0 - 270.0).max(120.0);
            let mut size = 26.0;
            while size > 15.0 && measure(size) > max_text {
                size -= 1.0;
            }
            let text_w = measure(size);
            let tab_w = (70.0 + text_w + 36.0).min(full.width() - 230.0);
            let (l, t) = (full.left(), full.top());
            let tab = vec![
                pos2(l, t),
                pos2(l + tab_w, t),
                pos2(l + tab_w - 26.0, t + 54.0),
                pos2(l, t + 54.0),
            ];
            painter.add(Shape::convex_polygon(tab, BLACK, Stroke::NONE));
            painter.add(Shape::line(
                vec![
                    pos2(l + 8.0, t + 49.0),
                    pos2(l + tab_w - 31.0, t + 49.0),
                    pos2(l + tab_w - 14.0, t + 8.0),
                ],
                Stroke::new(1.5_f32, WHITE),
            ));
            // Original emblem: a white star in a red slanted badge.
            let badge = Rect::from_min_size(pos2(l + 14.0, t + 8.0), vec2(42.0, 38.0));
            painter.add(Shape::convex_polygon(
                slant_quad(badge, 7.0),
                RED,
                Stroke::new(2.0_f32, WHITE),
            ));
            paint_star(
                &painter,
                badge.center() + vec2(3.0, 1.0),
                14.0,
                WHITE,
                Stroke::new(1.5_f32, BLACK),
            );
            let font = bold(ctx, size);
            let mut x = l + 68.0;
            let cy = t + 27.0;
            for (text, boxed) in &runs {
                let galley =
                    painter.layout_no_wrap(text.clone(), font.clone(), Color32::PLACEHOLDER);
                if *boxed {
                    let half = galley.size() / 2.0;
                    let c = pos2(x + half.x + 4.0, cy);
                    let (w, h) = (half.x + 4.0, half.y - 4.0);
                    let cut_out = [
                        (-w, -h),
                        (w - 1.0, -h - 3.0),
                        (w + 1.0, h),
                        (1.0 - w, h + 3.0),
                    ];
                    painter.add(Shape::convex_polygon(
                        cut_out.map(|(dx, dy)| c + vec2(dx, dy)).to_vec(),
                        RED,
                        Stroke::new(1.5_f32, WHITE),
                    ));
                    painter.galley(c - half, galley.clone(), WHITE);
                    x += galley.size().x + 8.0;
                } else {
                    painter.galley(pos2(x, cy - galley.size().y / 2.0), galley.clone(), WHITE);
                    x += galley.size().x;
                }
            }
            window_controls(ui, full);
        });
    egui::TopBottomPanel::top("phantom-menu")
        .frame(Frame::NONE.fill(WHITE).inner_margin(Margin {
            left: 20,
            right: 18,
            top: 0,
            bottom: 4,
        }))
        .show(ctx, |ui| {
            ui.visuals_mut().override_text_color = Some(BLACK);
            ui.style_mut().override_font_id = Some(bold(ctx, 15.0));
            let widgets = &mut ui.visuals_mut().widgets;
            widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
            widgets.inactive.bg_fill = Color32::TRANSPARENT;
            widgets.inactive.bg_stroke = Stroke::NONE;
            widgets.hovered.weak_bg_fill = RED_HOVER;
            widgets.open.weak_bg_fill = RED_HOVER;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                chrome::menus(app, ui, ctx, true);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let look = Look {
                        height: 26.0,
                        font: 12.0,
                        ..Look::default()
                    };
                    if comic_button_ex(ui, t("Refresh"), Tone::Secondary, true, false, look)
                        .on_hover_text(t("Refresh now (F5)"))
                        .clicked()
                    {
                        let _ = app.worker.commands.send(Command::Refresh);
                    }
                });
            });
        });
}

/// Minimise, maximise and close on a slanted black plate at the top right.
fn window_controls(ui: &mut egui::Ui, full: Rect) {
    let (r, top) = (full.right(), full.top());
    let plate = vec![
        pos2(r - 190.0, top),
        pos2(r, top),
        pos2(r, top + 42.0),
        pos2(r - 208.0, top + 42.0),
    ];
    ui.painter()
        .add(Shape::convex_polygon(plate, BLACK, Stroke::NONE));
    let ctx = ui.ctx().clone();
    let large = caption::maximized(&ctx);
    for (index, (button, x)) in [
        (caption::Button::Minimize, r - 150.0),
        (caption::Button::Maximize, r - 106.0),
        (caption::Button::Close, r - 60.0),
    ]
    .into_iter()
    .enumerate()
    {
        let rect = Rect::from_min_size(pos2(x, top + 6.0), vec2(44.0, 30.0));
        let response = ui.interact(
            rect,
            egui::Id::new(("phantom-window", index)),
            Sense::click(),
        );
        let name = match button {
            caption::Button::Minimize => t("Minimize"),
            caption::Button::Maximize if large => t("Restore"),
            caption::Button::Maximize => t("Maximize"),
            caption::Button::Close => t("Close"),
        };
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name));
        let painter = ui.painter();
        if response.hovered() {
            painter.rect_filled(
                rect,
                0.0,
                if button == caption::Button::Close {
                    RED
                } else {
                    Color32::from_white_alpha(50)
                },
            );
        }
        if response.has_focus() {
            painter.rect_stroke(
                rect,
                0.0,
                Stroke::new(2.0_f32, RED_HOVER),
                egui::StrokeKind::Inside,
            );
        }
        let c = rect.center();
        match button {
            caption::Button::Minimize => {
                painter.rect_filled(
                    Rect::from_center_size(c + vec2(0.0, 7.0), vec2(18.0, 4.0)),
                    0.0,
                    WHITE,
                );
            }
            caption::Button::Maximize => {
                painter.rect_stroke(
                    Rect::from_center_size(c, vec2(18.0, 15.0)),
                    0.0,
                    Stroke::new(3.0_f32, WHITE),
                    egui::StrokeKind::Inside,
                );
            }
            caption::Button::Close => {
                let a = [c + vec2(-8.0, -8.0), c + vec2(8.0, 8.0)];
                let b = [c + vec2(8.0, -8.0), c + vec2(-8.0, 8.0)];
                for line in [a, b] {
                    painter.line_segment(line, Stroke::new(9.0_f32, WHITE));
                }
                for line in [a, b] {
                    painter.line_segment(line, Stroke::new(4.5_f32, RED));
                }
            }
        }
        if response.clicked() {
            caption::act(&ctx, button);
        }
    }
}

const TABS: [(Page, &str, &str); 7] = [
    (Page::Processes, "Processes", "Processes"),
    (Page::Performance, "Performance // Status", "Performance"),
    (Page::Networking, "Network // Traffic", "Network"),
    (Page::Users, "Users", "Users"),
    (Page::Details, "Details", "Details"),
    (Page::Applications, "Apps", "Apps"),
    (Page::Preferences, "Settings", "Settings"),
];

const TAB_BAND: f32 = 66.0;

pub(super) fn navigation(app: &mut TaskottoApp, ctx: &egui::Context) {
    egui::TopBottomPanel::top("phantom-tabs")
        .frame(Frame::NONE.fill(OBSIDIAN))
        .show(ctx, |ui| {
            let (band, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), TAB_BAND), Sense::hover());
            // Faint star pattern behind the tabs.
            {
                let painter = ui.painter().with_clip_rect(band);
                let mut x = band.left() + 30.0;
                let mut k = 0;
                while x < band.right() + 30.0 {
                    let y = band.top() + if k % 2 == 0 { 20.0 } else { 44.0 };
                    paint_star(&painter, pos2(x, y), 17.0, BLACK, Stroke::NONE);
                    x += 74.0;
                    k += 1;
                }
            }
            let base = 12.5;
            let measure = |label: &str, size: f32| -> f32 {
                ui.painter()
                    .layout_no_wrap(tab_label(label), bold(ctx, size), Color32::PLACEHOLDER)
                    .size()
                    .x
            };
            let long: Vec<f32> = TABS.iter().map(|t| measure(t.1, base)).collect();
            let short: Vec<f32> = TABS.iter().map(|t| measure(t.2, base)).collect();
            let pad = 12.0;
            let gap = 8.0;
            let (use_short, scale) =
                tab_plan(&long, &short, 2.0 * pad + SKEW + gap, band.width() - 36.0);
            let size = base * scale;
            let widths = if use_short { &short } else { &long };
            let mut x = band.left() + 18.0;
            for (index, &(page, long_label, short_label)) in TABS.iter().enumerate() {
                let selected = app.page == page;
                let label = tab_label(if use_short { short_label } else { long_label });
                let w = widths[index] * scale + 2.0 * pad + SKEW;
                let height = 30.0 + 4.0 * index as f32 + if selected { 6.0 } else { 0.0 };
                let rect = Rect::from_min_size(pos2(x, band.bottom() - height), vec2(w, height));
                x += w + gap;
                let response =
                    ui.interact(rect, egui::Id::new(("phantom-tab", index)), Sense::click());
                response.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::WidgetType::SelectableLabel,
                        true,
                        selected,
                        label.clone(),
                    )
                });
                let hovered = response.hovered();
                let fill = if selected {
                    RED
                } else if hovered {
                    Color32::from_rgb(255, 214, 218)
                } else {
                    WHITE
                };
                let quad = slant_quad(rect, SKEW - (index % 3) as f32);
                let painter = ui.painter();
                painter.add(Shape::convex_polygon(quad.clone(), fill, Stroke::NONE));
                let outline = if selected { WHITE } else { BLACK };
                painter.add(Shape::line(
                    vec![quad[3], quad[0], quad[1], quad[2]],
                    Stroke::new(if selected { 3.0_f32 } else { 3.5_f32 }, outline),
                ));
                if selected {
                    // Jagged highlight along the top edge.
                    let steps = ((rect.width() - 20.0) / 9.0).max(2.0) as usize;
                    let zig: Vec<Pos2> = (0..=steps)
                        .map(|k| {
                            let f = k as f32 / steps as f32;
                            pos2(
                                rect.left() + 12.0 + (rect.width() - 24.0) * f,
                                rect.top() + 6.0 + if k % 2 == 0 { 0.0 } else { 4.0 },
                            )
                        })
                        .collect();
                    painter.add(Shape::line(zig, Stroke::new(1.5_f32, WHITE)));
                    paint_star(
                        painter,
                        rect.right_top() + vec2(-3.0, 2.0),
                        7.5,
                        WHITE,
                        Stroke::new(1.5_f32, BLACK),
                    );
                    paint_star(
                        painter,
                        rect.left_bottom() + vec2(4.0, -8.0),
                        6.5,
                        WHITE,
                        Stroke::new(1.5_f32, BLACK),
                    );
                }
                if response.has_focus() {
                    painter.add(Shape::closed_line(
                        slant_quad(rect.expand(2.0), SKEW),
                        Stroke::new(2.0_f32, RED_HOVER),
                    ));
                }
                paint_text(
                    painter,
                    &label,
                    bold(ctx, size),
                    if selected { WHITE } else { BLACK },
                    Align2::CENTER_CENTER,
                    rect.center() + vec2(1.0, 2.0),
                    rect.width() - 6.0,
                );
                if response.clicked() {
                    app.page = page;
                }
            }
        });
}

// ---------------------------------------------------------------------------
// Process table (shared by the Processes tab and the dashboard)
// ---------------------------------------------------------------------------

/// Slanted white search field with a black outline and a red focus rim.
fn search_field(app: &mut TaskottoApp, ui: &mut egui::Ui, width: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 32.0), Sense::hover());
    let id = egui::Id::new("phantom-search");
    let focused = ui.memory(|m| m.has_focus(id));
    let painter = ui.painter();
    if focused {
        painter.add(Shape::convex_polygon(
            slant_quad(rect.expand(2.0), SKEW),
            RED,
            Stroke::NONE,
        ));
    }
    painter.add(Shape::convex_polygon(
        slant_quad(rect, SKEW),
        WHITE,
        Stroke::new(2.5_f32, BLACK),
    ));
    let inner = Rect::from_min_max(
        pos2(rect.left() + SKEW + 8.0, rect.top() + 2.0),
        pos2(rect.right() - SKEW - 6.0, rect.bottom() - 2.0),
    );
    if app.focus_search {
        ui.memory_mut(|m| m.request_focus(id));
        app.focus_search = false;
    }
    ui.put(
        inner,
        egui::TextEdit::singleline(&mut app.query)
            .id(id)
            .frame(false)
            .text_color(BLACK)
            .vertical_align(Align::Center)
            .hint_text(t("Search name, command, PID, user…")),
    );
}

fn toolbar(app: &mut TaskottoApp, ui: &mut egui::Ui) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(12.0, 8.0);
        let width = (ui.available_width() * 0.42).clamp(180.0, 340.0);
        search_field(app, ui, width);
        let look = Look {
            height: 30.0,
            font: 12.0,
            ..Look::default()
        };
        let sort = tf("Sort: {}", &[&(app.settings.sort_by.label())]);
        if comic_button_ex(ui, &sort, Tone::Secondary, true, true, look)
            .on_hover_text(t("Cycle the sort column"))
            .clicked()
        {
            let all = SortBy::ALL;
            let at = all
                .iter()
                .position(|s| *s == app.settings.sort_by)
                .unwrap_or(0);
            app.settings.sort_by = all[(at + 1) % all.len()];
            app.save_preferences(ui.ctx());
        }
        let order = if app.settings.descending {
            t("Desc")
        } else {
            t("Asc")
        };
        if comic_button_ex(ui, order, Tone::Secondary, true, true, look)
            .on_hover_text(t("Reverse sort"))
            .clicked()
        {
            app.settings.descending = !app.settings.descending;
            app.save_preferences(ui.ctx());
        }
        let frozen = app.frozen_sort_order.is_some();
        if comic_button_ex(
            ui,
            t("Freeze"),
            if frozen {
                Tone::Primary
            } else {
                Tone::Secondary
            },
            true,
            true,
            look,
        )
        .on_hover_text(t("Keep the current visible order; Ctrl+Shift+Space"))
        .clicked()
        {
            app.set_sort_frozen(!frozen);
        }
        let tree = app.settings.tree_view;
        if comic_button_ex(
            ui,
            t("Tree"),
            if tree { Tone::Primary } else { Tone::Secondary },
            true,
            true,
            look,
        )
        .clicked()
        {
            app.settings.tree_view = !tree;
            app.save_preferences(ui.ctx());
        }
    });
}

pub(super) fn processes(app: &mut TaskottoApp, ui: &mut egui::Ui) {
    toolbar(app, ui);
    ui.add_space(8.0);
    let rows = app.processes();
    if app.snapshot.is_none() {
        ui.spinner();
        ui.label(t("Loading process information…"));
        return;
    }
    let panel = ui.available_rect_before_wrap();
    if panel.height() < 60.0 {
        return;
    }
    paint_panel(ui, panel);
    ui.scope_builder(
        UiBuilder::new().max_rect(panel.shrink2(vec2(8.0, 6.0))),
        |ui| {
            ui.visuals_mut().override_text_color = Some(WHITE);
            table_body(app, ui, &rows, None);
        },
    );
    ui.advance_cursor_after_rect(panel);
}

/// Black panel with a white outline.
fn paint_panel(ui: &egui::Ui, rect: Rect) {
    ui.painter().rect_filled(rect, 0.0, BLACK);
    ui.painter().rect_stroke(
        rect,
        0.0,
        Stroke::new(2.5_f32, WHITE),
        egui::StrokeKind::Inside,
    );
    ui.painter().rect_stroke(
        rect.expand(2.0),
        0.0,
        Stroke::new(2.0_f32, BLACK),
        egui::StrokeKind::Outside,
    );
}

/// `mini` = Some(rows): the dashboard's fixed list sorted by CPU, no scrolling
/// and no sort controls. None: the full scrolling Processes table.
fn table_body(app: &mut TaskottoApp, ui: &mut egui::Ui, rows: &[ProcessRow], mini: Option<usize>) {
    let ctx = ui.ctx().clone();
    ui.spacing_mut().item_spacing.y = 0.0;
    let inner = ui.max_rect().shrink2(vec2(8.0, 0.0));
    let scroll = if mini.is_some() {
        0.0
    } else {
        ui.spacing().scroll.allocated_width()
    };
    let width = ui.available_width() - 16.0 - scroll;
    let (show_io, show_user) = if mini.is_some() {
        (false, false)
    } else {
        (
            app.settings.show_io_column && width >= 780.0,
            app.settings.show_user_column && width >= 560.0,
        )
    };
    let cols = columns(width, show_io, show_user);
    let head_font = bold(&ctx, 14.0);

    let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
    ui.painter().rect_filled(
        Rect::from_min_size(
            pos2(head.left() + 4.0, head.bottom() - 2.0),
            vec2(head.width() - 8.0, 2.0),
        ),
        0.0,
        WHITE,
    );
    for &(col, x, w) in &cols {
        let cell = Rect::from_min_size(pos2(inner.left() + x, head.top()), vec2(w, 28.0));
        let sort = if mini.is_some() { None } else { col.sort() };
        let sorted = sort == Some(app.settings.sort_by);
        let mut hot = false;
        if let Some(sort) = sort {
            let r = ui.interact(
                cell,
                egui::Id::new(("phantom-sort", col.title())),
                Sense::click(),
            );
            r.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, true, col.title())
            });
            if r.clicked() {
                if app.settings.sort_by == sort {
                    app.settings.descending = !app.settings.descending;
                } else {
                    app.settings.sort_by = sort;
                    app.settings.descending = !matches!(sort, SortBy::Name | SortBy::Pid);
                }
                app.save_preferences(&ctx);
            }
            if r.has_focus() {
                ui.painter().rect_stroke(
                    cell,
                    0.0,
                    Stroke::new(2.0_f32, RED_HOVER),
                    egui::StrokeKind::Inside,
                );
            }
            hot = r.hovered();
            r.on_hover_text(t("Sort by this column"));
        }
        let (anchor, x_text) = if col.right_aligned() {
            (Align2::RIGHT_CENTER, cell.right() - 6.0)
        } else {
            (Align2::LEFT_CENTER, cell.left() + 6.0)
        };
        let reserve = if sorted { 14.0 } else { 0.0 };
        paint_text(
            ui.painter(),
            col.title(),
            head_font.clone(),
            if hot { RED_HOVER_ON_BLACK } else { WHITE },
            anchor,
            pos2(
                x_text - if col.right_aligned() { reserve } else { 0.0 },
                cell.center().y,
            ),
            w - 12.0 - reserve,
        );
        if sorted {
            let galley =
                ui.painter()
                    .layout_no_wrap(col.title().to_owned(), head_font.clone(), WHITE);
            let tx = if col.right_aligned() {
                x_text - reserve - galley.size().x - 8.0
            } else {
                x_text + galley.size().x + 8.0
            };
            let c = pos2(tx.max(cell.left() + 2.0), cell.center().y);
            let tri = if app.settings.descending {
                vec![
                    c + vec2(-4.0, -3.0),
                    c + vec2(4.0, -3.0),
                    c + vec2(0.0, 4.0),
                ]
            } else {
                vec![c + vec2(-4.0, 3.0), c + vec2(4.0, 3.0), c + vec2(0.0, -4.0)]
            };
            ui.painter()
                .add(Shape::convex_polygon(tri, WHITE, Stroke::NONE));
        }
    }

    if rows.is_empty() {
        ui.add_space(24.0);
        ui.vertical_centered(|ui| {
            ui.label(
                RichText::new(t("NO MATCHING PROCESSES"))
                    .font(bold(&ctx, 16.0))
                    .color(WHITE),
            );
            ui.label(
                RichText::new(t(
                    "Try another search or change the filters in Preferences.",
                ))
                .color(MUTED_ON_BLACK),
            );
            if mini.is_none() && ui.button(t("Clear search")).clicked() {
                app.query.clear();
            }
        });
        return;
    }

    let default_height = if app.settings.density == Density::Compact {
        22.0
    } else {
        26.0
    };
    let height = app
        .settings
        .table_row_height
        .unwrap_or(default_height)
        .clamp(20.0, 48.0);
    let font = FontId::proportional(14.0);
    let draw_row = |ui: &mut egui::Ui, app: &mut TaskottoApp, row: &ProcessRow| {
        let p = &row.process;
        let key = (p.pid, p.start_ticks);
        let selected = app.selected == Some(key);
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
        let response = response.on_hover_text(&p.command);
        if response.clicked() {
            app.selected = Some(key);
        }
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::WidgetType::SelectableLabel,
                true,
                selected,
                p.name.clone(),
            )
        });
        let painter = ui.painter();
        let hovered = response.hovered();
        if selected || hovered {
            painter.add(Shape::convex_polygon(
                slant_quad(rect.shrink2(vec2(2.0, 1.0)), SKEW),
                if hovered && !selected { RED_HOVER } else { RED },
                if selected {
                    Stroke::new(1.5_f32, WHITE)
                } else {
                    Stroke::NONE
                },
            ));
        }
        if response.has_focus() {
            painter.rect_stroke(
                rect.shrink(1.0),
                0.0,
                Stroke::new(2.0_f32, if selected { WHITE } else { RED_HOVER }),
                egui::StrokeKind::Inside,
            );
        }
        for &(col, x, w) in &cols {
            let text = match col {
                Col::Pid => p.pid.to_string(),
                Col::Name => {
                    let prefix = if row.depth == 0 || mini.is_some() {
                        String::new()
                    } else {
                        format!("{}↳ ", "  ".repeat(row.depth.min(10)))
                    };
                    format!("{prefix}{}", p.name)
                }
                Col::Status => state_name(p.state).to_uppercase(),
                Col::Cpu => format!("{:.0}%", p.cpu_percent),
                Col::Memory => format::bytes(p.resident_bytes),
                Col::Io => {
                    if p.io_accessible {
                        format::rate(process_io_rate(p))
                    } else {
                        "N/A".to_owned()
                    }
                }
                Col::User => app
                    .users
                    .get(&p.user_id)
                    .cloned()
                    .unwrap_or_else(|| p.user_id.to_string()),
            };
            let left = inner.left() + x;
            let (anchor, px) = if col.right_aligned() {
                (Align2::RIGHT_CENTER, left + w - 6.0)
            } else {
                (Align2::LEFT_CENTER, left + 6.0)
            };
            paint_text(
                painter,
                &text,
                font.clone(),
                WHITE,
                anchor,
                pos2(px, rect.center().y),
                w - 12.0,
            );
        }
    };
    if let Some(limit) = mini {
        for row in rows.iter().take(limit) {
            draw_row(ui, app, row);
        }
    } else {
        egui::ScrollArea::vertical()
            .id_salt("phantom-processes")
            .auto_shrink([false, false])
            .show_rows(ui, height, rows.len(), |ui, range| {
                for row in &rows[range] {
                    draw_row(ui, app, row);
                }
            });
    }
}

const RED_HOVER_ON_BLACK: Color32 = Color32::from_rgb(255, 92, 106);

/// Bottom action row: three wide slanted buttons across the full width.
pub(super) fn statusbar(app: &mut TaskottoApp, ctx: &egui::Context) {
    egui::TopBottomPanel::bottom("phantom-actions")
        .frame(Frame::NONE.fill(WHITE).inner_margin(Margin {
            left: 20,
            right: 22,
            top: 8,
            bottom: 14,
        }))
        .show(ctx, |ui| {
            let signal = app.selected_process().is_some_and(can_signal_process);
            let on_dashboard = app.page == Page::Performance;
            let gap = 18.0;
            let total = ui.available_width();
            let (w1, w2) = (total * 0.38, total * 0.2);
            let w3 = total - w1 - w2 - gap * 2.0 - 6.0;
            let look = |width: f32, spark: bool| Look {
                width: Some(width),
                height: 40.0,
                font: 14.5,
                spark,
            };
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                if comic_button_ex(
                    ui,
                    t("Terminate process // Kill"),
                    Tone::Primary,
                    signal,
                    true,
                    look(w1, true),
                )
                .on_hover_text(t("Force kill the selected process (SIGKILL)"))
                .clicked()
                {
                    app.queue_action(SignalAction::ForceKill);
                }
                if comic_button_ex(
                    ui,
                    t("End task"),
                    Tone::Primary,
                    signal,
                    true,
                    look(w2, false),
                )
                .on_hover_text(t("Ask the selected process to exit (SIGTERM)"))
                .clicked()
                {
                    app.queue_action(SignalAction::Terminate);
                }
                let (label, hint, target) = if on_dashboard {
                    (
                        t("Process list // More"),
                        t("Open the full process list"),
                        Page::Processes,
                    )
                } else {
                    (
                        t("Resource monitor // More"),
                        t("Open the performance view"),
                        Page::Performance,
                    )
                };
                if comic_button_ex(ui, label, Tone::Primary, true, true, look(w3, false))
                    .on_hover_text(hint)
                    .clicked()
                {
                    app.page = target;
                }
            });
        });
}

// ---------------------------------------------------------------------------
// Performance dashboard
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
enum Card {
    Cpu,
    Memory,
    Disk,
    Network,
    Gpu,
}

impl Card {
    fn title(self) -> &'static str {
        match self {
            Card::Cpu => "CPU USAGE",
            Card::Memory => "RAM / MEMORY",
            Card::Disk => "DISK / STORAGE",
            Card::Network => "NETWORK ACTIVITY",
            Card::Gpu => "GPU USAGE",
        }
    }
}

const BIG_CARD: f32 = 152.0;
const SMALL_CARD: f32 = 110.0;
const CARD_GAP: f32 = 6.0;
const TAG_OVERHANG: f32 = 13.0;
const BACKING: f32 = 8.0;

pub(super) fn performance(app: &mut TaskottoApp, ui: &mut egui::Ui) {
    let Some(snapshot) = app.snapshot.clone() else {
        ui.spinner();
        return;
    };
    let total_h = ui.available_height();
    egui::ScrollArea::vertical()
        .id_salt("phantom-performance")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let avail = ui.available_width() - 6.0;
            let gap = 18.0;
            let wide = avail >= 680.0;
            if wide {
                let cw = (avail - gap) / 2.0;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing = vec2(gap, 0.0);
                    ui.allocate_ui_with_layout(
                        vec2(cw, BIG_CARD + SMALL_CARD + CARD_GAP),
                        Layout::top_down(Align::Min),
                        |ui| {
                        ui.spacing_mut().item_spacing.y = CARD_GAP;
                        draw_card(ui, vec2(cw, BIG_CARD), Card::Cpu, true, |ui| {
                            card_body(app, &snapshot, ui, Card::Cpu);
                        });
                        draw_card(ui, vec2(cw, SMALL_CARD), Card::Disk, false, |ui| {
                            card_body(app, &snapshot, ui, Card::Disk);
                        });
                    },
                    );
                    ui.allocate_ui_with_layout(
                        vec2(cw, BIG_CARD + SMALL_CARD + CARD_GAP),
                        Layout::top_down(Align::Min),
                        |ui| {
                        ui.spacing_mut().item_spacing.y = CARD_GAP;
                        draw_card(ui, vec2(cw, SMALL_CARD), Card::Memory, false, |ui| {
                            card_body(app, &snapshot, ui, Card::Memory);
                        });
                        draw_card(ui, vec2(cw, BIG_CARD), Card::Network, false, |ui| {
                            card_body(app, &snapshot, ui, Card::Network);
                        });
                    },
                    );
                });
                ui.add_space(CARD_GAP);
                draw_card(ui, vec2(avail, SMALL_CARD), Card::Gpu, false, |ui| {
                    card_body(app, &snapshot, ui, Card::Gpu);
                });
            } else {
                for (card, height) in [
                    (Card::Cpu, BIG_CARD),
                    (Card::Memory, SMALL_CARD),
                    (Card::Disk, SMALL_CARD),
                    (Card::Network, BIG_CARD),
                    (Card::Gpu, SMALL_CARD),
                ] {
                    draw_card(ui, vec2(avail, height), card, matches!(card, Card::Cpu), |ui| {
                        card_body(app, &snapshot, ui, card);
                    });
                    ui.add_space(CARD_GAP);
                }
            }
            ui.add_space(10.0);
            // As many rows as fit below the cards, never fewer than six.
            let cards_h = if wide {
                BIG_CARD + 2.0 * (SMALL_CARD + CARD_GAP)
            } else {
                2.0 * BIG_CARD + 3.0 * SMALL_CARD + 5.0 * CARD_GAP
            };
            let remaining = total_h - cards_h - 10.0;
            let rows_fit = ((remaining - 62.0) / 26.0).floor().max(6.0) as usize;
            let limit = rows_fit.min(14);
            let mut rows = app.processes();
            rows.sort_by(|a, b| {
                b.process
                    .cpu_percent
                    .partial_cmp(&a.process.cpu_percent)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            let panel_h = 6.0 + 30.0 + limit.min(rows.len().max(1)) as f32 * 26.0 + 14.0;
            let (panel, _) = ui.allocate_exact_size(vec2(avail, panel_h), Sense::hover());
            paint_panel(ui, panel);
            ui.scope_builder(UiBuilder::new().max_rect(panel.shrink2(vec2(8.0, 6.0))), |ui| {
                ui.visuals_mut().override_text_color = Some(WHITE);
                table_body(app, ui, &rows, Some(limit));
            });
            ui.add_space(10.0);
            ui.label(
                RichText::new(t("The first sample has no rate baseline. Network totals can include virtual interfaces; disk activity is block-layer traffic. Storage is the root filesystem."))
                    .small()
                    .color(MUTED_ON_WHITE),
            );
            ui.add_space(12.0);
            app.gpu_telemetry_ui(ui);
            ui.add_space(14.0);
            app.power_telemetry_ui(ui);
            ui.add_space(14.0);
            app.pressure_telemetry_ui(ui);
        });
}

/// The network page: banner + 3 KPI cards + wide activity card with real data.
pub(super) fn networking(app: &mut TaskottoApp, ui: &mut egui::Ui) {
    let Some(snapshot) = app.snapshot.clone() else {
        ui.spinner();
        ui.label(t("Reading network activity…"));
        return;
    };
    let ctx = ui.ctx().clone();
    paint_page_banner(ui, &ctx, "NETWORK // TRAFFIC", "LIVE INTERFACE THROUGHPUT");
    let rx = snapshot.rates.received_per_second;
    let tx = snapshot.rates.sent_per_second;
    let peak = graph_max(&app.history.received, &app.history.sent).max(1.0);
    paint_kpi_strip(
        ui,
        &ctx,
        &[
            (
                t("DOWNLOAD"),
                format::rate(rx),
                (rx as f32 / peak).clamp(0.0, 1.0),
            ),
            (
                t("UPLOAD"),
                format::rate(tx),
                (tx as f32 / peak).clamp(0.0, 1.0),
            ),
            (t("PEAK RATE"), format::rate(peak as u64), 1.0),
        ],
    );
    let width = ui.available_width() - 6.0;
    let height = (ui.available_height() - 78.0).clamp(BIG_CARD + 30.0, 360.0);
    draw_card(ui, vec2(width, height), Card::Network, true, |ui| {
        card_body(app, &snapshot, ui, Card::Network);
    });
    ui.add_space(10.0);
    let note_rect = Rect::from_min_size(ui.cursor().min, vec2(width, 34.0));
    paint_panel(ui, note_rect);
    ui.painter().text(
        note_rect.left_center() + vec2(12.0, 0.0),
        Align2::LEFT_CENTER,
        t("All non-loopback interfaces, bytes per second. Virtual interfaces can double-count traffic; link speed and connection state are not inferred from byte counters."),
        FontId::proportional(11.0),
        MUTED_ON_BLACK,
    );
    ui.advance_cursor_after_rect(note_rect);
}

fn paint_page_banner(ui: &mut egui::Ui, ctx: &egui::Context, title: &str, subtitle: &str) {
    ui.add_space(4.0);
    let (head_rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
    let painter = ui.painter();
    let tag_w = (title.len() as f32 * 11.5 + 52.0).clamp(190.0, head_rect.width() * 0.65);
    let tag = Rect::from_min_size(head_rect.min + vec2(10.0, 3.0), vec2(tag_w, 32.0));
    painter.add(Shape::convex_polygon(
        slant_quad(tag.translate(vec2(-6.0, -3.0)), SKEW + 4.0),
        RED,
        Stroke::NONE,
    ));
    painter.add(Shape::convex_polygon(
        slant_quad(tag, SKEW + 4.0),
        BLACK,
        Stroke::new(2.2_f32, WHITE),
    ));
    paint_star(
        painter,
        pos2(tag.left() + 20.0, tag.center().y),
        8.0,
        RED,
        Stroke::new(1.5_f32, WHITE),
    );
    paint_outlined_text(
        painter,
        title,
        bold(ctx, 18.0),
        WHITE,
        BLACK,
        Align2::LEFT_CENTER,
        pos2(tag.left() + 34.0, tag.center().y + 0.5),
        tag.width() - 44.0,
    );
    let mut sx = tag.right() + 18.0;
    for i in 0..3 {
        if sx + 16.0 > head_rect.right() - 180.0 {
            break;
        }
        let bar = Rect::from_min_size(pos2(sx, tag.top() + 6.0), vec2(10.0, 20.0));
        painter.add(Shape::convex_polygon(
            slant_quad(bar, 8.0),
            if i == 0 {
                RED
            } else {
                Color32::from_rgb(56, 56, 66)
            },
            Stroke::NONE,
        ));
        sx += 16.0;
    }
    if !subtitle.is_empty() && head_rect.width() > tag_w + 150.0 {
        paint_star(
            painter,
            pos2(head_rect.right() - 14.0, tag.center().y),
            6.5,
            BLACK,
            Stroke::new(1.2_f32, RED),
        );
        paint_text(
            painter,
            subtitle,
            bold(ctx, 11.5),
            MUTED_ON_WHITE,
            Align2::RIGHT_CENTER,
            pos2(head_rect.right() - 28.0, tag.center().y + 0.5),
            head_rect.width() - tag_w - 58.0,
        );
    }
    ui.add_space(4.0);
}

fn paint_kpi_strip(ui: &mut egui::Ui, ctx: &egui::Context, kpis: &[(&str, String, f32)]) {
    let strip_w = ui.available_width();
    if strip_w < 420.0 || kpis.is_empty() {
        return;
    }
    let gap = 12.0;
    let cw = (strip_w - gap * (kpis.len() - 1) as f32) / kpis.len() as f32;
    let (strip_rect, _) = ui.allocate_exact_size(vec2(strip_w, 54.0), Sense::hover());
    let sp = ui.painter();
    for (i, (label, val, frac)) in kpis.iter().enumerate() {
        let x = strip_rect.left() + i as f32 * (cw + gap);
        let card = Rect::from_min_size(pos2(x, strip_rect.top() + 2.0), vec2(cw, 48.0));
        sp.add(Shape::convex_polygon(
            slant_quad(card.translate(vec2(4.0, 4.0)), 8.0),
            RED,
            Stroke::NONE,
        ));
        sp.add(Shape::convex_polygon(
            slant_quad(card, 8.0),
            BLACK,
            Stroke::new(2.0_f32, WHITE),
        ));
        paint_star(
            sp,
            pos2(card.left() + 18.0, card.center().y),
            7.0,
            RED,
            Stroke::new(1.2_f32, WHITE),
        );
        paint_text(
            sp,
            label,
            bold(ctx, 10.5),
            MUTED_ON_BLACK,
            Align2::LEFT_CENTER,
            pos2(card.left() + 30.0, card.top() + 14.0),
            (cw - 108.0).max(40.0),
        );
        paint_outlined_text(
            sp,
            val,
            bold(ctx, 17.5),
            WHITE,
            BLACK,
            Align2::RIGHT_CENTER,
            pos2(card.right() - 16.0, card.center().y - 3.0),
            120.0,
        );
        let bar = Rect::from_min_size(
            pos2(card.left() + 30.0, card.bottom() - 11.0),
            vec2((cw - 48.0).max(20.0), 5.0),
        );
        sp.rect_filled(bar, 0.0, Color32::from_rgb(44, 44, 52));
        sp.rect_filled(
            Rect::from_min_size(
                bar.min,
                vec2(bar.width() * frac.clamp(0.0, 1.0), bar.height()),
            ),
            0.0,
            RED,
        );
    }
    ui.add_space(8.0);
}

fn phantom_dark_visuals() -> egui::Visuals {
    let mut visuals = egui::Visuals::dark();
    visuals.override_text_color = Some(WHITE);
    visuals.panel_fill = BLACK;
    visuals.window_fill = BLACK;
    visuals.faint_bg_color = Color32::from_rgb(24, 24, 32);
    visuals.extreme_bg_color = Color32::from_rgb(16, 16, 22);
    visuals.striped = true;
    visuals.selection.bg_fill = RED;
    visuals.selection.stroke = Stroke::new(1.5_f32, WHITE);
    visuals.widgets.noninteractive.bg_fill = OBSIDIAN;
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, WHITE);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(72, 72, 86));
    visuals.widgets.noninteractive.corner_radius = egui::CornerRadius::ZERO;
    visuals.widgets.inactive.bg_fill = Color32::from_rgb(32, 32, 42);
    visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(32, 32, 42);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.5_f32, WHITE);
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.5_f32, Color32::from_rgb(190, 190, 204));
    visuals.widgets.inactive.corner_radius = egui::CornerRadius::ZERO;
    visuals.widgets.hovered.bg_fill = RED;
    visuals.widgets.hovered.weak_bg_fill = RED;
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.5_f32, WHITE);
    visuals.widgets.hovered.bg_stroke = Stroke::new(2.0_f32, WHITE);
    visuals.widgets.hovered.corner_radius = egui::CornerRadius::ZERO;
    visuals.widgets.active.bg_fill = RED_HOVER;
    visuals.widgets.active.weak_bg_fill = RED_HOVER;
    visuals.widgets.active.fg_stroke = Stroke::new(1.5_f32, WHITE);
    visuals.widgets.active.bg_stroke = Stroke::new(2.0_f32, WHITE);
    visuals.widgets.active.corner_radius = egui::CornerRadius::ZERO;
    visuals
}

/// Native Phantom Users tab: per-UID obsidian comic cards with CPU/RSS bars.
pub(super) fn users(app: &mut TaskottoApp, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    paint_page_banner(ui, &ctx, "USERS // OWNERS", "LIVE PROCESS OWNERS BY UID");
    let Some(snapshot) = app.snapshot.clone() else {
        ui.spinner();
        ui.label(t("Reading process owners…"));
        return;
    };
    let mut groups: std::collections::BTreeMap<u32, Vec<ProcessRow>> =
        std::collections::BTreeMap::new();
    for row in app.processes() {
        groups.entry(row.process.user_id).or_default().push(row);
    }
    let total_rss: u64 = snapshot
        .processes
        .iter()
        .fold(0_u64, |acc, p| acc.saturating_add(p.resident_bytes));
    let total_mem_base = snapshot.memory.total.max(1) as f32;
    paint_kpi_strip(
        ui,
        &ctx,
        &[
            (
                t("OWNERS"),
                format!("{}", groups.len()),
                (groups.len() as f32 / 12.0).clamp(0.0, 1.0),
            ),
            (
                t("CPU LOAD"),
                format!("{:.0}%", snapshot.cpu_percent),
                snapshot.cpu_percent / 100.0,
            ),
            (
                t("TOTAL RSS"),
                format::bytes(total_rss),
                (total_rss as f32 / total_mem_base).clamp(0.0, 1.0),
            ),
        ],
    );
    if groups.is_empty() {
        ui.label(RichText::new(t("No matching process owners.")).color(MUTED_ON_WHITE));
        return;
    }
    egui::ScrollArea::vertical()
        .id_salt("phantom-users-scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for (uid, rows) in &groups {
                let name = app
                    .users
                    .get(uid)
                    .cloned()
                    .unwrap_or_else(|| uid.to_string());
                let cpu: f32 = rows.iter().map(|r| r.process.cpu_percent).sum();
                let mem: u64 = rows
                    .iter()
                    .fold(0_u64, |s, r| s.saturating_add(r.process.resident_bytes));
                let open_id = ui.make_persistent_id(("phantom-user-open", uid));
                let mut is_open = ctx
                    .data(|d| d.get_temp::<bool>(open_id))
                    .unwrap_or(*uid == app.my_uid);

                let card_w = (ui.available_width() - 8.0).max(240.0);
                let (hdr_rect, hdr_resp) =
                    ui.allocate_exact_size(vec2(card_w, 46.0), Sense::click());
                if hdr_resp.clicked() {
                    is_open = !is_open;
                    ctx.data_mut(|d| d.insert_temp(open_id, is_open));
                }
                let p = ui.painter();
                // Drop shadow + obsidian header bar with crimson left stripe.
                p.rect_filled(
                    hdr_rect.translate(vec2(4.0, 4.0)),
                    0.0,
                    Color32::from_rgb(30, 30, 36),
                );
                p.rect_filled(
                    hdr_rect,
                    0.0,
                    if hdr_resp.hovered() {
                        Color32::from_rgb(38, 14, 18)
                    } else {
                        BLACK
                    },
                );
                p.rect_filled(
                    Rect::from_min_size(hdr_rect.min, vec2(6.0, hdr_rect.height())),
                    0.0,
                    RED,
                );
                p.rect_stroke(
                    hdr_rect,
                    0.0,
                    Stroke::new(2.0_f32, WHITE),
                    egui::StrokeKind::Inside,
                );
                let chevron = if is_open { "▼" } else { "▶" };
                paint_text(
                    p,
                    &format!("{chevron}  {}  //  UID {uid}", name.to_uppercase()),
                    bold(&ctx, 15.0),
                    WHITE,
                    Align2::LEFT_CENTER,
                    pos2(hdr_rect.left() + 18.0, hdr_rect.center().y),
                    (card_w * 0.48).max(120.0),
                );
                let meta = tf(
                    "{} PROCS   ·   CPU {}%   ·   RSS {}",
                    &[&(rows.len()), &format!("{:.1}", cpu), &(format::bytes(mem))],
                );
                paint_text(
                    p,
                    &meta,
                    bold(&ctx, 12.0),
                    if is_open { WHITE } else { MUTED_ON_BLACK },
                    Align2::RIGHT_CENTER,
                    pos2(hdr_rect.right() - 16.0, hdr_rect.center().y),
                    (card_w * 0.48).max(120.0),
                );

                if is_open {
                    let max_show = rows.len().min(10);
                    let body_h = 16.0 + 24.0 + max_show as f32 * 28.0;
                    let (body_rect, _) =
                        ui.allocate_exact_size(vec2(card_w, body_h), Sense::hover());
                    ui.painter().rect_filled(body_rect, 0.0, OBSIDIAN);
                    ui.painter().rect_stroke(
                        body_rect,
                        0.0,
                        Stroke::new(1.5_f32, Color32::from_rgb(80, 80, 96)),
                        egui::StrokeKind::Inside,
                    );
                    ui.scope_builder(
                        UiBuilder::new().max_rect(body_rect.shrink2(vec2(12.0, 8.0))),
                        |ui| {
                            ui.visuals_mut().override_text_color = Some(WHITE);
                            ui.spacing_mut().item_spacing.y = 2.0;
                            let (head, _) = ui.allocate_exact_size(
                                vec2(ui.available_width(), 22.0),
                                Sense::hover(),
                            );
                            for (label, x, anchor) in [
                                (t("PROCESS"), head.left() + 8.0, Align2::LEFT_CENTER),
                                ("PID", head.right() - 246.0, Align2::RIGHT_CENTER),
                                ("CPU", head.right() - 174.0, Align2::RIGHT_CENTER),
                                ("RSS", head.right() - 88.0, Align2::RIGHT_CENTER),
                            ] {
                                let at = pos2(x, head.center().y);
                                paint_text(
                                    ui.painter(),
                                    label,
                                    bold(&ctx, 12.0),
                                    MUTED_ON_BLACK,
                                    anchor,
                                    at,
                                    80.0,
                                );
                            }
                            for (ri, r) in rows.iter().take(max_show).enumerate() {
                                let proc = &r.process;
                                let sel = app.selected == Some((proc.pid, proc.start_ticks));
                                let row_bg = if sel {
                                    RED
                                } else if ri % 2 == 0 {
                                    BLACK
                                } else {
                                    Color32::from_rgb(26, 26, 34)
                                };
                                let rw = ui.available_width();
                                let (rr, rresp) =
                                    ui.allocate_exact_size(vec2(rw, 26.0), Sense::click());
                                ui.painter().rect_filled(rr, 0.0, row_bg);
                                if rresp.clicked() {
                                    app.selected = Some((proc.pid, proc.start_ticks));
                                }
                                let col_name = (rw - 310.0).max(120.0);
                                paint_text(
                                    ui.painter(),
                                    &proc.name,
                                    FontId::proportional(12.5),
                                    WHITE,
                                    Align2::LEFT_CENTER,
                                    pos2(rr.left() + 8.0, rr.center().y),
                                    col_name - 8.0,
                                );
                                paint_text(
                                    ui.painter(),
                                    &proc.pid.to_string(),
                                    FontId::proportional(11.5),
                                    WHITE,
                                    Align2::RIGHT_CENTER,
                                    pos2(rr.right() - 246.0, rr.center().y),
                                    58.0,
                                );
                                paint_text(
                                    ui.painter(),
                                    &format!("{:.1}%", proc.cpu_percent),
                                    FontId::proportional(11.5),
                                    WHITE,
                                    Align2::RIGHT_CENTER,
                                    pos2(rr.right() - 174.0, rr.center().y),
                                    58.0,
                                );
                                paint_text(
                                    ui.painter(),
                                    &format::bytes(proc.resident_bytes),
                                    FontId::proportional(11.5),
                                    WHITE,
                                    Align2::RIGHT_CENTER,
                                    pos2(rr.right() - 88.0, rr.center().y),
                                    80.0,
                                );
                                let btn_rect = Rect::from_min_size(
                                    pos2(rr.right() - 74.0, rr.top() + 3.0),
                                    vec2(68.0, 20.0),
                                );
                                let bresp = ui.interact(
                                    btn_rect,
                                    egui::Id::new(("ph-user-insp", proc.pid, proc.start_ticks)),
                                    Sense::click(),
                                );
                                ui.painter().rect_filled(
                                    btn_rect,
                                    0.0,
                                    if bresp.hovered() {
                                        RED_HOVER
                                    } else {
                                        Color32::from_rgb(44, 44, 56)
                                    },
                                );
                                ui.painter().rect_stroke(
                                    btn_rect,
                                    0.0,
                                    Stroke::new(1.0_f32, WHITE),
                                    egui::StrokeKind::Inside,
                                );
                                paint_text(
                                    ui.painter(),
                                    t("INSPECT"),
                                    bold(&ctx, 10.0),
                                    WHITE,
                                    Align2::CENTER_CENTER,
                                    btn_rect.center(),
                                    62.0,
                                );
                                if bresp.clicked() {
                                    app.selected = Some((proc.pid, proc.start_ticks));
                                    app.page = Page::Details;
                                }
                            }
                        },
                    );
                }
                ui.add_space(10.0);
            }
        });
}

/// Native Phantom Details tab: hero card + 2-column telemetry cards + comic action bar.
pub(super) fn details(app: &mut TaskottoApp, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    paint_page_banner(
        ui,
        &ctx,
        "DETAILS // INSPECTOR",
        t("SELECTED PROCESS TELEMETRY"),
    );
    let Some(process) = app.selected_process().cloned() else {
        let card_w = (ui.available_width() - 8.0).max(260.0);
        let (rect, _) = ui.allocate_exact_size(vec2(card_w, 128.0), Sense::hover());
        paint_panel(ui, rect);
        ui.scope_builder(UiBuilder::new().max_rect(rect.shrink2(vec2(20.0, 18.0))), |ui| {
            ui.label(RichText::new(t("NO PROCESS SELECTED")).font(bold(&ctx, 20.0)).color(WHITE));
            ui.add_space(6.0);
            ui.label(RichText::new(t("Select a process from Processes, Users, or Apps to inspect live telemetry.")).color(MUTED_ON_BLACK));
            ui.add_space(12.0);
            if comic_button_ex(ui, t("GO TO PROCESSES"), Tone::Primary, true, false, Look::default()).clicked() {
                app.page = Page::Processes;
            }
        });
        return;
    };

    let mem_total = app
        .snapshot
        .as_ref()
        .map(|s| s.memory.total.max(1))
        .unwrap_or(1) as f32;
    let user_name = app
        .users
        .get(&process.user_id)
        .cloned()
        .unwrap_or_else(|| process.user_id.to_string());

    egui::ScrollArea::vertical()
        .id_salt("phantom-details-scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let w = (ui.available_width() - 8.0).max(260.0);
            // Hero card.
            let (hero, _) = ui.allocate_exact_size(vec2(w, 130.0), Sense::hover());
            paint_panel(ui, hero);
            ui.painter().rect_filled(
                Rect::from_min_size(hero.min, vec2(8.0, hero.height())),
                0.0,
                RED,
            );
            ui.scope_builder(
                UiBuilder::new().max_rect(hero.shrink2(vec2(20.0, 12.0))),
                |ui| {
                    ui.visuals_mut().override_text_color = Some(WHITE);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(process.name.to_uppercase())
                                .font(bold(&ctx, 22.0))
                                .color(WHITE),
                        );
                        ui.add_space(10.0);
                        ui.label(
                            RichText::new(format!("[ PID {} ]", process.pid))
                                .font(bold(&ctx, 13.0))
                                .color(RED_HOVER),
                        );
                        ui.label(
                            RichText::new(format!(
                                "[ {} ]",
                                state_name(process.state).to_uppercase()
                            ))
                            .font(bold(&ctx, 12.0))
                            .color(MUTED_ON_BLACK),
                        );
                    });
                    ui.label(
                        RichText::new(&process.command)
                            .small()
                            .color(MUTED_ON_BLACK),
                    );
                    ui.add_space(8.0);
                    let hw = ui.available_width();
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.set_width((hw - 20.0) * 0.5);
                            ui.label(
                                RichText::new(format!("CPU  {:.1}%", process.cpu_percent))
                                    .font(bold(&ctx, 12.0))
                                    .color(WHITE),
                            );
                            stripe_bar(ui, (process.cpu_percent / 100.0).clamp(0.0, 1.0), 16.0);
                        });
                        ui.add_space(16.0);
                        ui.vertical(|ui| {
                            ui.set_width((hw - 20.0) * 0.5);
                            ui.label(
                                RichText::new(tf(
                                    "RSS  {}",
                                    &[&(format::bytes(process.resident_bytes))],
                                ))
                                .font(bold(&ctx, 12.0))
                                .color(WHITE),
                            );
                            stripe_bar(
                                ui,
                                (process.resident_bytes as f32 / mem_total).clamp(0.0, 1.0),
                                16.0,
                            );
                        });
                    });
                },
            );
            ui.add_space(22.0);

            // 2-column spec cards.
            let half_w = ((w - 14.0) * 0.5).max(200.0);
            let draw_kv_card = |ui: &mut egui::Ui, heading: &str, rows: &[(&str, String)]| {
                let ch = 36.0 + rows.len() as f32 * 22.0 + 10.0;
                let (rect, _) = ui.allocate_exact_size(vec2(half_w, ch), Sense::hover());
                paint_panel(ui, rect);
                // Own top-down layout: the cards sit side by side in a horizontal row.
                let inner = rect.shrink2(vec2(14.0, 10.0));
                let layout = Layout::top_down(Align::Min);
                let mut ui = ui.new_child(UiBuilder::new().max_rect(inner).layout(layout));
                ui.label(
                    RichText::new(format!("★ {heading}"))
                        .font(bold(&ctx, 13.5))
                        .color(RED_HOVER),
                );
                ui.spacing_mut().item_spacing.y = 3.0;
                for (k, v) in rows {
                    ui.horizontal(|ui| {
                        ui.set_height(19.0);
                        ui.label(RichText::new(*k).small().color(MUTED_ON_BLACK));
                        ui.add_space((inner.left() + half_w * 0.4 - ui.cursor().left()).max(4.0));
                        ui.label(RichText::new(v).small().color(WHITE));
                    });
                }
            };
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                draw_kv_card(
                    ui,
                    t("IDENTITY & SCHEDULING"),
                    &[
                        (t("User"), user_name),
                        (t("Parent PID"), process.parent_pid.to_string()),
                        (t("Nice"), process.nice.to_string()),
                        (
                            t("CPUs allowed"),
                            process
                                .cpus_allowed_list
                                .clone()
                                .unwrap_or_else(|| t("Unavailable").into()),
                        ),
                        (
                            t("Started"),
                            format::local_timestamp(process.start_unix_seconds),
                        ),
                        (t("Runtime"), format::process_age(process.elapsed_seconds)),
                    ],
                );
                ui.add_space(14.0);
                draw_kv_card(
                    ui,
                    t("MEMORY & DISK I/O"),
                    &[
                        (t("Resident (RSS)"), format::bytes(process.resident_bytes)),
                        (t("Virtual"), format::bytes(process.virtual_bytes)),
                        (t("Threads"), process.threads.to_string()),
                        (
                            t("Read total"),
                            format_process_io(process.io_accessible, process.read_bytes, false),
                        ),
                        (
                            t("Read / sec"),
                            format_process_io(process.io_accessible, process.read_per_second, true),
                        ),
                        (
                            t("Write / sec"),
                            format_process_io(
                                process.io_accessible,
                                process.written_per_second,
                                true,
                            ),
                        ),
                    ],
                );
            });
            ui.add_space(12.0);

            // Actions + extra inspection controls card.
            let (act_rect, _) = ui.allocate_exact_size(vec2(w, 134.0), Sense::hover());
            paint_panel(ui, act_rect);
            ui.scope_builder(
                UiBuilder::new().max_rect(act_rect.shrink2(vec2(16.0, 12.0))),
                |ui| {
                    *ui.visuals_mut() = phantom_dark_visuals();
                    ui.label(
                        RichText::new(t("★ PROCESS ACTIONS"))
                            .font(bold(&ctx, 14.0))
                            .color(WHITE),
                    );
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        let allowed = can_signal_process(&process);
                        for (action, tone) in [
                            (SignalAction::Terminate, Tone::Primary),
                            (SignalAction::Stop, Tone::Secondary),
                            (SignalAction::Continue, Tone::Secondary),
                            (SignalAction::ForceKill, Tone::Primary),
                        ] {
                            if comic_button_ex(
                                ui,
                                action.label(),
                                tone,
                                allowed,
                                false,
                                Look::default(),
                            )
                            .clicked()
                            {
                                app.queue_action(action);
                            }
                        }
                    });
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        app.process_follow_controls(ui);
                        app.pss_inspection_controls(ui);
                        app.cgroup_inspection_controls(ui);
                    });
                },
            );
        });
}

/// Native Phantom Applications tab: dark obsidian comic table of current-user processes.
pub(super) fn applications(app: &mut TaskottoApp, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    paint_page_banner(
        ui,
        &ctx,
        "APPS // USER TASKS",
        "CURRENT USER LINUX PROCESSES",
    );
    let Some(snapshot) = app.snapshot.clone() else {
        ui.spinner();
        ui.label(t("Reading processes…"));
        return;
    };
    let rows: Vec<ProcessRow> = app
        .processes()
        .into_iter()
        .filter(|r| r.process.user_id == app.my_uid)
        .collect();
    let user_cpu: f32 = rows.iter().map(|r| r.process.cpu_percent).sum();
    let user_rss: u64 = rows
        .iter()
        .fold(0_u64, |acc, r| acc.saturating_add(r.process.resident_bytes));
    let mem_base = snapshot.memory.total.max(1) as f32;
    paint_kpi_strip(
        ui,
        &ctx,
        &[
            (
                t("USER TASKS"),
                format!("{}", rows.len()),
                (rows.len() as f32 / 150.0).clamp(0.0, 1.0),
            ),
            (
                t("ACTIVE CPU"),
                format!("{user_cpu:.1}%"),
                (user_cpu / 100.0).clamp(0.0, 1.0),
            ),
            (
                t("USER RSS"),
                format::bytes(user_rss),
                (user_rss as f32 / mem_base).clamp(0.0, 1.0),
            ),
        ],
    );

    let panel_h = (ui.available_height() - 56.0).max(120.0);
    let panel = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), panel_h));
    paint_panel(ui, panel);
    ui.scope_builder(
        UiBuilder::new().max_rect(panel.shrink2(vec2(10.0, 8.0))),
        |ui| {
            let w = ui.available_width();
            let col_task = (w - 300.0).max(140.0);
            let (hdr, _) = ui.allocate_exact_size(vec2(w, 26.0), Sense::hover());
            ui.painter().rect_filled(
                Rect::from_min_size(pos2(hdr.left(), hdr.bottom() - 2.0), vec2(w, 2.0)),
                0.0,
                WHITE,
            );
            paint_text(
                ui.painter(),
                t("TASK"),
                bold(&ctx, 13.0),
                WHITE,
                Align2::LEFT_CENTER,
                pos2(hdr.left() + 8.0, hdr.center().y),
                col_task,
            );
            paint_text(
                ui.painter(),
                t("STATUS"),
                bold(&ctx, 13.0),
                WHITE,
                Align2::LEFT_CENTER,
                pos2(hdr.left() + col_task + 6.0, hdr.center().y),
                90.0,
            );
            paint_text(
                ui.painter(),
                "CPU",
                bold(&ctx, 13.0),
                WHITE,
                Align2::RIGHT_CENTER,
                pos2(hdr.left() + col_task + 150.0, hdr.center().y),
                56.0,
            );
            paint_text(
                ui.painter(),
                t("MEMORY"),
                bold(&ctx, 13.0),
                WHITE,
                Align2::RIGHT_CENTER,
                pos2(hdr.left() + col_task + 230.0, hdr.center().y),
                74.0,
            );
            paint_text(
                ui.painter(),
                "PID",
                bold(&ctx, 13.0),
                WHITE,
                Align2::RIGHT_CENTER,
                pos2(hdr.right() - 8.0, hdr.center().y),
                56.0,
            );

            egui::ScrollArea::vertical()
                .id_salt("phantom-apps-scroll")
                .auto_shrink([false, false])
                .show_rows(ui, 26.0, rows.len(), |ui, range| {
                    for i in range {
                        let p = &rows[i].process;
                        let sel = app.selected == Some((p.pid, p.start_ticks));
                        let (rr, resp) = ui.allocate_exact_size(vec2(w, 26.0), Sense::click());
                        let bg = if sel {
                            RED
                        } else if resp.hovered() {
                            Color32::from_rgb(48, 16, 22)
                        } else if i % 2 == 0 {
                            BLACK
                        } else {
                            OBSIDIAN
                        };
                        ui.painter().rect_filled(rr, 0.0, bg);
                        if resp.clicked() {
                            app.selected = Some((p.pid, p.start_ticks));
                        }
                        if resp.double_clicked() {
                            app.selected = Some((p.pid, p.start_ticks));
                            app.page = Page::Details;
                        }
                        paint_text(
                            ui.painter(),
                            &p.name,
                            FontId::proportional(13.0),
                            WHITE,
                            Align2::LEFT_CENTER,
                            pos2(rr.left() + 8.0, rr.center().y),
                            col_task - 10.0,
                        );
                        paint_text(
                            ui.painter(),
                            state_name(p.state),
                            FontId::proportional(12.0),
                            if sel { WHITE } else { MUTED_ON_BLACK },
                            Align2::LEFT_CENTER,
                            pos2(rr.left() + col_task + 6.0, rr.center().y),
                            86.0,
                        );
                        paint_text(
                            ui.painter(),
                            &format!("{:.1}%", p.cpu_percent),
                            FontId::proportional(12.0),
                            WHITE,
                            Align2::RIGHT_CENTER,
                            pos2(rr.left() + col_task + 150.0, rr.center().y),
                            56.0,
                        );
                        paint_text(
                            ui.painter(),
                            &format::bytes(p.resident_bytes),
                            FontId::proportional(12.0),
                            WHITE,
                            Align2::RIGHT_CENTER,
                            pos2(rr.left() + col_task + 230.0, rr.center().y),
                            74.0,
                        );
                        paint_text(
                            ui.painter(),
                            &p.pid.to_string(),
                            FontId::proportional(12.0),
                            if sel { WHITE } else { MUTED_ON_BLACK },
                            Align2::RIGHT_CENTER,
                            pos2(rr.right() - 8.0, rr.center().y),
                            56.0,
                        );
                    }
                });
        },
    );
    ui.advance_cursor_after_rect(panel);
    ui.add_space(10.0);
    let can_act = app.selected_process().is_some_and(can_signal_process);
    ui.horizontal(|ui| {
        if comic_button_ex(
            ui,
            t("INSPECT"),
            Tone::Secondary,
            app.selected_process().is_some(),
            true,
            Look::default(),
        )
        .clicked()
        {
            app.page = Page::Details;
        }
        ui.add_space(8.0);
        if comic_button_ex(
            ui,
            t("END TASK"),
            Tone::Primary,
            can_act,
            true,
            Look::default(),
        )
        .clicked()
        {
            app.queue_action(SignalAction::Terminate);
        }
    });
}

/// Native Phantom Settings tab: dark obsidian comic panel with crisp white text
/// (eliminates the white-on-white frame from `preferences_page`).
pub(super) fn preferences(app: &mut TaskottoApp, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    paint_page_banner(ui, &ctx, "SETTINGS // CONFIG", "TASKOTTO PREFERENCES");
    let panel = ui.available_rect_before_wrap();
    if panel.height() < 60.0 {
        return;
    }
    paint_panel(ui, panel);
    ui.scope_builder(
        UiBuilder::new().max_rect(panel.shrink2(vec2(18.0, 14.0))),
        |ui| {
            *ui.visuals_mut() = phantom_dark_visuals();
            ui.spacing_mut().button_padding = vec2(10.0, 5.0);
            ui.spacing_mut().item_spacing = vec2(8.0, 7.0);
            let heading = egui::TextStyle::Heading;
            ui.style_mut().text_styles.insert(heading, bold(&ctx, 20.0));
            app.preferences_contents(ui);
        },
    );
    ui.advance_cursor_after_rect(panel);
}

#[allow(clippy::too_many_arguments)]
fn paint_outlined_text(
    painter: &egui::Painter,
    text: &str,
    font: FontId,
    color: Color32,
    outline: Color32,
    anchor: Align2,
    pos: Pos2,
    max_width: f32,
) {
    let galley = fitted(painter, text, font, max_width);
    let rect = anchor.anchor_size(pos, galley.size());
    for (ox, oy) in [
        (-1.5, 0.0),
        (1.5, 0.0),
        (0.0, -1.5),
        (0.0, 1.5),
        (-1.2, -1.2),
        (1.2, -1.2),
        (-1.2, 1.2),
        (1.2, 1.2),
    ] {
        painter.galley(rect.min + vec2(ox, oy), galley.clone(), outline);
    }
    painter.galley(rect.min, galley, color);
}

/// Cohesive Noir-Comic framed panel for tabs that reuse shared data tables/forms
/// (Users, Details, Apps, Services, Startup, App history, Settings).
pub(super) fn framed_page(
    app: &mut TaskottoApp,
    ui: &mut egui::Ui,
    title: &str,
    subtitle: &str,
    body: impl FnOnce(&mut TaskottoApp, &mut egui::Ui),
) {
    let ctx = ui.ctx().clone();
    ui.add_space(4.0);
    // Bold slanted comic header banner with crimson backing slash, speed-stripes, and star accents.
    let (head_rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
    let painter = ui.painter();
    let tag_w = (title.len() as f32 * 12.0 + 48.0).clamp(180.0, head_rect.width() * 0.65);
    let tag = Rect::from_min_size(head_rect.min + vec2(10.0, 3.0), vec2(tag_w, 32.0));
    painter.add(Shape::convex_polygon(
        slant_quad(tag.translate(vec2(-6.0, -3.0)), SKEW + 4.0),
        RED,
        Stroke::NONE,
    ));
    painter.add(Shape::convex_polygon(
        slant_quad(tag, SKEW + 4.0),
        BLACK,
        Stroke::new(2.2_f32, WHITE),
    ));
    paint_star(
        painter,
        pos2(tag.left() + 20.0, tag.center().y),
        8.0,
        RED,
        Stroke::new(1.5_f32, WHITE),
    );
    paint_outlined_text(
        painter,
        title,
        bold(&ctx, 18.0),
        WHITE,
        BLACK,
        Align2::LEFT_CENTER,
        pos2(tag.left() + 34.0, tag.center().y + 0.5),
        tag.width() - 44.0,
    );
    // Decorative trailing slanted crimson bars on the right side of the header.
    let mut sx = tag.right() + 18.0;
    for i in 0..3 {
        if sx + 16.0 > head_rect.right() - 180.0 {
            break;
        }
        let bar = Rect::from_min_size(pos2(sx, tag.top() + 6.0), vec2(10.0, 20.0));
        painter.add(Shape::convex_polygon(
            slant_quad(bar, 8.0),
            if i == 0 {
                RED
            } else {
                Color32::from_rgb(56, 56, 66)
            },
            Stroke::NONE,
        ));
        sx += 16.0;
    }
    if !subtitle.is_empty() && head_rect.width() > tag_w + 150.0 {
        paint_star(
            painter,
            pos2(head_rect.right() - 14.0, tag.center().y),
            6.5,
            BLACK,
            Stroke::new(1.2_f32, RED),
        );
        paint_text(
            painter,
            subtitle,
            bold(&ctx, 11.5),
            MUTED_ON_WHITE,
            Align2::RIGHT_CENTER,
            pos2(head_rect.right() - 28.0, tag.center().y + 0.5),
            head_rect.width() - tag_w - 58.0,
        );
    }

    ui.add_space(4.0);
    // 3-card Phantom KPI summary strip above every non-Performance tab so all
    // pages share the same visual punch as the Performance tab.
    if let Some(snapshot) = app.snapshot.clone() {
        let strip_w = ui.available_width();
        if strip_w >= 420.0 {
            let gap = 12.0;
            let cw = (strip_w - gap * 2.0) / 3.0;
            let mem_frac = snapshot.memory.used_fraction();
            let mem_pct = mem_frac * 100.0;
            let cpu_pct = snapshot.cpu_percent;
            let proc_cnt = snapshot.processes.len();
            let kpis = [
                (t("CPU LOAD"), format!("{cpu_pct:.0}%"), cpu_pct / 100.0),
                (t("MEMORY"), format!("{mem_pct:.0}%"), mem_frac),
                (
                    t("PROCESSES"),
                    format!("{proc_cnt}"),
                    (proc_cnt as f32 / 300.0).clamp(0.0, 1.0),
                ),
            ];
            let (strip_rect, _) = ui.allocate_exact_size(vec2(strip_w, 54.0), Sense::hover());
            let sp = ui.painter();
            for (i, (label, val, frac)) in kpis.iter().enumerate() {
                let x = strip_rect.left() + i as f32 * (cw + gap);
                let card = Rect::from_min_size(pos2(x, strip_rect.top() + 2.0), vec2(cw, 48.0));
                sp.add(Shape::convex_polygon(
                    slant_quad(card.translate(vec2(4.0, 4.0)), 8.0),
                    RED,
                    Stroke::NONE,
                ));
                sp.add(Shape::convex_polygon(
                    slant_quad(card, 8.0),
                    BLACK,
                    Stroke::new(2.0_f32, WHITE),
                ));
                paint_star(
                    sp,
                    pos2(card.left() + 18.0, card.center().y),
                    7.0,
                    RED,
                    Stroke::new(1.2_f32, WHITE),
                );
                paint_text(
                    sp,
                    label,
                    bold(&ctx, 10.5),
                    MUTED_ON_BLACK,
                    Align2::LEFT_CENTER,
                    pos2(card.left() + 30.0, card.top() + 14.0),
                    cw - 90.0,
                );
                paint_outlined_text(
                    sp,
                    val,
                    bold(&ctx, 18.0),
                    WHITE,
                    BLACK,
                    Align2::RIGHT_CENTER,
                    pos2(card.right() - 16.0, card.center().y - 3.0),
                    86.0,
                );
                let bar = Rect::from_min_size(
                    pos2(card.left() + 30.0, card.bottom() - 11.0),
                    vec2((cw - 48.0).max(20.0), 5.0),
                );
                sp.rect_filled(bar, 0.0, Color32::from_rgb(44, 44, 52));
                sp.rect_filled(
                    Rect::from_min_size(
                        bar.min,
                        vec2(bar.width() * frac.clamp(0.0, 1.0), bar.height()),
                    ),
                    0.0,
                    RED,
                );
            }
            ui.add_space(6.0);
        }
    }
    let panel = ui.available_rect_before_wrap();
    if panel.height() < 60.0 {
        return;
    }
    paint_panel(ui, panel);
    // Subtle corner comic stars inside the obsidian frame.
    let bg = ui.painter();
    paint_star(
        bg,
        pos2(panel.right() - 28.0, panel.bottom() - 28.0),
        18.0,
        Color32::from_rgb(34, 10, 14),
        Stroke::NONE,
    );
    paint_star(
        bg,
        pos2(panel.right() - 62.0, panel.bottom() - 18.0),
        9.0,
        Color32::from_rgb(44, 12, 16),
        Stroke::NONE,
    );
    ui.scope_builder(
        UiBuilder::new().max_rect(panel.shrink2(vec2(14.0, 12.0))),
        |ui| {
            let mut visuals = egui::Visuals::dark();
            visuals.override_text_color = Some(WHITE);
            visuals.panel_fill = BLACK;
            visuals.window_fill = BLACK;
            visuals.faint_bg_color = Color32::from_rgb(24, 24, 30);
            visuals.extreme_bg_color = Color32::from_rgb(16, 16, 20);
            visuals.striped = true;
            visuals.selection.bg_fill = RED;
            visuals.selection.stroke = Stroke::new(1.5_f32, WHITE);
            visuals.widgets.noninteractive.bg_fill = BLACK;
            visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, WHITE);
            visuals.widgets.noninteractive.bg_stroke =
                Stroke::new(1.0_f32, Color32::from_rgb(72, 72, 82));
            visuals.widgets.noninteractive.corner_radius = egui::CornerRadius::ZERO;
            visuals.widgets.inactive.bg_fill = OBSIDIAN;
            visuals.widgets.inactive.weak_bg_fill = OBSIDIAN;
            visuals.widgets.inactive.fg_stroke = Stroke::new(1.5_f32, WHITE);
            visuals.widgets.inactive.bg_stroke = Stroke::new(1.5_f32, WHITE);
            visuals.widgets.inactive.corner_radius = egui::CornerRadius::ZERO;
            visuals.widgets.hovered.bg_fill = RED;
            visuals.widgets.hovered.weak_bg_fill = RED;
            visuals.widgets.hovered.fg_stroke = Stroke::new(1.5_f32, WHITE);
            visuals.widgets.hovered.bg_stroke = Stroke::new(2.0_f32, WHITE);
            visuals.widgets.hovered.corner_radius = egui::CornerRadius::ZERO;
            visuals.widgets.active.bg_fill = RED_HOVER;
            visuals.widgets.active.weak_bg_fill = RED_HOVER;
            visuals.widgets.active.fg_stroke = Stroke::new(1.5_f32, WHITE);
            visuals.widgets.active.bg_stroke = Stroke::new(2.0_f32, WHITE);
            visuals.widgets.active.corner_radius = egui::CornerRadius::ZERO;
            *ui.visuals_mut() = visuals;
            ui.spacing_mut().button_padding = vec2(10.0, 5.0);
            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
            egui::ScrollArea::vertical()
                .id_salt(("phantom-framed-scroll", title))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    body(app, ui);
                });
        },
    );
    ui.advance_cursor_after_rect(panel);
}

/// Black card with a white outline and a black label tag; the CPU card also
/// gets a red slanted backing shape offset to the upper left.
fn draw_card(
    ui: &mut egui::Ui,
    size: egui::Vec2,
    card: Card,
    backing: bool,
    body: impl FnOnce(&mut egui::Ui),
) {
    let (outer, _) = ui.allocate_exact_size(size, Sense::hover());
    let rect = Rect::from_min_max(
        pos2(outer.left() + BACKING, outer.top() + TAG_OVERHANG + 6.0),
        pos2(outer.right() - 2.0, outer.bottom() - 2.0),
    );
    let skew = 7.0;
    let painter = ui.painter().clone();
    if backing {
        painter.add(Shape::convex_polygon(
            slant_quad(rect.translate(vec2(-BACKING, -7.0)), 14.0),
            RED,
            Stroke::NONE,
        ));
    }
    painter.add(Shape::convex_polygon(
        slant_quad(rect, skew),
        BLACK,
        Stroke::new(2.5_f32, WHITE),
    ));
    let font = bold(ui.ctx(), 13.0);
    let title = card.title();
    let galley = painter.layout_no_wrap(title.to_owned(), font.clone(), Color32::PLACEHOLDER);
    let tag = Rect::from_min_size(
        pos2(rect.left() + 12.0, rect.top() - TAG_OVERHANG),
        vec2((galley.size().x + 26.0).min(rect.width() - 28.0), 26.0),
    );
    painter.add(Shape::convex_polygon(
        slant_quad(tag, 6.0),
        BLACK,
        Stroke::new(2.0_f32, WHITE),
    ));
    paint_text(
        &painter,
        title,
        font,
        WHITE,
        Align2::CENTER_CENTER,
        tag.center(),
        tag.width() - 18.0,
    );
    let inner = Rect::from_min_max(
        pos2(rect.left() + 20.0, tag.bottom() + 4.0),
        pos2(rect.right() - 20.0, rect.bottom() - 9.0),
    );
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::top_down(Align::Min)),
        |ui| {
            ui.set_clip_rect(rect.expand(2.0).intersect(ui.clip_rect()));
            ui.visuals_mut().override_text_color = Some(WHITE);
            ui.spacing_mut().item_spacing.y = 4.0;
            body(ui);
        },
    );
}

type Run = (String, Color32);

/// One line: runs on the left, runs right-aligned on the same line.
fn runs_row(ui: &mut egui::Ui, left: &[Run], right: &[Run], size: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), size + 6.0), Sense::hover());
    let font = bold(ui.ctx(), size);
    let painter = ui.painter();
    let width_of = |runs: &[Run]| -> f32 {
        runs.iter()
            .map(|(t, _)| {
                painter
                    .layout_no_wrap(t.clone(), font.clone(), Color32::PLACEHOLDER)
                    .size()
                    .x
            })
            .sum()
    };
    let right_w = width_of(right);
    let mut x = rect.left();
    for (text, color) in left {
        let g = painter.layout_no_wrap(text.clone(), font.clone(), Color32::PLACEHOLDER);
        if x + g.size().x > rect.right() - right_w - 8.0 {
            break;
        }
        painter.galley(
            pos2(x, rect.center().y - g.size().y / 2.0),
            g.clone(),
            *color,
        );
        x += g.size().x;
    }
    let mut x = (rect.right() - right_w).max(x + 8.0);
    for (text, color) in right {
        let g = painter.layout_no_wrap(text.clone(), font.clone(), Color32::PLACEHOLDER);
        if x + g.size().x > rect.right() + 0.5 {
            break;
        }
        painter.galley(
            pos2(x, rect.center().y - g.size().y / 2.0),
            g.clone(),
            *color,
        );
        x += g.size().x;
    }
}

fn run(text: impl Into<String>, color: Color32) -> Run {
    (text.into(), color)
}

fn note_text(ui: &mut egui::Ui, text: String) {
    ui.add(egui::Label::new(RichText::new(text).size(12.0).color(MUTED_ON_BLACK)).truncate());
}

fn card_body(app: &TaskottoApp, snapshot: &Arc<Snapshot>, ui: &mut egui::Ui, card: Card) {
    match card {
        Card::Gpu => {
            let name = snapshot.main_gpu().map(gpu_name).unwrap_or_default();
            let load = snapshot.gpu_percent();
            let mut left = vec![run(
                load.map_or_else(|| "GPU: –".to_owned(), |load| format!("GPU: {load:.0}% ")),
                WHITE,
            )];
            if let Some(load) = load {
                let (word, color) = load_word(load);
                left.push(run(format!("[{word}]"), color));
            }
            runs_row(ui, &left, &[run(name, MUTED_ON_BLACK)], 15.0);
            stripe_bar(ui, load.unwrap_or(0.0) / 100.0, 20.0);
            note_text(ui, gpu_summary(snapshot));
        }
        Card::Cpu => {
            let (word, color) = load_word(snapshot.cpu_percent);
            runs_row(
                ui,
                &[
                    run(format!("CPU: {:.0}% ", snapshot.cpu_percent), WHITE),
                    run(format!("[{word}]"), color),
                ],
                &[run(
                    tf("{} LOGICAL CPUS", &[&(snapshot.logical_cpus)]),
                    MUTED_ON_BLACK,
                )],
                15.0,
            );
            let reserve = 14.0 + 16.0 + 12.0;
            let height = (ui.available_height() - reserve).max(30.0);
            let busiest = busiest_core(&app.history.cores);
            let mut series: Vec<(&VecDeque<f32>, Color32, f32, bool)> =
                vec![(&app.history.cpu, RED_HOVER, 2.0, true)];
            if !busiest.is_empty() {
                series.push((&busiest, WHITE, 1.4, false));
            }
            plot(ui, height, &series, 100.0);
            core_strip(ui, &snapshot.cores_percent);
            note_text(
                ui,
                t("Multi-core status · red total · white busiest core").to_owned(),
            );
        }
        Card::Memory => {
            runs_row(
                ui,
                &[run(
                    tf(
                        "MEMORY: {}%",
                        &[&format!("{:.0}", snapshot.memory.used_fraction() * 100.0)],
                    ),
                    WHITE,
                )],
                &[run(
                    format!(
                        "[{} / {}]",
                        format::bytes(snapshot.memory.used()),
                        format::bytes(snapshot.memory.total)
                    ),
                    MUTED_ON_BLACK,
                )],
                15.0,
            );
            stripe_bar(ui, snapshot.memory.used_fraction(), 20.0);
            let swap_used = snapshot
                .memory
                .swap_total
                .saturating_sub(snapshot.memory.swap_free);
            note_text(
                ui,
                if snapshot.memory.swap_total == 0 {
                    t("Swap: none").to_owned()
                } else {
                    tf(
                        "Swap {} / {}",
                        &[
                            &(format::bytes(swap_used)),
                            &(format::bytes(snapshot.memory.swap_total)),
                        ],
                    )
                },
            );
        }
        Card::Disk => match storage(ui.ctx(), snapshot) {
            Some((used, total)) => {
                let fraction = used as f32 / total.max(1) as f32;
                runs_row(
                    ui,
                    &[run(
                        tf("STORAGE: {}%", &[&format!("{:.0}", fraction * 100.0)]),
                        WHITE,
                    )],
                    &[run(
                        format!("[{} / {}]", format::bytes(used), format::bytes(total)),
                        MUTED_ON_BLACK,
                    )],
                    15.0,
                );
                storage_bar(ui, fraction, 20.0);
                note_text(
                    ui,
                    tf(
                        "/ · I/O read {} · write {}",
                        &[
                            &(format::rate(snapshot.rates.disk_read_per_second)),
                            &(format::rate(snapshot.rates.disk_write_per_second)),
                        ],
                    ),
                );
            }
            None => {
                runs_row(ui, &[run(t("STORAGE: UNAVAILABLE"), WHITE)], &[], 15.0);
                note_text(ui, t("The root filesystem could not be read.").to_owned());
            }
        },
        Card::Network => {
            let max = graph_max(&app.history.received, &app.history.sent);
            runs_row(
                ui,
                &[run(t("ALL INTERFACES:"), WHITE)],
                &[
                    run(t("IN "), MUTED_ON_BLACK),
                    run(format::rate(snapshot.rates.received_per_second), WHITE),
                    run(t("  |  OUT "), MUTED_ON_BLACK),
                    run(format::rate(snapshot.rates.sent_per_second), WHITE),
                ],
                14.0,
            );
            let height = (ui.available_height() - 18.0).max(36.0);
            plot(
                ui,
                height,
                &[
                    (&app.history.received, RED_HOVER, 2.0, true),
                    (&app.history.sent, WHITE, 1.4, false),
                ],
                max,
            );
            note_text(
                ui,
                tf(
                    "Red in · white out · scale {} · no loopback",
                    &[&(format::rate(max as u64))],
                ),
            );
        }
    }
}

/// Highest single-core load per sample; empty when no per-core history exists.
fn busiest_core(cores: &[VecDeque<f32>]) -> VecDeque<f32> {
    let len = cores.iter().map(VecDeque::len).min().unwrap_or(0);
    (0..len)
        .map(|i| cores.iter().map(|c| c[i]).fold(0.0, f32::max))
        .collect()
}

/// Black plot area with faint grid lines; red area+line and thin white lines.
fn plot(ui: &mut egui::Ui, height: f32, series: &[(&VecDeque<f32>, Color32, f32, bool)], max: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 0.0, Color32::from_rgb(4, 4, 6));
    for line in [0.25, 0.5, 0.75] {
        let y = rect.bottom() - rect.height() * line;
        painter.line_segment(
            [pos2(rect.left(), y), pos2(rect.right(), y)],
            Stroke::new(1.0_f32, Color32::from_white_alpha(34)),
        );
    }
    let max = max.max(1.0);
    for &(values, color, width, area) in series {
        if values.len() < 2 {
            continue;
        }
        let points = chart_points(values, rect, max);
        if area {
            let mut mesh = Mesh::default();
            let top = Color32::from_rgba_unmultiplied(217, 4, 22, 90);
            let bottom = Color32::from_rgba_unmultiplied(217, 4, 22, 14);
            for point in &points {
                mesh.colored_vertex(*point, top);
                mesh.colored_vertex(pos2(point.x, rect.bottom()), bottom);
            }
            for i in 0..(points.len() as u32 - 1) {
                let a = i * 2;
                mesh.add_triangle(a, a + 1, a + 2);
                mesh.add_triangle(a + 1, a + 3, a + 2);
            }
            painter.add(Shape::mesh(mesh));
        }
        painter.add(Shape::line(points, Stroke::new(width, color)));
    }
}

/// Wide bar: black with a white outline, red fill with diagonal white
/// stripes and a white lightning tip at the end of the fill.
fn stripe_bar(ui: &mut egui::Ui, fraction: f32, height: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 0.0, BLACK);
    let inset = rect.shrink(4.0);
    let fraction = fraction.clamp(0.0, 1.0);
    let filled = Rect::from_min_size(inset.min, vec2(inset.width() * fraction, inset.height()));
    painter.rect_filled(filled, 0.0, RED);
    let clipped = painter.with_clip_rect(filled);
    let mut x = filled.left() - filled.height();
    while x < filled.right() {
        clipped.line_segment(
            [
                pos2(x, filled.bottom()),
                pos2(x + filled.height(), filled.top()),
            ],
            Stroke::new(2.0_f32, Color32::from_white_alpha(200)),
        );
        x += 9.0;
    }
    painter.rect_stroke(
        rect,
        0.0,
        Stroke::new(2.5_f32, WHITE),
        egui::StrokeKind::Inside,
    );
    if fraction > 0.02 {
        let tip = pos2(filled.right(), rect.center().y);
        let bolt = vec![
            tip + vec2(-2.0, -rect.height() * 0.6),
            tip + vec2(6.0, -3.0),
            tip + vec2(-4.0, 3.0),
            tip + vec2(4.0, rect.height() * 0.6),
        ];
        painter.add(Shape::line(bolt.clone(), Stroke::new(6.0_f32, BLACK)));
        painter.add(Shape::line(bolt, Stroke::new(2.5_f32, WHITE)));
    }
}

/// Red used space followed by a white free segment, white outline on black.
fn storage_bar(ui: &mut egui::Ui, fraction: f32, height: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 0.0, BLACK);
    let inset = rect.shrink(4.0);
    let split = inset.left() + inset.width() * fraction.clamp(0.0, 1.0);
    painter.rect_filled(
        Rect::from_min_max(inset.min, pos2(split, inset.bottom())),
        0.0,
        RED,
    );
    painter.rect_filled(
        Rect::from_min_max(pos2(split, inset.top()), inset.right_bottom()),
        0.0,
        WHITE,
    );
    painter.rect_stroke(
        rect,
        0.0,
        Stroke::new(2.5_f32, WHITE),
        egui::StrokeKind::Inside,
    );
}

/// One small bar per logical CPU.
fn core_strip(ui: &mut egui::Ui, cores: &[f32]) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 12.0), Sense::hover());
    if cores.is_empty() {
        return;
    }
    let gap = if cores.len() > 32 { 1.0 } else { 3.0 };
    let width = ((rect.width() - gap * (cores.len() as f32 - 1.0)) / cores.len() as f32).max(2.0);
    let painter = ui.painter();
    for (index, usage) in cores.iter().enumerate() {
        let x = rect.left() + index as f32 * (width + gap);
        let bar = Rect::from_min_size(pos2(x, rect.top()), vec2(width, rect.height()));
        if bar.right() > rect.right() + 0.5 {
            break;
        }
        painter.rect_filled(bar, 0.0, Color32::from_rgb(4, 4, 6));
        let w = bar.width() * (usage / 100.0).clamp(0.0, 1.0);
        painter.rect_filled(
            Rect::from_min_size(bar.min, vec2(w, bar.height())),
            0.0,
            RED,
        );
        painter.rect_stroke(
            bar,
            0.0,
            Stroke::new(1.0_f32, WHITE),
            egui::StrokeKind::Inside,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slant_quad_leans_right_and_stays_in_bounds() {
        let rect = Rect::from_min_size(pos2(10.0, 20.0), vec2(100.0, 30.0));
        let q = slant_quad(rect, 8.0);
        assert_eq!(q.len(), 4);
        assert_eq!(q[0], pos2(18.0, 20.0));
        assert_eq!(q[2], pos2(102.0, 50.0));
        assert!(q.iter().all(|p| rect.contains(*p)));
    }

    #[test]
    fn star_has_ten_alternating_vertices() {
        let c = pos2(50.0, 50.0);
        let pts = star_points(c, 10.0);
        assert_eq!(pts.len(), 10);
        for (i, p) in pts.iter().enumerate() {
            let want = if i % 2 == 0 { 10.0 } else { 4.2 };
            assert!(((*p - c).length() - want).abs() < 0.01);
        }
        assert!(pts[0].y < c.y, "first tip points up");
    }

    #[test]
    fn labels_are_bracketed_and_uppercase() {
        assert_eq!(tab_label("Processes"), "[ PROCESSES ]");
        assert_eq!(tab_label("Network // Traffic"), "[ NETWORK // TRAFFIC ]");
        assert_eq!(page_name(Page::Networking), "Network");
    }

    #[test]
    fn title_boxes_the_second_word_of_each_half() {
        let runs = title_runs("TASK MANAGER // PERFORMANCE");
        let boxed: Vec<&str> = runs.iter().filter(|r| r.1).map(|r| r.0.as_str()).collect();
        assert_eq!(boxed, ["M", "P"]);
        let joined: String = runs.iter().map(|r| r.0.as_str()).collect();
        assert_eq!(joined, "TASK MANAGER // PERFORMANCE");
        let two = title_runs("TASK MANAGER // APP HISTORY");
        let boxed: Vec<&str> = two.iter().filter(|r| r.1).map(|r| r.0.as_str()).collect();
        assert_eq!(boxed, ["M", "H"]);
    }

    #[test]
    fn tab_plan_shortens_labels_only_when_they_cannot_fit() {
        let long = [100.0; 7];
        let short = [60.0; 7];
        assert_eq!(tab_plan(&long, &short, 30.0, 1400.0), (false, 1.0));
        let (use_short, scale) = tab_plan(&long, &short, 30.0, 700.0);
        assert!(use_short && scale > 0.69);
        let (use_short, scale) = tab_plan(&long, &short, 30.0, 900.0);
        assert!(!use_short && (0.8..1.0).contains(&scale));
    }

    #[test]
    fn load_word_follows_the_real_percentage() {
        assert_eq!(load_word(23.0).0, "NORMAL");
        assert_eq!(load_word(75.0).0, "HIGH");
        assert_eq!(load_word(95.0).0, "CRITICAL");
        assert_eq!(load_word(69.9).1, Color32::from_rgb(61, 220, 132));
        assert_eq!(load_word(80.0).1, Color32::from_rgb(255, 212, 0));
    }

    #[test]
    fn storage_matches_df_semantics() {
        assert_eq!(storage_from(0, 0, 0, 4096), None);
        // 1000 blocks, 400 free, 300 available to unprivileged users.
        let (used, usable) = storage_from(1000, 400, 300, 1).unwrap();
        assert_eq!(used, 600);
        assert_eq!(usable, 900);
        assert!(read_storage().is_some_and(|(used, total)| used <= total && total > 0));
    }

    #[test]
    fn busiest_core_takes_the_maximum_per_sample() {
        let a: VecDeque<f32> = [10.0, 80.0].into();
        let b: VecDeque<f32> = [50.0, 20.0, 99.0].into();
        let m = busiest_core(&[a, b]);
        assert_eq!(m, VecDeque::from([50.0, 80.0]));
        assert!(busiest_core(&[]).is_empty());
    }

    #[test]
    fn columns_are_contiguous_and_name_never_collapses() {
        for (width, io, user) in [
            (300.0, false, false),
            (760.0, false, true),
            (1200.0, true, true),
        ] {
            let cols = columns(width, io, user);
            let mut expected = 0.0;
            for &(_, x, w) in &cols {
                assert!((x - expected).abs() < 0.01);
                expected = x + w;
            }
            let name = cols.iter().find(|c| c.0 == Col::Name).unwrap();
            assert!(name.2 >= 140.0);
            if width >= 700.0 {
                assert!((expected - width).abs() < 0.01);
            }
        }
    }

    #[test]
    fn only_real_columns_sort() {
        assert_eq!(Col::Cpu.sort(), Some(SortBy::Cpu));
        assert_eq!(Col::Status.sort(), None);
        assert!(Col::Memory.right_aligned() && !Col::Name.right_aligned());
    }

    #[test]
    fn phantom_gating_leaves_other_looks_alone() {
        assert!(!supports(Theme::Phantom));
        assert!(caption::own_frame(Theme::Phantom));
        assert!(!caption::own_frame(Theme::Windows7));
        assert!(!caption::rounded(Theme::Phantom));
    }

    #[test]
    fn long_names_elide_with_an_ellipsis() {
        let ctx = egui::Context::default();
        let mut width = 0.0;
        let mut elided = false;
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let g = fitted(
                    ui.painter(),
                    "a-very-long-process-name-that-cannot-fit-into-the-column",
                    FontId::proportional(13.5),
                    80.0,
                );
                width = g.size().x;
                elided = g.elided;
            });
        });
        assert!(width <= 81.0, "width {width}");
        assert!(elided);
    }
}
