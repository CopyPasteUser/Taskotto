use super::*;
use crate::theme::{ComponentPaint, readable_text};
use egui::{Align2, FontId, Rect, StrokeKind};

#[derive(Clone, Copy)]
enum Column {
    Name,
    Pid,
    Cpu,
    Memory,
    Io,
    User,
}

impl Column {
    fn sort(self) -> Option<SortBy> {
        match self {
            Self::Name => Some(SortBy::Name),
            Self::Pid => Some(SortBy::Pid),
            Self::Cpu => Some(SortBy::Cpu),
            Self::Memory => Some(SortBy::Memory),
            Self::Io => Some(SortBy::Io),
            Self::User => None,
        }
    }
}

struct TableColumns {
    columns: Vec<(Column, f32)>,
    width: f32,
}

impl TableColumns {
    fn new(available: f32, settings: &Settings) -> Self {
        let available = available.max(390.0);
        let xp = settings.theme == Theme::XpLuna;
        // XP uses a fixed-width report-view header. The list itself fills the
        // window, but stretching "Image Name" across a large monitor would
        // look unlike the classic Win32 control.
        let width = if xp { available.min(800.0) } else { available };
        let min_io_width = if xp { 840.0 } else { 875.0 };
        let min_user_width = if xp { 700.0 } else { 1040.0 };
        let mut columns = vec![
            (Column::Pid, if xp { 65.0 } else { 75.0 }),
            (Column::Cpu, if xp { 62.0 } else { 104.0 }),
            (Column::Memory, if xp { 113.0 } else { 126.0 }),
        ];
        if settings.show_io_column && available >= min_io_width {
            columns.push((Column::Io, if xp { 115.0 } else { 133.0 }));
        }
        if settings.show_user_column && available >= min_user_width {
            columns.push((Column::User, if xp { 120.0 } else { 128.0 }));
        }
        let other: f32 = columns.iter().map(|(_, w)| w).sum();
        columns.insert(0, (Column::Name, (width - other).max(140.0)));
        Self { columns, width }
    }

    fn cells(&self, rect: Rect) -> impl Iterator<Item = (Column, Rect)> + '_ {
        let mut x = rect.left();
        self.columns.iter().map(move |&(column, width)| {
            let cell =
                Rect::from_min_size(egui::pos2(x, rect.top()), egui::vec2(width, rect.height()));
            x += width;
            (column, cell)
        })
    }
}

enum Entry {
    Section(&'static str, usize),
    Process(ProcessRow),
}

fn grouped_rows(app: &TaskottoApp, rows: Vec<ProcessRow>) -> Vec<Entry> {
    if app.page == Page::Details || is_xp(app) || app.settings.tree_view {
        return rows.into_iter().map(Entry::Process).collect();
    }
    // Windows 10-style sectioning with truthful Linux semantics. Grouping by
    // owner is reliable; pretending to know which processes own GUI windows is not.
    let (owned, rest): (Vec<_>, Vec<_>) = rows
        .into_iter()
        .partition(|row| row.process.user_id == app.my_uid);
    let mut entries = Vec::with_capacity(owned.len() + rest.len() + 2);
    if !owned.is_empty() {
        entries.push(Entry::Section(t("User processes"), owned.len()));
        entries.extend(owned.into_iter().map(Entry::Process));
    }
    if !rest.is_empty() {
        entries.push(Entry::Section(t("Other processes"), rest.len()));
        entries.extend(rest.into_iter().map(Entry::Process));
    }
    entries
}

pub(super) fn page(app: &mut TaskottoApp, ui: &mut egui::Ui) {
    let xp = is_xp(app);
    let paint = ComponentPaint::from_settings(&app.settings);
    let ten = paint.ten();
    // Windows 10's Processes tab and XP's report view begin directly with
    // the column headers. The large heading belongs to Performance, not here.
    // Both historical task managers show their table immediately. Keep the
    // extra Linux search available with Ctrl+F / View rather than inserting a
    // permanent toolbar that changes the silhouette of either application.
    if app.focus_search || !app.query.is_empty() {
        ui.horizontal(|ui| {
            let search = ui.add_sized(
                [ui.available_width().min(300.0), 24.0],
                egui::TextEdit::singleline(&mut app.query)
                    .hint_text(t("Filter processes (Ctrl+F)")),
            );
            if app.focus_search {
                search.request_focus();
                app.focus_search = false;
            }
            if ui.small_button(t("Clear ×")).clicked() {
                app.query.clear();
            }
        });
    }
    ui.add_space(if xp { 2.0 } else { 5.0 });
    if app.snapshot.is_none() {
        ui.spinner();
        ui.label(t("Loading Linux process information…"));
        return;
    }
    let rows = app.processes();
    if rows.is_empty() {
        egui::Frame::new()
            .fill(paint.table(ten.table))
            .stroke(Stroke::new(1.0_f32, paint.border(ten.border_strong)))
            .show(ui, |ui| {
                ui.set_min_height((ui.available_height() - 12.0).max(100.0));
                ui.add_space(32.0);
                ui.vertical_centered(|ui| {
                    ui.colored_label(paint.on_table(ten.ink), t("No matching processes"));
                    if ui.button(t("Clear filter")).clicked() {
                        app.query.clear();
                    }
                });
            });
        return;
    }
    let footer_height = if xp { 32.0 } else { 0.0 };
    let table_height = (ui.available_height() - footer_height - 6.0).max(100.0);
    egui::Frame::new()
        .fill(paint.table(ten.table))
        .stroke(Stroke::new(
            1.0_f32,
            paint.border(if xp {
                Color32::from_rgb(128, 128, 128)
            } else {
                ten.border
            }),
        ))
        .show(ui, |ui| {
            ui.set_min_height(table_height);
            let layout = TableColumns::new(ui.available_width() - 14.0, &app.settings);
            header(app, ui, &layout, paint);
            let entries = grouped_rows(app, rows);
            let row_height = app
                .settings
                .table_row_height
                .unwrap_or(if xp { 21.0 } else { 33.0 });
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .max_height((table_height - if xp { 25.0 } else { 66.0 }).max(60.0))
                .show_rows(ui, row_height, entries.len(), |ui, range| {
                    for index in range {
                        match &entries[index] {
                            Entry::Section(label, count) => {
                                section(ui, &layout, label, *count, row_height, paint)
                            }
                            Entry::Process(row) => {
                                process_row(app, ui, &layout, row, index, row_height, paint)
                            }
                        }
                    }
                });
        });
    if xp {
        ui.add_space(4.0);
        let mut all_users = !app.settings.only_my_processes;
        if ui
            .checkbox(&mut all_users, t("Show processes from all users"))
            .changed()
        {
            app.settings.only_my_processes = !all_users;
            app.save_preferences(ui.ctx());
        }
    }
}

fn header(app: &mut TaskottoApp, ui: &mut egui::Ui, layout: &TableColumns, paint: ComponentPaint) {
    let xp = is_xp(app);
    let ten = paint.ten();
    let details = app.page == Page::Details;
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(layout.width, if xp || details { 23.0 } else { 65.0 }),
        Sense::hover(),
    );
    ui.painter().rect_filled(rect, 0.0, paint.table(ten.table));
    for (column, cell) in layout.cells(rect) {
        let painter = ui.painter();
        if xp {
            painter.rect_stroke(
                cell,
                0.0,
                Stroke::new(1.0_f32, paint.border(Color32::from_rgb(169, 167, 153))),
                StrokeKind::Inside,
            );
            painter.line_segment(
                [
                    cell.left_top() + egui::vec2(1.0, 1.0),
                    cell.right_top() + egui::vec2(-1.0, 1.0),
                ],
                Stroke::new(1.0_f32, Color32::WHITE),
            );
        } else {
            painter.line_segment(
                [cell.right_top(), cell.right_bottom()],
                Stroke::new(1.0_f32, paint.border(ten.header_v)),
            );
            painter.line_segment(
                [cell.left_bottom(), cell.right_bottom()],
                Stroke::new(1.0_f32, paint.border(ten.header_h)),
            );
        }
        let label = match column {
            Column::Name => {
                if xp {
                    t("Image Name")
                } else {
                    t("Name")
                }
            }
            Column::Pid => "PID",
            Column::Cpu => "CPU",
            Column::Memory => {
                if xp {
                    t("Mem Usage")
                } else {
                    t("Memory")
                }
            }
            Column::Io => {
                if xp {
                    t("I/O Bytes")
                } else {
                    t("Disk I/O")
                }
            }
            Column::User => {
                if xp {
                    t("User Name")
                } else {
                    t("User")
                }
            }
        };
        if !xp && !details && matches!(column, Column::Cpu | Column::Memory) {
            let percent = match column {
                Column::Cpu => app.snapshot.as_ref().map_or(0.0, |s| s.cpu_percent),
                _ => app
                    .snapshot
                    .as_ref()
                    .map_or(0.0, |s| s.memory.used_fraction() * 100.0),
            };
            let metric_fill = paint.hover(ten.metric_fill);
            painter.rect_filled(cell.shrink2(egui::vec2(1.0, 1.0)), 0.0, metric_fill);
            painter.text(
                egui::pos2(cell.center().x, cell.top() + 24.0),
                Align2::CENTER_CENTER,
                format!("{percent:.0}%"),
                FontId::proportional(22.0),
                if paint.hover.is_some() {
                    readable_text(metric_fill)
                } else {
                    ten.metric_ink
                },
            );
        }
        painter.text(
            egui::pos2(
                cell.left() + if xp { 7.0 } else { 10.0 },
                cell.bottom() - if xp { 15.0 } else { 12.0 },
            ),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(if xp || details { 12.0 } else { 13.0 }),
            paint.on_table(ten.ink),
        );
        if let Some(sort) = column.sort() {
            let response = ui.interact(cell, ui.id().with(("rice-sort", label)), Sense::click());
            if response.has_focus() {
                ui.painter().rect_stroke(
                    cell.shrink(2.0),
                    0.0,
                    Stroke::new(2.0_f32, accent(app)),
                    StrokeKind::Inside,
                );
            }
            if response.clicked() {
                if app.settings.sort_by == sort {
                    app.settings.descending = !app.settings.descending;
                } else {
                    app.settings.sort_by = sort;
                    app.settings.descending = !matches!(sort, SortBy::Name | SortBy::Pid);
                }
                app.save_preferences(ui.ctx());
            }
            response.on_hover_text(tf("Sort by {}", &[&(label)]));
            if app.settings.sort_by == sort {
                painter.text(
                    egui::pos2(
                        cell.right() - 12.0,
                        cell.bottom() - if xp { 15.0 } else { 12.0 },
                    ),
                    Align2::CENTER_CENTER,
                    if app.settings.descending { "v" } else { "^" },
                    FontId::monospace(10.0),
                    paint.on_table(ten.ink_sort),
                );
            }
        }
    }
}

fn section(
    ui: &mut egui::Ui,
    layout: &TableColumns,
    label: &str,
    count: usize,
    height: f32,
    paint: ComponentPaint,
) {
    let ten = paint.ten();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(layout.width, height), Sense::hover());
    ui.painter()
        .rect_filled(rect, 0.0, paint.control(ten.section));
    ui.painter().text(
        rect.left_center() + egui::vec2(11.0, 0.0),
        Align2::LEFT_CENTER,
        format!("{label} ({count})"),
        FontId::proportional(14.0),
        paint.on_control(ten.section, ten.section_ink),
    );
}

fn process_row(
    app: &mut TaskottoApp,
    ui: &mut egui::Ui,
    layout: &TableColumns,
    row: &ProcessRow,
    index: usize,
    height: f32,
    paint: ComponentPaint,
) {
    let p = &row.process;
    let xp = is_xp(app);
    let ten = paint.ten();
    let selected = app.selected == Some((p.pid, p.start_ticks));
    let (rect, response) = ui.allocate_exact_size(egui::vec2(layout.width, height), Sense::click());
    let background = if selected {
        if xp {
            paint.selection(Color32::from_rgb(49, 106, 195))
        } else {
            paint.selection(ten.selected)
        }
    } else if xp || index.is_multiple_of(2) {
        paint.table(ten.table)
    } else {
        paint.table(ten.table_alt)
    };
    let background = if response.hovered() && !selected {
        paint.hover(if xp {
            Color32::from_rgb(228, 237, 249)
        } else {
            ten.hover
        })
    } else {
        background
    };
    ui.painter().rect_filled(rect, 0.0, background);
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect.shrink(1.0),
            0.0,
            Stroke::new(2.0_f32, accent(app)),
            StrokeKind::Inside,
        );
    }
    let text_color = if (selected && paint.selection.is_some())
        || (!selected && (paint.table.is_some() || paint.hover.is_some()))
    {
        readable_text(background)
    } else if xp && selected {
        Color32::WHITE
    } else if selected {
        ten.selected_ink
    } else {
        ten.ink
    };
    let font = FontId::proportional(if xp { 12.0 } else { 13.5 });
    let memory_used = app.snapshot.as_ref().map_or(1, |s| s.memory.used()).max(1);
    for (column, cell) in layout.cells(rect) {
        if !xp && matches!(column, Column::Name) {
            // Original generic app mark: Linux process identities do not
            // provide a Windows executable icon or imply a desktop window.
            let icon = Rect::from_min_size(
                egui::pos2(cell.left() + 9.0, cell.center().y - 7.0),
                egui::vec2(14.0, 14.0),
            );
            ui.painter().rect_filled(icon, 1.0, accent(app));
            ui.painter()
                .rect_filled(icon.shrink(4.0), 0.0, ten.icon_inner);
        }
        let mut cell_text_color = text_color;
        if !selected && !xp && matches!(column, Column::Cpu | Column::Memory) {
            let intensity = match column {
                Column::Cpu => (p.cpu_percent / 100.0).clamp(0.0, 1.0),
                _ => (p.resident_bytes as f32 / memory_used as f32).clamp(0.0, 1.0),
            };
            let heat_fill = if paint.table.is_some() {
                let tint = paint.hover(Color32::from_rgb(216, 237, 251));
                blend(background, tint, 0.16 + intensity * 0.42)
            } else {
                heat_color(intensity, response.hovered(), ten.dark)
            };
            ui.painter()
                .rect_filled(cell.shrink2(egui::vec2(1.0, 0.0)), 0.0, heat_fill);
            if paint.table.is_some() {
                cell_text_color = readable_text(heat_fill);
            }
        }
        if xp {
            ui.painter().line_segment(
                [cell.right_top(), cell.right_bottom()],
                Stroke::new(0.5_f32, paint.border(Color32::from_rgb(225, 225, 225))),
            );
        }
        let value = match column {
            Column::Name => {
                let prefix = if row.depth > 0 {
                    format!("{}> ", "  ".repeat(row.depth.min(9)))
                } else {
                    String::new()
                };
                format!("{prefix}{}", p.name)
            }
            Column::Pid => p.pid.to_string(),
            Column::Cpu => {
                if xp {
                    format!("{:.0}", p.cpu_percent)
                } else {
                    format!("{:.1}%", p.cpu_percent)
                }
            }
            Column::Memory => {
                if xp {
                    format!("{} K", p.resident_bytes.div_ceil(1024))
                } else {
                    format::bytes(p.resident_bytes)
                }
            }
            Column::Io => {
                if p.io_accessible {
                    format::rate(process_io_rate(p))
                } else {
                    "N/A".to_owned()
                }
            }
            Column::User => app
                .users
                .get(&p.user_id)
                .cloned()
                .unwrap_or_else(|| p.user_id.to_string()),
        };
        ui.painter().with_clip_rect(cell.shrink(3.0)).text(
            egui::pos2(
                cell.left()
                    + if xp {
                        7.0
                    } else if matches!(column, Column::Name) {
                        30.0
                    } else {
                        10.0
                    },
                cell.center().y,
            ),
            Align2::LEFT_CENTER,
            value,
            font.clone(),
            cell_text_color,
        );
    }
    if response.clicked() {
        app.selected = Some((p.pid, p.start_ticks));
    }
    if response.double_clicked() {
        app.selected = Some((p.pid, p.start_ticks));
        app.page = Page::Details;
    }
    response.on_hover_text(&p.command).context_menu(|ui| {
        if ui.button(t("View process details")).clicked() {
            app.selected = Some((p.pid, p.start_ticks));
            app.page = Page::Details;
            ui.close();
        }
        ui.separator();
        for (label, action) in [
            (t("End process…"), SignalAction::Terminate),
            (t("Force kill…"), SignalAction::ForceKill),
            (t("Suspend process…"), SignalAction::Stop),
            (t("Resume process…"), SignalAction::Continue),
        ] {
            if ui
                .add_enabled(can_signal_process(p), egui::Button::new(label))
                .clicked()
            {
                app.selected = Some((p.pid, p.start_ticks));
                app.queue_action(action);
                ui.close();
            }
        }
    });
}

fn heat_color(intensity: f32, hovered: bool, dark: bool) -> Color32 {
    // Windows 10 shades resource cells from pale yellow to amber as use grows.
    let t = intensity.max(0.08).clamp(0.0, 1.0);
    if dark {
        // Muted amber on the dark table; white text stays above 4.5:1.
        let (low, high) = if hovered {
            ((78.0, 68.0, 34.0), (166.0, 102.0, 14.0))
        } else {
            ((66.0, 58.0, 30.0), (156.0, 94.0, 12.0))
        };
        let mix = |a: f32, b: f32| (a + (b - a) * t) as u8;
        return Color32::from_rgb(mix(low.0, high.0), mix(low.1, high.1), mix(low.2, high.2));
    }
    let base = if hovered {
        (250.0, 236.0, 178.0)
    } else {
        (255.0, 244.0, 196.0)
    };
    Color32::from_rgb(
        (base.0 - t * 8.0) as u8,
        (base.1 - t * 52.0) as u8,
        (base.2 - t * 110.0) as u8,
    )
}

/// Preserve numeric heatmap meaning on user-chosen dark/light table backgrounds.
fn blend(base: Color32, tint: Color32, fraction: f32) -> Color32 {
    let t = fraction.clamp(0.0, 1.0);
    let channel = |a: u8, b: u8| ((a as f32) * (1.0 - t) + (b as f32) * t).round() as u8;
    Color32::from_rgb(
        channel(base.r(), tint.r()),
        channel(base.g(), tint.g()),
        channel(base.b(), tint.b()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heat_scale_is_bounded_for_outlier_percentages() {
        assert_eq!(
            heat_color(-20.0, false, false),
            heat_color(0.0, false, false)
        );
        assert_eq!(
            heat_color(200.0, false, false),
            heat_color(1.0, false, false)
        );
    }

    #[test]
    fn xp_report_columns_stay_compact_without_disabling_optional_io() {
        let settings = Settings {
            theme: Theme::XpLuna,
            show_io_column: true,
            show_user_column: true,
            ..Settings::default()
        };
        let wide = TableColumns::new(1200.0, &settings);
        assert_eq!(wide.width, 800.0);
        assert!(
            wide.columns
                .iter()
                .any(|(column, _)| matches!(column, Column::Io))
        );
        assert!(
            wide.columns
                .iter()
                .any(|(column, _)| matches!(column, Column::User))
        );
        let narrow = TableColumns::new(650.0, &settings);
        assert!(
            narrow
                .columns
                .iter()
                .all(|(column, _)| !matches!(column, Column::Io))
        );
    }

    #[test]
    fn xp_and_modern_ricepacks_recolor_reports_without_changing_process_columns() {
        for (toml, expected_theme) in [
            (
                include_str!("../../../examples/ricepacks/xp-midnight.toml"),
                Theme::XpLuna,
            ),
            (
                include_str!("../../../examples/ricepacks/win10-indigo.toml"),
                Theme::Windows10,
            ),
        ] {
            let original = Settings {
                theme: expected_theme,
                ..Settings::default()
            };
            let before = TableColumns::new(990.0, &original);
            let mut themed = original.clone();
            crate::ricepack::RicePack::from_toml(toml)
                .expect("checked-in ricepack must validate")
                .apply(&mut themed);
            let after = TableColumns::new(990.0, &themed);
            assert_eq!(themed.theme, expected_theme);
            assert_eq!(before.columns.len(), after.columns.len());
            assert_eq!(before.width, after.width);

            let paint = ComponentPaint::from_settings(&themed);
            assert_ne!(paint.table(Color32::WHITE), Color32::WHITE);
            assert_ne!(paint.border(Color32::WHITE), Color32::WHITE);
            assert_eq!(paint.on_table(Color32::BLACK), Color32::WHITE);
            assert_eq!(
                paint.on_selection(Color32::WHITE, Color32::BLACK),
                Color32::WHITE
            );
        }
        let untouched = ComponentPaint::from_settings(&Settings::default());
        assert_eq!(untouched.table(Color32::WHITE), Color32::WHITE);
        assert_eq!(untouched.on_table(Color32::BLACK), Color32::BLACK);
    }

    #[test]
    fn customized_heatmap_interpolation_is_bounded_and_preserves_signal() {
        let base = Color32::from_rgb(20, 40, 60);
        let tint = Color32::from_rgb(120, 140, 160);
        assert_eq!(blend(base, tint, -1.0), base);
        assert_eq!(blend(base, tint, 2.0), tint);
        assert_eq!(blend(base, tint, 0.5), Color32::from_rgb(70, 90, 110));
        assert_ne!(blend(base, tint, 0.2), blend(base, tint, 0.5));
    }
}
