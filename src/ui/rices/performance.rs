use super::*;
use crate::theme::ComponentPaint;
use egui::{Align2, FontId, Rect, StrokeKind};

pub(super) fn page(app: &mut TaskottoApp, ui: &mut egui::Ui) {
    if app.snapshot.is_none() {
        ui.spinner();
        ui.label(t("Reading system performance…"));
        return;
    }
    if matches!(app.settings.theme, Theme::Windows98 | Theme::XpLuna) {
        xp_performance(app, ui);
    } else {
        modern_performance(app, ui);
    }
}

/// XP's Networking tab has an activity graph and adapter list. The Linux
/// sampler measures aggregate non-loopback bytes, not adapter negotiated link
/// speeds, so units here are bytes/second rather than an invented percentage.
pub(super) fn networking_page(app: &TaskottoApp, ui: &mut egui::Ui) {
    let Some(snapshot) = &app.snapshot else {
        ui.spinner();
        ui.label(t("Reading network activity…"));
        return;
    };
    let paint = ComponentPaint::from_settings(&app.settings);
    ui.label(RichText::new(t("Network activity")).size(14.0).strong());
    ui.add_space(8.0);
    ui.label(t("All interfaces except loopback"));
    ui.add_space(4.0);
    let scale = graph_max(&app.history.received, &app.history.sent);
    let chart_height = ui.available_height().clamp(185.0, 340.0) * 0.67 * app.settings.chart_scale;
    let rect = graph_rect(
        ui,
        chart_height,
        Color32::from_rgb(1, 13, 4),
        Color32::from_rgb(24, 91, 29),
    );
    plot_lines(
        ui,
        rect.shrink(2.0),
        &[
            (&app.history.received, Color32::from_rgb(69, 242, 74)),
            (&app.history.sent, Color32::from_rgb(244, 226, 59)),
        ],
        scale,
        true,
    );
    ui.add_space(8.0);
    ui.horizontal_wrapped(|ui| {
        ui.colored_label(Color32::from_rgb(27, 108, 34), t("Receive"));
        ui.label(format::rate(snapshot.rates.received_per_second));
        ui.add_space(16.0);
        ui.colored_label(Color32::from_rgb(128, 105, 15), t("Send"));
        ui.label(format::rate(snapshot.rates.sent_per_second));
        ui.add_space(16.0);
        ui.label(tf("Graph scale: {}", &[&(format::rate(scale as u64))]));
    });
    ui.add_space(15.0);
    ui.label(RichText::new(t("Connection status")).size(12.0).strong());
    egui::Frame::new()
        .fill(paint.table(Color32::WHITE))
        .stroke(Stroke::new(
            1.0_f32,
            paint.border(Color32::from_rgb(155, 153, 137)),
        ))
        .inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            ui.visuals_mut().override_text_color = Some(paint.on_table(Color32::BLACK));
            egui::Grid::new("xp-network-summary")
                .num_columns(2)
                .spacing([30.0, 8.0])
                .show(ui, |ui| {
                    for (name, value) in [
                        (
                            t("Monitored interfaces"),
                            t("Non-loopback aggregate").to_owned(),
                        ),
                        (
                            t("Data received"),
                            format::rate(snapshot.rates.received_per_second),
                        ),
                        (t("Data sent"), format::rate(snapshot.rates.sent_per_second)),
                        (t("History samples"), app.history.received.len().to_string()),
                    ] {
                        ui.label(name);
                        ui.label(value);
                        ui.end_row();
                    }
                });
        });
    ui.add_space(10.0);
    ui.label(RichText::new(t("Virtual interfaces can double-count traffic. Link speed and connection state are not inferred from byte counters.")).small().weak());
}

fn modern_performance(app: &mut TaskottoApp, ui: &mut egui::Ui) {
    let wide = ui.available_width() > 800.0;
    ui.add_space(4.0);
    ui.heading(RichText::new(t("Performance")).size(30.0));
    ui.add_space(6.0);
    egui::ScrollArea::vertical().show(ui, |ui| {
        if wide {
            let room = ui.available_width();
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(
                    egui::vec2(224.0, ui.available_height()),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        for focus in ALL_FOCUS {
                            metric_tile(app, ui, focus, 212.0, 72.0);
                        }
                    },
                );
                ui.separator();
                ui.allocate_ui_with_layout(
                    egui::vec2((room - 254.0).max(250.0), ui.available_height()),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| focused_chart(app, ui),
                );
            });
        } else {
            ui.horizontal_wrapped(|ui| {
                for focus in ALL_FOCUS {
                    metric_tile(app, ui, focus, 139.0, 57.0);
                }
            });
            ui.add_space(12.0);
            focused_chart(app, ui);
        }
    });
}

const ALL_FOCUS: [PerformanceFocus; 5] = [
    PerformanceFocus::Cpu,
    PerformanceFocus::Memory,
    PerformanceFocus::Disk,
    PerformanceFocus::Network,
    PerformanceFocus::Gpu,
];

fn metric_data(
    app: &TaskottoApp,
    focus: PerformanceFocus,
) -> (&'static str, String, Color32, &VecDeque<f32>, f32) {
    let snapshot = app.snapshot.as_ref().expect("checked by page");
    match focus {
        PerformanceFocus::Cpu => (
            "CPU",
            tf(
                "{}%  ·  {} cores",
                &[
                    &format!("{:.0}", snapshot.cpu_percent),
                    &(snapshot.logical_cpus),
                ],
            ),
            Color32::from_rgb(45, 145, 193),
            &app.history.cpu,
            100.0,
        ),
        PerformanceFocus::Memory => (
            t("Memory"),
            format!(
                "{} / {}",
                format::bytes(snapshot.memory.used()),
                format::bytes(snapshot.memory.total)
            ),
            Color32::from_rgb(136, 84, 174),
            &app.history.memory,
            100.0,
        ),
        PerformanceFocus::Disk => (
            t("Disk"),
            tf(
                "Read {}",
                &[&(format::rate(snapshot.rates.disk_read_per_second))],
            ),
            Color32::from_rgb(60, 152, 91),
            &app.history.disk_read,
            graph_max(&app.history.disk_read, &app.history.disk_write),
        ),
        PerformanceFocus::Network => (
            t("Network"),
            tf(
                "Rx {}",
                &[&(format::rate(snapshot.rates.received_per_second))],
            ),
            Color32::from_rgb(182, 117, 39),
            &app.history.received,
            graph_max(&app.history.received, &app.history.sent),
        ),
        PerformanceFocus::Gpu => (
            "GPU",
            snapshot
                .gpu_percent()
                .map_or_else(|| t("Unavailable").to_owned(), |load| format!("{load:.0}%")),
            Color32::from_rgb(38, 150, 160),
            &app.history.gpu,
            100.0,
        ),
    }
}

fn metric_tile(
    app: &mut TaskottoApp,
    ui: &mut egui::Ui,
    focus: PerformanceFocus,
    width: f32,
    height: f32,
) {
    let (title, detail, color, values, scale) = metric_data(app, focus);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), Sense::click());
    let selected = app.performance_focus == focus;
    let paint = ComponentPaint::from_settings(&app.settings);
    let ten = paint.ten();
    let default_selected = ten.tile_selected;
    let ink = if selected {
        paint.on_selection(default_selected, ten.ink)
    } else {
        paint.on_table(ten.ink)
    };
    let detail_ink = if (selected && paint.selection.is_some()) || paint.table.is_some() {
        ink
    } else {
        ten.ink_muted
    };
    ui.painter().rect_filled(
        rect,
        0.0,
        if selected {
            paint.selection(default_selected)
        } else {
            paint.table(ten.table)
        },
    );
    ui.painter().rect_stroke(
        rect,
        0.0,
        Stroke::new(
            if selected { 2.0_f32 } else { 1.0_f32 },
            if selected {
                color
            } else {
                paint.border(ten.border)
            },
        ),
        StrokeKind::Inside,
    );
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect.shrink(3.0),
            0.0,
            Stroke::new(2.0_f32, color),
            StrokeKind::Inside,
        );
    }
    let spark_width = if width > 160.0 { 78.0 } else { 43.0 };
    let graph_rect = Rect::from_min_size(
        egui::pos2(rect.right() - spark_width - 7.0, rect.top() + 13.0),
        egui::vec2(spark_width, height - 24.0),
    );
    ui.painter().rect_stroke(
        graph_rect,
        0.0,
        Stroke::new(1.0_f32, color),
        StrokeKind::Inside,
    );
    plot_lines(ui, graph_rect.shrink(2.0), &[(values, color)], scale, false);
    ui.painter()
        .with_clip_rect(Rect::from_min_max(
            rect.left_top(),
            egui::pos2(graph_rect.left() - 3.0, rect.bottom()),
        ))
        .text(
            rect.min + egui::vec2(10.0, 20.0),
            Align2::LEFT_CENTER,
            title,
            FontId::proportional(16.0),
            ink,
        );
    ui.painter()
        .with_clip_rect(Rect::from_min_max(
            rect.left_top(),
            egui::pos2(graph_rect.left() - 3.0, rect.bottom()),
        ))
        .text(
            rect.min + egui::vec2(10.0, height - 20.0),
            Align2::LEFT_CENTER,
            detail,
            FontId::proportional(11.5),
            detail_ink,
        );
    if response.clicked() {
        app.performance_focus = focus;
    }
    response.on_hover_text(t("Show detailed live history"));
}

fn focused_chart(app: &TaskottoApp, ui: &mut egui::Ui) {
    let snapshot = app.snapshot.as_ref().expect("checked by page");
    let paint = ComponentPaint::from_settings(&app.settings);
    let focus = app.performance_focus;
    let (title, summary, color, first, scale) = metric_data(app, focus);
    ui.horizontal(|ui| {
        ui.heading(RichText::new(title).size(31.0));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(summary).size(13.0).weak());
        });
    });
    ui.add_space(4.0);
    let subtitle = match focus {
        PerformanceFocus::Cpu => t("CPU utilization · percentage over time"),
        PerformanceFocus::Memory => t("Physical memory use · percentage over time"),
        PerformanceFocus::Disk => t("Block device throughput · bytes per second"),
        PerformanceFocus::Gpu => t("GPU utilization · percentage over time"),
        PerformanceFocus::Network => t("Received and transmitted throughput · bytes per second"),
    };
    ui.label(RichText::new(subtitle).small().weak());
    ui.add_space(3.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new("100%").size(10.0).weak());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(t("Live · rolling history")).size(10.0).weak());
        });
    });
    let rect = graph_rect(
        ui,
        260.0 * app.settings.chart_scale,
        paint.table(paint.ten().chart_fill),
        paint.border(paint.ten().chart_grid),
    );
    let second = match focus {
        PerformanceFocus::Disk => Some(&app.history.disk_write),
        PerformanceFocus::Network => Some(&app.history.sent),
        _ => None,
    };
    if let Some(second) = second {
        plot_lines(
            ui,
            rect.shrink(2.0),
            &[(first, color), (second, Color32::from_rgb(76, 169, 150))],
            scale,
            false,
        );
    } else {
        plot_lines(ui, rect.shrink(2.0), &[(first, color)], scale, false);
    }
    ui.horizontal(|ui| {
        ui.label(RichText::new(t("Oldest sample")).size(10.0).weak());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new("0").size(10.0).weak());
        });
    });
    ui.add_space(11.0);
    match focus {
        PerformanceFocus::Gpu => {
            ui.label(gpu_summary(snapshot));
        }
        PerformanceFocus::Cpu => {
            ui.horizontal_wrapped(|ui| {
                metric(
                    ui,
                    t("Utilization"),
                    format!("{:.1}%", snapshot.cpu_percent),
                );
                metric(
                    ui,
                    t("Logical processors"),
                    snapshot.logical_cpus.to_string(),
                );
                metric(ui, t("Processes"), snapshot.processes.len().to_string());
                metric(ui, t("Up time"), format::duration(snapshot.uptime_seconds));
            });
            ui.add_space(14.0);
            ui.separator();
            ui.label(
                RichText::new(t("Logical processors · current load"))
                    .size(12.0)
                    .weak(),
            );
            // A row of labeled readings is accurate without pretending that a
            // single sample is a per-core *history* chart.
            ui.horizontal_wrapped(|ui| {
                for (index, usage) in snapshot.cores_percent.iter().enumerate() {
                    ui.label(RichText::new(format!("CPU {index}: {usage:.0}%")).size(11.0));
                }
            });
        }
        PerformanceFocus::Memory => {
            ui.horizontal_wrapped(|ui| {
                metric(ui, t("In use"), format::bytes(snapshot.memory.used()));
                metric(ui, t("Available"), format::bytes(snapshot.memory.available));
                metric(
                    ui,
                    t("Installed / visible"),
                    format::bytes(snapshot.memory.total),
                );
                metric(
                    ui,
                    t("Swap"),
                    format!(
                        "{} / {}",
                        format::bytes(
                            snapshot
                                .memory
                                .swap_total
                                .saturating_sub(snapshot.memory.swap_free)
                        ),
                        format::bytes(snapshot.memory.swap_total)
                    ),
                );
            });
        }
        PerformanceFocus::Disk => {
            ui.horizontal_wrapped(|ui| {
                metric(
                    ui,
                    t("Read speed"),
                    format::rate(snapshot.rates.disk_read_per_second),
                );
                metric(
                    ui,
                    t("Write speed"),
                    format::rate(snapshot.rates.disk_write_per_second),
                );
                metric(ui, t("Scale"), format::rate(scale as u64));
            });
            ui.label(RichText::new(t("Blue-green curves: read and write. Block-layer totals, not per-filesystem I/O.")).small().weak());
        }
        PerformanceFocus::Network => {
            ui.horizontal_wrapped(|ui| {
                metric(
                    ui,
                    t("Receive"),
                    format::rate(snapshot.rates.received_per_second),
                );
                metric(ui, t("Send"), format::rate(snapshot.rates.sent_per_second));
                metric(ui, t("Scale"), format::rate(scale as u64));
            });
            ui.label(RichText::new(t("Blue-green curves: receive and send. Virtual interfaces can double-count traffic.")).small().weak());
        }
    }
}

fn metric(ui: &mut egui::Ui, label: &str, value: String) {
    ui.vertical(|ui| {
        ui.label(RichText::new(label).size(12.0).weak());
        ui.label(RichText::new(value).size(20.0).strong());
    });
    ui.add_space(24.0);
}

fn xp_performance(app: &TaskottoApp, ui: &mut egui::Ui) {
    let snapshot = app.snapshot.as_ref().expect("checked by page");
    let paint = ComponentPaint::from_settings(&app.settings);
    ui.add_space(2.0);
    // All three graphs stay in view in the small Windows 98 window as well.
    let graph_height =
        ((ui.available_height() - 125.0) / 3.0).clamp(48.0, 117.0) * app.settings.chart_scale;
    egui::ScrollArea::vertical().show(ui, |ui| {
        xp_graph(
            ui,
            t("CPU Usage"),
            Some(snapshot.cpu_percent),
            &app.history.cpu,
            100.0,
            graph_height,
        );
        ui.add_space(11.0);
        xp_graph(
            ui,
            t("PF Usage (RAM)"),
            Some(snapshot.memory.used_fraction() * 100.0),
            &app.history.memory,
            100.0,
            graph_height,
        );
        ui.add_space(11.0);
        xp_graph(
            ui,
            t("GPU Usage"),
            snapshot.gpu_percent(),
            &app.history.gpu,
            100.0,
            graph_height,
        );
        ui.label(RichText::new(gpu_summary(snapshot)).size(11.0));
        ui.add_space(13.0);
        let groups = [
            (
                t("Totals"),
                [
                    (t("Processes"), snapshot.processes.len().to_string()),
                    (
                        t("Threads"),
                        snapshot
                            .processes
                            .iter()
                            .map(|p| p.threads as u64)
                            .sum::<u64>()
                            .to_string(),
                    ),
                    (t("Up time"), format::duration(snapshot.uptime_seconds)),
                ],
            ),
            (
                t("Physical Memory"),
                [
                    (t("Total"), format::bytes(snapshot.memory.total)),
                    (t("Available"), format::bytes(snapshot.memory.available)),
                    (t("In use"), format::bytes(snapshot.memory.used())),
                ],
            ),
            (
                t("Swap"),
                [
                    (t("Total"), format::bytes(snapshot.memory.swap_total)),
                    (t("Available"), format::bytes(snapshot.memory.swap_free)),
                    (
                        t("In use"),
                        format::bytes(
                            snapshot
                                .memory
                                .swap_total
                                .saturating_sub(snapshot.memory.swap_free),
                        ),
                    ),
                ],
            ),
        ];
        if ui.available_width() >= 680.0 {
            ui.columns(3, |columns| {
                for (column, (title, values)) in columns.iter_mut().zip(&groups) {
                    xp_stat_group(column, title, values, paint);
                }
            });
        } else {
            for (title, values) in &groups {
                xp_stat_group(ui, title, values, paint);
                ui.add_space(6.0);
            }
        }
    });
}

fn xp_stat_group(ui: &mut egui::Ui, title: &str, values: &[(&str, String)], paint: ComponentPaint) {
    ui.label(RichText::new(title).size(12.0).strong());
    egui::Frame::new()
        .stroke(Stroke::new(
            1.0_f32,
            paint.border(Color32::from_rgb(166, 162, 145)),
        ))
        .fill(paint.table(Color32::from_rgb(245, 243, 231)))
        .inner_margin(egui::Margin::same(7))
        .show(ui, |ui| {
            ui.visuals_mut().override_text_color = Some(paint.on_table(Color32::BLACK));
            ui.set_min_width(ui.available_width().max(100.0) - 16.0);
            for (label, value) in values {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(*label).size(11.0));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(value).size(11.0));
                    });
                });
            }
        });
}

fn xp_graph(
    ui: &mut egui::Ui,
    title: &str,
    percent: Option<f32>,
    history: &VecDeque<f32>,
    scale: f32,
    height: f32,
) {
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.label(RichText::new(title).size(12.0).strong());
            let (bar, _) = ui.allocate_exact_size(egui::vec2(103.0, height), Sense::hover());
            let frame = Color32::from_rgb(106, 105, 98);
            ui.painter()
                .rect_filled(bar, 0.0, Color32::from_rgb(2, 12, 5));
            ui.painter()
                .rect_stroke(bar, 0.0, Stroke::new(2.0_f32, frame), StrokeKind::Inside);
            let filled = (bar.height() - 10.0) * (percent.unwrap_or(0.0) / 100.0).clamp(0.0, 1.0);
            if filled > 1.0 {
                ui.painter().rect_filled(
                    Rect::from_min_max(
                        egui::pos2(bar.left() + 5.0, bar.bottom() - 5.0 - filled),
                        egui::pos2(bar.right() - 5.0, bar.bottom() - 5.0),
                    ),
                    0.0,
                    Color32::from_rgb(57, 212, 64),
                );
            }
            ui.painter().text(
                bar.center(),
                Align2::CENTER_CENTER,
                percent.map_or_else(|| "–".to_owned(), |value| format!("{value:.0}%")),
                FontId::proportional(18.0),
                Color32::from_rgb(160, 255, 160),
            );
        });
        ui.vertical(|ui| {
            ui.label(
                RichText::new(tf("{} History", &[&(title)]))
                    .size(12.0)
                    .strong(),
            );
            let rect = graph_rect(
                ui,
                height,
                Color32::from_rgb(0, 15, 3),
                Color32::from_rgb(21, 92, 27),
            );
            plot_lines(
                ui,
                rect.shrink(2.0),
                &[(history, Color32::from_rgb(62, 236, 65))],
                scale,
                true,
            );
        });
    });
}

pub(super) fn graph_rect(ui: &mut egui::Ui, height: f32, fill: Color32, grid: Color32) -> Rect {
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width().max(175.0), height),
        Sense::hover(),
    );
    ui.painter().rect_filled(rect, 0.0, fill);
    for index in 1..=12 {
        let x = rect.left() + rect.width() * index as f32 / 12.0;
        ui.painter().line_segment(
            [egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())],
            Stroke::new(0.65_f32, grid),
        );
    }
    for index in 1..=6 {
        let y = rect.top() + rect.height() * index as f32 / 6.0;
        ui.painter().line_segment(
            [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
            Stroke::new(0.65_f32, grid),
        );
    }
    ui.painter()
        .rect_stroke(rect, 0.0, Stroke::new(1.0_f32, grid), StrokeKind::Inside);
    rect
}

pub(super) fn plot_lines(
    ui: &mut egui::Ui,
    rect: Rect,
    series: &[(&VecDeque<f32>, Color32)],
    max: f32,
    classic: bool,
) {
    for &(history, color) in series {
        if history.len() >= 2 {
            let points = chart_points(history, rect, max.max(1.0));
            if !classic {
                // Build a translucent area from convex segments, not a
                // non-convex polygon spanning the entire history.
                let fill = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 32);
                for pair in points.windows(2) {
                    ui.painter().add(egui::Shape::convex_polygon(
                        vec![
                            egui::pos2(pair[0].x, rect.bottom()),
                            pair[0],
                            pair[1],
                            egui::pos2(pair[1].x, rect.bottom()),
                        ],
                        fill,
                        Stroke::NONE,
                    ));
                }
            }
            ui.painter()
                .add(egui::Shape::line(points, Stroke::new(1.7_f32, color)));
        }
    }
}
