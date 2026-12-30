//! Asset-free macOS Activity Monitor-inspired client. The Linux sampler is
//! authoritative: unavailable macOS-only metrics are labeled, never simulated.
use super::*;
use crate::theme::ComponentPaint;
use egui::{Align2, FontId, Frame, Margin, StrokeKind};
use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Focus {
    Cpu,
    Memory,
    Energy,
    Disk,
    Network,
}

fn tabs() -> [(Page, &'static str, Focus); 5] {
    // The toolbar segment is too narrow for "Arbeitsspeicher".
    let memory = match t("Memory") {
        "Arbeitsspeicher" => "Speicher",
        other => other,
    };
    [
        (Page::Processes, "CPU", Focus::Cpu),
        (Page::Performance, memory, Focus::Memory),
        (Page::MacEnergy, t("Energy"), Focus::Energy),
        (Page::MacDisk, t("Disk"), Focus::Disk),
        (Page::Networking, t("Network"), Focus::Network),
    ]
}

fn focus(page: Page) -> Focus {
    tabs()
        .iter()
        .find(|(p, _, _)| *p == page)
        .map_or(Focus::Cpu, |(_, _, f)| *f)
}

/// Activity Monitor's unified toolbar: title, tool buttons, the CPU…Network
/// segments, search and (with Taskotto's own frame) the window buttons.
pub(super) fn topbar(app: &mut TaskottoApp, ctx: &egui::Context) {
    let paint = ComponentPaint::from_settings(&app.settings);
    let pal = paint.mac();
    let own = super::caption::own_frame(app.settings.theme);
    let fill = paint.control(pal.toolbar);
    let ink = paint.on_control(pal.toolbar, pal.ink);
    let muted = paint.on_control(pal.toolbar, pal.muted);
    egui::TopBottomPanel::top("mac-activity-toolbar")
        .exact_height(52.0)
        .show_separator_line(false)
        .frame(
            Frame::NONE
                .fill(fill)
                .corner_radius(super::caption::top_corners(app.settings.theme, ctx)),
        )
        .show(ctx, |ui| {
            if paint.control.is_some() || ThemeStyle::from_settings(&app.settings).dark {
                ui.visuals_mut().override_text_color = Some(ink);
            }
            let rect = ui.max_rect();
            if own {
                super::caption::title_area(app, ui, rect);
            }
            ui.painter().line_segment(
                [
                    rect.left_bottom() - egui::vec2(0.0, 0.5),
                    rect.right_bottom() - egui::vec2(0.0, 0.5),
                ],
                Stroke::new(1.0_f32, paint.border(pal.border)),
            );
            let cy = rect.center().y;
            // Title and subtitle, as in the original's toolbar.
            let left = rect.left() + 16.0;
            let painter = ui.painter().clone();
            painter.text(
                egui::pos2(left, cy - 7.0),
                Align2::LEFT_CENTER,
                t("Activity Monitor"),
                FontId::proportional(13.5),
                ink,
            );
            painter.text(
                egui::pos2(left, cy + 9.0),
                Align2::LEFT_CENTER,
                if app.settings.only_my_processes {
                    t("My Processes")
                } else {
                    t("All Processes")
                },
                FontId::proportional(11.0),
                muted,
            );
            let mut x = left + 128.0;
            let can_stop = app.selected_process().is_some_and(can_signal_process);
            if tool_button(ui, egui::pos2(x, cy), Tool::Stop, can_stop, ink)
                .on_hover_text(t("Quit the selected process (confirmation required)"))
                .clicked()
            {
                app.queue_action(SignalAction::Terminate);
            }
            x += 38.0;
            if tool_button(
                ui,
                egui::pos2(x, cy),
                Tool::Info,
                app.selected_process().is_some(),
                ink,
            )
            .on_hover_text(t("Inspect the selected process"))
            .clicked()
            {
                app.mac_info_open = true;
            }
            x += 38.0;
            let more = tool_button(ui, egui::pos2(x, cy), Tool::More, true, ink)
                .on_hover_text(t("View options"));
            egui::Popup::menu(&more).show(|ui| view_menu(app, ui));
            let tools_end = x + 22.0;
            // Window buttons at the right end, then the search field.
            let mut right = rect.right() - 14.0;
            if own {
                right = super::caption::mac_buttons(ui, right, cy) - 14.0;
            }
            let room = right - tools_end;
            let segments_here = app.settings.layout_mode.resolve(app.settings.theme)
                != LayoutMode::Sidebar
                && room >= 5.0 * 60.0 + 150.0;
            let search_width = if segments_here {
                (room - 5.0 * 74.0 - 40.0).clamp(130.0, 210.0)
            } else {
                (room - 20.0).clamp(110.0, 210.0)
            };
            let search = egui::Rect::from_min_max(
                egui::pos2(right - search_width, cy - 12.0),
                egui::pos2(right, cy + 12.0),
            );
            search_field(app, ui, search, &paint);
            if segments_here {
                let width = ((search.left() - tools_end - 40.0) / 5.0).clamp(60.0, 74.0);
                let total = width * 5.0;
                let centre = (rect.center().x).clamp(
                    tools_end + 20.0 + total / 2.0,
                    search.left() - 20.0 - total / 2.0,
                );
                segments(
                    app,
                    ui,
                    egui::Rect::from_center_size(egui::pos2(centre, cy), egui::vec2(total, 26.0)),
                    &paint,
                );
            }
            app.mac_segments_in_toolbar = segments_here;
        });
}

#[derive(Clone, Copy)]
enum Tool {
    Stop,
    Info,
    More,
}

/// A borderless toolbar glyph button centred at `centre`.
fn tool_button(
    ui: &mut egui::Ui,
    centre: egui::Pos2,
    tool: Tool,
    enabled: bool,
    ink: Color32,
) -> egui::Response {
    let rect = egui::Rect::from_center_size(centre, egui::vec2(34.0, 28.0));
    let id = ui.id().with(("mac-tool", tool as u8));
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let response = ui.interact(rect, id, sense);
    let painter = ui.painter();
    if enabled && response.hovered() {
        painter.rect_filled(rect, 6.0, {
            let alpha = if response.is_pointer_button_down_on() {
                30
            } else {
                16
            };
            // Light ink means a dark toolbar: lighten instead of darken.
            if ink.r() > 160 {
                Color32::from_white_alpha(alpha + 8)
            } else {
                Color32::from_black_alpha(alpha)
            }
        });
    }
    let ink = if enabled {
        ink
    } else {
        ink.gamma_multiply(0.35)
    };
    let line = Stroke::new(1.4_f32, ink);
    let c = rect.center();
    match tool {
        Tool::Stop => {
            painter.circle_stroke(c, 8.0, line);
            painter.line_segment([c + egui::vec2(-3.2, -3.2), c + egui::vec2(3.2, 3.2)], line);
            painter.line_segment([c + egui::vec2(3.2, -3.2), c + egui::vec2(-3.2, 3.2)], line);
        }
        Tool::Info => {
            painter.circle_stroke(c, 8.0, line);
            painter.circle_filled(c + egui::vec2(0.0, -4.0), 1.1, ink);
            painter.line_segment([c + egui::vec2(0.0, -1.0), c + egui::vec2(0.0, 4.5)], line);
        }
        Tool::More => {
            let c = c - egui::vec2(4.0, 0.0);
            painter.circle_stroke(c, 8.0, line);
            for dx in [-3.5, 0.0, 3.5] {
                painter.circle_filled(c + egui::vec2(dx, 0.0), 1.2, ink);
            }
            let tip = c + egui::vec2(13.0, 1.5);
            painter.line_segment([tip + egui::vec2(-2.5, -2.5), tip], line);
            painter.line_segment([tip, tip + egui::vec2(2.5, -2.5)], line);
        }
    }
    response
}

fn view_menu(app: &mut TaskottoApp, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let mut all = !app.settings.only_my_processes;
    if ui.checkbox(&mut all, t("All Processes")).changed() {
        app.settings.only_my_processes = !all;
        app.save_preferences(&ctx);
    }
    if ui
        .checkbox(
            &mut app.settings.tree_view,
            t("All Processes, Hierarchically"),
        )
        .changed()
    {
        app.save_preferences(&ctx);
    }
    if ui
        .checkbox(
            &mut app.settings.show_kernel_threads,
            t("Show kernel threads"),
        )
        .changed()
    {
        app.save_preferences(&ctx);
    }
    ui.menu_button(t("Update Frequency"), |ui| {
        if app.settings.low_overhead {
            ui.label(
                RichText::new(t("Low-overhead active: minimum 3 s actual interval"))
                    .small()
                    .weak(),
            );
        }
        for (interval, name) in [
            (500, t("Very often")),
            (1500, t("Often")),
            (5000, t("Normal")),
            (10000, t("Less often")),
        ] {
            if ui
                .selectable_label(app.settings.refresh_ms == interval, name)
                .clicked()
            {
                app.settings.refresh_ms = interval;
                app.save_preferences(&ctx);
                ui.close();
            }
        }
    });
    ui.separator();
    if ui.button(t("Preferences…")).clicked() {
        app.page = Page::Preferences;
        ui.close();
    }
}

/// The rounded search field with its magnifier.
fn search_field(
    app: &mut TaskottoApp,
    ui: &mut egui::Ui,
    rect: egui::Rect,
    paint: &ComponentPaint,
) {
    let pal = paint.mac();
    let focused = ui.memory(|memory| memory.has_focus(egui::Id::new("mac-search")));
    ui.painter()
        .rect_filled(rect, 6.0, paint.control(pal.field));
    if focused {
        ui.painter().rect_stroke(
            rect.expand(1.5),
            7.0,
            Stroke::new(3.0_f32, pal.blue.gamma_multiply(0.45)),
            StrokeKind::Outside,
        );
    }
    let ink = paint.on_control(pal.toolbar, pal.muted);
    let glass = rect.left_center() + egui::vec2(13.0, -1.0);
    ui.painter()
        .circle_stroke(glass, 4.5, Stroke::new(1.4_f32, ink));
    ui.painter().line_segment(
        [glass + egui::vec2(3.3, 3.3), glass + egui::vec2(6.8, 6.8)],
        Stroke::new(1.6_f32, ink),
    );
    let field = egui::Rect::from_min_max(
        rect.min + egui::vec2(24.0, 4.0),
        rect.max - egui::vec2(6.0, 3.0),
    );
    let response = ui.put(
        field,
        egui::TextEdit::singleline(&mut app.query)
            .id(egui::Id::new("mac-search"))
            .frame(false)
            .hint_text(t("Search"))
            .vertical_align(egui::Align::Center),
    );
    if app.focus_search {
        response.request_focus();
        app.focus_search = false;
    }
}

/// The CPU / Memory / Energy / Disk / Network segmented control.
fn segments(app: &mut TaskottoApp, ui: &mut egui::Ui, rect: egui::Rect, paint: &ComponentPaint) {
    let pal = paint.mac();
    let painter = ui.painter().clone();
    painter.rect_filled(rect, 6.0, paint.control(pal.segment_bg));
    let width = rect.width() / tabs().len() as f32;
    let active = tabs().iter().position(|(page, _, _)| *page == app.page);
    for (index, (page, name, _)) in tabs().iter().enumerate() {
        let cell = egui::Rect::from_min_size(
            rect.min + egui::vec2(width * index as f32, 0.0),
            egui::vec2(width, rect.height()),
        );
        let response = ui.interact(cell, egui::Id::new(("mac-segment", index)), Sense::click());
        let selected = active == Some(index);
        if selected {
            let pill = cell.shrink(2.0);
            painter.rect_filled(
                pill.translate(egui::vec2(0.0, 0.6)),
                5.0,
                Color32::from_black_alpha(26),
            );
            painter.rect_filled(pill, 5.0, paint.selection(pal.pill));
        } else if index > 0 && active != Some(index - 1) {
            painter.line_segment(
                [
                    cell.left_top() + egui::vec2(0.0, 6.0),
                    cell.left_bottom() - egui::vec2(0.0, 6.0),
                ],
                Stroke::new(1.0_f32, paint.border(pal.segment_border)),
            );
        }
        let color = if selected {
            paint.on_selection(pal.white, pal.ink)
        } else {
            paint.on_control(pal.toolbar, pal.ink)
        };
        painter.text(
            cell.center(),
            Align2::CENTER_CENTER,
            *name,
            FontId::proportional(12.5),
            color,
        );
        if response.clicked() {
            app.page = *page;
        }
    }
}

/// The segments in a row of their own when the toolbar is too narrow.
pub(super) fn navigation(app: &mut TaskottoApp, ctx: &egui::Context) {
    if app.mac_segments_in_toolbar {
        return;
    }
    let paint = ComponentPaint::from_settings(&app.settings);
    let pal = paint.mac();
    egui::TopBottomPanel::top("mac-activity-segments")
        .exact_height(36.0)
        .show_separator_line(false)
        .frame(Frame::NONE.fill(paint.control(pal.toolbar)))
        .show(ctx, |ui| {
            let rect = ui.max_rect();
            let total = (rect.width() - 24.0).min(5.0 * 74.0);
            segments(
                app,
                ui,
                egui::Rect::from_center_size(rect.center(), egui::vec2(total, 26.0)),
                &paint,
            );
        });
}

pub(super) fn vertical_navigation(app: &mut TaskottoApp, ctx: &egui::Context) {
    let paint = ComponentPaint::from_settings(&app.settings);
    let pal = paint.mac();
    egui::SidePanel::left("mac-custom-sidebar")
        .resizable(false)
        .exact_width(147.0)
        .frame(
            Frame::NONE
                .fill(paint.control(pal.toolbar))
                .inner_margin(Margin::symmetric(9, 12)),
        )
        .show(ctx, |ui| {
            if paint.control.is_some() || ThemeStyle::from_settings(&app.settings).dark {
                ui.visuals_mut().override_text_color = Some(paint.on_control(pal.toolbar, pal.ink));
            }
            ui.label(
                RichText::new(t("ACTIVITY"))
                    .small()
                    .strong()
                    .color(paint.on_control(pal.toolbar, pal.muted)),
            );
            ui.add_space(7.0);
            for (page, name, _) in tabs() {
                let active = app.page == page;
                let button = if paint.control.is_some() || paint.selection.is_some() {
                    egui::Button::new(RichText::new(name).color(if active {
                        paint.on_selection(pal.blue, pal.white)
                    } else {
                        paint.on_control(pal.toolbar, pal.ink)
                    }))
                    .fill(if active {
                        paint.selection(pal.blue)
                    } else {
                        paint.control(pal.toolbar)
                    })
                    .selected(active)
                } else {
                    egui::Button::new(name).selected(active)
                };
                if ui.add_sized([128.0, 33.0], button).clicked() {
                    app.page = page;
                }
                ui.add_space(2.0);
            }
            ui.separator();
            if ui.button(t("Preferences…")).clicked() {
                app.page = Page::Preferences;
            }
        });
}

pub(super) fn statusbar(app: &TaskottoApp, ctx: &egui::Context) {
    let current = focus(app.page);
    let paint = ComponentPaint::from_settings(&app.settings);
    let pal = paint.mac();
    egui::TopBottomPanel::bottom("mac-activity-summary")
        .resizable(false)
        .exact_height(133.0 * app.settings.chart_scale)
        .frame(
            Frame::NONE
                .corner_radius(super::caption::bottom_corners(app.settings.theme, ctx))
                .fill(paint.table(pal.window))
                .inner_margin(Margin::symmetric(14, 11)),
        )
        .show(ctx, |ui| {
            if paint.table.is_some() || ThemeStyle::from_settings(&app.settings).dark {
                ui.visuals_mut().override_text_color = Some(paint.on_table(pal.ink));
            }
            ui.painter().line_segment(
                [ui.max_rect().left_top(), ui.max_rect().right_top()],
                Stroke::new(1.0_f32, paint.border(pal.border)),
            );
            ui.horizontal_top(|ui| {
                let available = ui.available_width();
                let chart_width = (available * 0.33).clamp(155.0, 350.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(chart_width, 103.0 * app.settings.chart_scale),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        let label = match current {
                            Focus::Cpu => t("CPU LOAD"),
                            Focus::Memory => t("MEMORY USED"),
                            Focus::Energy => t("CPU ACTIVITY (ENERGY PROXY)"),
                            Focus::Disk => t("DISK ACTIVITY"),
                            Focus::Network => t("NETWORK ACTIVITY"),
                        };
                        ui.label(
                            RichText::new(label)
                                .size(10.0)
                                .color(paint.on_table(pal.muted))
                                .strong(),
                        );
                        let series: Vec<(&VecDeque<f32>, Color32)> = match current {
                            Focus::Cpu | Focus::Energy => vec![(&app.history.cpu, pal.blue)],
                            Focus::Memory => vec![(&app.history.memory, pal.green)],
                            Focus::Disk => vec![
                                (&app.history.disk_read, pal.blue),
                                (&app.history.disk_write, pal.orange),
                            ],
                            Focus::Network => {
                                vec![
                                    (&app.history.received, pal.blue),
                                    (&app.history.sent, pal.orange),
                                ]
                            }
                        };
                        let max = if matches!(current, Focus::Cpu | Focus::Memory | Focus::Energy) {
                            100.0
                        } else {
                            super::super::graph_max(series[0].0, series[1].0)
                        };
                        sparkline(
                            ui,
                            &series,
                            max,
                            chart_width - 2.0,
                            60.0 * app.settings.chart_scale,
                            paint,
                        );
                    },
                );
                ui.add_space(17.0);
                ui.separator();
                ui.add_space(14.0);
                if let Some(s) = &app.snapshot {
                    let stats = match current {
                        Focus::Cpu => vec![
                            (t("CPU used"), format!("{:.1}%", s.cpu_percent)),
                            (
                                t("Idle"),
                                format!("{:.1}%", 100.0 - s.cpu_percent.min(100.0)),
                            ),
                            (
                                t("Processes / threads"),
                                format!(
                                    "{} / {}",
                                    s.processes.len(),
                                    s.processes.iter().map(|p| p.threads as u64).sum::<u64>()
                                ),
                            ),
                        ],
                        Focus::Memory => vec![
                            (t("Physical Memory"), format::bytes(s.memory.total)),
                            (t("Memory Used"), format::bytes(s.memory.used())),
                            (
                                t("Swap Used"),
                                format::bytes(
                                    s.memory.swap_total.saturating_sub(s.memory.swap_free),
                                ),
                            ),
                        ],
                        Focus::Energy => vec![
                            (t("System CPU activity"), format!("{:.1}%", s.cpu_percent)),
                            (t("Energy Impact"), t("Not exposed by /proc").to_owned()),
                            (t("Active processes"), s.processes.len().to_string()),
                        ],
                        Focus::Disk => vec![
                            (
                                t("Data read/sec"),
                                format::rate(s.rates.disk_read_per_second),
                            ),
                            (
                                t("Data written/sec"),
                                format::rate(s.rates.disk_write_per_second),
                            ),
                            (t("Scope"), t("Block devices").to_owned()),
                        ],
                        Focus::Network => vec![
                            (
                                t("Data received/sec"),
                                format::rate(s.rates.received_per_second),
                            ),
                            (t("Data sent/sec"), format::rate(s.rates.sent_per_second)),
                            (t("Scope"), t("Non-loopback aggregate").to_owned()),
                        ],
                    };
                    egui::Grid::new("mac-summary-stats")
                        .num_columns(2)
                        .spacing([15.0, 8.0])
                        .show(ui, |ui| {
                            for (title, value) in stats {
                                ui.label(
                                    RichText::new(title)
                                        .size(11.0)
                                        .color(paint.on_table(pal.muted)),
                                );
                                ui.label(
                                    RichText::new(value)
                                        .size(11.0)
                                        .strong()
                                        .color(paint.on_table(pal.ink)),
                                );
                                ui.end_row();
                            }
                        });
                    // The CPU tab also carries the GPU load when there is room.
                    if current == Focus::Cpu && ui.available_width() >= 175.0 {
                        ui.add_space(14.0);
                        ui.separator();
                        ui.add_space(14.0);
                        let width = ui.available_width().min(chart_width);
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new(match s.gpu_percent() {
                                    Some(load) => tf("GPU LOAD · {}%", &[&format!("{load:.0}")]),
                                    None => t("GPU LOAD · UNAVAILABLE").to_owned(),
                                })
                                .size(10.0)
                                .color(paint.on_table(pal.muted))
                                .strong(),
                            );
                            sparkline(
                                ui,
                                &[(&app.history.gpu, pal.orange)],
                                100.0,
                                width - 2.0,
                                60.0 * app.settings.chart_scale,
                                paint,
                            );
                        });
                    }
                } else {
                    ui.spinner();
                    ui.label(t("Reading Linux activity…"));
                }
            });
        });
}

fn sparkline(
    ui: &mut egui::Ui,
    series: &[(&VecDeque<f32>, Color32)],
    max: f32,
    width: f32,
    height: f32,
    paint: ComponentPaint,
) {
    let pal = paint.mac();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width.max(115.0), height), Sense::hover());
    ui.painter().rect_filled(rect, 3.0, paint.table(pal.white));
    ui.painter().rect_stroke(
        rect,
        3.0,
        Stroke::new(1.0_f32, paint.border(pal.border)),
        StrokeKind::Inside,
    );
    for level in [0.25, 0.5, 0.75] {
        let y = rect.bottom() - rect.height() * level;
        ui.painter().line_segment(
            [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
            Stroke::new(0.5_f32, paint.border(pal.row_line)),
        );
    }
    for &(data, color) in series {
        if data.len() >= 2 {
            let points = super::super::chart_points(data, rect.shrink(2.0), max.max(1.0));
            ui.painter()
                .add(egui::Shape::line(points, Stroke::new(1.8_f32, color)));
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Column {
    Name,
    Cpu,
    CpuTime,
    Threads,
    Memory,
    Virtual,
    Pid,
    User,
    Read,
    Written,
    ReadRate,
    WriteRate,
}

impl Column {
    fn name(self) -> &'static str {
        match self {
            Self::Name => t("Process Name"),
            Self::Cpu => "% CPU",
            Self::CpuTime => t("CPU Time"),
            Self::Threads => t("Threads"),
            Self::Memory => t("Memory"),
            Self::Virtual => t("Virtual Mem"),
            Self::Pid => "PID",
            Self::User => t("User"),
            Self::Read => t("Bytes Read"),
            Self::Written => t("Bytes Written"),
            Self::ReadRate => t("Read/sec"),
            Self::WriteRate => t("Write/sec"),
        }
    }
    fn sort(self) -> Option<SortBy> {
        match self {
            Self::Name => Some(SortBy::Name),
            Self::Cpu => Some(SortBy::Cpu),
            Self::Memory => Some(SortBy::Memory),
            Self::Pid => Some(SortBy::Pid),
            Self::Read | Self::Written | Self::ReadRate | Self::WriteRate => Some(SortBy::Io),
            _ => None,
        }
    }
}

fn columns(focus: Focus, width: f32, settings: &Settings) -> Vec<(Column, f32)> {
    let mut fixed: Vec<(Column, f32)> = match focus {
        Focus::Cpu => vec![
            (Column::Cpu, 76.0),
            (Column::Threads, 75.0),
            (Column::Pid, 68.0),
        ],
        Focus::Memory => vec![
            (Column::Memory, 105.0),
            (Column::Threads, 75.0),
            (Column::Pid, 68.0),
        ],
        Focus::Energy => vec![
            (Column::Cpu, 96.0),
            (Column::Threads, 75.0),
            (Column::Pid, 68.0),
        ],
        Focus::Disk if width < 560.0 => vec![
            (Column::Read, 80.0),
            (Column::Written, 80.0),
            (Column::Pid, 64.0),
        ],
        Focus::Disk => vec![
            (Column::Read, 110.0),
            (Column::Written, 110.0),
            (Column::Pid, 68.0),
        ],
        Focus::Network => unreachable!("network has an aggregate view"),
    };
    if width >= 780.0 && focus == Focus::Cpu {
        fixed.insert(2, (Column::CpuTime, 105.0));
    }
    if width >= 830.0 && focus == Focus::Memory {
        fixed.insert(2, (Column::Virtual, 110.0));
    }
    if width >= 920.0 && focus == Focus::Disk {
        fixed.insert(2, (Column::ReadRate, 108.0));
        fixed.insert(3, (Column::WriteRate, 108.0));
    }
    if width >= 1000.0 && settings.show_user_column && focus != Focus::Disk {
        fixed.push((Column::User, 120.0));
    }
    let rest = (width - fixed.iter().map(|(_, w)| w).sum::<f32>()).max(160.0);
    let mut result = vec![(Column::Name, rest)];
    result.extend(fixed);
    result
}

fn cell(
    ui: &mut egui::Ui,
    text: &str,
    width: f32,
    row: usize,
    selected: bool,
    height: f32,
    paint: ComponentPaint,
) -> egui::Response {
    let pal = paint.mac();
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), Sense::click());
    let background = if selected {
        paint.selection(pal.selected)
    } else if response.hovered() {
        paint.hover(pal.hover)
    } else if row.is_multiple_of(2) {
        paint.table(pal.white)
    } else {
        paint.table(pal.row_alt)
    };
    ui.painter().rect_filled(rect, 0.0, background);
    ui.painter().with_clip_rect(rect.shrink(4.0)).text(
        rect.left_center() + egui::vec2(9.0, 0.0),
        Align2::LEFT_CENTER,
        text,
        FontId::proportional(12.3),
        if selected {
            paint.on_selection(pal.selected, pal.white)
        } else if response.hovered() && paint.hover.is_some() {
            crate::theme::readable_text(background)
        } else {
            paint.on_table(pal.ink)
        },
    );
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect.shrink(1.0),
            0.0,
            Stroke::new(
                1.3_f32,
                if selected {
                    pal.white
                } else {
                    paint.border(pal.blue)
                },
            ),
            StrokeKind::Inside,
        );
    }
    response
}

fn column_value(column: Column, process: &Process, app: &TaskottoApp) -> String {
    match column {
        Column::Name => process.name.clone(),
        Column::Cpu => format!("{:.1}", process.cpu_percent),
        Column::CpuTime => {
            let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) }.max(1) as u64;
            let time = process.total_ticks / hz;
            format!("{}:{:02}:{:02}", time / 3600, time / 60 % 60, time % 60)
        }
        Column::Threads => process.threads.to_string(),
        Column::Memory => format::bytes(process.resident_bytes),
        Column::Virtual => format::bytes(process.virtual_bytes),
        Column::Pid => process.pid.to_string(),
        Column::User => app
            .users
            .get(&process.user_id)
            .cloned()
            .unwrap_or_else(|| process.user_id.to_string()),
        Column::Read => {
            if process.io_accessible {
                format::bytes(process.read_bytes)
            } else {
                "N/A".into()
            }
        }
        Column::Written => {
            if process.io_accessible {
                format::bytes(process.written_bytes)
            } else {
                "N/A".into()
            }
        }
        Column::ReadRate => {
            if process.io_accessible {
                format::rate(process.read_per_second)
            } else {
                "N/A".into()
            }
        }
        Column::WriteRate => {
            if process.io_accessible {
                format::rate(process.written_per_second)
            } else {
                "N/A".into()
            }
        }
    }
}

pub(super) fn process_table(app: &mut TaskottoApp, ui: &mut egui::Ui, focus: Focus) {
    let paint = ComponentPaint::from_settings(&app.settings);
    let pal = paint.mac();
    let Some(_) = &app.snapshot else {
        ui.spinner();
        ui.label(t("Reading live Linux processes…"));
        return;
    };
    let rows = app.processes();
    let note = match focus {
        Focus::Cpu => {
            t("Linux process CPU is sampled from /proc; CPU Time is accumulated process time.")
        }
        Focus::Memory => {
            t("Memory is resident set size (RSS), not macOS compressed or private app memory.")
        }
        Focus::Energy => t(
            "Energy Impact and App Nap have no portable Linux equivalent. % CPU shows actual activity, not watts.",
        ),
        Focus::Disk => {
            t("Per-process disk data is permission-limited /proc/PID/io; N/A means unavailable.")
        }
        Focus::Network => unreachable!(),
    };
    let height = (ui.available_height() - 26.0).max(60.0);
    Frame::NONE
        .fill(paint.table(pal.white))
        .stroke(Stroke::new(1.0_f32, paint.border(pal.border)))
        .show(ui, |ui| {
            ui.set_min_height(height);
            let width = (ui.available_width() - 13.0).max(395.0);
            let specs = columns(focus, width, &app.settings);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                for &(kind, width) in &specs {
                    let title = if kind.sort().is_some_and(|s| s == app.settings.sort_by) {
                        format!(
                            "{} {}",
                            kind.name(),
                            if app.settings.descending { "v" } else { "^" }
                        )
                    } else {
                        kind.name().to_owned()
                    };
                    let (rect, response) =
                        ui.allocate_exact_size(egui::vec2(width, 27.0), Sense::click());
                    ui.painter().rect_filled(rect, 0.0, paint.table(pal.header));
                    ui.painter().line_segment(
                        [rect.left_bottom(), rect.right_bottom()],
                        Stroke::new(1.0_f32, paint.border(pal.border)),
                    );
                    ui.painter().line_segment(
                        [rect.right_top(), rect.right_bottom()],
                        Stroke::new(0.7_f32, paint.border(pal.border)),
                    );
                    ui.painter().with_clip_rect(rect.shrink(4.0)).text(
                        rect.left_center() + egui::vec2(9.0, 0.0),
                        Align2::LEFT_CENTER,
                        title,
                        FontId::proportional(11.5),
                        if paint.table.is_some() {
                            paint.on_table(pal.ink)
                        } else {
                            pal.muted
                        },
                    );
                    if response.clicked()
                        && let Some(sort) = kind.sort()
                    {
                        if app.settings.sort_by == sort {
                            app.settings.descending = !app.settings.descending;
                        } else {
                            app.settings.sort_by = sort;
                            app.settings.descending = false;
                        }
                        app.save_preferences(ui.ctx());
                    }
                }
            });
            if rows.is_empty() {
                ui.add_space(34.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new(t("No processes match the current search or filter."))
                            .color(paint.on_table(pal.ink)),
                    );
                    if ui.button(t("Clear search")).clicked() {
                        app.query.clear();
                    }
                });
                return;
            }
            let row_h = app.settings.table_row_height.unwrap_or(27.0).max(22.0);
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .max_height((height - 29.0).max(42.0))
                .show_rows(ui, row_h, rows.len(), |ui, range| {
                    for index in range {
                        let process = &rows[index].process;
                        let selected = app.selected == Some((process.pid, process.start_ticks));
                        let mut response = None;
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            for &(kind, width) in &specs {
                                let value = column_value(kind, process, app);
                                let cell_response =
                                    cell(ui, &value, width, index, selected, row_h, paint);
                                if kind == Column::Name
                                    || cell_response.clicked()
                                    || cell_response.double_clicked()
                                    || cell_response.secondary_clicked()
                                {
                                    response = Some(cell_response);
                                }
                            }
                        });
                        if let Some(response) = response {
                            let response = response.on_hover_text(&process.command);
                            if response.clicked() || response.double_clicked() {
                                app.selected = Some((process.pid, process.start_ticks));
                            }
                            if response.double_clicked() {
                                app.mac_info_open = true;
                            }
                            response.context_menu(|ui| {
                                if ui.button(t("Get Info")).clicked() {
                                    app.selected = Some((process.pid, process.start_ticks));
                                    app.mac_info_open = true;
                                    ui.close();
                                }
                                for (label, action) in [
                                    (t("Quit Process…"), SignalAction::Terminate),
                                    (t("Force Quit…"), SignalAction::ForceKill),
                                    (t("Pause Process…"), SignalAction::Stop),
                                    (t("Resume Process…"), SignalAction::Continue),
                                ] {
                                    if ui
                                        .add_enabled(
                                            can_signal_process(process),
                                            egui::Button::new(label),
                                        )
                                        .clicked()
                                    {
                                        app.selected = Some((process.pid, process.start_ticks));
                                        app.queue_action(action);
                                        ui.close();
                                    }
                                }
                            });
                        }
                    }
                });
        });
    ui.label(RichText::new(note).size(10.5).color(pal.muted));
}

pub(super) fn network_page(app: &TaskottoApp, ui: &mut egui::Ui) {
    let Some(snapshot) = &app.snapshot else {
        ui.spinner();
        ui.label(t("Reading network activity…"));
        return;
    };
    let paint = ComponentPaint::from_settings(&app.settings);
    let pal = paint.mac();
    let style = ThemeStyle::from_settings(&app.settings);
    let ink = if style.dark { style.text } else { pal.ink };
    let muted = if style.dark { style.text } else { pal.muted };
    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.label(RichText::new(t("Network Activity")).size(17.0).strong().color(ink));
        ui.label(RichText::new(t("Linux-wide non-loopback interfaces · true rate samples, not per-process networking")).small().color(muted));
        ui.add_space(11.0);
        let max = super::super::graph_max(&app.history.received, &app.history.sent);
        sparkline(ui, &[(&app.history.received, pal.blue), (&app.history.sent, pal.orange)],
            max, ui.available_width() - 5.0, ui.available_height().clamp(125.0, 310.0) * 0.62 * app.settings.chart_scale, paint);
        ui.add_space(16.0);
        egui::Grid::new("mac-network-details").num_columns(2).spacing([32.0, 12.0]).show(ui, |ui| {
            for (label, value) in [
                (t("Data received/sec"), format::rate(snapshot.rates.received_per_second)),
                (t("Data sent/sec"), format::rate(snapshot.rates.sent_per_second)),
                (t("Sample history"), app.history.received.len().to_string()),
                (t("Interfaces"), t("Aggregate, excluding loopback").to_owned()),
            ] {
                ui.label(RichText::new(label).color(muted)); ui.label(value); ui.end_row();
            }
        });
        ui.add_space(16.0);
        ui.label(RichText::new(t("Taskotto does not attribute aggregate /proc/net/dev counters to individual PIDs. Virtual adapters may double-count traffic.")).small().color(muted));
    });
}

pub(super) fn info_dialog(app: &mut TaskottoApp, ctx: &egui::Context) {
    let mut open = app.mac_info_open;
    let paint = ComponentPaint::from_settings(&app.settings);
    let pal = paint.mac();
    let ink = paint.on_table(pal.ink);
    let muted = paint.on_table(pal.muted);
    egui::Window::new(t("Process Information"))
        .id(egui::Id::new("mac-process-information"))
        .anchor(Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .default_width(485.0)
        .resizable(true)
        .open(&mut open)
        .frame(
            Frame::window(&ctx.style())
                .fill(paint.table(pal.dialog))
                .stroke(Stroke::new(1.0_f32, paint.border(pal.border)))
                .inner_margin(Margin::same(13)),
        )
        .show(ctx, |ui| {
            if paint.table.is_some() {
                ui.visuals_mut().override_text_color = Some(ink);
            }
            let Some(process) = app.selected_process().cloned() else {
                ui.label(t("The selected process has exited or is no longer available."));
                return;
            };
            ui.label(RichText::new(&process.name).size(20.0).strong().color(ink));
            let command_preview: String = process.command.chars().take(95).collect();
            let command_preview = if process.command.chars().nth(95).is_some() {
                format!("{command_preview}…")
            } else {
                command_preview
            };
            ui.label(RichText::new(command_preview).small().color(muted))
                .on_hover_text(&process.command);
            ui.separator();
            egui::Grid::new("mac-info-actual-fields")
                .num_columns(2)
                .spacing([28.0, 9.0])
                .show(ui, |ui| {
                    for (label, value) in [
                        (t("Process ID"), process.pid.to_string()),
                        (t("Parent PID"), process.parent_pid.to_string()),
                        (
                            t("User"),
                            app.users
                                .get(&process.user_id)
                                .cloned()
                                .unwrap_or_else(|| process.user_id.to_string()),
                        ),
                        (t("Status"), state_name(process.state).to_owned()),
                        ("CPU", format!("{:.1}%", process.cpu_percent)),
                        (t("Nice (leader)"), process.nice.to_string()),
                        (t("CPU affinity (leader)"), process.cpus_allowed_list.clone().unwrap_or_else(|| t("Unavailable").into())),
                        (t("Real Memory (RSS)"), format::bytes(process.resident_bytes)),
                        (t("Virtual Memory"), format::bytes(process.virtual_bytes)),
                        (t("Threads"), process.threads.to_string()),
                        (t("Running Time"), format::process_age(process.elapsed_seconds)),
                        (
                            t("Read bytes"),
                            if process.io_accessible {
                                format::bytes(process.read_bytes)
                            } else {
                                t("Unavailable").into()
                            },
                        ),
                        (
                            t("Written bytes"),
                            if process.io_accessible {
                                format::bytes(process.written_bytes)
                            } else {
                                t("Unavailable").into()
                            },
                        ),
                    ] {
                        ui.label(RichText::new(label).color(muted));
                        ui.label(value);
                        ui.end_row();
                    }
                });
            if let Some(totals) = app.snapshot.as_ref().and_then(|snapshot| {
                snapshot.tree_summary(process.pid, process.start_ticks)
            }) {
                ui.add_space(10.0);
                ui.label(RichText::new(t("Observed process tree (Linux)")).strong().color(ink));
                ui.label(tf("{} processes · {}% summed CPU · {} summed RSS", &[&(totals.process_count), &format!("{:.1}", totals.cpu_percent), &(format::bytes(totals.summed_rss_bytes))]));
                ui.label(RichText::new(t("Selected PID and visible descendants only. Summed RSS may overlap shared pages; not unique physical memory.")).small().color(muted));
            }
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(can_signal_process(&process), egui::Button::new(t("Quit…")))
                    .clicked()
                {
                    app.queue_action(SignalAction::Terminate);
                }
                if ui
                    .add_enabled(
                        can_signal_process(&process),
                        egui::Button::new(t("Force Quit…")),
                    )
                    .clicked()
                {
                    app.queue_action(SignalAction::ForceKill);
                }
            });
            ui.label(
                RichText::new(t("Linux signals require confirmation; no automatic elevation."))
                    .small()
                    .color(pal.muted),
            );
        });
    app.mac_info_open = open;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn activity_monitor_has_five_historical_sections() {
        assert_eq!(
            tabs().map(|(_, title, _)| title),
            ["CPU", "Memory", "Energy", "Disk", "Network"]
        );
    }

    #[test]
    fn responsive_report_columns_preserve_name_and_fit() {
        let settings = Settings::default();
        for section in [Focus::Cpu, Focus::Memory, Focus::Energy, Focus::Disk] {
            for width in [420.0, 650.0, 850.0, 1230.0] {
                let cells = columns(section, width, &settings);
                assert_eq!(cells[0].0, Column::Name);
                assert!(cells.iter().all(|(_, size)| *size >= 60.0));
                let total: f32 = cells.iter().map(|(_, size)| size).sum();
                assert!(
                    (total - width).abs() < 0.01,
                    "section {section:?}, width {width}: {total}"
                );
            }
        }
    }

    #[test]
    fn missing_io_is_not_reported_as_zero() {
        let process = Process {
            io_accessible: false,
            ..Default::default()
        };
        let ctx = egui::Context::default();
        let app = TaskottoApp {
            scheme_watcher: None,
            settings: Settings::default(),
            worker: Worker::start(10_000, ctx),
            snapshot: None,
            process_order_cache: RefCell::new(None),
            history: History::default(),
            history_export_path: String::new(),
            page: Page::Processes,
            performance_focus: PerformanceFocus::Cpu,
            query: String::new(),
            focus_search: false,
            frozen_sort_order: None,
            selected: None,
            pending: None,
            notification: None,
            theme_accent_input: String::new(),
            theme_surface_input: String::new(),
            theme_text_input: String::new(),
            my_uid: 1000,
            users: Default::default(),
            system_pages: SystemPages::default(),
            new_task: NewTaskDialog::default(),
            mac_info_open: false,
            frame: super::FrameState::default(),
            mac_segments_in_toolbar: false,
            ricepack_watcher: None,
            active_theme_watcher: None,
            ricepack_library: RicePackLibraryUi::default(),
        };
        assert_eq!(column_value(Column::ReadRate, &process, &app), "N/A");
    }
}
