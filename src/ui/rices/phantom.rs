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
            Col::Name => "NAME",
            Col::Status => "STATUS",
            Col::Cpu => "CPU",
            Col::Memory => "MEMORY",
            Col::Io => "I/O RATE",
            Col::User => "USER",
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

/// Tab font size and horizontal padding for the available width.
fn tab_metrics(width: f32) -> (f32, f32) {
    if width < 1000.0 {
        (11.5, 7.0)
    } else {
        (13.0, 12.0)
    }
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
    const CANDIDATES: [&str; 8] = [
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

/// Slanted comic button. `on_white` adds the hard offset shadow that lifts it
/// off the white canvas.
fn comic_button(
    ui: &mut egui::Ui,
    label: &str,
    tone: Tone,
    enabled: bool,
    on_white: bool,
) -> egui::Response {
    let font = bold(ui.ctx(), 13.0);
    let text = label.to_uppercase();
    let natural = ui
        .painter()
        .layout_no_wrap(text.clone(), font.clone(), Color32::PLACEHOLDER);
    let width = (natural.size().x + 30.0 + SKEW).min(ui.available_width().max(70.0));
    let (rect, response) = ui.allocate_exact_size(
        vec2(width, 32.0),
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
    let body = Rect::from_min_size(rect.min, rect.size() - vec2(3.0, 3.0));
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
    if response.has_focus() {
        painter.add(Shape::closed_line(
            slant_quad(body.expand(3.0), SKEW),
            Stroke::new(2.0_f32, RED),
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

// ---------------------------------------------------------------------------
// Header, menu strip and tabs
// ---------------------------------------------------------------------------

pub(super) fn topbar(app: &mut TaskottoApp, ctx: &egui::Context) {
    egui::TopBottomPanel::top("phantom-header")
        .exact_height(48.0)
        .frame(
            Frame::NONE
                .fill(BLACK)
                .inner_margin(Margin::symmetric(14, 0)),
        )
        .show(ctx, |ui| {
            let full = ui.max_rect();
            ui.painter().rect_filled(
                Rect::from_min_max(
                    pos2(full.left() - 14.0, full.bottom() - 3.0),
                    full.right_bottom() + vec2(14.0, 0.0),
                ),
                0.0,
                RED,
            );
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                let (star, _) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
                paint_star(
                    ui.painter(),
                    star.center(),
                    13.0,
                    WHITE,
                    Stroke::new(1.5_f32, RED),
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new("TASK MANAGER")
                        .font(bold(ctx, 22.0))
                        .color(WHITE),
                );
                ui.add_space(8.0);
                let tag = format!("// {}", page_name(app.page).to_uppercase());
                let font = bold(ctx, 14.0);
                let galley =
                    ui.painter()
                        .layout_no_wrap(tag.clone(), font.clone(), Color32::PLACEHOLDER);
                let max = (ui.available_width() - 240.0).max(90.0);
                let (rect, _) = ui.allocate_exact_size(
                    vec2((galley.size().x + 26.0 + SKEW).min(max), 26.0),
                    Sense::hover(),
                );
                ui.painter().add(Shape::convex_polygon(
                    slant_quad(rect, SKEW),
                    RED,
                    Stroke::new(2.0_f32, WHITE),
                ));
                paint_text(
                    ui.painter(),
                    &tag,
                    font,
                    WHITE,
                    Align2::CENTER_CENTER,
                    rect.center(),
                    rect.width() - SKEW - 12.0,
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if comic_button(ui, "Refresh", Tone::Secondary, true, false)
                        .on_hover_text("Refresh now (F5)")
                        .clicked()
                    {
                        let _ = app.worker.commands.send(Command::Refresh);
                    }
                    if ui.available_width() > 190.0 {
                        let text = match &app.snapshot {
                            Some(snapshot) => format!(
                                "CPU {:.0}%   RAM {:.0}%",
                                snapshot.cpu_percent,
                                snapshot.memory.used_fraction() * 100.0
                            ),
                            None => "READING /PROC…".to_owned(),
                        };
                        ui.add_space(8.0);
                        ui.label(RichText::new(text).font(bold(ctx, 13.0)).color(WHITE));
                    }
                });
            });
        });
    egui::TopBottomPanel::top("phantom-menu")
        .frame(
            Frame::NONE
                .fill(BLACK)
                .inner_margin(Margin::symmetric(14, 2)),
        )
        .show(ctx, |ui| {
            ui.visuals_mut().override_text_color = Some(WHITE);
            let widgets = &mut ui.visuals_mut().widgets;
            widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
            widgets.inactive.bg_fill = Color32::TRANSPARENT;
            widgets.inactive.bg_stroke = Stroke::NONE;
            widgets.hovered.weak_bg_fill = RED_HOVER;
            widgets.open.weak_bg_fill = RED;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                chrome::menus(app, ui, ctx, true);
            });
        });
}

const TABS: [(Page, &str); 7] = [
    (Page::Applications, "Applications"),
    (Page::Processes, "Processes"),
    (Page::Performance, "Performance"),
    (Page::Networking, "Network"),
    (Page::Users, "Users"),
    (Page::Details, "Details"),
    (Page::Preferences, "Preferences"),
];

pub(super) fn navigation(app: &mut TaskottoApp, ctx: &egui::Context) {
    egui::TopBottomPanel::top("phantom-tabs")
        .frame(Frame::NONE.fill(WHITE).inner_margin(Margin {
            left: 14,
            right: 14,
            top: 10,
            bottom: 0,
        }))
        .show(ctx, |ui| {
            let (size, pad) = tab_metrics(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                for (page, name) in TABS {
                    let selected = app.page == page;
                    let label = tab_label(name);
                    let font = bold(ctx, size);
                    let galley = ui.painter().layout_no_wrap(
                        label.clone(),
                        font.clone(),
                        Color32::PLACEHOLDER,
                    );
                    let (rect, response) = ui.allocate_exact_size(
                        vec2(galley.size().x + pad * 2.0 + SKEW, 30.0),
                        Sense::click(),
                    );
                    response.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::WidgetType::SelectableLabel,
                            true,
                            selected,
                            label.clone(),
                        )
                    });
                    let fill = if selected {
                        RED
                    } else if response.hovered() {
                        RED_HOVER
                    } else {
                        BLACK
                    };
                    let painter = ui.painter();
                    painter.add(Shape::convex_polygon(
                        slant_quad(rect.shrink(1.0), SKEW),
                        fill,
                        Stroke::new(2.0_f32, WHITE),
                    ));
                    // A white rim inside the black fill keeps the border visible on white.
                    painter.add(Shape::closed_line(
                        slant_quad(rect.shrink2(vec2(5.0, 4.0)), SKEW - 3.0),
                        Stroke::new(1.0_f32, WHITE),
                    ));
                    if response.has_focus() {
                        painter.add(Shape::closed_line(
                            slant_quad(rect.expand(2.0), SKEW),
                            Stroke::new(2.0_f32, RED),
                        ));
                    }
                    paint_text(
                        painter,
                        &label,
                        font,
                        WHITE,
                        Align2::CENTER_CENTER,
                        rect.center() + vec2(SKEW * 0.0, 0.0),
                        rect.width() - 8.0,
                    );
                    if selected {
                        paint_star(
                            painter,
                            rect.right_top() + vec2(1.0, 0.0),
                            7.5,
                            WHITE,
                            Stroke::new(1.5_f32, BLACK),
                        );
                    }
                    if response.clicked() {
                        app.page = page;
                    }
                }
            });
            ui.add_space(6.0);
            let (rule, _) = ui.allocate_exact_size(vec2(ui.available_width(), 3.0), Sense::hover());
            ui.painter().rect_filled(rule, 0.0, BLACK);
        });
}

// ---------------------------------------------------------------------------
// Processes
// ---------------------------------------------------------------------------

pub(super) fn processes(app: &mut TaskottoApp, ui: &mut egui::Ui) {
    ui.horizontal_wrapped(|ui| {
        let search = ui.add_sized(
            [ui.available_width().min(320.0), 30.0],
            egui::TextEdit::singleline(&mut app.query)
                .hint_text("Search name, command, PID, user…"),
        );
        if app.focus_search {
            search.request_focus();
            app.focus_search = false;
        }
        egui::ComboBox::from_id_salt("sort")
            .selected_text(format!("Sort: {}", app.settings.sort_by.label()))
            .show_ui(ui, |ui| {
                for sort in SortBy::ALL {
                    if ui
                        .selectable_value(&mut app.settings.sort_by, sort, sort.label())
                        .changed()
                    {
                        app.save_preferences(ui.ctx());
                    }
                }
            });
        if ui
            .button(if app.settings.descending {
                "DESC"
            } else {
                "ASC"
            })
            .on_hover_text("Reverse sort")
            .clicked()
        {
            app.settings.descending = !app.settings.descending;
            app.save_preferences(ui.ctx());
        }
        if ui
            .selectable_label(app.frozen_sort_order.is_some(), "Freeze order")
            .on_hover_text(
                "Keep the current visible order as CPU and memory values change; Ctrl+Shift+Space",
            )
            .clicked()
        {
            app.set_sort_frozen(app.frozen_sort_order.is_none());
        }
        if ui
            .selectable_label(app.settings.tree_view, "Tree")
            .clicked()
        {
            app.settings.tree_view = !app.settings.tree_view;
            app.save_preferences(ui.ctx());
        }
    });
    ui.add_space(8.0);
    let rows = app.processes();
    if app.snapshot.is_none() {
        ui.spinner();
        ui.label("Loading process information…");
        return;
    }
    let table = ui.available_rect_before_wrap();
    if table.height() < 40.0 {
        return;
    }
    ui.painter().rect_filled(table, 0.0, BLACK);
    ui.scope_builder(UiBuilder::new().max_rect(table), |ui| {
        ui.visuals_mut().override_text_color = Some(WHITE);
        table_body(app, ui, &rows);
    });
    ui.advance_cursor_after_rect(table);
}

fn table_body(app: &mut TaskottoApp, ui: &mut egui::Ui, rows: &[ProcessRow]) {
    let ctx = ui.ctx().clone();
    let inner = ui.max_rect().shrink2(vec2(8.0, 0.0));
    let scroll = ui.spacing().scroll.allocated_width();
    let width = ui.available_width() - 16.0 - scroll;
    let show_io = app.settings.show_io_column && width >= 780.0;
    let show_user = app.settings.show_user_column && width >= 560.0;
    let cols = columns(width, show_io, show_user);
    let head_font = bold(&ctx, 12.0);

    // Header row with the sort indicator.
    let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
    ui.painter().rect_filled(
        Rect::from_min_size(
            pos2(head.left(), head.bottom() - 2.0),
            vec2(head.width(), 2.0),
        ),
        0.0,
        WHITE,
    );
    for &(col, x, w) in &cols {
        let cell = Rect::from_min_size(pos2(inner.left() + x, head.top()), vec2(w, 28.0));
        let sorted = col.sort() == Some(app.settings.sort_by);
        let mut response = None;
        if let Some(sort) = col.sort() {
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
                    Stroke::new(2.0_f32, RED),
                    egui::StrokeKind::Inside,
                );
            }
            response = Some(r.on_hover_text("Sort by this column"));
        }
        let hot = response.as_ref().is_some_and(|r| r.hovered());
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
        ui.add_space(30.0);
        ui.vertical_centered(|ui| {
            ui.label(
                RichText::new("NO MATCHING PROCESSES")
                    .font(bold(&ctx, 16.0))
                    .color(WHITE),
            );
            ui.label(
                RichText::new("Try another search or change the filters in Preferences.")
                    .color(MUTED_ON_BLACK),
            );
            if ui.button("Clear search").clicked() {
                app.query.clear();
            }
        });
        return;
    }

    let default_height = if app.settings.density == Density::Compact {
        24.0
    } else {
        30.0
    };
    let height = app
        .settings
        .table_row_height
        .unwrap_or(default_height)
        .clamp(20.0, 48.0);
    let font = FontId::proportional(13.5);
    egui::ScrollArea::vertical()
        .id_salt("phantom-processes")
        .auto_shrink([false, false])
        .show_rows(ui, height, rows.len(), |ui, range| {
            for row in &rows[range] {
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
                } else {
                    painter.rect_filled(
                        Rect::from_min_size(
                            pos2(rect.left(), rect.bottom() - 1.0),
                            vec2(rect.width(), 1.0),
                        ),
                        0.0,
                        Color32::from_white_alpha(70),
                    );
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
                            let prefix = if row.depth == 0 {
                                String::new()
                            } else {
                                format!("{}↳ ", "  ".repeat(row.depth.min(10)))
                            };
                            format!("{prefix}{}", p.name)
                        }
                        Col::Status => state_name(p.state).to_uppercase(),
                        Col::Cpu => format!("{:.1}%", p.cpu_percent),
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
            }
        });
}

const RED_HOVER_ON_BLACK: Color32 = Color32::from_rgb(255, 92, 106);

/// Bottom action bar of the processes page.
pub(super) fn statusbar(app: &mut TaskottoApp, ctx: &egui::Context) {
    egui::TopBottomPanel::bottom("phantom-actions")
        .frame(Frame::NONE.fill(WHITE).inner_margin(Margin {
            left: 14,
            right: 14,
            top: 8,
            bottom: 10,
        }))
        .show(ctx, |ui| {
            let (rule, _) = ui.allocate_exact_size(vec2(ui.available_width(), 3.0), Sense::hover());
            ui.painter().rect_filled(rule, 0.0, BLACK);
            ui.add_space(8.0);
            let signal = app.selected_process().is_some_and(can_signal_process);
            let selected = app.selected_process().is_some();
            let summary = app
                .selected_process()
                .map(|p| format!("PID {} · {}", p.pid, p.name))
                .unwrap_or_else(|| "SELECT A PROCESS".to_owned());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                if comic_button(ui, "End task", Tone::Primary, signal, true)
                    .on_hover_text("Ask the selected process to exit (SIGTERM)")
                    .clicked()
                {
                    app.queue_action(SignalAction::Terminate);
                }
                if comic_button(ui, "Kill", Tone::Primary, signal, true)
                    .on_hover_text("Force kill the selected process (SIGKILL)")
                    .clicked()
                {
                    app.queue_action(SignalAction::ForceKill);
                }
                if comic_button(ui, "Details", Tone::Secondary, selected, true).clicked() {
                    app.page = Page::Details;
                }
                if comic_button(ui, "Resource view", Tone::Secondary, true, true)
                    .on_hover_text("Open the performance view")
                    .clicked()
                {
                    app.page = Page::Performance;
                }
                let shown = ui.available_width();
                if shown > 90.0 {
                    ui.allocate_ui_with_layout(
                        vec2(shown, 32.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(summary)
                                        .font(bold(ctx, 12.5))
                                        .color(MUTED_ON_WHITE),
                                )
                                .truncate(),
                            );
                        },
                    );
                }
            });
        });
}

// ---------------------------------------------------------------------------
// Performance
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
enum Card {
    Cpu,
    Memory,
    Disk,
    Network,
}

impl Card {
    fn title(self) -> &'static str {
        match self {
            Card::Cpu => "CPU USAGE",
            Card::Memory => "RAM / MEMORY",
            Card::Disk => "DISK I/O",
            Card::Network => "NETWORK ACTIVITY",
        }
    }
}

const CARD_HEIGHT: f32 = 226.0;
const SHADOW: f32 = 4.0;
const TAG_OVERHANG: f32 = 13.0;

pub(super) fn performance(app: &mut TaskottoApp, ui: &mut egui::Ui) {
    ui.label(
        RichText::new("PERFORMANCE")
            .font(bold(ui.ctx(), 20.0))
            .color(BLACK),
    );
    ui.label(
        RichText::new("LIVE SYSTEM ACTIVITY · LAST 120 SAMPLES")
            .font(bold(ui.ctx(), 11.5))
            .color(MUTED_ON_WHITE),
    );
    ui.add_space(6.0);
    let Some(snapshot) = app.snapshot.clone() else {
        ui.spinner();
        return;
    };
    egui::ScrollArea::vertical()
        .id_salt("phantom-performance")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let avail = ui.available_width() - 4.0;
            let gap = 20.0;
            let per_row = if avail >= 680.0 { 2 } else { 1 };
            let card_w = (avail - gap * (per_row as f32 - 1.0)) / per_row as f32;
            let cards = [Card::Cpu, Card::Memory, Card::Disk, Card::Network];
            for chunk in cards.chunks(per_row) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing = vec2(gap, 0.0);
                    for &card in chunk {
                        draw_card(ui, vec2(card_w, CARD_HEIGHT), card.title(), |ui| {
                            card_body(app, &snapshot, ui, card);
                        });
                    }
                });
                ui.add_space(8.0);
            }
            ui.add_space(6.0);
            ui.label(
                RichText::new("The first sample has no rate baseline. Network totals can include virtual interfaces; disk data represents block-layer traffic, not filesystem-only I/O.")
                    .small()
                    .color(MUTED_ON_WHITE),
            );
            ui.add_space(14.0);
            app.gpu_telemetry_ui(ui);
            ui.add_space(14.0);
            app.power_telemetry_ui(ui);
            ui.add_space(14.0);
            app.pressure_telemetry_ui(ui);
        });
}

/// The network page: one wide activity card with the same real data.
pub(super) fn networking(app: &mut TaskottoApp, ui: &mut egui::Ui) {
    let Some(snapshot) = app.snapshot.clone() else {
        ui.spinner();
        ui.label("Reading network activity…");
        return;
    };
    ui.add_space(4.0);
    let width = ui.available_width() - 4.0;
    let height = (ui.available_height() - 60.0).clamp(CARD_HEIGHT, 380.0);
    draw_card(ui, vec2(width, height), Card::Network.title(), |ui| {
        card_body(app, &snapshot, ui, Card::Network);
    });
    ui.add_space(10.0);
    ui.label(
        RichText::new("All non-loopback interfaces, bytes per second. Virtual interfaces can double-count traffic; link speed and connection state are not inferred from byte counters.")
            .small()
            .color(MUTED_ON_WHITE),
    );
}

/// Obsidian card with white outline, hard black shadow and a black tag.
fn draw_card(ui: &mut egui::Ui, size: egui::Vec2, title: &str, body: impl FnOnce(&mut egui::Ui)) {
    let (outer, _) = ui.allocate_exact_size(size, Sense::hover());
    let card = Rect::from_min_max(
        pos2(outer.left(), outer.top() + TAG_OVERHANG),
        pos2(outer.right() - SHADOW, outer.bottom() - SHADOW),
    );
    let skew = 6.0;
    let painter = ui.painter().clone();
    painter.add(Shape::convex_polygon(
        slant_quad(card.translate(vec2(SHADOW, SHADOW)), skew),
        BLACK,
        Stroke::NONE,
    ));
    painter.add(Shape::convex_polygon(
        slant_quad(card, skew),
        OBSIDIAN,
        Stroke::new(2.0_f32, WHITE),
    ));
    let font = bold(ui.ctx(), 13.0);
    let galley = painter.layout_no_wrap(title.to_owned(), font.clone(), Color32::PLACEHOLDER);
    let tag = Rect::from_min_size(
        pos2(card.left() + 14.0, outer.top()),
        vec2((galley.size().x + 26.0).min(card.width() - 28.0), 26.0),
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
        pos2(card.left() + 18.0, tag.bottom() + 8.0),
        pos2(card.right() - 18.0, card.bottom() - 10.0),
    );
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::top_down(Align::Min)),
        |ui| {
            ui.set_clip_rect(card.intersect(ui.clip_rect()));
            ui.visuals_mut().override_text_color = Some(WHITE);
            ui.spacing_mut().item_spacing.y = 4.0;
            body(ui);
        },
    );
}

fn value_text(ui: &mut egui::Ui, text: String) {
    ui.add(
        egui::Label::new(RichText::new(text).font(bold(ui.ctx(), 15.0)).color(WHITE)).truncate(),
    );
}

fn note_text(ui: &mut egui::Ui, text: String) {
    ui.add(egui::Label::new(RichText::new(text).size(11.5).color(MUTED_ON_BLACK)).truncate());
}

fn card_body(app: &TaskottoApp, snapshot: &Snapshot, ui: &mut egui::Ui, card: Card) {
    match card {
        Card::Cpu => {
            value_text(
                ui,
                format!(
                    "CPU: {:.1}%  ·  {} LOGICAL CPUS",
                    snapshot.cpu_percent, snapshot.logical_cpus
                ),
            );
            let reserve = 22.0 + 16.0 + 18.0;
            let height = (ui.available_height() - reserve).max(36.0);
            plot(ui, height, &[(&app.history.cpu, RED, 2.5, true)], 100.0);
            core_strip(ui, &snapshot.cores_percent);
            note_text(
                ui,
                format!("UPTIME {}", format::duration(snapshot.uptime_seconds)),
            );
        }
        Card::Memory => {
            value_text(
                ui,
                format!("MEMORY: {:.1}%", snapshot.memory.used_fraction() * 100.0),
            );
            usage_bar(ui, snapshot.memory.used_fraction(), 22.0);
            note_text(
                ui,
                format!(
                    "{} USED / {} TOTAL",
                    format::bytes(snapshot.memory.used()),
                    format::bytes(snapshot.memory.total)
                ),
            );
            let swap_used = snapshot
                .memory
                .swap_total
                .saturating_sub(snapshot.memory.swap_free);
            note_text(
                ui,
                if snapshot.memory.swap_total == 0 {
                    "SWAP: NONE".to_owned()
                } else {
                    format!(
                        "SWAP {} / {}",
                        format::bytes(swap_used),
                        format::bytes(snapshot.memory.swap_total)
                    )
                },
            );
            let height = (ui.available_height() - 2.0).max(30.0);
            plot(ui, height, &[(&app.history.memory, RED, 2.5, true)], 100.0);
        }
        Card::Disk => {
            let max = graph_max(&app.history.disk_read, &app.history.disk_write);
            value_text(
                ui,
                format!(
                    "READ {}  |  WRITE {}",
                    format::rate(snapshot.rates.disk_read_per_second),
                    format::rate(snapshot.rates.disk_write_per_second)
                ),
            );
            let height = (ui.available_height() - 20.0).max(36.0);
            plot(
                ui,
                height,
                &[
                    (&app.history.disk_read, RED, 2.5, true),
                    (&app.history.disk_write, WHITE, 1.2, false),
                ],
                max,
            );
            note_text(
                ui,
                format!(
                    "RED READ · WHITE WRITE · SCALE {} · BLOCK LAYER",
                    format::rate(max as u64)
                ),
            );
        }
        Card::Network => {
            let max = graph_max(&app.history.received, &app.history.sent);
            value_text(
                ui,
                format!(
                    "IN {}  |  OUT {}",
                    format::rate(snapshot.rates.received_per_second),
                    format::rate(snapshot.rates.sent_per_second)
                ),
            );
            let height = (ui.available_height() - 20.0).max(36.0);
            plot(
                ui,
                height,
                &[
                    (&app.history.received, RED, 2.5, true),
                    (&app.history.sent, WHITE, 1.2, false),
                ],
                max,
            );
            note_text(
                ui,
                format!(
                    "RED IN · WHITE OUT · SCALE {} · NO LOOPBACK",
                    format::rate(max as u64)
                ),
            );
        }
    }
}

/// Black plot area with faint grid lines; red area+line and thin white lines.
fn plot(ui: &mut egui::Ui, height: f32, series: &[(&VecDeque<f32>, Color32, f32, bool)], max: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 0.0, BLACK);
    for line in [0.25, 0.5, 0.75] {
        let y = rect.bottom() - rect.height() * line;
        painter.line_segment(
            [pos2(rect.left(), y), pos2(rect.right(), y)],
            Stroke::new(1.0_f32, Color32::from_white_alpha(38)),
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
            let fill = Color32::from_rgba_unmultiplied(217, 4, 22, 90);
            for point in &points {
                mesh.colored_vertex(*point, fill);
                mesh.colored_vertex(
                    pos2(point.x, rect.bottom()),
                    Color32::from_rgba_unmultiplied(217, 4, 22, 20),
                );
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
    painter.rect_stroke(
        rect,
        0.0,
        Stroke::new(1.0_f32, Color32::from_white_alpha(120)),
        egui::StrokeKind::Inside,
    );
}

/// Red fill on black with a white outline.
fn usage_bar(ui: &mut egui::Ui, fraction: f32, height: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 0.0, BLACK);
    let inset = rect.shrink(3.0);
    let filled = Rect::from_min_size(
        inset.min,
        vec2(inset.width() * fraction.clamp(0.0, 1.0), inset.height()),
    );
    painter.rect_filled(filled, 0.0, RED);
    painter.rect_stroke(
        rect,
        0.0,
        Stroke::new(2.0_f32, WHITE),
        egui::StrokeKind::Inside,
    );
}

/// One small bar per logical CPU.
fn core_strip(ui: &mut egui::Ui, cores: &[f32]) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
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
        painter.rect_filled(bar, 0.0, BLACK);
        let h = bar.height() * (usage / 100.0).clamp(0.0, 1.0);
        painter.rect_filled(
            Rect::from_min_max(pos2(bar.left(), bar.bottom() - h), bar.right_bottom()),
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
        assert_eq!(tab_label("App history"), "[ APP HISTORY ]");
        assert_eq!(page_name(Page::Networking), "Network");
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
            assert_eq!(cols.iter().any(|c| c.0 == Col::Io), io);
            assert_eq!(cols.iter().any(|c| c.0 == Col::User), user);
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
        assert_eq!(tab_metrics(800.0).0, 11.5);
        assert_eq!(tab_metrics(1400.0).0, 13.0);
    }

    #[test]
    fn long_names_elide_with_an_ellipsis() {
        let ctx = egui::Context::default();
        let mut width = 0.0;
        let mut text = String::new();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let g = fitted(
                    ui.painter(),
                    "a-very-long-process-name-that-cannot-fit-into-the-column",
                    FontId::proportional(13.5),
                    80.0,
                );
                width = g.size().x;
                text = g.elided.to_string();
            });
        });
        assert!(width <= 81.0, "width {width}");
        assert_eq!(text, "true");
    }
}
