//! Standalone Taskotto views inspired by historical task-manager design
//! languages. They share the existing procfs sampler, process actions, and
//! settings; only drawing/navigation is specialized.

mod aero;
mod applications;
mod caption;
mod chrome;
mod chromeos;
mod classic98;
mod declarative;
mod details;
mod macos;
mod performance;
mod phantom;
mod process;
mod seven;
mod system;
mod users;
mod win10;

pub(super) use caption::{FrameState, own_frame, rounded, sync as sync_frame, window_title};
pub(super) use declarative::render as declarative_processes;
pub(super) use system::SystemPages;

use super::*;

pub(super) fn supports(theme: Theme) -> bool {
    matches!(
        theme,
        Theme::Windows98
            | Theme::XpLuna
            | Theme::Windows7
            | Theme::Windows10
            | Theme::Chromeos
            | Theme::FrutigerAero
            | Theme::Macos
    )
}

/// The look's own caption (Windows 10, XP) above everything else.
pub(super) fn caption(app: &mut TaskottoApp, ctx: &egui::Context) {
    caption::caption(app, ctx);
}

/// Border and resize edges of an own window frame, above every panel.
pub(super) fn frame_edges(app: &mut TaskottoApp, ctx: &egui::Context) {
    caption::frame_edges(app, ctx);
}

pub(super) fn topbar(app: &mut TaskottoApp, ctx: &egui::Context) {
    if app.settings.theme == Theme::FrutigerAero {
        return aero::topbar(app, ctx);
    }
    if app.settings.theme == Theme::Windows98 {
        return;
    }
    if app.settings.theme == Theme::Macos {
        return macos::topbar(app, ctx);
    }
    if app.settings.theme == Theme::Chromeos {
        return chromeos::topbar(app, ctx);
    }
    if app.settings.theme == Theme::Windows7 {
        return seven::topbar(app, ctx);
    }
    if win10::modern(app) {
        return win10::topbar(app, ctx);
    }
    chrome::topbar(app, ctx);
}

pub(super) fn classic98_navigation(app: &mut TaskottoApp, ui: &mut egui::Ui) {
    classic98::navigation(app, ui);
}

pub(super) fn navigation(app: &mut TaskottoApp, ctx: &egui::Context) {
    if app.settings.theme == Theme::FrutigerAero {
        return aero::navigation(app, ctx);
    }
    if app.settings.theme == Theme::Windows98 {
        return;
    }
    if app.settings.theme == Theme::Macos {
        return macos::navigation(app, ctx);
    }
    if app.settings.theme == Theme::Chromeos {
        return chromeos::navigation(app, ctx);
    }
    if app.settings.theme == Theme::Windows7 {
        return seven::navigation(app, ctx);
    }
    if win10::modern(app) {
        return win10::navigation(app, ctx);
    }
    chrome::navigation(app, ctx);
}

pub(super) fn vertical_navigation(app: &mut TaskottoApp, ctx: &egui::Context) {
    if app.settings.theme == Theme::FrutigerAero {
        return aero::sidebar(app, ctx);
    }
    if app.settings.theme == Theme::Macos {
        return macos::vertical_navigation(app, ctx);
    }
    if app.settings.theme == Theme::Chromeos {
        return chromeos::vertical_navigation(app, ctx);
    }
    chrome::vertical_navigation(app, ctx);
}

pub(super) fn statusbar(app: &mut TaskottoApp, ctx: &egui::Context) {
    if app.settings.theme == Theme::FrutigerAero {
        return aero::statusbar(app, ctx);
    }
    if app.settings.theme == Theme::Windows98 {
        return classic98::statusbar(app, ctx);
    }
    if app.settings.theme == Theme::Macos {
        return macos::statusbar(app, ctx);
    }
    if app.settings.theme == Theme::Chromeos {
        return chromeos::statusbar(app, ctx);
    }
    if app.settings.theme == Theme::Windows7 {
        return seven::statusbar(app, ctx);
    }
    if win10::modern(app) {
        return win10::statusbar(app, ctx);
    }
    chrome::statusbar(app, ctx);
}

pub(super) fn processes(app: &mut TaskottoApp, ui: &mut egui::Ui) {
    if app.settings.theme == Theme::FrutigerAero {
        return aero::processes(app, ui);
    }
    if app.settings.theme == Theme::Windows98 {
        return classic98::processes(app, ui);
    }
    if app.settings.theme == Theme::Macos {
        return macos::process_table(app, ui, macos::Focus::Cpu);
    }
    if app.settings.theme == Theme::Chromeos {
        return chromeos::processes(app, ui);
    }
    if app.settings.theme == Theme::Windows7 {
        return seven::processes(app, ui);
    }
    if win10::modern(app) {
        return if app.page == Page::Details {
            win10::details(app, ui)
        } else {
            win10::processes(app, ui)
        };
    }
    process::page(app, ui);
}

pub(super) fn performance(app: &mut TaskottoApp, ui: &mut egui::Ui) {
    if app.settings.theme == Theme::FrutigerAero {
        return aero::performance(app, ui);
    }
    if app.settings.theme == Theme::Chromeos {
        return chromeos::performance(app, ui);
    }
    if app.settings.theme == Theme::Macos {
        return macos::process_table(app, ui, macos::Focus::Memory);
    }
    if app.settings.theme == Theme::Windows7 {
        return seven::performance(app, ui);
    }
    if win10::modern(app) {
        return win10::performance(app, ui);
    }
    performance::page(app, ui);
}

pub(super) fn networking(app: &mut TaskottoApp, ui: &mut egui::Ui) {
    if phantom::active(app) {
        return phantom::networking(app, ui);
    }
    if app.settings.theme == Theme::FrutigerAero {
        return aero::networking(app, ui);
    }
    if app.settings.theme == Theme::Chromeos {
        return chromeos::networking(app, ui);
    }
    if app.settings.theme == Theme::Macos {
        return macos::network_page(app, ui);
    }
    if app.settings.theme == Theme::Windows7 {
        return seven::networking(app, ui);
    }
    performance::networking_page(app, ui);
}

pub(super) fn users(app: &mut TaskottoApp, ui: &mut egui::Ui) {
    if phantom::active(app) {
        return phantom::framed_page(app, ui, "USERS // SESSIONS", "ACTIVE ACCOUNTS", users::page);
    }
    if win10::modern(app) {
        return win10::users(app, ui);
    }
    if app.settings.theme == Theme::Windows7 {
        return seven::users(app, ui);
    }
    users::page(app, ui);
}

pub(super) fn xp_details(app: &mut TaskottoApp, ui: &mut egui::Ui) {
    details::xp_page(app, ui);
}

pub(super) fn applications(app: &mut TaskottoApp, ui: &mut egui::Ui) {
    if phantom::active(app) {
        return phantom::framed_page(
            app,
            ui,
            "APPS // RUNNING",
            "OPEN WINDOWS",
            applications::page,
        );
    }
    if app.settings.theme == Theme::Windows98 {
        return classic98::close_program(app, ui);
    }
    if app.settings.theme == Theme::Windows7 {
        return seven::applications(app, ui);
    }
    applications::page(app, ui);
}

pub(super) fn app_history(app: &mut TaskottoApp, ui: &mut egui::Ui) {
    if phantom::active(app) {
        return phantom::framed_page(
            app,
            ui,
            "APP HISTORY",
            "RESOURCE LOG",
            system::app_history,
        );
    }
    if win10::modern(app) {
        return win10::app_history(app, ui);
    }
    system::app_history(app, ui);
}

pub(super) fn startup(app: &mut TaskottoApp, ui: &mut egui::Ui) {
    if phantom::active(app) {
        return phantom::framed_page(app, ui, "STARTUP // AUTO", "LOGIN ITEMS", system::startup);
    }
    if win10::modern(app) {
        return win10::startup(app, ui);
    }
    system::startup(app, ui);
}

pub(super) fn services(app: &mut TaskottoApp, ui: &mut egui::Ui) {
    if phantom::active(app) {
        return phantom::framed_page(
            app,
            ui,
            "SERVICES // UNITS",
            "SYSTEM DAEMONS",
            system::services,
        );
    }
    if win10::modern(app) {
        return win10::services(app, ui);
    }
    if app.settings.theme == Theme::Windows7 {
        return seven::services(app, ui);
    }
    system::services(app, ui);
}

pub(super) fn seven_properties_dialog(app: &mut TaskottoApp, ctx: &egui::Context) {
    seven::properties_dialog(app, ctx);
}

pub(super) fn mac_energy(app: &mut TaskottoApp, ui: &mut egui::Ui) {
    macos::process_table(app, ui, macos::Focus::Energy);
}

pub(super) fn mac_disk(app: &mut TaskottoApp, ui: &mut egui::Ui) {
    macos::process_table(app, ui, macos::Focus::Disk);
}

pub(super) fn mac_info_dialog(app: &mut TaskottoApp, ctx: &egui::Context) {
    macos::info_dialog(app, ctx);
}

/// True while the rebuilt Windows 10 Task Manager view is on screen.
pub(super) fn win10_modern(app: &TaskottoApp) -> bool {
    win10::modern(app)
}

/// Loads or drops the Windows 10 UI font; a no-op for every other look.
pub(super) fn sync_fonts(app: &mut TaskottoApp, ctx: &egui::Context) {
    win10::sync(app, ctx);
    phantom::sync_fonts(app, ctx);
}

/// True while the native noir-comic Phantom layout is on screen.
pub(super) fn phantom_active(app: &TaskottoApp) -> bool {
    phantom::active(app)
}

pub(super) fn phantom_topbar(app: &mut TaskottoApp, ctx: &egui::Context) {
    phantom::topbar(app, ctx);
}

pub(super) fn phantom_navigation(app: &mut TaskottoApp, ctx: &egui::Context) {
    phantom::navigation(app, ctx);
}

pub(super) fn phantom_statusbar(app: &mut TaskottoApp, ctx: &egui::Context) {
    phantom::statusbar(app, ctx);
}

pub(super) fn phantom_processes(app: &mut TaskottoApp, ui: &mut egui::Ui) {
    phantom::processes(app, ui);
}

pub(super) fn phantom_performance(app: &mut TaskottoApp, ui: &mut egui::Ui) {
    phantom::performance(app, ui);
}

pub(super) fn phantom_framed(
    app: &mut TaskottoApp,
    ui: &mut egui::Ui,
    title: &str,
    subtitle: &str,
    body: impl FnOnce(&mut TaskottoApp, &mut egui::Ui),
) {
    phantom::framed_page(app, ui, title, subtitle, body);
}

fn is_xp(app: &TaskottoApp) -> bool {
    app.settings.theme == Theme::XpLuna
}

fn accent(app: &TaskottoApp) -> Color32 {
    ThemeStyle::from_settings(&app.settings).accent
}

fn subtle_separator(ui: &mut egui::Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, color);
}
