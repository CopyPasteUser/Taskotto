//! Windows 10 Task Manager (1909-22H2) rebuilt as its own view: flat menu and
//! tab strip, grouped Processes table with the yellow heat map, Performance
//! with tile list and big graph, Details list, and the "Fewer details" list.
//!
//! All artwork is drawn from code. Everything shown comes from the shared
//! Linux sampler; fields Linux cannot supply honestly (per-process network,
//! disk active time, Windows handles) are labelled or left out, never faked.
use super::*;
use crate::theme::{ComponentPaint, TenPalette};
use egui::{Align2, FontId, Frame, Margin, Rect, StrokeKind};
use std::{
    collections::{HashMap, HashSet},
    env, fs,
    path::{Path, PathBuf},
    sync::OnceLock,
};

// ---------------------------------------------------------------------------
// Pure helpers: heat map, number formatting. Unit-tested below.
// ---------------------------------------------------------------------------

/// Which column a heat-map cell belongs to; each has its own thresholds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Heat {
    Cpu,
    Memory,
    Disk,
    /// Whole-system percentage in a column header (CPU %, memory %).
    TotalPercent,
}

const CPU_STEPS: [f64; 5] = [0.05, 2.0, 10.0, 25.0, 50.0];
const MEMORY_STEPS: [f64; 5] = [1.0, 50.0, 200.0, 500.0, 1000.0];
const DISK_STEPS: [f64; 5] = [0.01, 0.5, 2.0, 10.0, 30.0];
const TOTAL_STEPS: [f64; 5] = [0.5, 10.0, 30.0, 55.0, 80.0];

/// Heat level 0 (no tint) to 5 (darkest). `value` is percent for CPU and
/// `TotalPercent`, MiB for memory and MiB/s for disk.
pub(super) fn heat_level(kind: Heat, value: f64) -> u8 {
    let steps = match kind {
        Heat::Cpu => &CPU_STEPS,
        Heat::Memory => &MEMORY_STEPS,
        Heat::Disk => &DISK_STEPS,
        Heat::TotalPercent => &TOTAL_STEPS,
    };
    if !value.is_finite() {
        return 0;
    }
    steps.iter().take_while(|&&limit| value >= limit).count() as u8
}

/// Pale yellow to orange for light mode, olive to brown for dark mode.
pub(super) fn heat_color(level: u8, dark: bool) -> Option<Color32> {
    const LIGHT: [(u8, u8, u8); 5] = [
        (255, 244, 206),
        (255, 235, 180),
        (255, 222, 148),
        (253, 199, 120),
        (248, 165, 86),
    ];
    const DARK: [(u8, u8, u8); 5] = [
        (60, 56, 38),
        (76, 68, 38),
        (98, 80, 38),
        (124, 92, 40),
        (152, 100, 42),
    ];
    if level == 0 {
        return None;
    }
    let table = if dark { &DARK } else { &LIGHT };
    let (r, g, b) = table[(level as usize - 1).min(4)];
    Some(Color32::from_rgb(r, g, b))
}

/// "0%", "0.4%", "12%", "12.5%": at most one decimal, like Task Manager.
pub(super) fn format_cpu(percent: f32) -> String {
    let tenths = (percent.max(0.0) * 10.0).round() as u32;
    if tenths == 0 {
        "0%".to_owned()
    } else if tenths.is_multiple_of(10) {
        format!("{}%", tenths / 10)
    } else {
        format!("{}.{}%", tenths / 10, tenths % 10)
    }
}

/// Column-header total, whole percent: "12%".
pub(super) fn format_total_percent(percent: f32) -> String {
    format!("{}%", percent.clamp(0.0, 100.0).round() as u32)
}

fn group_thousands(number: u64) -> String {
    let digits = number.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// Memory column: always MB with one decimal ("1,234.5 MB").
pub(super) fn format_memory(bytes: u64) -> String {
    let tenths = (bytes as f64 / 1_048_576.0 * 10.0).round() as u64;
    if tenths == 0 {
        "0 MB".to_owned()
    } else {
        format!("{}.{} MB", group_thousands(tenths / 10), tenths % 10)
    }
}

/// Disk column: "0 MB/s", "0.1 MB/s".
pub(super) fn format_disk(bytes_per_second: u64) -> String {
    let tenths = (bytes_per_second as f64 / 1_048_576.0 * 10.0).round() as u64;
    if tenths == 0 {
        "0 MB/s".to_owned()
    } else {
        format!("{}.{} MB/s", group_thousands(tenths / 10), tenths % 10)
    }
}

/// Network throughput in bits per second as Task Manager prints it.
pub(super) fn format_bits(bytes_per_second: u64) -> String {
    let bits = bytes_per_second as f64 * 8.0;
    if bits >= 1e9 {
        format!("{:.1} Gbps", bits / 1e9)
    } else if bits >= 1e6 {
        format!("{:.1} Mbps", bits / 1e6)
    } else if bits >= 1e3 {
        format!("{:.1} Kbps", bits / 1e3)
    } else {
        format!("{bits:.0} bps")
    }
}

/// Memory in the Details list: "12,345 K".
pub(super) fn format_kilobytes(bytes: u64) -> String {
    format!("{} K", group_thousands(bytes / 1024))
}

/// Details-list CPU column: two digits, "00", "07", "42".
pub(super) fn format_cpu_details(percent: f32) -> String {
    format!("{:02}", percent.clamp(0.0, 99.0).round() as u32)
}

/// Uptime as Task Manager's Performance tab prints it: d:hh:mm:ss.
pub(super) fn format_uptime(seconds: f64) -> String {
    let total = seconds.max(0.0) as u64;
    format!(
        "{}:{:02}:{:02}:{:02}",
        total / 86_400,
        (total / 3_600) % 24,
        (total / 60) % 60,
        total % 60
    )
}

/// Gigabytes with one decimal, as in the Performance tiles.
fn format_gb(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / 1_073_741_824.0)
}

// ---------------------------------------------------------------------------
// Desktop-entry based "Apps" classification.
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct DesktopApp {
    pub name: String,
    /// Lower-case executable base names that identify the app's processes.
    pub exec: Vec<String>,
}

const LAUNCHER_WORDS: [&str; 9] = [
    "env",
    "sh",
    "bash",
    "dash",
    "snap",
    "flatpak",
    "gtk-launch",
    "xdg-open",
    "nohup",
];
const INTERPRETERS: [&str; 7] = ["node", "java", "perl", "ruby", "bash", "sh", "electron"];

fn base_name(token: &str) -> String {
    token
        .trim_matches('"')
        .rsplit('/')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase()
}

/// Parses one `.desktop` file. Returns `None` for hidden, terminal-only and
/// non-application entries. Only unlocalized keys are read.
pub(super) fn parse_desktop_entry(text: &str) -> Option<DesktopApp> {
    let mut in_entry = false;
    let (mut name, mut exec, mut wm_class) = (None, None, None);
    let mut is_application = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        match key.trim() {
            "Type" => is_application = value.trim() == "Application",
            "Name" if name.is_none() => name = Some(value.trim().to_owned()),
            "Exec" => exec = Some(value.trim().to_owned()),
            "StartupWMClass" => wm_class = Some(value.trim().to_ascii_lowercase()),
            "NoDisplay" | "Hidden" | "Terminal" if value.trim() == "true" => return None,
            _ => {}
        }
    }
    if !is_application {
        return None;
    }
    let name = name.filter(|n| !n.is_empty())?;
    let mut names = Vec::new();
    let exec = exec?;
    let mut tokens = exec.split_whitespace().peekable();
    // Skip `env VAR=value` style prefixes.
    while let Some(&token) = tokens.peek() {
        if token.contains('=') && !token.starts_with('/') {
            tokens.next();
        } else {
            break;
        }
    }
    let mut first = tokens.next().map(base_name).unwrap_or_default();
    if first == "env" {
        first = tokens
            .by_ref()
            .find(|t| !t.contains('=') || t.starts_with('/'))
            .map(base_name)
            .unwrap_or_default();
    }
    if first == "flatpak" {
        // `flatpak run [options] org.mozilla.firefox`: the processes show the
        // short program name, so use the last dotted segment of the app id.
        let mut seen_run = false;
        for token in tokens {
            if token == "run" {
                seen_run = true;
            } else if seen_run && !token.starts_with('-') && token.contains('.') {
                if let Some(last) = token.rsplit('.').next() {
                    names.push(last.to_ascii_lowercase());
                }
                break;
            }
        }
    } else if !first.is_empty() && !LAUNCHER_WORDS.contains(&first.as_str()) {
        names.push(first);
    }
    if let Some(class) = wm_class.filter(|c| !c.is_empty()) {
        names.push(class);
    }
    names.dedup();
    if names.is_empty() {
        return None;
    }
    Some(DesktopApp { name, exec: names })
}

#[derive(Default)]
pub(super) struct AppIndex {
    apps: Vec<DesktopApp>,
    by_exec: HashMap<String, usize>,
}

impl AppIndex {
    pub(super) fn from_apps(apps: Vec<DesktopApp>) -> Self {
        let mut by_exec = HashMap::new();
        for (index, app) in apps.iter().enumerate() {
            for exec in &app.exec {
                by_exec.entry(exec.clone()).or_insert(index);
            }
        }
        Self { apps, by_exec }
    }

    /// Display name of the desktop application a process belongs to.
    pub(super) fn lookup(&self, process: &Process) -> Option<usize> {
        let mut candidates = Vec::with_capacity(3);
        let mut words = process.command.split_whitespace();
        if let Some(first) = words.next() {
            let first = base_name(first);
            if first.starts_with("python") || INTERPRETERS.contains(&first.as_str()) {
                if let Some(script) = words.find(|w| !w.starts_with('-')) {
                    candidates.push(base_name(script));
                }
            }
            candidates.push(first);
        }
        candidates.push(process.name.to_ascii_lowercase());
        for candidate in &candidates {
            if let Some(&index) = self.by_exec.get(candidate) {
                return Some(index);
            }
        }
        // `comm` is cut at 15 bytes; match longer executable names by prefix.
        if process.name.len() >= 15 {
            let comm = process.name.to_ascii_lowercase();
            if let Some((_, &index)) = self
                .by_exec
                .iter()
                .find(|(exec, _)| exec.len() > comm.len() && exec.starts_with(&comm))
            {
                return Some(index);
            }
        }
        None
    }

    fn name(&self, index: usize) -> &str {
        &self.apps[index].name
    }
}

fn desktop_dirs() -> Vec<PathBuf> {
    let home = env::var_os("HOME").map(PathBuf::from);
    let mut dirs = Vec::new();
    match env::var_os("XDG_DATA_HOME") {
        Some(dir) if !dir.is_empty() => dirs.push(PathBuf::from(dir).join("applications")),
        _ => {
            if let Some(home) = &home {
                dirs.push(home.join(".local/share/applications"));
            }
        }
    }
    let data_dirs = env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".to_owned());
    dirs.extend(
        data_dirs
            .split(':')
            .map(|d| Path::new(d).join("applications")),
    );
    dirs.push(PathBuf::from("/var/lib/flatpak/exports/share/applications"));
    if let Some(home) = &home {
        dirs.push(home.join(".local/share/flatpak/exports/share/applications"));
    }
    dirs.push(PathBuf::from("/var/lib/snapd/desktop/applications"));
    dirs
}

fn load_apps() -> AppIndex {
    let mut apps = Vec::new();
    let mut seen = HashSet::new();
    for dir in desktop_dirs() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        let mut files: Vec<_> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "desktop"))
            .collect();
        files.sort();
        for path in files {
            let Some(id) = path.file_name().map(|n| n.to_owned()) else {
                continue;
            };
            // Earlier directories override later ones, as in the XDG spec.
            if !seen.insert(id) {
                continue;
            }
            if let Some(app) = fs::read_to_string(&path)
                .ok()
                .and_then(|text| parse_desktop_entry(&text))
            {
                apps.push(app);
            }
        }
    }
    AppIndex::from_apps(apps)
}

fn app_index() -> &'static AppIndex {
    static INDEX: OnceLock<AppIndex> = OnceLock::new();
    INDEX.get_or_init(load_apps)
}

// ---------------------------------------------------------------------------
// Grouping into "Apps", "Background processes" and "Linux processes".
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Section {
    Apps,
    Background,
    System,
}

impl Section {
    fn key(self) -> &'static str {
        match self {
            Self::Apps => "apps",
            Self::Background => "background",
            Self::System => "system",
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::Apps => "Apps",
            Self::Background => "Background processes",
            Self::System => "Linux processes",
        }
    }
}

#[derive(Clone)]
pub(super) struct Group {
    pub name: String,
    pub section: Section,
    pub lead: ProcessHandle,
    pub members: Vec<ProcessHandle>,
    pub cpu: f32,
    pub memory: u64,
    pub disk: u64,
    pub status: &'static str,
}

impl Group {
    fn single(row: &ProcessRow, section: Section) -> Self {
        let mut group = Self {
            name: row.process.name.clone(),
            section,
            lead: row.process.clone(),
            members: vec![row.process.clone()],
            cpu: 0.0,
            memory: 0,
            disk: 0,
            status: "",
        };
        group.totals();
        group
    }

    fn totals(&mut self) {
        self.cpu = self.members.iter().map(|p| p.cpu_percent.max(0.0)).sum();
        self.memory = self.members.iter().map(|p| p.resident_bytes).sum();
        self.disk = self.members.iter().map(|p| process_io_rate(p)).sum();
        self.status = if self.members.iter().all(|p| p.state == 'T') {
            "Suspended"
        } else {
            ""
        };
    }

    pub(super) fn key(&self) -> String {
        format!("{}:{}", self.section.key(), self.name)
    }
}

fn sort_groups(groups: &mut [Group], sort: SortBy, descending: bool) {
    groups.sort_by(|a, b| {
        let order = match sort {
            SortBy::Cpu => a.cpu.total_cmp(&b.cpu),
            SortBy::Memory => a.memory.cmp(&b.memory),
            SortBy::Io => a.disk.cmp(&b.disk),
            SortBy::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
            SortBy::Pid => b.lead.pid.cmp(&a.lead.pid),
        };
        let order = if descending { order.reverse() } else { order };
        order.then_with(|| a.lead.pid.cmp(&b.lead.pid))
    });
}

/// Splits already filtered and sorted rows into the three Task Manager
/// sections. User processes that match a desktop entry become apps, merged by
/// application name; other user processes are background processes and
/// processes owned by other accounts are Linux (system) processes.
pub(super) fn build_groups(
    rows: &[ProcessRow],
    index: &AppIndex,
    my_uid: u32,
    sort: SortBy,
    descending: bool,
) -> Vec<Group> {
    let mut apps: Vec<Group> = Vec::new();
    let mut app_slot: HashMap<usize, usize> = HashMap::new();
    let mut background = Vec::new();
    let mut system = Vec::new();
    for row in rows {
        let p = &row.process;
        if p.user_id != my_uid {
            system.push(Group::single(row, Section::System));
        } else if let Some(app) = index.lookup(p) {
            let slot = *app_slot.entry(app).or_insert_with(|| {
                apps.push(Group {
                    name: index.name(app).to_owned(),
                    section: Section::Apps,
                    lead: p.clone(),
                    members: Vec::new(),
                    cpu: 0.0,
                    memory: 0,
                    disk: 0,
                    status: "",
                });
                apps.len() - 1
            });
            apps[slot].members.push(p.clone());
        } else {
            background.push(Group::single(row, Section::Background));
        }
    }
    for group in &mut apps {
        // The lead is the oldest process, which is normally the main one.
        if let Some(lead) = group.members.iter().min_by_key(|p| p.start_ticks) {
            group.lead = lead.clone();
        }
        group.totals();
    }
    sort_groups(&mut apps, sort, descending);
    sort_groups(&mut background, sort, descending);
    sort_groups(&mut system, sort, descending);
    let mut all = apps;
    all.extend(background);
    all.extend(system);
    all
}

// ---------------------------------------------------------------------------
// Session state kept in egui memory (no new fields on the app struct).
// ---------------------------------------------------------------------------

#[derive(Clone, Default)]
struct State {
    collapsed: HashSet<String>,
    open_apps: HashSet<String>,
    ungrouped: bool,
    always_on_top: bool,
    font_active: bool,
    applied_fewer: Option<bool>,
    restore_size: Option<Vec2>,
    scroll_y: f32,
    view_h: f32,
}

fn state<R>(ctx: &egui::Context, f: impl FnOnce(&mut State) -> R) -> R {
    ctx.data_mut(|data| f(data.get_temp_mut_or_default::<State>(egui::Id::new("win10-state"))))
}

pub(super) fn modern(app: &TaskottoApp) -> bool {
    app.settings.theme == Theme::Windows10
        && app.settings.layout_mode.resolve(app.settings.theme) == LayoutMode::TopTabs
}

fn fewer(app: &TaskottoApp) -> bool {
    modern(app) && app.settings.fewer_details
}

/// Loads the Segoe UI stand-in while this look is active and restores the
/// built-in fonts when another look is selected. Called every frame; cheap.
pub(super) fn sync(app: &mut TaskottoApp, ctx: &egui::Context) {
    let wants_font = modern(app);
    let font_active = state(ctx, |s| s.font_active);
    if wants_font && !font_active {
        if let Some(data) = ui_font_bytes() {
            let mut fonts = egui::FontDefinitions::default();
            fonts.font_data.insert(
                "win10-ui".to_owned(),
                std::sync::Arc::new(egui::FontData::from_owned(data)),
            );
            if let Some(family) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
                family.insert(0, "win10-ui".to_owned());
            }
            ctx.set_fonts(fonts);
            state(ctx, |s| s.font_active = true);
        }
    } else if !wants_font && font_active {
        ctx.set_fonts(egui::FontDefinitions::default());
        state(ctx, |s| s.font_active = false);
    }
    if !wants_font {
        return;
    }
    // Compact view lives on the processes page only.
    if app.settings.fewer_details && app.page != Page::Processes && app.page != Page::Preferences {
        app.page = Page::Processes;
    }
    let want_fewer = app.settings.fewer_details;
    let applied = state(ctx, |s| s.applied_fewer);
    if applied != Some(want_fewer) {
        if applied.is_none() && !want_fewer {
            // Normal startup size is chosen by the launcher.
        } else if want_fewer {
            let current = ctx.input(|i| i.viewport().inner_rect.map(|r| r.size()));
            state(ctx, |s| s.restore_size = current);
            ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(Vec2::new(300.0, 260.0)));
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(404.0, 480.0)));
        } else {
            let size = state(ctx, |s| s.restore_size.take()).unwrap_or(Vec2::new(1000.0, 640.0));
            ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(Vec2::new(650.0, 420.0)));
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
        }
        state(ctx, |s| s.applied_fewer = Some(want_fewer));
    }
}

fn ui_font_bytes() -> Option<Vec<u8>> {
    // Closest available metrics to Segoe UI; Selawik is metric compatible.
    const CANDIDATES: [&str; 6] = [
        "/usr/share/fonts/truetype/selawik/selawk.ttf",
        "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/opentype/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/truetype/open-sans/OpenSans-Regular.ttf",
        "/usr/share/fonts/TTF/NotoSans-Regular.ttf",
    ];
    CANDIDATES.iter().find_map(|path| fs::read(path).ok())
}

fn toggle_fewer(app: &mut TaskottoApp, ctx: &egui::Context) {
    app.settings.fewer_details = !app.settings.fewer_details;
    if app.settings.fewer_details {
        app.page = Page::Processes;
    }
    app.save_preferences(ctx);
}

// ---------------------------------------------------------------------------
// Palette
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct Pal {
    paint: ComponentPaint,
    ten: TenPalette,
    dark: bool,
    ink: Color32,
    muted: Color32,
    table: Color32,
    chrome: Color32,
    menu: Color32,
    border: Color32,
    selected: Color32,
    hover: Color32,
    accent: Color32,
}

impl Pal {
    fn new(app: &TaskottoApp) -> Self {
        let paint = ComponentPaint::from_settings(&app.settings);
        let ten = paint.ten();
        let dark = paint.dark;
        let table = paint.table(ten.table);
        let menu = paint.control(ten.bar);
        Self {
            paint,
            ten,
            dark,
            ink: paint.on_table(if dark { ten.ink } else { Color32::BLACK }),
            muted: paint.on_table(if dark {
                ten.ink_muted
            } else {
                Color32::from_rgb(96, 96, 96)
            }),
            table,
            chrome: paint.control(if dark {
                ten.bar
            } else {
                Color32::from_rgb(240, 240, 240)
            }),
            menu,
            border: paint.border(if dark {
                ten.border
            } else {
                Color32::from_rgb(217, 217, 217)
            }),
            selected: paint.selection(if dark {
                ten.selected
            } else {
                Color32::from_rgb(205, 232, 255)
            }),
            hover: paint.hover(if dark {
                ten.hover
            } else {
                Color32::from_rgb(229, 243, 255)
            }),
            accent: accent(app),
        }
    }

    fn on_chrome(&self) -> Color32 {
        self.paint.on_control(
            self.chrome,
            if self.dark {
                self.ten.ink
            } else {
                Color32::BLACK
            },
        )
    }
}

fn font(size: f32) -> FontId {
    FontId::proportional(size)
}

fn text_width(painter: &egui::Painter, text: &str, size: f32) -> f32 {
    painter
        .layout_no_wrap(text.to_owned(), font(size), Color32::WHITE)
        .size()
        .x
}

// ---------------------------------------------------------------------------
// Menu, tabs, bottom bar
// ---------------------------------------------------------------------------

pub(super) fn topbar(app: &mut TaskottoApp, ctx: &egui::Context) {
    sync(app, ctx);
    let pal = Pal::new(app);
    egui::TopBottomPanel::top("win10-menu")
        .frame(
            Frame::NONE
                .fill(pal.menu)
                .inner_margin(Margin::symmetric(2, 1)),
        )
        .show(ctx, |ui| {
            if pal.dark || pal.paint.control.is_some() {
                ui.visuals_mut().override_text_color = Some(pal.on_chrome());
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.spacing_mut().button_padding = Vec2::new(8.0, 2.0);
                let widgets = &mut ui.visuals_mut().widgets;
                widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
                widgets.inactive.bg_stroke = Stroke::NONE;
                ui.menu_button("File", |ui| file_menu(app, ctx, ui));
                ui.menu_button("Options", |ui| options_menu(app, ctx, ui));
                ui.menu_button("View", |ui| view_menu(app, ctx, ui));
            });
        });
}

fn file_menu(app: &mut TaskottoApp, ctx: &egui::Context, ui: &mut egui::Ui) {
    if ui.button("Run new task").clicked() {
        app.new_task.open = true;
        app.new_task.error = None;
        ui.close();
    }
    ui.separator();
    if ui.button("Exit").clicked() {
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        ui.close();
    }
}

fn options_menu(app: &mut TaskottoApp, ctx: &egui::Context, ui: &mut egui::Ui) {
    let mut on_top = state(ctx, |s| s.always_on_top);
    if ui.checkbox(&mut on_top, "Always on top").changed() {
        state(ctx, |s| s.always_on_top = on_top);
        // The compositor may ignore this request (labwc honours it).
        ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(if on_top {
            egui::WindowLevel::AlwaysOnTop
        } else {
            egui::WindowLevel::Normal
        }));
    }
    for label in [
        "Minimize on use",
        "Hide when minimized",
        "Show full account name",
    ] {
        ui.add_enabled(false, egui::Button::new(label))
            .on_disabled_hover_text("Not available in Taskotto");
    }
    ui.separator();
    let mut all_users = !app.settings.only_my_processes;
    if ui
        .checkbox(&mut all_users, "Show processes from all users")
        .changed()
    {
        app.settings.only_my_processes = !all_users;
        app.save_preferences(ctx);
    }
    if ui
        .checkbox(&mut app.settings.show_kernel_threads, "Show kernel threads")
        .changed()
    {
        app.save_preferences(ctx);
    }
    ui.separator();
    if ui.button("Taskotto settings…").clicked() {
        app.page = Page::Preferences;
        ui.close();
    }
}

fn view_menu(app: &mut TaskottoApp, ctx: &egui::Context, ui: &mut egui::Ui) {
    if ui.button("Refresh now    F5").clicked() {
        let _ = app.worker.commands.send(Command::Refresh);
        ui.close();
    }
    ui.menu_button("Update speed", |ui| {
        if app.settings.low_overhead {
            ui.label(RichText::new("Low-overhead: at least 3 s").small().weak());
        }
        for (ms, label) in [(500, "High"), (1_500, "Normal"), (5_000, "Low")] {
            if ui.radio(app.settings.refresh_ms == ms, label).clicked() {
                app.settings.refresh_ms = ms;
                app.save_preferences(ctx);
                ui.close();
            }
        }
        ui.add_enabled(false, egui::RadioButton::new(false, "Paused"))
            .on_disabled_hover_text("Pausing the sampler is not supported");
    });
    ui.separator();
    let on_processes = app.page == Page::Processes && !app.settings.fewer_details;
    let mut grouped = !state(ctx, |s| s.ungrouped);
    if ui
        .add_enabled(
            on_processes,
            egui::Checkbox::new(&mut grouped, "Group by type"),
        )
        .changed()
    {
        state(ctx, |s| s.ungrouped = !grouped);
    }
    if ui
        .add_enabled(on_processes, egui::Button::new("Expand all"))
        .clicked()
    {
        state(ctx, |s| {
            s.collapsed.clear();
            if let Some(index) = app.snapshot.as_ref().map(|_| app_index()) {
                for name in index.apps.iter().map(|a| a.name.clone()) {
                    s.open_apps.insert(format!("apps:{name}"));
                }
            }
        });
        ui.close();
    }
    if ui
        .add_enabled(on_processes, egui::Button::new("Collapse all"))
        .clicked()
    {
        state(ctx, |s| {
            s.open_apps.clear();
            for section in [Section::Apps, Section::Background, Section::System] {
                s.collapsed.insert(section.key().to_owned());
            }
        });
        ui.close();
    }
    ui.add_enabled(false, egui::Button::new("Status values"))
        .on_disabled_hover_text("Not available in Taskotto");
    ui.separator();
    if ui.button("Find processes…    Ctrl+F").clicked() {
        app.page = Page::Processes;
        app.settings.fewer_details = false;
        app.focus_search = true;
        ui.close();
    }
}

pub(super) fn navigation(app: &mut TaskottoApp, ctx: &egui::Context) {
    if fewer(app) {
        return;
    }
    let pal = Pal::new(app);
    egui::TopBottomPanel::top("win10-tabs")
        .frame(Frame::NONE.fill(pal.menu).inner_margin(Margin {
            left: 0,
            right: 0,
            top: 3,
            bottom: 0,
        }))
        .show(ctx, |ui| {
            let tabs = [
                (Page::Processes, "Processes"),
                (Page::Performance, "Performance"),
                (Page::AppHistory, "App history"),
                (Page::Startup, "Startup"),
                (Page::Users, "Users"),
                (Page::Details, "Details"),
                (Page::Services, "Services"),
            ];
            let (strip, _) =
                ui.allocate_exact_size(egui::vec2(ui.available_width(), 24.0), Sense::hover());
            let painter = ui.painter().clone();
            painter.line_segment(
                [strip.left_bottom(), strip.right_bottom()],
                Stroke::new(1.0_f32, pal.border),
            );
            let mut x = strip.left() + 8.0;
            for (page, label) in tabs {
                let width = text_width(&painter, label, 12.0) + 26.0;
                let rect = Rect::from_min_size(egui::pos2(x, strip.top()), egui::vec2(width, 24.0));
                x += width - 1.0;
                let response =
                    ui.interact(rect, ui.id().with(("win10-tab", label)), Sense::click());
                response.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::WidgetType::Button,
                        true,
                        app.page == page,
                        label,
                    )
                });
                let selected = app.page == page;
                let top_pad = if selected { 0.0 } else { 2.0 };
                let tab = Rect::from_min_max(
                    egui::pos2(rect.left(), rect.top() + top_pad),
                    egui::pos2(
                        rect.right(),
                        rect.bottom() + if selected { 1.0 } else { 0.0 },
                    ),
                );
                let fill = if selected {
                    pal.table
                } else if response.hovered() {
                    pal.hover
                } else {
                    pal.chrome
                };
                painter.rect_filled(tab, 0.0, fill);
                let edge = Stroke::new(1.0_f32, pal.border);
                painter.line_segment([tab.left_top(), tab.left_bottom()], edge);
                painter.line_segment([tab.right_top(), tab.right_bottom()], edge);
                painter.line_segment([tab.left_top(), tab.right_top()], edge);
                if selected {
                    // Open at the bottom: the tab joins the white body.
                    painter.line_segment(
                        [
                            egui::pos2(tab.left() + 1.0, tab.bottom()),
                            egui::pos2(tab.right() - 1.0, tab.bottom()),
                        ],
                        Stroke::new(1.0_f32, pal.table),
                    );
                }
                painter.text(
                    egui::pos2(tab.center().x, tab.center().y),
                    Align2::CENTER_CENTER,
                    label,
                    font(12.0),
                    pal.paint.on_control(
                        fill,
                        if pal.dark {
                            pal.ten.ink
                        } else {
                            Color32::BLACK
                        },
                    ),
                );
                if response.has_focus() {
                    painter.rect_stroke(
                        tab.shrink(3.0),
                        0.0,
                        Stroke::new(1.0_f32, pal.accent),
                        StrokeKind::Inside,
                    );
                }
                if response.clicked() {
                    app.page = page;
                }
            }
        });
}

pub(super) fn statusbar(app: &mut TaskottoApp, ctx: &egui::Context) {
    let pal = Pal::new(app);
    let fewer_mode = fewer(app);
    let can_act = app.selected_process().is_some_and(can_signal_process);
    let end_task_page = matches!(app.page, Page::Processes | Page::Details);
    egui::TopBottomPanel::bottom("win10-bottom")
        .frame(
            Frame::NONE
                .fill(pal.chrome)
                .inner_margin(Margin::symmetric(12, 7)),
        )
        .show(ctx, |ui| {
            if pal.dark || pal.paint.control.is_some() {
                ui.visuals_mut().override_text_color = Some(pal.on_chrome());
            }
            ui.horizontal(|ui| {
                // "Fewer details" / "More details" link with a chevron.
                let label = if fewer_mode {
                    "More details"
                } else {
                    "Fewer details"
                };
                let width = text_width(ui.painter(), label, 12.0) + 22.0;
                let (rect, response) =
                    ui.allocate_exact_size(egui::vec2(width, 23.0), Sense::click());
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label)
                });
                let ink = pal.on_chrome();
                let chevron_center = egui::pos2(rect.left() + 7.0, rect.center().y);
                draw_chevron(ui.painter(), chevron_center, !fewer_mode, ink, 1.3);
                ui.painter().text(
                    egui::pos2(rect.left() + 18.0, rect.center().y),
                    Align2::LEFT_CENTER,
                    label,
                    font(12.0),
                    ink,
                );
                if response.hovered() {
                    let y = rect.center().y + 8.0;
                    ui.painter().line_segment(
                        [
                            egui::pos2(rect.left() + 18.0, y),
                            egui::pos2(rect.right(), y),
                        ],
                        Stroke::new(1.0_f32, ink),
                    );
                }
                if response.has_focus() {
                    ui.painter().rect_stroke(
                        rect,
                        0.0,
                        Stroke::new(1.0_f32, pal.accent),
                        StrokeKind::Inside,
                    );
                }
                if response.clicked() {
                    toggle_fewer(app, ctx);
                }
                if end_task_page || fewer_mode {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if flat_button(ui, &pal, "End task", can_act) {
                            app.queue_action(SignalAction::Terminate);
                        }
                    });
                }
            });
        });
}

fn flat_button(ui: &mut egui::Ui, pal: &Pal, label: &str, enabled: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(78.0, 23.0),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let fill = if !enabled {
        pal.chrome
    } else if response.is_pointer_button_down_on() {
        Color32::from_rgb(204, 228, 247)
    } else if response.hovered() {
        Color32::from_rgb(229, 241, 251)
    } else {
        pal.paint.control(if pal.dark {
            Color32::from_rgb(62, 62, 62)
        } else {
            Color32::from_rgb(225, 225, 225)
        })
    };
    let border = if !enabled {
        pal.border
    } else if response.hovered() {
        pal.accent
    } else {
        pal.paint.border(if pal.dark {
            Color32::from_rgb(110, 110, 110)
        } else {
            Color32::from_rgb(173, 173, 173)
        })
    };
    ui.painter().rect_filled(rect, 0.0, fill);
    ui.painter()
        .rect_stroke(rect, 0.0, Stroke::new(1.0_f32, border), StrokeKind::Inside);
    let ink = pal.paint.on_control(
        fill,
        if pal.dark {
            pal.ten.ink
        } else {
            Color32::BLACK
        },
    );
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        font(12.0),
        if enabled {
            ink
        } else {
            ink.gamma_multiply(0.45)
        },
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect.shrink(3.0),
            0.0,
            Stroke::new(1.0_f32, pal.accent),
            StrokeKind::Inside,
        );
    }
    enabled && response.clicked()
}

/// A thin chevron: apex up (`up == true`, "^") or down ("v").
fn draw_chevron(painter: &egui::Painter, center: egui::Pos2, up: bool, color: Color32, width: f32) {
    let (d, h) = (3.5, 1.9);
    let (near, far) = if up { (h, -h) } else { (-h, h) };
    let points = vec![
        egui::pos2(center.x - d, center.y + near),
        egui::pos2(center.x, center.y + far),
        egui::pos2(center.x + d, center.y + near),
    ];
    painter.add(egui::Shape::line(points, Stroke::new(width, color)));
}

fn draw_expander(painter: &egui::Painter, center: egui::Pos2, open: bool, color: Color32) {
    let d = 3.0;
    let points = if open {
        vec![
            egui::pos2(center.x - d, center.y - d * 0.6),
            egui::pos2(center.x, center.y + d * 0.6),
            egui::pos2(center.x + d, center.y - d * 0.6),
        ]
    } else {
        vec![
            egui::pos2(center.x - d * 0.6, center.y - d),
            egui::pos2(center.x + d * 0.6, center.y),
            egui::pos2(center.x - d * 0.6, center.y + d),
        ]
    };
    painter.add(egui::Shape::line(points, Stroke::new(1.2_f32, color)));
}

/// Original generic icons drawn in code: a window for apps, a small cog-like
/// square for background processes.
fn draw_icon(painter: &egui::Painter, rect: Rect, app: bool, accent: Color32, inner: Color32) {
    if app {
        painter.rect_filled(rect, 1.0, inner);
        painter.rect_stroke(rect, 1.0, Stroke::new(1.0_f32, accent), StrokeKind::Inside);
        painter.rect_filled(
            Rect::from_min_size(rect.min, egui::vec2(rect.width(), 4.0)),
            1.0,
            accent,
        );
    } else {
        painter.rect_filled(rect.shrink(1.0), 2.0, Color32::from_rgb(120, 130, 142));
        painter.rect_filled(rect.shrink(5.0), 0.0, inner);
    }
}

// ---------------------------------------------------------------------------
// Processes tab
// ---------------------------------------------------------------------------

const ROW_H: f32 = 25.0;
const HEADER_H: f32 = 56.0;

#[derive(Clone, Copy)]
struct Cols {
    status: f32,
    cpu: f32,
    memory: f32,
    disk: f32,
    network: f32,
    width: f32,
}

impl Cols {
    fn new(width: f32) -> Self {
        let narrow = width < 780.0;
        let (status, cpu, memory, disk, network) = if narrow {
            (70.0, 64.0, 92.0, 84.0, 84.0)
        } else {
            (100.0, 80.0, 104.0, 100.0, 100.0)
        };
        Self {
            status,
            cpu,
            memory,
            disk,
            network,
            width,
        }
    }
    fn fixed(&self) -> f32 {
        self.status + self.cpu + self.memory + self.disk + self.network
    }
    fn name(&self) -> f32 {
        (self.width - self.fixed()).max(120.0)
    }
    /// Left edges of Name, Status, CPU, Memory, Disk, Network.
    fn edges(&self, left: f32) -> [f32; 7] {
        let name = self.name();
        let a = left + name;
        let b = a + self.status;
        let c = b + self.cpu;
        let d = c + self.memory;
        let e = d + self.disk;
        [left, a, b, c, d, e, e + self.network]
    }
}

#[derive(Clone)]
enum Line {
    Section(Section, usize),
    Group(usize),
    Child(usize, usize),
}

fn selected_id(app: &TaskottoApp) -> Option<(i32, u64)> {
    app.selected
}

fn process_id(p: &Process) -> (i32, u64) {
    (p.pid, p.start_ticks)
}

pub(super) fn processes(app: &mut TaskottoApp, ui: &mut egui::Ui) {
    let pal = Pal::new(app);
    let ctx = ui.ctx().clone();
    if app.snapshot.is_none() {
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.add_space(12.0);
            ui.spinner();
            ui.label("Loading process information…");
        });
        return;
    }
    if app.focus_search || !app.query.is_empty() {
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            let search = ui.add_sized(
                [ui.available_width().min(300.0), 22.0],
                egui::TextEdit::singleline(&mut app.query).hint_text("Filter processes (Ctrl+F)"),
            );
            if app.focus_search {
                search.request_focus();
                app.focus_search = false;
            }
            if ui.small_button("Clear ×").clicked() {
                app.query.clear();
            }
        });
    }
    let rows = app.processes();
    let fewer_mode = fewer(app);
    let ungrouped = state(&ctx, |s| s.ungrouped) || fewer_mode;
    let groups = build_groups(
        &rows,
        app_index(),
        app.my_uid,
        app.settings.sort_by,
        app.settings.descending,
    );
    if fewer_mode {
        fewer_list(app, ui, &pal, &groups);
        return;
    }
    let cols = Cols::new(ui.available_width());
    paint_header(app, ui, &pal, &cols);
    if rows.is_empty() {
        ui.add_space(20.0);
        ui.vertical_centered(|ui| {
            ui.label("No matching processes");
            if ui.button("Clear filter").clicked() {
                app.query.clear();
            }
        });
        return;
    }
    // Flatten to display lines.
    let (collapsed, open_apps) = state(&ctx, |s| (s.collapsed.clone(), s.open_apps.clone()));
    let mut lines: Vec<Line> = Vec::with_capacity(groups.len() + 4);
    if ungrouped {
        // Flat list: every process once, no section rows.
        for (i, group) in groups.iter().enumerate() {
            lines.push(Line::Group(i));
            if group.section == Section::Apps
                && group.members.len() > 1
                && open_apps.contains(&group.key())
            {
                for m in 0..group.members.len() {
                    lines.push(Line::Child(i, m));
                }
            }
        }
    } else {
        for section in [Section::Apps, Section::Background, Section::System] {
            let indices: Vec<usize> = groups
                .iter()
                .enumerate()
                .filter(|(_, g)| g.section == section)
                .map(|(i, _)| i)
                .collect();
            if indices.is_empty() {
                continue;
            }
            lines.push(Line::Section(section, indices.len()));
            if collapsed.contains(section.key()) {
                continue;
            }
            for i in indices {
                lines.push(Line::Group(i));
                let group = &groups[i];
                if group.members.len() > 1 && open_apps.contains(&group.key()) {
                    for m in 0..group.members.len() {
                        lines.push(Line::Child(i, m));
                    }
                }
            }
        }
    }
    keyboard_navigation(app, ui, &lines, &groups);
    let selected = selected_id(app);
    let (offset, _) = state(&ctx, |s| (s.scroll_y, s.view_h));
    let mut scroll = egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .id_salt("win10-processes-scroll");
    // Keep the keyboard selection in view.
    if let Some(sel) = selected
        && ui.input(|i| i.key_pressed(egui::Key::ArrowDown) || i.key_pressed(egui::Key::ArrowUp))
        && let Some(row) = lines.iter().position(|line| match line {
            Line::Group(g) => process_id(&groups[*g].lead) == sel,
            Line::Child(g, m) => process_id(&groups[*g].members[*m]) == sel,
            Line::Section(..) => false,
        })
    {
        let top = row as f32 * ROW_H;
        let view = ui.available_height();
        if top < offset {
            scroll = scroll.vertical_scroll_offset(top);
        } else if top + ROW_H > offset + view {
            scroll = scroll.vertical_scroll_offset(top + ROW_H - view);
        }
    }
    let output = scroll.show_rows(ui, ROW_H, lines.len(), |ui, range| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        for index in range {
            match lines[index].clone() {
                Line::Section(section, count) => section_row(
                    app,
                    ui,
                    &pal,
                    &cols,
                    section,
                    count,
                    !collapsed.contains(section.key()),
                ),
                Line::Group(g) => group_row(
                    app,
                    ui,
                    &pal,
                    &cols,
                    &groups[g],
                    &groups[g].lead.clone(),
                    index,
                    open_apps.contains(&groups[g].key()),
                    0,
                ),
                Line::Child(g, m) => {
                    let member = groups[g].members[m].clone();
                    group_row(app, ui, &pal, &cols, &groups[g], &member, index, false, 1)
                }
            }
        }
    });
    state(&ctx, |s| {
        s.scroll_y = output.state.offset.y;
        s.view_h = output.inner_rect.height();
    });
}

fn keyboard_navigation(app: &mut TaskottoApp, ui: &egui::Ui, lines: &[Line], groups: &[Group]) {
    if ui.ctx().wants_keyboard_input() || app.pending.is_some() {
        return;
    }
    let (down, up, delete) = ui.input(|i| {
        (
            i.key_pressed(egui::Key::ArrowDown),
            i.key_pressed(egui::Key::ArrowUp),
            i.key_pressed(egui::Key::Delete),
        )
    });
    if delete && app.selected.is_some() {
        app.queue_action(SignalAction::Terminate);
        return;
    }
    if !down && !up {
        return;
    }
    let ids: Vec<(i32, u64)> = lines
        .iter()
        .filter_map(|line| match line {
            Line::Group(g) => Some(process_id(&groups[*g].lead)),
            Line::Child(g, m) => Some(process_id(&groups[*g].members[*m])),
            Line::Section(..) => None,
        })
        .collect();
    if ids.is_empty() {
        return;
    }
    let current = app
        .selected
        .and_then(|sel| ids.iter().position(|id| *id == sel));
    let next = match (current, down) {
        (None, _) => 0,
        (Some(i), true) => (i + 1).min(ids.len() - 1),
        (Some(i), false) => i.saturating_sub(1),
    };
    app.selected = Some(ids[next]);
}

fn paint_header(app: &mut TaskottoApp, ui: &mut egui::Ui, pal: &Pal, cols: &Cols) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(cols.width, HEADER_H), Sense::hover());
    let edges = cols.edges(rect.left());
    let snapshot = app.snapshot.clone();
    let (cpu_total, mem_total, disk_total, net_total) =
        snapshot.as_ref().map_or((0.0, 0.0, 0, 0), |s| {
            (
                s.cpu_percent,
                s.memory.used_fraction() * 100.0,
                s.rates.disk_read_per_second + s.rates.disk_write_per_second,
                s.rates.received_per_second + s.rates.sent_per_second,
            )
        });
    let painter = ui.painter().clone();
    painter.rect_filled(rect, 0.0, pal.table);
    let heat_ink = if pal.dark {
        Color32::from_rgb(235, 235, 235)
    } else {
        Color32::from_rgb(77, 96, 130)
    };
    let columns: [(usize, &str, Option<String>, Option<Color32>, Option<SortBy>); 6] = [
        (0, "Name", None, None, Some(SortBy::Name)),
        (1, "Status", None, None, None),
        (
            2,
            "CPU",
            Some(format_total_percent(cpu_total)),
            heat_color(
                heat_level(Heat::TotalPercent, f64::from(cpu_total)),
                pal.dark,
            ),
            Some(SortBy::Cpu),
        ),
        (
            3,
            "Memory",
            Some(format_total_percent(mem_total)),
            heat_color(
                heat_level(Heat::TotalPercent, f64::from(mem_total)),
                pal.dark,
            ),
            Some(SortBy::Memory),
        ),
        (
            4,
            "Disk",
            Some(format_disk(disk_total)),
            heat_color(
                heat_level(Heat::Disk, disk_total as f64 / 1_048_576.0),
                pal.dark,
            ),
            Some(SortBy::Io),
        ),
        (5, "Network", Some(format_bits(net_total)), None, None),
    ];
    for (index, label, total, fill, sort) in columns {
        let cell = Rect::from_min_max(
            egui::pos2(edges[index], rect.top()),
            egui::pos2(edges[index + 1], rect.bottom()),
        );
        if let Some(fill) = fill {
            painter.rect_filled(cell, 0.0, fill);
        }
        if index > 0 {
            painter.line_segment(
                [cell.left_top(), cell.left_bottom()],
                Stroke::new(1.0_f32, pal.border),
            );
        }
        let numeric = index >= 2;
        let anchor_x = if numeric {
            cell.right() - 8.0
        } else {
            cell.left() + 8.0
        };
        let align = if numeric {
            Align2::RIGHT_BOTTOM
        } else {
            Align2::LEFT_BOTTOM
        };
        painter.text(
            egui::pos2(anchor_x, cell.bottom() - 6.0),
            align,
            label,
            font(12.0),
            pal.ink,
        );
        if let Some(total) = total {
            let size = if total.len() > 6 { 13.0 } else { 20.0 };
            painter.text(
                egui::pos2(anchor_x, cell.bottom() - 21.0),
                if numeric {
                    Align2::RIGHT_BOTTOM
                } else {
                    Align2::LEFT_BOTTOM
                },
                total,
                font(size),
                heat_ink,
            );
        }
        if let Some(sort) = sort {
            let response = ui.interact(cell, ui.id().with(("win10-sort", label)), Sense::click());
            response.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::WidgetType::Button,
                    true,
                    format!("Sort by {label}"),
                )
            });
            if response.hovered() {
                painter.rect_stroke(
                    cell,
                    0.0,
                    Stroke::new(1.0_f32, pal.border),
                    StrokeKind::Inside,
                );
            }
            if response.has_focus() {
                painter.rect_stroke(
                    cell.shrink(2.0),
                    0.0,
                    Stroke::new(1.0_f32, pal.accent),
                    StrokeKind::Inside,
                );
            }
            if app.settings.sort_by == sort {
                draw_chevron(
                    &painter,
                    egui::pos2(cell.center().x, cell.top() + 5.0),
                    !app.settings.descending,
                    pal.muted,
                    1.0,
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
            response.on_hover_text(format!("Sort by {label}"));
        }
    }
    painter.line_segment(
        [rect.left_bottom(), rect.right_bottom()],
        Stroke::new(1.0_f32, pal.border),
    );
}

fn section_row(
    app: &mut TaskottoApp,
    ui: &mut egui::Ui,
    pal: &Pal,
    cols: &Cols,
    section: Section,
    count: usize,
    open: bool,
) {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(cols.width, ROW_H), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::WidgetType::Button,
            true,
            format!("{} ({count})", section.label()),
        )
    });
    let fill = if response.hovered() {
        pal.hover
    } else {
        pal.table
    };
    ui.painter().rect_filled(rect, 0.0, fill);
    let ink = if pal.dark {
        Color32::from_rgb(160, 200, 245)
    } else {
        Color32::from_rgb(30, 57, 91)
    };
    draw_expander(
        ui.painter(),
        egui::pos2(rect.left() + 14.0, rect.center().y),
        open,
        ink,
    );
    ui.painter().text(
        egui::pos2(rect.left() + 28.0, rect.center().y),
        Align2::LEFT_CENTER,
        format!("{} ({count})", section.label()),
        font(12.0),
        ink,
    );
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect.shrink(1.0),
            0.0,
            Stroke::new(1.0_f32, pal.accent),
            StrokeKind::Inside,
        );
    }
    if response.clicked() {
        state(ui.ctx(), |s| {
            if !s.collapsed.remove(section.key()) {
                s.collapsed.insert(section.key().to_owned());
            }
        });
    }
    let _ = app;
}

#[allow(clippy::too_many_arguments)]
fn group_row(
    app: &mut TaskottoApp,
    ui: &mut egui::Ui,
    pal: &Pal,
    cols: &Cols,
    group: &Group,
    shown: &ProcessHandle,
    line_index: usize,
    open: bool,
    depth: usize,
) {
    let child = depth > 0;
    let multi = !child && group.members.len() > 1;
    let (rect, response) = ui.allocate_exact_size(egui::vec2(cols.width, ROW_H), Sense::click());
    let id = process_id(shown);
    let selected = app.selected == Some(id);
    let base = pal.table;
    let background = if selected {
        pal.selected
    } else if response.hovered() {
        pal.hover
    } else {
        base
    };
    let painter = ui.painter().clone();
    painter.rect_filled(rect, 0.0, background);
    let edges = cols.edges(rect.left());
    let snapshot = app.snapshot.clone();
    let total_mem = snapshot.as_ref().map_or(1, |s| s.memory.total.max(1)) as f64;
    let _ = total_mem;
    // Values: groups show sums, children their own numbers.
    let (cpu, memory, disk, status) = if child {
        (
            shown.cpu_percent,
            shown.resident_bytes,
            process_io_rate(shown),
            if shown.state == 'T' { "Suspended" } else { "" },
        )
    } else {
        (group.cpu, group.memory, group.disk, group.status)
    };
    let ink = if selected && pal.paint.selection.is_some() {
        crate::theme::readable_text(pal.selected)
    } else if pal.paint.hover.is_some() && response.hovered() {
        crate::theme::readable_text(pal.hover)
    } else {
        pal.ink
    };
    // Heat-map cells. A selected row blends the tint into the selection.
    let tint = |level: u8| -> Option<Color32> {
        heat_color(level, pal.dark).map(|c| {
            if selected {
                blend(c, pal.selected, 0.5)
            } else if response.hovered() {
                blend(c, pal.hover, 0.4)
            } else {
                c
            }
        })
    };
    let cells = [
        (2usize, tint(heat_level(Heat::Cpu, f64::from(cpu)))),
        (
            3,
            tint(heat_level(Heat::Memory, memory as f64 / 1_048_576.0)),
        ),
        (4, tint(heat_level(Heat::Disk, disk as f64 / 1_048_576.0))),
    ];
    for (column, fill) in cells {
        if let Some(fill) = fill {
            painter.rect_filled(
                Rect::from_min_max(
                    egui::pos2(edges[column], rect.top()),
                    egui::pos2(edges[column + 1], rect.bottom()),
                ),
                0.0,
                fill,
            );
        }
    }
    let name_left = rect.left() + if child { 52.0 } else { 28.0 };
    if multi {
        draw_expander(
            &painter,
            egui::pos2(rect.left() + 14.0, rect.center().y),
            open,
            ink,
        );
    }
    let icon = Rect::from_min_size(
        egui::pos2(name_left, rect.center().y - 7.0),
        egui::vec2(14.0, 14.0),
    );
    draw_icon(
        &painter,
        icon,
        group.section == Section::Apps,
        pal.accent,
        pal.table,
    );
    let label = if multi {
        format!("{} ({})", group.name, group.members.len())
    } else if child {
        format!("{} ({})", shown.name, shown.pid)
    } else {
        group.name.clone()
    };
    let name_clip = Rect::from_min_max(rect.min, egui::pos2(edges[1] - 6.0, rect.bottom()));
    painter.with_clip_rect(name_clip).text(
        egui::pos2(name_left + 20.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font(12.0),
        ink,
    );
    painter.text(
        egui::pos2(edges[1] + 8.0, rect.center().y),
        Align2::LEFT_CENTER,
        status,
        font(12.0),
        ink,
    );
    let right = |column: usize, text: String, color: Color32| {
        painter.text(
            egui::pos2(edges[column + 1] - 8.0, rect.center().y),
            Align2::RIGHT_CENTER,
            text,
            font(12.0),
            color,
        );
    };
    right(2, format_cpu(cpu), ink);
    right(3, format_memory(memory), ink);
    right(
        4,
        if shown.io_accessible || !child && group.members.iter().any(|m| m.io_accessible) {
            format_disk(disk)
        } else {
            "—".to_owned()
        },
        ink,
    );
    right(5, "—".to_owned(), pal.muted);
    if response.has_focus() {
        painter.rect_stroke(
            rect.shrink(1.0),
            0.0,
            Stroke::new(1.0_f32, pal.accent),
            StrokeKind::Inside,
        );
    }
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, group.name.clone())
    });
    let _ = line_index;
    if response.clicked() {
        app.selected = Some(id);
        if multi {
            let chevron = Rect::from_min_size(rect.min, egui::vec2(24.0, ROW_H));
            if response
                .interact_pointer_pos()
                .is_some_and(|pos| chevron.contains(pos))
            {
                toggle_open(ui.ctx(), group);
            }
        }
    }
    if multi && response.double_clicked() {
        toggle_open(ui.ctx(), group);
    }
    let response = response.on_hover_text(format!(
        "{}\nPID {}{}",
        shown.command,
        shown.pid,
        if group.members.len() > 1 && !child {
            format!(" · {} processes", group.members.len())
        } else {
            String::new()
        }
    ));
    context_menu(app, ui, pal, &response, group, shown);
}

fn toggle_open(ctx: &egui::Context, group: &Group) {
    let key = group.key();
    state(ctx, |s| {
        if !s.open_apps.remove(&key) {
            s.open_apps.insert(key);
        }
    });
}

fn blend(a: Color32, b: Color32, t: f32) -> Color32 {
    let mix = |x: u8, y: u8| (f32::from(x) * (1.0 - t) + f32::from(y) * t).round() as u8;
    Color32::from_rgb(mix(a.r(), b.r()), mix(a.g(), b.g()), mix(a.b(), b.b()))
}

fn executable_dir(pid: i32) -> Option<PathBuf> {
    fs::read_link(format!("/proc/{pid}/exe"))
        .ok()
        .and_then(|path| path.parent().map(Path::to_path_buf))
}

fn context_menu(
    app: &mut TaskottoApp,
    ui: &mut egui::Ui,
    _pal: &Pal,
    response: &egui::Response,
    group: &Group,
    shown: &ProcessHandle,
) {
    let id = process_id(shown);
    let multi = group.members.len() > 1 && shown.pid == group.lead.pid;
    let section_apps = group.section == Section::Apps;
    response.context_menu(|ui| {
        // Right-click selects, like the list view in the original.
        app.selected = Some(id);
        if multi || (section_apps && group.members.len() > 1) {
            let open = state(ui.ctx(), |s| s.open_apps.contains(&group.key()));
            if ui
                .button(if open { "Collapse" } else { "Expand" })
                .clicked()
            {
                toggle_open(ui.ctx(), group);
                ui.close();
            }
        }
        let can_act = can_signal_process(shown);
        if ui
            .add_enabled(can_act, egui::Button::new("End task"))
            .clicked()
        {
            app.queue_action(SignalAction::Terminate);
            ui.close();
        }
        ui.separator();
        if ui.button("Go to details").clicked() {
            app.page = Page::Details;
            app.settings.fewer_details = false;
            ui.close();
        }
        let dir = executable_dir(shown.pid);
        let open_location = ui.add_enabled(dir.is_some(), egui::Button::new("Open file location"));
        let open_location = if dir.is_none() {
            open_location.on_disabled_hover_text("The executable path is not readable")
        } else {
            open_location
        };
        if open_location.clicked() {
            if let Some(dir) = dir {
                if let Err(err) = std::process::Command::new("xdg-open").arg(&dir).spawn() {
                    app.notification = Some(format!("Could not open {}: {err}", dir.display()));
                }
            }
            ui.close();
        }
        ui.add_enabled(false, egui::Button::new("Search online"))
            .on_disabled_hover_text("Not available in Taskotto");
        ui.add_enabled(false, egui::Button::new("Properties"))
            .on_disabled_hover_text("Not available on Linux; use Go to details");
    });
    let _ = ui;
}

/// "Fewer details": a single "Name" list of apps.
fn fewer_list(app: &mut TaskottoApp, ui: &mut egui::Ui, pal: &Pal, groups: &[Group]) {
    let width = ui.available_width();
    let (header, _) = ui.allocate_exact_size(egui::vec2(width, 24.0), Sense::hover());
    ui.painter().rect_filled(header, 0.0, pal.table);
    ui.painter().text(
        egui::pos2(header.left() + 8.0, header.center().y),
        Align2::LEFT_CENTER,
        "Name",
        font(12.0),
        pal.ink,
    );
    ui.painter().line_segment(
        [header.left_bottom(), header.right_bottom()],
        Stroke::new(1.0_f32, pal.border),
    );
    let apps: Vec<&Group> = groups
        .iter()
        .filter(|g| g.section == Section::Apps)
        .collect();
    if apps.is_empty() {
        ui.add_space(24.0);
        ui.vertical_centered(|ui| {
            ui.label(RichText::new("No apps detected").color(pal.muted));
            ui.label(
                RichText::new("Apps are matched through installed desktop entries.")
                    .small()
                    .color(pal.muted),
            );
        });
        return;
    }
    let cols = Cols::new(width);
    // Keyboard handling shares the lines logic: one flat list of leads.
    let lines: Vec<Line> = groups
        .iter()
        .enumerate()
        .filter(|(_, g)| g.section == Section::Apps)
        .map(|(i, _)| Line::Group(i))
        .collect();
    keyboard_navigation(app, ui, &lines, groups);
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .id_salt("win10-fewer-scroll")
        .show_rows(ui, ROW_H, apps.len(), |ui, range| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            for index in range {
                let group = apps[index];
                let lead = group.lead.clone();
                fewer_row(app, ui, pal, &cols, group, &lead);
            }
        });
}

fn fewer_row(
    app: &mut TaskottoApp,
    ui: &mut egui::Ui,
    pal: &Pal,
    cols: &Cols,
    group: &Group,
    lead: &ProcessHandle,
) {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(cols.width, ROW_H), Sense::click());
    let id = process_id(lead);
    let selected = app.selected == Some(id);
    let fill = if selected {
        pal.selected
    } else if response.hovered() {
        pal.hover
    } else {
        pal.table
    };
    ui.painter().rect_filled(rect, 0.0, fill);
    let icon = Rect::from_min_size(
        egui::pos2(rect.left() + 10.0, rect.center().y - 7.0),
        egui::vec2(14.0, 14.0),
    );
    draw_icon(ui.painter(), icon, true, pal.accent, pal.table);
    let label = if group.members.len() > 1 {
        format!("{} ({})", group.name, group.members.len())
    } else {
        group.name.clone()
    };
    ui.painter().text(
        egui::pos2(rect.left() + 32.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font(12.0),
        pal.ink,
    );
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect.shrink(1.0),
            0.0,
            Stroke::new(1.0_f32, pal.accent),
            StrokeKind::Inside,
        );
    }
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, group.name.clone())
    });
    if response.clicked() {
        app.selected = Some(id);
    }
    let response = response.on_hover_text(lead.command.clone());
    context_menu(app, ui, pal, &response, group, lead);
}

// ---------------------------------------------------------------------------
// Details tab
// ---------------------------------------------------------------------------

const DETAILS_ROW_H: f32 = 19.0;

pub(super) fn details(app: &mut TaskottoApp, ui: &mut egui::Ui) {
    let pal = Pal::new(app);
    if app.snapshot.is_none() {
        ui.add_space(12.0);
        ui.spinner();
        return;
    }
    if app.focus_search || !app.query.is_empty() {
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            let search = ui.add_sized(
                [ui.available_width().min(300.0), 22.0],
                egui::TextEdit::singleline(&mut app.query).hint_text("Filter processes (Ctrl+F)"),
            );
            if app.focus_search {
                search.request_focus();
                app.focus_search = false;
            }
            if ui.small_button("Clear ×").clicked() {
                app.query.clear();
            }
        });
    }
    let rows = app.processes();
    let width = ui.available_width();
    // Name, PID, Status, User name, CPU, Memory, Description.
    let fixed = [70.0, 74.0, 120.0, 52.0, 130.0];
    let name_w = 190.0_f32.min((width * 0.25).max(110.0));
    let desc_w = (width - name_w - fixed.iter().sum::<f32>()).max(80.0);
    let widths = [
        name_w, fixed[0], fixed[1], fixed[2], fixed[3], fixed[4], desc_w,
    ];
    let mut edges = [0.0_f32; 8];
    let (header, _) = ui.allocate_exact_size(egui::vec2(width, 24.0), Sense::hover());
    edges[0] = header.left();
    for (i, w) in widths.iter().enumerate() {
        edges[i + 1] = edges[i] + w;
    }
    let labels: [(&str, Option<SortBy>, bool); 7] = [
        ("Name", Some(SortBy::Name), false),
        ("PID", Some(SortBy::Pid), true),
        ("Status", None, false),
        ("User name", None, false),
        ("CPU", Some(SortBy::Cpu), true),
        ("Memory (RSS)", Some(SortBy::Memory), true),
        ("Description", None, false),
    ];
    ui.painter().rect_filled(header, 0.0, pal.table);
    for (i, (label, sort, right_align)) in labels.iter().enumerate() {
        let cell = Rect::from_min_max(
            egui::pos2(edges[i], header.top()),
            egui::pos2(edges[i + 1], header.bottom()),
        );
        if i > 0 {
            ui.painter().line_segment(
                [
                    cell.left_top() + egui::vec2(0.0, 3.0),
                    cell.left_bottom() - egui::vec2(0.0, 3.0),
                ],
                Stroke::new(1.0_f32, pal.border),
            );
        }
        ui.painter().with_clip_rect(cell).text(
            if *right_align {
                egui::pos2(cell.right() - 8.0, cell.center().y + 2.0)
            } else {
                egui::pos2(cell.left() + 8.0, cell.center().y + 2.0)
            },
            if *right_align {
                Align2::RIGHT_CENTER
            } else {
                Align2::LEFT_CENTER
            },
            *label,
            font(12.0),
            pal.ink,
        );
        if let Some(sort) = sort {
            if app.settings.sort_by == *sort {
                draw_chevron(
                    ui.painter(),
                    egui::pos2(cell.center().x, cell.top() + 4.0),
                    !app.settings.descending,
                    pal.muted,
                    1.0,
                );
            }
            let response = ui.interact(cell, ui.id().with(("win10-dsort", *label)), Sense::click());
            if response.hovered() {
                ui.painter()
                    .rect_filled(cell, 0.0, pal.hover.gamma_multiply(0.6));
            }
            if response.clicked() {
                if app.settings.sort_by == *sort {
                    app.settings.descending = !app.settings.descending;
                } else {
                    app.settings.sort_by = *sort;
                    app.settings.descending = !matches!(sort, SortBy::Name | SortBy::Pid);
                }
                app.save_preferences(ui.ctx());
            }
            response.on_hover_text(format!("Sort by {label}"));
        }
    }
    ui.painter().line_segment(
        [header.left_bottom(), header.right_bottom()],
        Stroke::new(1.0_f32, pal.border),
    );
    if rows.is_empty() {
        ui.add_space(20.0);
        ui.vertical_centered(|ui| {
            ui.label("No matching processes");
        });
        return;
    }
    // Keyboard navigation over the flat list.
    if !ui.ctx().wants_keyboard_input() && app.pending.is_none() {
        let (down, up, delete) = ui.input(|i| {
            (
                i.key_pressed(egui::Key::ArrowDown),
                i.key_pressed(egui::Key::ArrowUp),
                i.key_pressed(egui::Key::Delete),
            )
        });
        if delete && app.selected.is_some() {
            app.queue_action(SignalAction::Terminate);
        } else if down || up {
            let current = app
                .selected
                .and_then(|sel| rows.iter().position(|r| process_id(&r.process) == sel));
            let next = match (current, down) {
                (None, _) => 0,
                (Some(i), true) => (i + 1).min(rows.len() - 1),
                (Some(i), false) => i.saturating_sub(1),
            };
            app.selected = Some(process_id(&rows[next].process));
        }
    }
    let apps = app_index();
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .id_salt("win10-details-scroll")
        .show_rows(ui, DETAILS_ROW_H, rows.len(), |ui, range| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            for index in range {
                let p = rows[index].process.clone();
                let (rect, response) =
                    ui.allocate_exact_size(egui::vec2(width, DETAILS_ROW_H), Sense::click());
                let selected = app.selected == Some(process_id(&p));
                let fill = if selected {
                    pal.selected
                } else if response.hovered() {
                    pal.hover
                } else {
                    pal.table
                };
                ui.painter().rect_filled(rect, 0.0, fill);
                let ink = if (selected && pal.paint.selection.is_some())
                    || (response.hovered() && pal.paint.hover.is_some())
                {
                    crate::theme::readable_text(fill)
                } else {
                    pal.ink
                };
                let user = app
                    .users
                    .get(&p.user_id)
                    .cloned()
                    .unwrap_or_else(|| p.user_id.to_string());
                let description = apps
                    .lookup(&p)
                    .map(|i| apps.name(i).to_owned())
                    .unwrap_or_else(|| p.command.clone());
                let status = match p.state {
                    'T' | 't' => "Suspended",
                    'Z' => "Zombie",
                    _ => "Running",
                };
                let texts: [(String, bool); 7] = [
                    (p.name.clone(), false),
                    (p.pid.to_string(), true),
                    (status.to_owned(), false),
                    (user, false),
                    (format_cpu_details(p.cpu_percent), true),
                    (format_kilobytes(p.resident_bytes), true),
                    (description, false),
                ];
                for (i, (text, right_align)) in texts.into_iter().enumerate() {
                    let cell = Rect::from_min_max(
                        egui::pos2(edges[i], rect.top()),
                        egui::pos2(edges[i + 1], rect.bottom()),
                    );
                    let (pos, align) = if right_align {
                        (
                            egui::pos2(cell.right() - 8.0, cell.center().y),
                            Align2::RIGHT_CENTER,
                        )
                    } else if i == 0 {
                        (
                            egui::pos2(cell.left() + 26.0, cell.center().y),
                            Align2::LEFT_CENTER,
                        )
                    } else {
                        (
                            egui::pos2(cell.left() + 8.0, cell.center().y),
                            Align2::LEFT_CENTER,
                        )
                    };
                    ui.painter()
                        .with_clip_rect(cell.shrink2(egui::vec2(2.0, 0.0)))
                        .text(pos, align, text, font(12.0), ink);
                }
                let icon = Rect::from_min_size(
                    egui::pos2(rect.left() + 7.0, rect.center().y - 6.0),
                    egui::vec2(12.0, 12.0),
                );
                draw_icon(ui.painter(), icon, false, pal.accent, fill);
                if response.has_focus() {
                    ui.painter().rect_stroke(
                        rect.shrink(1.0),
                        0.0,
                        Stroke::new(1.0_f32, pal.accent),
                        StrokeKind::Inside,
                    );
                }
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, true, p.name.clone())
                });
                if response.clicked() {
                    app.selected = Some(process_id(&p));
                }
                let response = response.on_hover_text(p.command.clone());
                let group = Group::single(&rows[index], Section::Background);
                context_menu(app, ui, &pal, &response, &group, &p);
            }
        });
}

// ---------------------------------------------------------------------------
// Performance tab
// ---------------------------------------------------------------------------

const CPU_COLOR: Color32 = Color32::from_rgb(17, 125, 187);
const MEMORY_COLOR: Color32 = Color32::from_rgb(139, 18, 174);
const DISK_COLOR: Color32 = Color32::from_rgb(77, 167, 44);
const NETWORK_COLOR: Color32 = Color32::from_rgb(167, 69, 9);

fn focus_color(focus: PerformanceFocus) -> Color32 {
    match focus {
        PerformanceFocus::Cpu => CPU_COLOR,
        PerformanceFocus::Memory => MEMORY_COLOR,
        PerformanceFocus::Disk => DISK_COLOR,
        PerformanceFocus::Network => NETWORK_COLOR,
    }
}

#[derive(Default)]
struct CpuInfo {
    model: String,
    sockets: usize,
    cores: usize,
    virtualization: bool,
    max_ghz: Option<f64>,
    l1: Option<u64>,
    l2: Option<u64>,
    l3: Option<u64>,
}

/// Parses `/proc/cpuinfo` text (testable, no file access).
fn parse_cpuinfo(text: &str, logical: usize) -> CpuInfo {
    let mut info = CpuInfo::default();
    let mut packages = HashSet::new();
    let mut cores_per_package = 0;
    for line in text.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        match key.trim() {
            "model name" | "Model" | "Hardware" if info.model.is_empty() => {
                info.model = value.to_owned()
            }
            "physical id" => {
                packages.insert(value.to_owned());
            }
            "cpu cores" if cores_per_package == 0 => cores_per_package = value.parse().unwrap_or(0),
            "flags" if !info.virtualization => {
                info.virtualization = value.split_whitespace().any(|f| f == "vmx" || f == "svm");
            }
            _ => {}
        }
    }
    info.sockets = packages.len().max(1);
    info.cores = if cores_per_package > 0 {
        cores_per_package * info.sockets
    } else {
        logical.max(1)
    };
    info
}

fn cpu_info(logical: usize) -> &'static CpuInfo {
    static INFO: OnceLock<CpuInfo> = OnceLock::new();
    INFO.get_or_init(|| {
        let mut info = fs::read_to_string("/proc/cpuinfo")
            .map(|text| parse_cpuinfo(&text, logical))
            .unwrap_or_default();
        if info.model.is_empty() {
            info.model = "Processor".to_owned();
        }
        info.max_ghz = fs::read_to_string("/sys/devices/system/cpu/cpu0/cpufreq/cpuinfo_max_freq")
            .ok()
            .and_then(|s| s.trim().parse::<f64>().ok())
            .map(|khz| khz / 1e6);
        // Per-core cache sizes times physical cores approximate the totals
        // Windows shows; the L3 is shared and counted once.
        let (mut l1, mut l2, mut l3) = (0u64, 0u64, 0u64);
        for index in 0..8 {
            let base = format!("/sys/devices/system/cpu/cpu0/cache/index{index}");
            let level: u32 = fs::read_to_string(format!("{base}/level"))
                .ok()
                .and_then(|s| s.trim().parse().ok())
                .unwrap_or(0);
            let size = fs::read_to_string(format!("{base}/size"))
                .ok()
                .and_then(|s| parse_cache_size(&s))
                .unwrap_or(0);
            match level {
                1 => l1 += size,
                2 => l2 += size,
                3 => l3 = l3.max(size),
                _ => {}
            }
        }
        let cores = info.cores.max(1) as u64;
        info.l1 = (l1 > 0).then_some(l1 * cores);
        info.l2 = (l2 > 0).then_some(l2 * cores);
        info.l3 = (l3 > 0).then_some(l3);
        info
    })
}

/// "32K" / "8M" cache sizes in bytes.
fn parse_cache_size(text: &str) -> Option<u64> {
    let text = text.trim();
    let (number, unit) = text.split_at(text.find(|c: char| !c.is_ascii_digit())?);
    let number: u64 = number.parse().ok()?;
    Some(match unit {
        "K" => number * 1024,
        "M" => number * 1024 * 1024,
        _ => return None,
    })
}

fn format_cache(bytes: Option<u64>) -> String {
    match bytes {
        None => "Unavailable".to_owned(),
        Some(b) if b >= 1024 * 1024 => format!("{:.1} MB", b as f64 / 1_048_576.0),
        Some(b) => format!("{} KB", b / 1024),
    }
}

fn current_ghz() -> Option<f64> {
    fs::read_to_string("/sys/devices/system/cpu/cpu0/cpufreq/scaling_cur_freq")
        .ok()
        .and_then(|s| s.trim().parse::<f64>().ok())
        .map(|khz| khz / 1e6)
}

fn parse_meminfo(text: &str) -> HashMap<String, u64> {
    text.lines()
        .filter_map(|line| {
            let (key, rest) = line.split_once(':')?;
            let kb: u64 = rest.split_whitespace().next()?.parse().ok()?;
            Some((key.to_owned(), kb * 1024))
        })
        .collect()
}

fn file_handles() -> Option<u64> {
    fs::read_to_string("/proc/sys/fs/file-nr")
        .ok()?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

/// Wi-Fi or Ethernet and the interface name of the first physical link.
fn network_identity() -> &'static (String, String) {
    static IDENTITY: OnceLock<(String, String)> = OnceLock::new();
    IDENTITY.get_or_init(|| {
        let mut best: Option<(bool, String, bool)> = None;
        if let Ok(entries) = fs::read_dir("/sys/class/net") {
            for entry in entries.filter_map(Result::ok) {
                let name = entry.file_name().to_string_lossy().into_owned();
                let path = entry.path();
                if name == "lo" || !path.join("device").exists() {
                    continue;
                }
                let up = fs::read_to_string(path.join("operstate"))
                    .map(|s| s.trim() == "up")
                    .unwrap_or(false);
                let wireless = path.join("wireless").exists();
                if best.as_ref().is_none_or(|(best_up, _, _)| up && !best_up) {
                    best = Some((up, name, wireless));
                }
            }
        }
        match best {
            Some((_, name, true)) => ("Wi-Fi".to_owned(), name),
            Some((_, name, false)) => ("Ethernet".to_owned(), name),
            None => ("Network".to_owned(), String::new()),
        }
    })
}

struct Series<'a> {
    values: &'a VecDeque<f32>,
    color: Color32,
    dashed: bool,
    fill: bool,
}

fn visible_samples(app: &TaskottoApp) -> usize {
    // Task Manager shows the last 60 seconds; the history keeps 120 samples.
    (60_000 / app.settings.effective_refresh_ms().max(500)).clamp(8, 120) as usize
}

#[allow(clippy::too_many_arguments)]
fn plot(
    painter: &egui::Painter,
    rect: Rect,
    series: &[Series],
    max: f32,
    samples: usize,
    pal: &Pal,
    color: Color32,
    grid_rows: usize,
) {
    let bg = if pal.dark {
        pal.ten.chart_fill
    } else {
        Color32::from_rgb(251, 253, 255)
    };
    painter.rect_filled(rect, 0.0, pal.paint.table(bg));
    let grid = if pal.dark {
        pal.ten.chart_grid
    } else {
        blend(color, Color32::WHITE, 0.82)
    };
    let cell = rect.height() / grid_rows as f32;
    let grid_stroke = Stroke::new(1.0_f32, pal.paint.border(grid));
    for row in 1..grid_rows {
        let y = rect.top() + cell * row as f32;
        painter.line_segment(
            [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
            grid_stroke,
        );
    }
    let mut x = rect.left() + cell;
    while x < rect.right() {
        painter.line_segment(
            [egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())],
            grid_stroke,
        );
        x += cell;
    }
    let clip = painter.with_clip_rect(rect);
    let max = if max.is_finite() && max > 0.0 {
        max
    } else {
        1.0
    };
    let step = rect.width() / (samples.max(2) - 1) as f32;
    for series in series {
        let n = series.values.len().min(samples);
        if n == 0 {
            continue;
        }
        let skip = series.values.len() - n;
        let points: Vec<egui::Pos2> = series
            .values
            .iter()
            .skip(skip)
            .enumerate()
            .map(|(i, v)| {
                egui::pos2(
                    rect.right() - (n - 1 - i) as f32 * step,
                    rect.bottom() - (v / max).clamp(0.0, 1.0) * (rect.height() - 1.0),
                )
            })
            .collect();
        if series.fill && points.len() > 1 {
            let fill = if pal.dark {
                series.color.gamma_multiply(0.30)
            } else {
                blend(series.color, Color32::WHITE, 0.78)
            };
            let mut mesh = egui::Mesh::default();
            for pair in points.windows(2) {
                let base = mesh.vertices.len() as u32;
                mesh.colored_vertex(pair[0], fill);
                mesh.colored_vertex(pair[1], fill);
                mesh.colored_vertex(egui::pos2(pair[1].x, rect.bottom()), fill);
                mesh.colored_vertex(egui::pos2(pair[0].x, rect.bottom()), fill);
                mesh.add_triangle(base, base + 1, base + 2);
                mesh.add_triangle(base, base + 2, base + 3);
            }
            clip.add(egui::Shape::mesh(mesh));
        }
        let stroke = Stroke::new(1.25_f32, series.color);
        if series.dashed {
            for shape in egui::Shape::dashed_line(&points, stroke, 4.0, 3.0) {
                clip.add(shape);
            }
        } else {
            clip.add(egui::Shape::line(points, stroke));
        }
    }
    painter.rect_stroke(rect, 0.0, Stroke::new(1.0_f32, color), StrokeKind::Inside);
}

struct TileData {
    focus: PerformanceFocus,
    title: String,
    line1: String,
}

fn tiles(app: &TaskottoApp) -> Vec<TileData> {
    let Some(s) = app.snapshot.as_ref() else {
        return Vec::new();
    };
    let ghz = current_ghz()
        .map(|g| format!("  {g:.2} GHz"))
        .unwrap_or_default();
    let (kind, _) = {
        let id = network_identity();
        (id.0.clone(), id.1.clone())
    };
    vec![
        TileData {
            focus: PerformanceFocus::Cpu,
            title: "CPU".into(),
            line1: format!("{:.0}%{ghz}", s.cpu_percent),
        },
        TileData {
            focus: PerformanceFocus::Memory,
            title: "Memory".into(),
            line1: format!(
                "{}/{} ({:.0}%)",
                format_gb(s.memory.used()).replace(" GB", ""),
                format_gb(s.memory.total),
                s.memory.used_fraction() * 100.0
            ),
        },
        TileData {
            focus: PerformanceFocus::Disk,
            title: "Disk".into(),
            line1: format!(
                "R {}  W {}",
                format_disk(s.rates.disk_read_per_second),
                format_disk(s.rates.disk_write_per_second)
            ),
        },
        TileData {
            focus: PerformanceFocus::Network,
            title: kind,
            line1: format!(
                "S: {}  R: {}",
                format_bits(s.rates.sent_per_second).replace(" bps", ""),
                format_bits(s.rates.received_per_second)
            ),
        },
    ]
}

pub(super) fn performance(app: &mut TaskottoApp, ui: &mut egui::Ui) {
    let pal = Pal::new(app);
    if app.snapshot.is_none() {
        ui.add_space(12.0);
        ui.spinner();
        return;
    }
    let data = tiles(app);
    let total_w = ui.available_width();
    let total_h = ui.available_height();
    let narrow = total_w < 620.0;
    let side_w = if narrow { 168.0 } else { 232.0 };
    let samples = visible_samples(app);
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    ui.horizontal_top(|ui| {
        // Left: tile list.
        let (side, _) = ui.allocate_exact_size(egui::vec2(side_w, total_h), Sense::hover());
        let mut y = side.top() + 6.0;
        for tile in &data {
            let rect = Rect::from_min_size(
                egui::pos2(side.left() + 4.0, y),
                egui::vec2(side_w - 8.0, 62.0),
            );
            y += 64.0;
            tile_ui(app, ui, &pal, tile, rect, samples);
        }
        ui.painter().line_segment(
            [side.right_top(), side.right_bottom()],
            Stroke::new(1.0_f32, pal.border),
        );
        // Right: detail pane in a scroll area.
        let pane_w = total_w - side_w;
        ui.allocate_ui_with_layout(
            egui::vec2(pane_w, total_h),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .id_salt("win10-perf-pane")
                    .show(ui, |ui| detail_pane(app, ui, &pal, samples));
            },
        );
    });
}

fn tile_ui(
    app: &mut TaskottoApp,
    ui: &mut egui::Ui,
    pal: &Pal,
    tile: &TileData,
    rect: Rect,
    samples: usize,
) {
    let response = ui.interact(
        rect,
        ui.id().with(("win10-tile", tile.title.as_str())),
        Sense::click(),
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::Button,
            true,
            app.performance_focus == tile.focus,
            tile.title.clone(),
        )
    });
    let selected = app.performance_focus == tile.focus;
    let fill = if selected {
        pal.paint.selection(if pal.dark {
            pal.ten.tile_selected
        } else {
            Color32::from_rgb(230, 230, 230)
        })
    } else if response.hovered() {
        pal.hover
    } else {
        pal.table
    };
    let painter = ui.painter().clone();
    painter.rect_filled(rect, 0.0, fill);
    if selected {
        painter.rect_stroke(
            rect,
            0.0,
            Stroke::new(1.0_f32, focus_color(tile.focus)),
            StrokeKind::Inside,
        );
    }
    if response.has_focus() {
        painter.rect_stroke(
            rect.shrink(3.0),
            0.0,
            Stroke::new(1.0_f32, pal.accent),
            StrokeKind::Inside,
        );
    }
    let color = focus_color(tile.focus);
    let thumb = Rect::from_min_size(
        egui::pos2(rect.left() + 8.0, rect.top() + 8.0),
        egui::vec2(if rect.width() > 200.0 { 76.0 } else { 52.0 }, 46.0),
    );
    thumb_plot(app, &painter, thumb, pal, tile.focus, samples);
    let text_left = thumb.right() + 10.0;
    let clip = Rect::from_min_max(egui::pos2(text_left, rect.top()), rect.right_bottom());
    let text_painter = painter.with_clip_rect(clip);
    let ink = pal.paint.on_control(
        fill,
        if pal.dark {
            pal.ten.ink
        } else {
            Color32::BLACK
        },
    );
    text_painter.text(
        egui::pos2(text_left, rect.top() + 18.0),
        Align2::LEFT_CENTER,
        &tile.title,
        font(13.5),
        ink,
    );
    text_painter.text(
        egui::pos2(text_left, rect.top() + 38.0),
        Align2::LEFT_CENTER,
        &tile.line1,
        font(11.0),
        ink.gamma_multiply(0.7),
    );
    let _ = color;
    if response.clicked() {
        app.performance_focus = tile.focus;
    }
}

fn thumb_plot(
    app: &TaskottoApp,
    painter: &egui::Painter,
    rect: Rect,
    pal: &Pal,
    focus: PerformanceFocus,
    samples: usize,
) {
    let h = &app.history;
    let color = focus_color(focus);
    match focus {
        PerformanceFocus::Cpu => plot(
            painter,
            rect,
            &[Series {
                values: &h.cpu,
                color,
                dashed: false,
                fill: true,
            }],
            100.0,
            samples,
            pal,
            color,
            1,
        ),
        PerformanceFocus::Memory => plot(
            painter,
            rect,
            &[Series {
                values: &h.memory,
                color,
                dashed: false,
                fill: true,
            }],
            100.0,
            samples,
            pal,
            color,
            1,
        ),
        PerformanceFocus::Disk => plot(
            painter,
            rect,
            &[
                Series {
                    values: &h.disk_read,
                    color,
                    dashed: false,
                    fill: true,
                },
                Series {
                    values: &h.disk_write,
                    color,
                    dashed: true,
                    fill: false,
                },
            ],
            graph_max(&h.disk_read, &h.disk_write),
            samples,
            pal,
            color,
            1,
        ),
        PerformanceFocus::Network => plot(
            painter,
            rect,
            &[
                Series {
                    values: &h.received,
                    color,
                    dashed: false,
                    fill: true,
                },
                Series {
                    values: &h.sent,
                    color,
                    dashed: true,
                    fill: false,
                },
            ],
            graph_max(&h.received, &h.sent),
            samples,
            pal,
            color,
            1,
        ),
    }
}

fn stat(painter: &egui::Painter, pos: egui::Pos2, label: &str, value: &str, pal: &Pal) -> f32 {
    painter.text(pos, Align2::LEFT_TOP, label, font(11.5), pal.muted);
    let galley_w = text_width(painter, value, 24.0).max(text_width(painter, label, 11.5));
    painter.text(
        egui::pos2(pos.x, pos.y + 16.0),
        Align2::LEFT_TOP,
        value,
        font(24.0),
        pal.ink,
    );
    galley_w
}

fn info_lines(painter: &egui::Painter, origin: egui::Pos2, lines: &[(&str, String)], pal: &Pal) {
    let mut y = origin.y;
    let value_x = origin.x
        + lines
            .iter()
            .map(|(label, _)| text_width(painter, label, 11.5))
            .fold(0.0, f32::max)
        + 10.0;
    for (label, value) in lines {
        painter.text(
            egui::pos2(origin.x, y),
            Align2::LEFT_TOP,
            label,
            font(11.5),
            pal.muted,
        );
        painter.text(
            egui::pos2(value_x, y),
            Align2::LEFT_TOP,
            value,
            font(11.5),
            pal.ink,
        );
        y += 17.0;
    }
}

fn detail_pane(app: &mut TaskottoApp, ui: &mut egui::Ui, pal: &Pal, samples: usize) {
    let Some(snapshot) = app.snapshot.clone() else {
        return;
    };
    let focus = app.performance_focus;
    let color = focus_color(focus);
    let width = ui.available_width();
    let pad = 14.0;
    let graph_h = ((ui.available_height() - 250.0).clamp(110.0, 520.0) * app.settings.chart_scale)
        .clamp(90.0, 620.0);
    let stats_h = 215.0;
    let total_h = 70.0 + graph_h + 30.0 + stats_h;
    let (area, _) = ui.allocate_exact_size(egui::vec2(width, total_h), Sense::hover());
    let painter = ui.painter().clone();
    let left = area.left() + pad;
    let right = area.right() - pad;
    let (title, right_title, subtitle, scale_label) = match focus {
        PerformanceFocus::Cpu => (
            "CPU".to_owned(),
            cpu_info(snapshot.logical_cpus).model.clone(),
            "% Utilization".to_owned(),
            "100%".to_owned(),
        ),
        PerformanceFocus::Memory => (
            "Memory".to_owned(),
            format_gb(snapshot.memory.total),
            "Memory usage".to_owned(),
            format_gb(snapshot.memory.total),
        ),
        PerformanceFocus::Disk => (
            "Disk".to_owned(),
            "Block devices".to_owned(),
            "Disk transfer rate".to_owned(),
            format_disk(graph_max(&app.history.disk_read, &app.history.disk_write) as u64),
        ),
        PerformanceFocus::Network => (
            network_identity().0.clone(),
            network_identity().1.clone(),
            "Throughput".to_owned(),
            format_bits(graph_max(&app.history.received, &app.history.sent) as u64),
        ),
    };
    painter.text(
        egui::pos2(left, area.top() + 14.0),
        Align2::LEFT_TOP,
        title,
        font(22.0),
        pal.ink,
    );
    painter
        .with_clip_rect(Rect::from_min_max(
            egui::pos2(left + 120.0, area.top()),
            egui::pos2(right, area.top() + 50.0),
        ))
        .text(
            egui::pos2(right, area.top() + 22.0),
            Align2::RIGHT_TOP,
            right_title,
            font(13.0),
            pal.muted,
        );
    painter.text(
        egui::pos2(left, area.top() + 50.0),
        Align2::LEFT_TOP,
        subtitle,
        font(11.5),
        pal.muted,
    );
    painter.text(
        egui::pos2(right, area.top() + 50.0),
        Align2::RIGHT_TOP,
        scale_label,
        font(11.5),
        pal.muted,
    );
    let graph = Rect::from_min_size(
        egui::pos2(left, area.top() + 68.0),
        egui::vec2((right - left).max(60.0), graph_h),
    );
    let h = &app.history;
    match focus {
        PerformanceFocus::Cpu => plot(
            &painter,
            graph,
            &[Series {
                values: &h.cpu,
                color,
                dashed: false,
                fill: true,
            }],
            100.0,
            samples,
            pal,
            color,
            10,
        ),
        PerformanceFocus::Memory => plot(
            &painter,
            graph,
            &[Series {
                values: &h.memory,
                color,
                dashed: false,
                fill: true,
            }],
            100.0,
            samples,
            pal,
            color,
            10,
        ),
        PerformanceFocus::Disk => plot(
            &painter,
            graph,
            &[
                Series {
                    values: &h.disk_read,
                    color,
                    dashed: false,
                    fill: true,
                },
                Series {
                    values: &h.disk_write,
                    color,
                    dashed: true,
                    fill: false,
                },
            ],
            graph_max(&h.disk_read, &h.disk_write),
            samples,
            pal,
            color,
            10,
        ),
        PerformanceFocus::Network => plot(
            &painter,
            graph,
            &[
                Series {
                    values: &h.received,
                    color,
                    dashed: false,
                    fill: true,
                },
                Series {
                    values: &h.sent,
                    color,
                    dashed: true,
                    fill: false,
                },
            ],
            graph_max(&h.received, &h.sent),
            samples,
            pal,
            color,
            10,
        ),
    }
    painter.text(
        egui::pos2(left, graph.bottom() + 4.0),
        Align2::LEFT_TOP,
        format!(
            "{} seconds",
            (samples as u64 * app.settings.effective_refresh_ms() / 1000).min(60)
        ),
        font(11.0),
        pal.muted,
    );
    painter.text(
        egui::pos2(right, graph.bottom() + 4.0),
        Align2::RIGHT_TOP,
        "0",
        font(11.0),
        pal.muted,
    );
    let sy = graph.bottom() + 28.0;
    match focus {
        PerformanceFocus::Cpu => {
            let info = cpu_info(snapshot.logical_cpus);
            let threads: u32 = snapshot.processes.iter().map(|p| p.threads).sum();
            let speed = current_ghz().map_or("Unavailable".to_owned(), |g| format!("{g:.2} GHz"));
            let mut x = left;
            for (label, value) in [
                ("Utilization", format!("{:.0}%", snapshot.cpu_percent)),
                ("Speed", speed),
            ] {
                x += stat(&painter, egui::pos2(x, sy), label, &value, pal).max(86.0) + 24.0;
            }
            let mut x = left;
            for (label, value) in [
                ("Processes", snapshot.processes.len().to_string()),
                ("Threads", group_thousands(u64::from(threads))),
                (
                    "Handles",
                    file_handles().map_or("N/A".to_owned(), group_thousands),
                ),
            ] {
                x += stat(&painter, egui::pos2(x, sy + 56.0), label, &value, pal).max(86.0) + 24.0;
            }
            stat(
                &painter,
                egui::pos2(left, sy + 112.0),
                "Up time",
                &format_uptime(snapshot.uptime_seconds),
                pal,
            );
            let lines = [
                (
                    "Maximum speed:",
                    info.max_ghz
                        .map_or("Unavailable".to_owned(), |g| format!("{g:.2} GHz")),
                ),
                ("Sockets:", info.sockets.to_string()),
                ("Cores:", info.cores.to_string()),
                ("Logical processors:", snapshot.logical_cpus.to_string()),
                (
                    "Virtualization:",
                    if info.virtualization {
                        "Supported"
                    } else {
                        "Not supported"
                    }
                    .to_owned(),
                ),
                ("L1 cache:", format_cache(info.l1)),
                ("L2 cache:", format_cache(info.l2)),
                ("L3 cache:", format_cache(info.l3)),
            ];
            let info_x = (left + 360.0).min(right - 200.0).max(left + 280.0);
            if info_x + 200.0 <= right + 1.0 {
                info_lines(&painter, egui::pos2(info_x, sy + 4.0), &lines, pal);
            } else {
                info_lines(&painter, egui::pos2(left, sy + 160.0), &lines[..4], pal);
            }
        }
        PerformanceFocus::Memory => {
            let m = &snapshot.memory;
            let extra = fs::read_to_string("/proc/meminfo")
                .map(|t| parse_meminfo(&t))
                .unwrap_or_default();
            let get = |key: &str| extra.get(key).copied();
            painter.text(
                egui::pos2(left, sy - 6.0),
                Align2::LEFT_TOP,
                "Memory composition",
                font(11.5),
                pal.muted,
            );
            let bar = Rect::from_min_size(
                egui::pos2(left, sy + 12.0),
                egui::vec2((right - left).max(60.0), 28.0),
            );
            let used_w = bar.width() * m.used_fraction();
            painter.rect_filled(bar, 0.0, pal.table);
            painter.rect_filled(
                Rect::from_min_size(bar.min, egui::vec2(used_w, bar.height())),
                0.0,
                if pal.dark {
                    MEMORY_COLOR.gamma_multiply(0.55)
                } else {
                    blend(MEMORY_COLOR, Color32::WHITE, 0.72)
                },
            );
            painter.rect_stroke(bar, 0.0, Stroke::new(1.0_f32, color), StrokeKind::Inside);
            painter.text(
                egui::pos2(bar.left() + 6.0, bar.center().y),
                Align2::LEFT_CENTER,
                "In use",
                font(11.0),
                pal.ink,
            );
            painter.text(
                egui::pos2(bar.right() - 6.0, bar.center().y),
                Align2::RIGHT_CENTER,
                "Available",
                font(11.0),
                pal.ink,
            );
            let y2 = sy + 52.0;
            let mut x = left;
            for (label, value) in [
                ("In use", format_gb(m.used())),
                ("Available", format_gb(m.available)),
            ] {
                x += stat(&painter, egui::pos2(x, y2), label, &value, pal).max(86.0) + 24.0;
            }
            let mut lines = vec![(
                "Swap in use:",
                format!(
                    "{} / {}",
                    format_gb(m.swap_total.saturating_sub(m.swap_free)),
                    format_gb(m.swap_total)
                ),
            )];
            if let Some(committed) = get("Committed_AS") {
                lines.push((
                    "Committed:",
                    format!(
                        "{} / {}",
                        format_gb(committed),
                        get("CommitLimit").map_or("N/A".to_owned(), format_gb)
                    ),
                ));
            }
            if let Some(cached) = get("Cached") {
                lines.push(("Cached:", format_gb(cached)));
            }
            if let Some(slab) = get("Slab") {
                lines.push(("Kernel slab:", format_gb(slab)));
            }
            info_lines(&painter, egui::pos2(left, y2 + 62.0), &lines, pal);
        }
        PerformanceFocus::Disk => {
            let mut x = left;
            for (label, value) in [
                (
                    "Read speed",
                    format_disk(snapshot.rates.disk_read_per_second),
                ),
                (
                    "Write speed",
                    format_disk(snapshot.rates.disk_write_per_second),
                ),
            ] {
                x += stat(&painter, egui::pos2(x, sy), label, &value, pal).max(110.0) + 24.0;
            }
            info_lines(
                &painter,
                egui::pos2(left, sy + 64.0),
                &[
                    (
                        "Source:",
                        "Block-layer throughput of all devices".to_owned(),
                    ),
                    ("Active time:", "Not measured by Taskotto".to_owned()),
                ],
                pal,
            );
        }
        PerformanceFocus::Network => {
            let mut x = left;
            for (label, value) in [
                ("Send", format_bits(snapshot.rates.sent_per_second)),
                ("Receive", format_bits(snapshot.rates.received_per_second)),
            ] {
                x += stat(&painter, egui::pos2(x, sy), label, &value, pal).max(110.0) + 24.0;
            }
            let id = network_identity();
            info_lines(
                &painter,
                egui::pos2(left, sy + 64.0),
                &[
                    (
                        "Adapter name:",
                        if id.1.is_empty() {
                            "Unknown".to_owned()
                        } else {
                            id.1.clone()
                        },
                    ),
                    ("Source:", "All interfaces except loopback".to_owned()),
                    ("Link speed:", "Not measured by Taskotto".to_owned()),
                ],
                pal,
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heat_levels_grow_with_usage_and_ignore_garbage() {
        assert_eq!(heat_level(Heat::Cpu, 0.0), 0);
        assert_eq!(heat_level(Heat::Cpu, 0.3), 1);
        assert_eq!(heat_level(Heat::Cpu, 12.0), 3);
        assert_eq!(heat_level(Heat::Cpu, 100.0), 5);
        assert_eq!(heat_level(Heat::Cpu, f64::NAN), 0);
        assert_eq!(heat_level(Heat::Memory, 0.0), 0);
        assert_eq!(heat_level(Heat::Memory, 300.0), 3);
        assert_eq!(heat_level(Heat::Disk, 40.0), 5);
        let mut last = 0;
        for percent in [0.0, 0.1, 3.0, 12.0, 30.0, 70.0] {
            let level = heat_level(Heat::Cpu, percent);
            assert!(level >= last);
            last = level;
        }
    }

    #[test]
    fn heat_colors_get_darker_with_level_in_light_mode() {
        assert_eq!(heat_color(0, false), None);
        let luminance = |c: Color32| u32::from(c.r()) + u32::from(c.g()) + u32::from(c.b());
        let mut previous = u32::MAX;
        for level in 1..=5 {
            let color = heat_color(level, false).unwrap();
            assert!(luminance(color) < previous, "level {level}");
            previous = luminance(color);
            // Yellow/orange family: red stays high, blue stays lowest.
            assert!(color.r() > 240 && color.b() < color.g());
        }
        assert!(heat_color(9, false).is_some());
        let dark = heat_color(3, true).unwrap();
        assert!(dark.r() < 140, "dark mode tint must stay dark");
    }

    #[test]
    fn column_total_and_cell_formatting_matches_task_manager() {
        assert_eq!(format_total_percent(11.6), "12%");
        assert_eq!(format_total_percent(0.2), "0%");
        assert_eq!(format_total_percent(250.0), "100%");
        assert_eq!(format_cpu(0.0), "0%");
        assert_eq!(format_cpu(0.04), "0%");
        assert_eq!(format_cpu(0.4), "0.4%");
        assert_eq!(format_cpu(12.0), "12%");
        assert_eq!(format_cpu(12.46), "12.5%");
        assert_eq!(format_memory(0), "0 MB");
        assert_eq!(format_memory(100 * 1024 * 1024), "100.0 MB");
        assert_eq!(format_memory(1536 * 1024 * 1024), "1,536.0 MB");
        assert_eq!(format_disk(0), "0 MB/s");
        assert_eq!(format_disk(524_288), "0.5 MB/s");
        assert_eq!(format_bits(0), "0 bps");
        assert_eq!(format_bits(1_000), "8.0 Kbps");
        assert_eq!(format_bits(2_000_000), "16.0 Mbps");
        assert_eq!(format_kilobytes(12_345 * 1024), "12,345 K");
        assert_eq!(format_cpu_details(7.2), "07");
        assert_eq!(format_cpu_details(150.0), "99");
        assert_eq!(format_uptime(90_061.0), "1:01:01:01");
    }

    #[test]
    fn desktop_entries_parse_and_reject_hidden_or_terminal_apps() {
        let firefox = "[Desktop Entry]\nType=Application\nName=Firefox Web Browser\nName[de]=Firefox\nExec=/usr/lib/firefox/firefox %u\nStartupWMClass=firefox\n[Desktop Action new-window]\nName=Neues Fenster\nExec=other\n";
        let app = parse_desktop_entry(firefox).unwrap();
        assert_eq!(app.name, "Firefox Web Browser");
        assert_eq!(app.exec, vec!["firefox"]);
        assert!(
            parse_desktop_entry(
                "[Desktop Entry]\nType=Application\nName=X\nExec=x\nNoDisplay=true\n"
            )
            .is_none()
        );
        assert!(
            parse_desktop_entry(
                "[Desktop Entry]\nType=Application\nName=htop\nExec=htop\nTerminal=true\n"
            )
            .is_none()
        );
        assert!(parse_desktop_entry("[Desktop Entry]\nType=Link\nName=X\nExec=x\n").is_none());
        let flat = "[Desktop Entry]\nType=Application\nName=Files\nExec=flatpak run --branch=stable org.example.Files @@u %U @@\n";
        assert_eq!(parse_desktop_entry(flat).unwrap().exec, vec!["files"]);
        let env = "[Desktop Entry]\nType=Application\nName=Edit\nExec=env GTK_THEME=x /opt/Edit/edit %F\n";
        assert_eq!(parse_desktop_entry(env).unwrap().exec, vec!["edit"]);
    }

    fn process(pid: i32, name: &str, command: &str, uid: u32, cpu: f32, rss: u64) -> Process {
        Process {
            pid,
            parent_pid: 1,
            user_id: uid,
            name: name.into(),
            command: command.into(),
            state: 'S',
            cpu_percent: cpu,
            resident_bytes: rss,
            start_ticks: pid as u64,
            ..Process::default()
        }
    }

    #[test]
    fn processes_group_into_apps_background_and_linux_sections() {
        let index = AppIndex::from_apps(vec![DesktopApp {
            name: "Firefox".into(),
            exec: vec!["firefox".into()],
        }]);
        let rows: Vec<ProcessRow> = vec![
            process(
                10,
                "firefox",
                "/usr/lib/firefox/firefox",
                1000,
                5.0,
                300 << 20,
            ),
            process(
                11,
                "firefox",
                "/usr/lib/firefox/firefox -contentproc",
                1000,
                3.0,
                200 << 20,
            ),
            process(12, "bash", "-bash", 1000, 0.0, 4 << 20),
            process(1, "systemd", "/sbin/init", 0, 0.0, 10 << 20),
        ]
        .into_iter()
        .map(ProcessRow::for_test)
        .collect();
        let groups = build_groups(&rows, &index, 1000, SortBy::Cpu, true);
        assert_eq!(groups.len(), 3);
        assert_eq!(groups[0].section, Section::Apps);
        assert_eq!(groups[0].name, "Firefox");
        assert_eq!(groups[0].members.len(), 2);
        assert_eq!(groups[0].cpu, 8.0);
        assert_eq!(groups[0].memory, 500 << 20);
        assert_eq!(groups[0].lead.pid, 10);
        assert_eq!(groups[1].section, Section::Background);
        assert_eq!(groups[2].section, Section::System);
    }

    #[test]
    fn app_index_matches_script_interpreters_and_truncated_comm() {
        let index = AppIndex::from_apps(vec![
            DesktopApp {
                name: "Tool".into(),
                exec: vec!["tool-script".into()],
            },
            DesktopApp {
                name: "Long".into(),
                exec: vec!["averylongexecutable".into()],
            },
        ]);
        let py = process(
            5,
            "python3",
            "python3 /usr/bin/tool-script --x",
            1000,
            0.0,
            0,
        );
        assert_eq!(index.lookup(&py), Some(0));
        let long = process(6, "averylongexecut", "x", 1000, 0.0, 0);
        assert_eq!(index.lookup(&long), Some(1));
        assert_eq!(
            index.lookup(&process(7, "nothing", "nothing", 1000, 0.0, 0)),
            None
        );
    }

    #[test]
    fn cpuinfo_and_meminfo_parsers() {
        let text = "processor : 0\nmodel name\t: Test CPU @ 3.0GHz\nphysical id\t: 0\ncpu cores\t: 4\nflags\t\t: fpu vmx sse\n\nprocessor : 1\nmodel name\t: Test CPU @ 3.0GHz\nphysical id\t: 0\ncpu cores\t: 4\n";
        let info = parse_cpuinfo(text, 8);
        assert_eq!(info.model, "Test CPU @ 3.0GHz");
        assert_eq!((info.sockets, info.cores), (1, 4));
        assert!(info.virtualization);
        assert_eq!(parse_cache_size("32K\n"), Some(32 * 1024));
        assert_eq!(parse_cache_size("8M"), Some(8 << 20));
        let mem = parse_meminfo("MemTotal:  1000 kB\nCached: 10 kB\n");
        assert_eq!(mem["Cached"], 10 * 1024);
    }

    #[test]
    fn fewer_details_flag_persists_and_old_configs_still_load() {
        let old: Settings = toml::from_str("theme = \"windows10\"\n").unwrap();
        assert!(!old.fewer_details, "More details is the default");
        let luna: Settings = toml::from_str("theme = \"xp-luna\"\n").unwrap();
        assert_eq!(luna.theme, Theme::XpLuna);
        let mut settings = Settings {
            theme: Theme::Windows10,
            fewer_details: true,
            ..Settings::default()
        };
        settings.normalize();
        let text = toml::to_string(&settings).unwrap();
        let back: Settings = toml::from_str(&text).unwrap();
        assert!(back.fewer_details);
        assert_eq!(back.theme, Theme::Windows10);
    }

    #[test]
    fn luna_is_the_display_name_and_old_names_still_parse() {
        assert_eq!(Theme::XpLuna.label(), "Luna");
        for name in ["xp-luna", "luna", "xp", "Windows XP"] {
            assert_eq!(Theme::parse(name), Some(Theme::XpLuna), "{name}");
        }
        assert!(Theme::ALL.iter().all(|t| !t.label().contains("XP")));
    }

    #[test]
    fn sort_orders_groups_by_requested_column() {
        let index = AppIndex::default();
        let rows: Vec<ProcessRow> = vec![
            process(1, "bbb", "bbb", 1000, 1.0, 10 << 20),
            process(2, "aaa", "aaa", 1000, 9.0, 5 << 20),
        ]
        .into_iter()
        .map(ProcessRow::for_test)
        .collect();
        let by_name = build_groups(&rows, &index, 1000, SortBy::Name, false);
        assert_eq!(by_name[0].name, "aaa");
        let by_mem = build_groups(&rows, &index, 1000, SortBy::Memory, true);
        assert_eq!(by_mem[0].name, "bbb");
    }
}
