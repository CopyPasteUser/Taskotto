use crate::{
    actions::{SignalAction, send_signal},
    config::{Density, LayoutMode, Settings, SortBy, Theme, is_hex_color},
    format,
    i18n::{t, tf},
    monitor::{Monitor, Process, Snapshot},
    ricepack::{self, LibraryEntry, RicePack},
    theme::ThemeStyle,
};
use eframe::egui::{self, Color32, FontId, RichText, Sense, Stroke, Vec2};
use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    io,
    path::PathBuf,
    sync::{
        Arc,
        mpsc::{self, Receiver, Sender, TryRecvError, TrySendError},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Page {
    Applications,
    Processes,
    Performance,
    AppHistory,
    Startup,
    Networking,
    Users,
    Details,
    Services,
    MacEnergy,
    MacDisk,
    Preferences,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum PerformanceFocus {
    #[default]
    Cpu,
    Memory,
    Disk,
    Network,
    Gpu,
}

enum Command {
    Refresh,
    SetPeriod(u64),
    SetMinimized(bool),
    Shutdown,
}

/// Background windows do not need the same system-wide /proc scan cadence.
/// Keep the user-selected interval intact so restoring is immediate.
fn sampler_period(base_ms: u64, minimized: bool) -> u64 {
    if minimized {
        base_ms.max(5_000)
    } else {
        base_ms
    }
}

struct Worker {
    commands: Sender<Command>,
    snapshots: Receiver<io::Result<Snapshot>>,
    thread: Option<JoinHandle<()>>,
    minimized: bool,
}

impl Worker {
    fn start(interval: u64, ctx: egui::Context) -> Self {
        let (commands, rx) = mpsc::channel();
        // A minimized window may stop consuming frames. Never retain an
        // unlimited number of full process snapshots in that case.
        let (tx, snapshots) = mpsc::sync_channel(1);
        let thread = thread::spawn(move || {
            let mut monitor = Monitor::default();
            let mut interval = interval;
            let mut minimized = false;
            loop {
                let result = monitor.sample();
                match tx.try_send(result) {
                    Ok(()) => ctx.request_repaint(),
                    Err(TrySendError::Full(_)) => {}
                    Err(TrySendError::Disconnected(_)) => break,
                }
                loop {
                    match rx
                        .recv_timeout(Duration::from_millis(sampler_period(interval, minimized)))
                    {
                        Ok(Command::Refresh) | Err(mpsc::RecvTimeoutError::Timeout) => break,
                        Ok(Command::SetPeriod(ms)) => interval = ms,
                        Ok(Command::SetMinimized(value)) => minimized = value,
                        Ok(Command::Shutdown) | Err(mpsc::RecvTimeoutError::Disconnected) => return,
                    }
                }
            }
        });
        Self {
            commands,
            snapshots,
            thread: Some(thread),
            minimized: false,
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.commands.send(Command::Shutdown);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[derive(Default)]
struct History {
    /// One timestamp per completed sampler tick; no additional resident timer.
    sampled_at_unix_ms: VecDeque<Option<u64>>,
    cpu: VecDeque<f32>,
    cores: Vec<VecDeque<f32>>,
    memory: VecDeque<f32>,
    /// Only measured samples; stays empty when no driver reports a load.
    gpu: VecDeque<f32>,
    received: VecDeque<f32>,
    sent: VecDeque<f32>,
    disk_read: VecDeque<f32>,
    disk_write: VecDeque<f32>,
    psi_cpu_some: VecDeque<f32>,
    psi_memory_some: VecDeque<f32>,
    psi_memory_full: VecDeque<f32>,
    psi_io_some: VecDeque<f32>,
    psi_io_full: VecDeque<f32>,
    /// Per-tick pressure data retains unavailable fields as None; unlike the
    /// charts this is aligned with timestamps and never erases missing ticks.
    psi_ticks: VecDeque<[Option<f32>; 5]>,
    process_follow: Option<ProcessFollow>,
    pss_inspection: Option<PssInspection>,
    cgroup_inspection: Option<CgroupInspection>,
}

struct CgroupInspection {
    target: (i32, u64),
    previous: Option<Box<crate::monitor::cgroup::CgroupReport>>,
    state: CgroupState,
}

enum CgroupState {
    Loading(Receiver<Result<crate::monitor::cgroup::CgroupReport, String>>),
    Ready(Result<Box<crate::monitor::cgroup::CgroupReport>, String>),
}

struct PssInspection {
    target: (i32, u64),
    state: PssState,
}

enum PssState {
    Loading(Receiver<Result<crate::monitor::pss::TreePss, String>>),
    Ready(Result<crate::monitor::pss::TreePss, String>),
}

/// Explicitly followed process only; avoids keeping an unbounded global PID
/// database and never mistakes a recycled PID for the original process.
struct ProcessFollow {
    pid: i32,
    start_ticks: u64,
    name: String,
    cpu: VecDeque<f32>,
    rss_mib: VecDeque<f32>,
    sampled_at_unix_ms: VecDeque<Option<u64>>,
    /// Session-only elapsed window, relative to the last observed sample.
    view_seconds: Option<u64>,
    /// Opt-in destination; never serialized to user preferences.
    export_path: String,
    missed: usize,
    active: bool,
}

impl ProcessFollow {
    const LIMIT: usize = 120;

    fn new(process: &Process) -> Self {
        Self {
            pid: process.pid,
            start_ticks: process.start_ticks,
            name: process.name.clone(),
            cpu: VecDeque::new(),
            rss_mib: VecDeque::new(),
            sampled_at_unix_ms: VecDeque::new(),
            view_seconds: None,
            export_path: String::new(),
            missed: 0,
            active: true,
        }
    }

    fn record(&mut self, snapshot: &Snapshot, timestamp: Option<u64>) {
        if !self.active {
            return;
        }
        let Some(process) = snapshot
            .processes
            .iter()
            .find(|p| p.pid == self.pid && p.start_ticks == self.start_ticks)
        else {
            self.missed = self.missed.saturating_add(1);
            if self.missed >= 3 {
                self.active = false;
            }
            return;
        };
        self.missed = 0;
        if self.sampled_at_unix_ms.len() == Self::LIMIT {
            self.sampled_at_unix_ms.pop_front();
        }
        self.sampled_at_unix_ms.push_back(timestamp);
        for (history, value) in [
            (&mut self.cpu, process.cpu_percent),
            (
                &mut self.rss_mib,
                process.resident_bytes as f32 / (1024.0 * 1024.0),
            ),
        ] {
            if history.len() == Self::LIMIT {
                history.pop_front();
            }
            history.push_back(value);
        }
    }
}

impl History {
    fn record(&mut self, snapshot: &Snapshot) {
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .ok()
            .and_then(|duration| u64::try_from(duration.as_millis()).ok());
        self.record_at(snapshot, timestamp);
    }

    fn record_at(&mut self, snapshot: &Snapshot, timestamp: Option<u64>) {
        if self.sampled_at_unix_ms.len() == 120 {
            self.sampled_at_unix_ms.pop_front();
        }
        self.sampled_at_unix_ms.push_back(timestamp);
        if let Some(follow) = &mut self.process_follow {
            follow.record(snapshot, timestamp);
        }
        self.cores
            .resize_with(snapshot.cores_percent.len(), VecDeque::new);
        self.cores.truncate(snapshot.cores_percent.len());
        for (history, &load) in self.cores.iter_mut().zip(&snapshot.cores_percent) {
            if history.len() == 120 {
                history.pop_front();
            }
            history.push_back(load);
        }
        for (queue, value) in [
            (&mut self.cpu, snapshot.cpu_percent),
            (&mut self.memory, snapshot.memory.used_fraction() * 100.0),
            (
                &mut self.received,
                snapshot.rates.received_per_second as f32,
            ),
            (&mut self.sent, snapshot.rates.sent_per_second as f32),
            (
                &mut self.disk_read,
                snapshot.rates.disk_read_per_second as f32,
            ),
            (
                &mut self.disk_write,
                snapshot.rates.disk_write_per_second as f32,
            ),
        ] {
            if queue.len() == 120 {
                queue.pop_front();
            }
            queue.push_back(value);
        }
        if let Some(load) = snapshot.gpu_percent() {
            if self.gpu.len() == 120 {
                self.gpu.pop_front();
            }
            self.gpu.push_back(load);
        }
        for (queue, measured) in [
            (&mut self.psi_cpu_some, snapshot.pressure.cpu_some.as_ref()),
            (
                &mut self.psi_memory_some,
                snapshot.pressure.memory_some.as_ref(),
            ),
            (
                &mut self.psi_memory_full,
                snapshot.pressure.memory_full.as_ref(),
            ),
            (&mut self.psi_io_some, snapshot.pressure.io_some.as_ref()),
            (&mut self.psi_io_full, snapshot.pressure.io_full.as_ref()),
        ] {
            if let Some(metric) = measured {
                if queue.len() == 120 {
                    queue.pop_front();
                }
                queue.push_back(metric.avg10_percent);
            }
        }
        if self.psi_ticks.len() == 120 {
            self.psi_ticks.pop_front();
        }
        self.psi_ticks.push_back([
            snapshot.pressure.cpu_some.as_ref().map(|v| v.avg10_percent),
            snapshot
                .pressure
                .memory_some
                .as_ref()
                .map(|v| v.avg10_percent),
            snapshot
                .pressure
                .memory_full
                .as_ref()
                .map(|v| v.avg10_percent),
            snapshot.pressure.io_some.as_ref().map(|v| v.avg10_percent),
            snapshot.pressure.io_full.as_ref().map(|v| v.avg10_percent),
        ]);
    }
}

struct PendingAction {
    target: Process,
    action: SignalAction,
}

#[derive(Clone)]
struct ProcessHandle {
    snapshot: Arc<Snapshot>,
    index: usize,
}

impl std::ops::Deref for ProcessHandle {
    type Target = Process;

    fn deref(&self) -> &Process {
        &self.snapshot.processes[self.index]
    }
}

#[derive(Clone)]
struct ProcessRow {
    process: ProcessHandle,
    depth: usize,
}

/// Only row indices and tree depths are retained between repaints. The cache
/// never owns a snapshot, so old process/command strings can be freed promptly.
struct ProcessOrderCache {
    snapshot_identity: usize,
    snapshot_len: usize,
    query: String,
    sort_by: SortBy,
    descending: bool,
    tree_view: bool,
    show_kernel_threads: bool,
    only_my_processes: bool,
    frozen: bool,
    rows: Vec<(usize, usize)>,
}

impl ProcessOrderCache {
    fn matches(&self, app: &TaskottoApp) -> bool {
        app.snapshot.as_ref().is_some_and(|snapshot| {
            Arc::as_ptr(snapshot) as usize == self.snapshot_identity
                && snapshot.processes.len() == self.snapshot_len
        }) && self.query == app.query
            && self.sort_by == app.settings.sort_by
            && self.descending == app.settings.descending
            && self.tree_view == app.settings.tree_view
            && self.show_kernel_threads == app.settings.show_kernel_threads
            && self.only_my_processes == app.settings.only_my_processes
            && self.frozen == app.frozen_sort_order.is_some()
    }
}

#[cfg(test)]
impl ProcessRow {
    fn for_test(process: Process) -> Self {
        Self {
            process: ProcessHandle {
                snapshot: Arc::new(Snapshot {
                    cpu_percent: 0.0,
                    cores_percent: Vec::new(),
                    memory: Default::default(),
                    rates: Default::default(),
                    uptime_seconds: 0.0,
                    processes: vec![process],
                    logical_cpus: 1,
                    gpus: Vec::new(),
                    power: Default::default(),
                    pressure: Default::default(),
                }),
                index: 0,
            },
            depth: 0,
        }
    }
}

#[derive(Clone)]
struct RicePackWatcher {
    path: PathBuf,
    applied: RicePack,
    forced_theme: Option<Theme>,
    next_check: Instant,
    last_error: Option<String>,
}

#[derive(Default)]
struct RicePackLibraryUi {
    source_path: String,
    export_path: String,
    entries: Vec<LibraryEntry>,
    loaded: bool,
    preview: Option<RicePackPreview>,
    editor_layout: Option<crate::layout::LayoutSpec>,
    editor_page: usize,
    editor_compact: bool,
    editor_error: Option<String>,
}

struct RicePackPreview {
    settings: Settings,
    watcher: Option<RicePackWatcher>,
    path: PathBuf,
    pack: RicePack,
}

pub struct TaskottoApp {
    settings: Settings,
    scheme_watcher: Option<crate::system_scheme::Watcher>,
    worker: Worker,
    snapshot: Option<Arc<Snapshot>>,
    process_order_cache: RefCell<Option<ProcessOrderCache>>,
    history: History,
    history_export_path: String,
    page: Page,
    performance_focus: PerformanceFocus,
    query: String,
    focus_search: bool,
    /// Session-only order. PID and start tick together prevent PID-reuse aliasing.
    frozen_sort_order: Option<HashMap<(i32, u64), usize>>,
    selected: Option<(i32, u64)>,
    pending: Option<PendingAction>,
    notification: Option<String>,
    theme_accent_input: String,
    theme_surface_input: String,
    theme_text_input: String,
    my_uid: u32,
    users: HashMap<u32, String>,
    system_pages: rices::SystemPages,
    new_task: NewTaskDialog,
    mac_info_open: bool,
    frame: rices::FrameState,
    /// The macOS segments fit into the toolbar this frame.
    mac_segments_in_toolbar: bool,
    ricepack_watcher: Option<RicePackWatcher>,
    active_theme_watcher: Option<crate::active_theme::Watcher>,
    ricepack_library: RicePackLibraryUi,
}

#[derive(Default)]
struct NewTaskDialog {
    open: bool,
    command: String,
    error: Option<String>,
}

fn launch_user_task(command: &str) -> io::Result<()> {
    if command.trim().is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            t("Enter a command first"),
        ));
    }
    // Explicitly user-entered shell input, never an untrusted .desktop Exec
    // string or a synthesized command. Inherits only normal user permissions.
    let mut child = std::process::Command::new("/bin/sh")
        .arg("-c")
        .arg(command)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()?;
    // A dropped Child is not reaped on Unix; wait without blocking the GUI.
    thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

impl TaskottoApp {
    /// Keep the portal watcher alive for the app's lifetime; changes restyle the UI live.
    pub fn with_scheme_watcher(mut self, watcher: crate::system_scheme::Watcher) -> Self {
        self.scheme_watcher = Some(watcher);
        self
    }

    pub fn new(
        context: &eframe::CreationContext<'_>,
        settings: Settings,
        warning: Option<String>,
    ) -> Self {
        apply_theme(&context.egui_ctx, &settings);
        let accent_input = settings.accent_hex.clone().unwrap_or_default();
        let surface_input = settings.surface_hex.clone().unwrap_or_default();
        let text_input = settings.text_hex.clone().unwrap_or_default();
        let initial_page = if settings.theme == Theme::Windows98 {
            Page::Applications
        } else if settings.theme == Theme::Phantom {
            // No page is persisted, so every start is a fresh one: open on the dashboard.
            Page::Performance
        } else {
            Page::Processes
        };
        let startup_source = settings
            .startup_ricepack
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_default();
        Self {
            scheme_watcher: None,
            worker: Worker::start(settings.effective_refresh_ms(), context.egui_ctx.clone()),
            settings,
            snapshot: None,
            process_order_cache: RefCell::new(None),
            history: History::default(),
            history_export_path: String::new(),
            page: initial_page,
            performance_focus: PerformanceFocus::Cpu,
            query: String::new(),
            focus_search: false,
            frozen_sort_order: None,
            selected: None,
            pending: None,
            notification: warning,
            theme_accent_input: accent_input,
            theme_surface_input: surface_input,
            theme_text_input: text_input,
            my_uid: unsafe { libc::geteuid() },
            users: load_users(),
            system_pages: rices::SystemPages::default(),
            new_task: NewTaskDialog::default(),
            mac_info_open: false,
            frame: rices::FrameState::default(),
            mac_segments_in_toolbar: false,
            ricepack_watcher: None,
            active_theme_watcher: None,
            ricepack_library: RicePackLibraryUi {
                source_path: startup_source,
                ..RicePackLibraryUi::default()
            },
        }
    }

    /// Watch only an explicitly launched RicePack. Regular Taskotto sessions
    /// retain their sampler-driven, timer-free idle behavior.
    pub fn watch_ricepack(
        mut self,
        path: PathBuf,
        applied: RicePack,
        forced_theme: Option<Theme>,
    ) -> Self {
        self.ricepack_watcher = Some(RicePackWatcher {
            path,
            applied,
            forced_theme,
            next_check: Instant::now() + Duration::from_secs(2),
            last_error: None,
        });
        self
    }

    /// Re-reads the live RiceBowl rice on `active-theme.toml` / `.active-recipe`
    /// filesystem events (0 idle wakeups) or window focus gain.
    fn follow_live_rice(&mut self, ctx: &egui::Context) {
        if self.active_theme_watcher.is_none() {
            self.active_theme_watcher = crate::active_theme::Watcher::start(ctx.clone());
        }
        let fs_changed = self
            .active_theme_watcher
            .as_ref()
            .is_some_and(crate::active_theme::Watcher::take_changed);
        let focused = ctx.input(|input| input.viewport().focused).unwrap_or(false);
        let id = egui::Id::new("taskotto-live-rice-focus");
        let was_focused = ctx.data_mut(|data| data.get_temp::<bool>(id).unwrap_or(false));
        ctx.data_mut(|data| data.insert_temp(id, focused));
        if !fs_changed && (focused == was_focused || !focused) {
            return;
        }
        let user_pack = self.settings.launch_ricepack_name.is_some()
            && self
                .ricepack_watcher
                .as_ref()
                .is_none_or(|watcher| !watcher.applied.name.starts_with("RiceBowl: "));
        let pinned = self
            .ricepack_watcher
            .as_ref()
            .is_some_and(|watcher| watcher.forced_theme.is_some());
        let follows =
            self.settings.launch_theme_original.is_some() || self.settings.theme == Theme::System;
        if user_pack || pinned || !follows {
            return;
        }
        let active = crate::active_theme::load();
        let Some(theme) = active
            .as_ref()
            .and_then(|t| Theme::parse(&t.base_theme))
            .or_else(crate::config::configured_theme)
        else {
            return;
        };
        let mut changed = theme != self.settings.theme;
        if let Some(t) = active.as_ref() {
            if t.use_custom_palette {
                let mode = if t.color_mode == "dark" {
                    crate::config::ColorMode::Dark
                } else {
                    crate::config::ColorMode::Light
                };
                if self.settings.accent_hex.as_deref() != Some(t.palette.accent.as_str())
                    || self.settings.surface_hex.as_deref() != Some(t.palette.surface.as_str())
                    || self.settings.text_hex.as_deref() != Some(t.palette.text.as_str())
                    || self.settings.corner_radius != Some(t.palette.corner_radius)
                    || self.settings.color_mode != mode
                {
                    self.settings.accent_hex = Some(t.palette.accent.clone());
                    self.settings.surface_hex = Some(t.palette.surface.clone());
                    self.settings.text_hex = Some(t.palette.text.clone());
                    self.settings.corner_radius = Some(t.palette.corner_radius);
                    self.settings.color_mode = mode;
                    changed = true;
                }
            } else if changed {
                self.settings.accent_hex = None;
                self.settings.surface_hex = None;
                self.settings.text_hex = None;
                self.settings.corner_radius = None;
                self.settings.color_mode = crate::config::ColorMode::Auto;
            }
        }
        if !changed {
            return;
        }
        self.settings.theme = theme;
        if theme == Theme::Windows98 {
            self.page = Page::Applications;
        } else if self.page == Page::Applications {
            self.page = Page::Processes;
        }
        apply_theme(ctx, &self.settings);
        ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(!own_window_frame(theme)));
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(window_title(theme).to_owned()));
        ctx.request_repaint();
    }

    fn maybe_reload_ricepack(&mut self, ctx: &egui::Context) {
        let Some(watcher) = self.ricepack_watcher.as_mut() else {
            return;
        };
        let now = Instant::now();
        if now < watcher.next_check {
            ctx.request_repaint_after(watcher.next_check.duration_since(now));
            return;
        }
        watcher.next_check = now + Duration::from_secs(2);
        ctx.request_repaint_after(Duration::from_secs(2));
        let pack = match RicePack::load(&watcher.path) {
            Ok(pack) => pack,
            Err(err) => {
                let message = tf(
                    "RicePack reload failed (keeping the last valid design): {}",
                    &[&(err)],
                );
                if watcher.last_error.as_deref() != Some(message.as_str()) {
                    self.notification = Some(message.clone());
                    watcher.last_error = Some(message);
                }
                return;
            }
        };
        watcher.last_error = None;
        if pack == watcher.applied {
            return;
        }
        let old_theme = self.settings.theme;
        self.settings.reset_ricepack_appearance();
        pack.apply(&mut self.settings);
        if let Some(theme) = watcher.forced_theme {
            self.settings.theme = theme;
        } else if pack.name.starts_with("RiceBowl: ")
            && let Some(theme) = crate::config::configured_theme()
        {
            self.settings.theme = theme;
        }
        self.theme_accent_input = self.settings.accent_hex.clone().unwrap_or_default();
        self.theme_surface_input = self.settings.surface_hex.clone().unwrap_or_default();
        self.theme_text_input = self.settings.text_hex.clone().unwrap_or_default();
        if self.settings.theme != old_theme {
            if self.settings.theme == Theme::Windows98 {
                self.page = Page::Applications;
            } else if self.page == Page::Applications {
                self.page = Page::Processes;
            }
        }
        apply_theme(ctx, &self.settings);
        // A RiceBowl session rewrites its pack on every live rice switch; the
        // window changing its whole look already says enough there.
        if !pack.name.starts_with("RiceBowl: ") {
            self.notification = Some(tf("Reloaded RicePack: {}", &[&(pack.name)]));
        }
        watcher.applied = pack;
    }

    fn sync_ricepack_color_inputs(&mut self) {
        self.theme_accent_input = self.settings.accent_hex.clone().unwrap_or_default();
        self.theme_surface_input = self.settings.surface_hex.clone().unwrap_or_default();
        self.theme_text_input = self.settings.text_hex.clone().unwrap_or_default();
    }

    fn refresh_ricepack_library(&mut self) {
        let result = ricepack::library_dir().and_then(|dir| ricepack::discover_in(&dir));
        match result {
            Ok(entries) => {
                self.ricepack_library.entries = entries;
                self.ricepack_library.loaded = true;
            }
            Err(error) => {
                self.notification = Some(tf("Cannot scan RicePack library: {}", &[&(error)]))
            }
        }
    }

    /// A preview is reversible even if the user originally started Taskotto
    /// with an active RicePack. The original file watcher is paused during it.
    fn preview_ricepack(&mut self, ctx: &egui::Context) {
        let path = PathBuf::from(self.ricepack_library.source_path.trim());
        let pack = match RicePack::load(&path) {
            Ok(pack) => pack,
            Err(error) => {
                self.notification = Some(tf("Cannot preview RicePack: {}", &[&(error)]));
                return;
            }
        };
        self.restore_ricepack_preview(ctx);
        self.ricepack_library.preview = Some(RicePackPreview {
            settings: self.settings.clone(),
            watcher: self.ricepack_watcher.take(),
            path,
            pack: pack.clone(),
        });
        self.settings.reset_ricepack_appearance();
        self.settings.launch_ricepack_original = None;
        self.settings.launch_ricepack_name = None;
        pack.apply(&mut self.settings);
        self.sync_page_for_theme();
        self.sync_ricepack_color_inputs();
        apply_theme(ctx, &self.settings);
        self.notification = Some(tf(
            "Previewing {} — choose Revert or Keep for session",
            &[&(pack.name)],
        ));
    }

    fn restore_ricepack_preview(&mut self, ctx: &egui::Context) {
        let Some(previous) = self.ricepack_library.preview.take() else {
            return;
        };
        // Monitoring preferences may have been changed and saved while the
        // visual preview was active. Preserve them when restoring its palette.
        let current = &self.settings;
        let mut settings = previous.settings;
        settings.refresh_ms = current.refresh_ms;
        settings.sort_by = current.sort_by;
        settings.descending = current.descending;
        settings.tree_view = current.tree_view;
        settings.only_my_processes = current.only_my_processes;
        settings.show_kernel_threads = current.show_kernel_threads;
        settings.show_io_column = current.show_io_column;
        settings.show_user_column = current.show_user_column;
        settings
            .startup_ricepack
            .clone_from(&current.startup_ricepack);
        self.settings = settings;
        self.ricepack_watcher = previous.watcher;
        self.sync_page_for_theme();
        self.sync_ricepack_color_inputs();
        apply_theme(ctx, &self.settings);
        self.notification =
            Some(t("RicePack preview reverted; previous appearance restored").into());
    }

    fn keep_ricepack_preview(&mut self) {
        let Some(preview) = self.ricepack_library.preview.take() else {
            return;
        };
        let forced_theme = preview.watcher.and_then(|watcher| watcher.forced_theme);
        if let Some(theme) = forced_theme {
            self.settings.theme = theme;
        }
        self.ricepack_watcher = Some(RicePackWatcher {
            path: preview.path,
            applied: preview.pack,
            forced_theme,
            next_check: Instant::now() + Duration::from_secs(2),
            last_error: None,
        });
        self.notification =
            Some(t("RicePack active for this session; saved design unchanged").into());
    }

    fn sync_page_for_theme(&mut self) {
        if self.settings.theme == Theme::Windows98 {
            self.page = Page::Applications;
        } else if self.page == Page::Applications {
            self.page = Page::Processes;
        }
    }

    fn ricepack_library_controls(&mut self, ui: &mut egui::Ui, xp: bool) {
        if !self.ricepack_library.loaded {
            self.refresh_ricepack_library();
        }
        preference_section(ui, t("RicePack library"), xp);
        if let Ok(path) = ricepack::library_dir() {
            ui.label(
                RichText::new(tf("Local designs: {}", &[&(path.display())]))
                    .small()
                    .weak(),
            );
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button(t("Refresh library")).clicked() {
                self.refresh_ricepack_library();
            }
            ui.label(tf("{} designs", &[&(self.ricepack_library.entries.len())]));
        });
        egui::ComboBox::from_id_salt("ricepack-library")
            .selected_text(
                self.ricepack_library
                    .entries
                    .iter()
                    .find(|entry| entry.path.to_string_lossy() == self.ricepack_library.source_path)
                    .map(|entry| entry.name.as_str())
                    .unwrap_or(t("Choose a local RicePack…")),
            )
            .show_ui(ui, |ui| {
                for entry in &self.ricepack_library.entries {
                    let label = if entry.error.is_some() {
                        tf("⚠ {} (invalid)", &[&(entry.name)])
                    } else {
                        entry.name.clone()
                    };
                    if ui.selectable_label(false, label).clicked() {
                        self.ricepack_library.source_path = entry.path.display().to_string();
                    }
                }
            });
        ui.horizontal_wrapped(|ui| {
            ui.label(t("Pack file"));
            ui.add(
                egui::TextEdit::singleline(&mut self.ricepack_library.source_path)
                    .desired_width(380.0)
                    .hint_text("/absolute/path/to/design.toml"),
            );
        });
        ui.horizontal_wrapped(|ui| {
            if ui.button(t("Use this RicePack at startup")).clicked() {
                let path = PathBuf::from(self.ricepack_library.source_path.trim());
                if !crate::config::valid_startup_ricepack_path(&path) {
                    self.notification =
                        Some(t("Startup RicePack must be an absolute .toml file path").into());
                } else {
                    match RicePack::load(&path) {
                        Ok(_) => {
                            self.settings.startup_ricepack = Some(path);
                            self.save_preferences(ui.ctx());
                        }
                        Err(error) => {
                            self.notification = Some(tf("Cannot pin RicePack: {}", &[&(error)]))
                        }
                    }
                }
            }
            if self.settings.startup_ricepack.is_some()
                && ui.button(t("Clear startup RicePack")).clicked()
            {
                self.settings.startup_ricepack = None;
                self.save_preferences(ui.ctx());
            }
        });
        if let Some(path) = &self.settings.startup_ricepack {
            ui.label(
                RichText::new(tf("Startup design: {}", &[&(path.display())]))
                    .small()
                    .weak(),
            );
        }
        ui.label(RichText::new(t("Opt-in only. A missing or broken saved design falls back to normal Taskotto on next start. CLI and RiceBowl RicePack paths take precedence.")).small().weak());
        ui.horizontal_wrapped(|ui| {
            if ui.button(t("Preview design")).clicked() {
                self.preview_ricepack(ui.ctx());
            }
            if ui.button(t("Import to library")).clicked() {
                let source = PathBuf::from(self.ricepack_library.source_path.trim());
                let result = RicePack::load(&source).and_then(|pack| {
                    let directory = ricepack::library_dir()?;
                    ricepack::import_into(&pack, &directory)
                });
                match result {
                    Ok(path) => {
                        self.ricepack_library.source_path = path.display().to_string();
                        self.refresh_ricepack_library();
                        self.notification = Some(tf("Imported design: {}", &[&(path.display())]));
                    }
                    Err(error) => {
                        self.notification = Some(tf("RicePack import failed: {}", &[&(error)]))
                    }
                }
            }
        });
        if let Some(preview) = &self.ricepack_library.preview {
            ui.label(
                RichText::new(tf(
                    "Preview: {} · changes are temporary",
                    &[&(preview.pack.name)],
                ))
                .strong(),
            );
            ui.horizontal(|ui| {
                if ui.button(t("Keep for session")).clicked() {
                    self.keep_ricepack_preview();
                    apply_theme(ui.ctx(), &self.settings);
                }
                if ui.button(t("Revert preview")).clicked() {
                    self.restore_ricepack_preview(ui.ctx());
                }
            });
        }
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(t("Export to"));
            ui.add(
                egui::TextEdit::singleline(&mut self.ricepack_library.export_path)
                    .desired_width(320.0)
                    .hint_text("/absolute/path/to/new-design.toml"),
            );
            if ui.button(t("Export current appearance")).clicked() {
                let path = PathBuf::from(self.ricepack_library.export_path.trim());
                match RicePack::from_settings(&self.settings).write_new(&path) {
                    Ok(()) => {
                        self.notification = Some(tf("Exported design: {}", &[&(path.display())]))
                    }
                    Err(error) => {
                        self.notification = Some(tf("RicePack export failed: {}", &[&(error)]))
                    }
                }
            }
        });
        ui.add_space(12.0);
        layout_editor::draw(self, ui, xp);
        ui.label(RichText::new(t("Preview changes only this window. Import and export never overwrite files. RicePacks cannot run commands or change monitoring permissions.")).small().weak());
    }

    fn accept_snapshots(&mut self) {
        while let Ok(result) = self.worker.snapshots.try_recv() {
            match result {
                Ok(snapshot) => {
                    self.history.record(&snapshot);
                    self.process_order_cache.get_mut().take();
                    self.snapshot = Some(Arc::new(snapshot));
                }
                Err(err) => self.notification = Some(tf("Monitoring error: {}", &[&(err)])),
            }
        }
        if let Some(inspection) = &mut self.history.pss_inspection {
            let result = if let PssState::Loading(rx) = &inspection.state {
                match rx.try_recv() {
                    Ok(result) => Some(result),
                    Err(TryRecvError::Disconnected) => {
                        Some(Err(t("PSS inspection worker exited unexpectedly").into()))
                    }
                    Err(TryRecvError::Empty) => None,
                }
            } else {
                None
            };
            if let Some(result) = result {
                inspection.state = PssState::Ready(result);
            }
        }
        if let Some(inspection) = &mut self.history.cgroup_inspection {
            let result = if let CgroupState::Loading(rx) = &inspection.state {
                match rx.try_recv() {
                    Ok(result) => Some(result),
                    Err(TryRecvError::Disconnected) => {
                        Some(Err(t("Cgroup inspection worker exited unexpectedly").into()))
                    }
                    Err(TryRecvError::Empty) => None,
                }
            } else {
                None
            };
            if let Some(result) = result {
                inspection.state = CgroupState::Ready(result.map(Box::new));
            }
        }
    }

    fn save_preferences(&mut self, ctx: &egui::Context) {
        self.settings.normalize();
        apply_theme(ctx, &self.settings);
        let _ = self
            .worker
            .commands
            .send(Command::SetPeriod(self.settings.effective_refresh_ms()));
        if let Err(err) = self.settings.save() {
            self.notification = Some(tf("Could not save preferences: {}", &[&(err)]));
        }
    }

    fn selected_process(&self) -> Option<&Process> {
        let (pid, start) = self.selected?;
        self.snapshot
            .as_ref()?
            .processes
            .iter()
            .find(|p| p.pid == pid && p.start_ticks == start)
    }

    fn queue_action(&mut self, action: SignalAction) {
        if let Some(process) = self.selected_process().cloned() {
            if !can_signal_process(&process) {
                self.notification =
                    Some(t("Taskotto refuses to signal PID 1 or itself").to_owned());
                return;
            }
            self.pending = Some(PendingAction {
                target: process,
                action,
            });
        }
    }

    fn processes(&self) -> Vec<ProcessRow> {
        let Some(snapshot) = &self.snapshot else {
            return Vec::new();
        };
        if let Some(cache) = self.process_order_cache.borrow().as_ref()
            && cache.matches(self)
        {
            return cache
                .rows
                .iter()
                .map(|&(index, depth)| ProcessRow {
                    process: ProcessHandle {
                        snapshot: Arc::clone(snapshot),
                        index,
                    },
                    depth,
                })
                .collect();
        }
        let rows = self.build_processes();
        self.process_order_cache.replace(Some(ProcessOrderCache {
            snapshot_identity: Arc::as_ptr(snapshot) as usize,
            snapshot_len: snapshot.processes.len(),
            query: self.query.clone(),
            sort_by: self.settings.sort_by,
            descending: self.settings.descending,
            tree_view: self.settings.tree_view,
            show_kernel_threads: self.settings.show_kernel_threads,
            only_my_processes: self.settings.only_my_processes,
            frozen: self.frozen_sort_order.is_some(),
            rows: rows
                .iter()
                .map(|row| (row.process.index, row.depth))
                .collect(),
        }));
        rows
    }

    fn build_processes(&self) -> Vec<ProcessRow> {
        let Some(snapshot) = &self.snapshot else {
            return Vec::new();
        };
        let query = self.query.to_lowercase();
        let mut matches: Vec<usize> = snapshot
            .processes
            .iter()
            .enumerate()
            .filter(|(_, p)| self.process_matches_filters(p, &query))
            .map(|(index, _)| index)
            .collect();
        if self.settings.sort_by == SortBy::Name && self.frozen_sort_order.is_none() {
            // Unicode name normalization once per process, not on every sort
            // comparison. PID remains the ascending tie-break in either order.
            if self.settings.descending {
                matches.sort_by_cached_key(|&index| {
                    let p = &snapshot.processes[index];
                    (std::cmp::Reverse(p.name.to_lowercase()), p.pid)
                });
            } else {
                matches.sort_by_cached_key(|&index| {
                    let p = &snapshot.processes[index];
                    (p.name.to_lowercase(), p.pid)
                });
            }
        } else {
            matches.sort_by(|&a, &b| {
                self.compare_process_order(&snapshot.processes[a], &snapshot.processes[b])
            });
        }
        if !self.settings.tree_view {
            return matches
                .into_iter()
                .map(|index| ProcessRow {
                    process: ProcessHandle {
                        snapshot: Arc::clone(snapshot),
                        index,
                    },
                    depth: 0,
                })
                .collect();
        }
        // Preserve sorting among siblings, then visit every child exactly once.
        // Reuse this order for the tree rather than sorting the same processes twice.
        let ordered = matches
            .iter()
            .map(|&index| snapshot.processes[index].pid)
            .collect::<Vec<_>>();
        let mut by_pid = HashMap::with_capacity(matches.len());
        for index in matches {
            by_pid.insert(snapshot.processes[index].pid, index);
        }
        let mut children: HashMap<i32, Vec<i32>> = HashMap::new();
        let mut roots = Vec::new();
        for pid in &ordered {
            let Some(&index) = by_pid.get(pid) else {
                continue;
            };
            let process = &snapshot.processes[index];
            if process.pid != process.parent_pid && by_pid.contains_key(&process.parent_pid) {
                children.entry(process.parent_pid).or_default().push(*pid);
            } else {
                roots.push(*pid);
            }
        }
        let mut result = Vec::with_capacity(by_pid.len());
        for pid in roots.into_iter().chain(ordered) {
            append_tree(pid, 0, &mut by_pid, &children, snapshot, &mut result);
        }
        result
    }

    fn process_matches_filters(&self, process: &Process, lowercase_query: &str) -> bool {
        (self.settings.show_kernel_threads || !is_kernel_thread(process))
            && (!self.settings.only_my_processes || process.user_id == self.my_uid)
            && (lowercase_query.is_empty()
                || process.name.to_lowercase().contains(lowercase_query)
                || process.command.to_lowercase().contains(lowercase_query)
                || process.pid.to_string().contains(lowercase_query)
                || self
                    .users
                    .get(&process.user_id)
                    .is_some_and(|name| name.to_lowercase().contains(lowercase_query)))
    }

    fn compare_process_order(&self, a: &Process, b: &Process) -> std::cmp::Ordering {
        compare_process_order(
            a,
            b,
            self.settings.sort_by,
            self.settings.descending,
            self.frozen_sort_order.as_ref(),
        )
    }

    fn set_sort_frozen(&mut self, frozen: bool) {
        if !frozen {
            self.frozen_sort_order = None;
        } else if self.frozen_sort_order.is_none() {
            if self.snapshot.is_none() {
                self.notification =
                    Some(t("Wait for the first process sample to freeze order").into());
                return;
            }
            let order = self
                .processes()
                .iter()
                .enumerate()
                .map(|(index, row)| ((row.process.pid, row.process.start_ticks), index))
                .collect();
            self.frozen_sort_order = Some(order);
        }
        self.process_order_cache.get_mut().take();
    }

    fn topbar(&mut self, ctx: &egui::Context) {
        if rices::phantom_active(self) {
            rices::phantom_topbar(self, ctx);
            return;
        }
        if rices::supports(self.settings.theme) {
            rices::topbar(self, ctx);
            return;
        }
        egui::TopBottomPanel::top("topbar").show(ctx, |ui| {
            ui.add_space(9.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Taskotto").strong().size(21.0));
                ui.add_space(14.0);
                if let Some(snapshot) = &self.snapshot {
                    let cpu = snapshot.cpu_percent / 100.0;
                    ui.label("CPU");
                    ui.add_sized([105.0, 15.0], egui::ProgressBar::new(cpu).show_percentage());
                    ui.add_space(8.0);
                    ui.label("RAM");
                    ui.add_sized(
                        [105.0, 15.0],
                        egui::ProgressBar::new(snapshot.memory.used_fraction()).show_percentage(),
                    );
                } else {
                    ui.spinner();
                    ui.label(t("Reading /proc…"));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .button(t("↻ Refresh"))
                        .on_hover_text(t("Refresh now (F5)"))
                        .clicked()
                    {
                        let _ = self.worker.commands.send(Command::Refresh);
                    }
                });
            });
            ui.add_space(8.0);
        });
    }

    fn nav(&mut self, ctx: &egui::Context) {
        if rices::phantom_active(self)
            && self.settings.layout_mode.resolve(self.settings.theme) == LayoutMode::TopTabs
        {
            rices::phantom_navigation(self, ctx);
            return;
        }
        if self.settings.theme == Theme::Chromeos {
            // ChromeOS presents one primary task table. Additional navigation
            // is opt-in, with all views available from the toolbar menu.
            match self.settings.layout_mode {
                LayoutMode::Auto => {}
                LayoutMode::TopTabs => rices::navigation(self, ctx),
                LayoutMode::Sidebar => rices::vertical_navigation(self, ctx),
            }
            return;
        }
        if self.settings.theme == Theme::FrutigerAero
            && self.settings.layout_mode.resolve(self.settings.theme) == LayoutMode::Sidebar
        {
            rices::vertical_navigation(self, ctx);
            return;
        }
        if self.settings.theme == Theme::Macos
            && self.settings.layout_mode.resolve(self.settings.theme) == LayoutMode::Sidebar
        {
            rices::vertical_navigation(self, ctx);
            return;
        }
        if self.settings.theme == Theme::Windows10
            && self.settings.layout_mode.resolve(self.settings.theme) == LayoutMode::Sidebar
        {
            rices::vertical_navigation(self, ctx);
            return;
        }
        if rices::supports(self.settings.theme)
            && self.settings.layout_mode.resolve(self.settings.theme) == LayoutMode::TopTabs
        {
            rices::navigation(self, ctx);
            return;
        }
        if self.settings.layout_mode.resolve(self.settings.theme) == LayoutMode::TopTabs {
            egui::TopBottomPanel::top("navigation-tabs").show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (page, label) in [
                        (Page::Applications, t("Applications")),
                        (Page::Processes, t("Processes")),
                        (Page::Performance, t("Performance")),
                        (Page::Networking, t("Network")),
                        (Page::Users, t("Users")),
                        (Page::Details, t("Details")),
                        (Page::Preferences, t("Preferences")),
                    ] {
                        if ui.selectable_label(self.page == page, label).clicked() {
                            self.page = page;
                        }
                    }
                });
            });
            return;
        }
        egui::SidePanel::left("navigation")
            .resizable(false)
            .exact_width(156.0)
            .show(ctx, |ui| {
                ui.add_space(16.0);
                ui.heading(t("WORKSPACE"));
                ui.add_space(11.0);
                for (page, label) in [
                    (Page::Applications, t("Applications")),
                    (Page::Processes, t("Processes")),
                    (Page::Performance, t("Performance")),
                    (Page::Networking, t("Network")),
                    (Page::Users, t("Users")),
                    (Page::Details, t("Details")),
                    (Page::Preferences, t("⚙  Preferences")),
                ] {
                    if ui
                        .add_sized(
                            [144.0, 35.0],
                            egui::Button::new(label).selected(self.page == page),
                        )
                        .clicked()
                    {
                        self.page = page;
                    }
                    ui.add_space(3.0);
                }
                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    ui.label(
                        RichText::new(format!(
                            "v{} · {}",
                            env!("CARGO_PKG_VERSION"),
                            self.settings.theme.label()
                        ))
                        .small()
                        .weak(),
                    );
                    ui.label(RichText::new("Linux · X11 / Wayland").small().weak());
                });
            });
    }

    fn processes_page(&mut self, ui: &mut egui::Ui) {
        if self.settings.custom_layout.is_some() {
            rices::declarative_processes(self, ui);
            return;
        }
        if rices::phantom_active(self) {
            rices::phantom_processes(self, ui);
            return;
        }
        if rices::supports(self.settings.theme) {
            rices::processes(self, ui);
            return;
        }
        ui.horizontal(|ui| {
            ui.heading(t("Processes"));
            if let Some(snapshot) = &self.snapshot {
                ui.label(RichText::new(tf("{} running", &[&(snapshot.processes.len())])).weak());
            }
        });
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            let search = ui.add_sized(
                [ui.available_width().min(320.0), 30.0],
                egui::TextEdit::singleline(&mut self.query)
                    .hint_text(t("Search name, command, PID, user…")),
            );
            if self.focus_search {
                search.request_focus();
                self.focus_search = false;
            }
            egui::ComboBox::from_id_salt("sort")
                .selected_text(tf("Sort: {}", &[&(self.settings.sort_by.label())]))
                .show_ui(ui, |ui| {
                    for sort in SortBy::ALL {
                        if ui
                            .selectable_value(&mut self.settings.sort_by, sort, sort.label())
                            .changed()
                        {
                            self.save_preferences(ui.ctx());
                        }
                    }
                });
            if ui
                .button(if self.settings.descending {
                    t("DESC")
                } else {
                    t("ASC")
                })
                .on_hover_text(t("Reverse sort"))
                .clicked()
            {
                self.settings.descending = !self.settings.descending;
                self.save_preferences(ui.ctx());
            }
            if ui
                .selectable_label(self.frozen_sort_order.is_some(), t("Freeze order"))
                .on_hover_text(t("Keep the current visible order as CPU and memory values change; Ctrl+Shift+Space"))
                .clicked()
            {
                self.set_sort_frozen(self.frozen_sort_order.is_none());
            }
            if ui
                .selectable_label(self.settings.tree_view, t("Tree"))
                .clicked()
            {
                self.settings.tree_view = !self.settings.tree_view;
                self.save_preferences(ui.ctx());
            }
        });
        ui.add_space(8.0);
        let rows = self.processes();
        if self.snapshot.is_none() {
            ui.spinner();
            ui.label(t("Loading process information…"));
            return;
        }
        if rows.is_empty() {
            ui.add_space(40.0);
            ui.vertical_centered(|ui| {
                ui.heading(t("No matching processes"));
                ui.label(t(
                    "Try another search or change the filters in Preferences.",
                ));
                if ui.button(t("Clear search")).clicked() {
                    self.query.clear();
                }
            });
            return;
        }
        let default_height = if self.settings.density == Density::Compact {
            26.0
        } else {
            34.0
        };
        let height = self.settings.table_row_height.unwrap_or(default_height);
        let show_io = self.settings.show_io_column && ui.available_width() >= 780.0;
        let show_user = self.settings.show_user_column && ui.available_width() >= 560.0;
        let reserved = 58.0
            + 68.0
            + 91.0
            + if show_io { 104.0 } else { 0.0 }
            + if show_user { 110.0 } else { 0.0 }
            + 28.0;
        let label_width = (ui.available_width() - reserved).max(135.0);
        ui.horizontal(|ui| {
            ui.add_sized(
                [label_width, 21.0],
                egui::Label::new(RichText::new(t("PROCESS")).strong().small()),
            );
            ui.add_sized(
                [58.0, 21.0],
                egui::Label::new(RichText::new("PID").strong().small()),
            );
            ui.add_sized(
                [68.0, 21.0],
                egui::Label::new(RichText::new("CPU %").strong().small()),
            );
            ui.add_sized(
                [91.0, 21.0],
                egui::Label::new(RichText::new(t("MEMORY")).strong().small()),
            );
            if show_io {
                ui.add_sized(
                    [104.0, 21.0],
                    egui::Label::new(RichText::new(t("I/O RATE")).strong().small()),
                );
            }
            if show_user {
                ui.label(RichText::new(t("USER")).strong().small());
            }
        });
        ui.separator();
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, height, rows.len(), |ui, range| {
                for row in &rows[range] {
                    let p = &row.process;
                    let selected = self.selected == Some((p.pid, p.start_ticks));
                    ui.horizontal(|ui| {
                        let prefix = if row.depth == 0 {
                            String::new()
                        } else {
                            format!("{}↳ ", "  ".repeat(row.depth.min(10)))
                        };
                        let label = format!("{prefix}{}", p.name);
                        let button = egui::Button::new(label).selected(selected);
                        if ui
                            .add_sized([label_width, height - 3.0], button)
                            .on_hover_text(&p.command)
                            .clicked()
                        {
                            self.selected = Some((p.pid, p.start_ticks));
                        }
                        ui.add_sized([58.0, height], egui::Label::new(p.pid.to_string()));
                        ui.add_sized(
                            [68.0, height],
                            egui::Label::new(format!("{:.1}", p.cpu_percent)),
                        );
                        ui.add_sized(
                            [91.0, height],
                            egui::Label::new(format::bytes(p.resident_bytes)),
                        );
                        if show_io {
                            ui.add_sized(
                                [104.0, height],
                                egui::Label::new(if p.io_accessible {
                                    format::rate(process_io_rate(p))
                                } else {
                                    t("Unavailable").to_owned()
                                }),
                            );
                        }
                        if show_user {
                            ui.label(
                                self.users
                                    .get(&p.user_id)
                                    .cloned()
                                    .unwrap_or_else(|| p.user_id.to_string()),
                            );
                        }
                    });
                }
            });
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(RichText::new(tf("{} shown", &[&(rows.len())])).weak());
            if self.selected_process().is_some() {
                if ui.button(t("Details")).clicked() {
                    self.page = Page::Details;
                }
                if ui
                    .add_enabled(
                        self.selected_process().is_some_and(can_signal_process),
                        egui::Button::new(t("Terminate…")),
                    )
                    .clicked()
                {
                    self.queue_action(SignalAction::Terminate);
                }
            } else {
                ui.label(RichText::new(t("Select a process to inspect or manage it")).weak());
            }
        });
    }

    fn performance_page(&mut self, ui: &mut egui::Ui) {
        if rices::phantom_active(self) {
            rices::phantom_performance(self, ui);
            return;
        }
        if rices::supports(self.settings.theme) {
            rices::performance(self, ui);
            return;
        }
        ui.heading(t("Performance"));
        ui.label(RichText::new(t("Live system activity · last 120 samples")).weak());
        ui.add_space(12.0);
        let Some(snapshot) = &self.snapshot else {
            ui.spinner();
            return;
        };
        let accent = accent_color(&self.settings);
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.columns(2, |columns| {
                columns[0].heading(tf("CPU  {}%", &[&format!("{:.1}", snapshot.cpu_percent)]));
                chart(&mut columns[0], &self.history.cpu, 100.0, accent);
                columns[0].label(tf("{} logical CPUs · Uptime {}", &[&(snapshot.logical_cpus), &(format::duration(snapshot.uptime_seconds))]));
                columns[1].heading(tf("Memory  {}%", &[&format!("{:.1}", snapshot.memory.used_fraction() * 100.0)]));
                chart(&mut columns[1], &self.history.memory, 100.0, Color32::from_rgb(82, 173, 155));
                columns[1].label(tf("{} used / {} total", &[&(format::bytes(snapshot.memory.used())), &(format::bytes(snapshot.memory.total))]));
                columns[1].label(tf("Swap: {} / {}", &[&(format::bytes(snapshot.memory.swap_total.saturating_sub(snapshot.memory.swap_free))), &(format::bytes(snapshot.memory.swap_total))]));
            });
            ui.add_space(14.0);
            ui.heading(match snapshot.gpu_percent() {
                Some(load) => format!("GPU  {load:.0}%"),
                None => "GPU".to_owned(),
            });
            chart(ui, &self.history.gpu, 100.0, Color32::from_rgb(196, 112, 60));
            ui.label(gpu_summary(snapshot));
            ui.add_space(20.0);
            ui.heading(t("CPU cores"));
            egui::Grid::new("cores").num_columns(4).spacing([15.0, 7.0]).show(ui, |ui| {
                for (index, usage) in snapshot.cores_percent.iter().enumerate() {
                    ui.vertical(|ui| {
                        ui.label(tf("CPU {} · {}%", &[&(index), &format!("{:.0}", usage)]));
                        ui.add_sized([ui.available_width().clamp(80.0, 160.0), 13.0], egui::ProgressBar::new(usage / 100.0));
                    });
                    if (index + 1) % 4 == 0 { ui.end_row(); }
                }
            });
            ui.add_space(18.0);
            ui.heading(t("I/O throughput"));
            ui.columns(2, |columns| {
                columns[0].label(RichText::new(t("Network (all interfaces except loopback)")).strong());
                columns[0].label(tf("Rx  {}", &[&(format::rate(snapshot.rates.received_per_second))]));
                columns[0].label(tf("Tx  {}", &[&(format::rate(snapshot.rates.sent_per_second))]));
                let network_max = graph_max(&self.history.received, &self.history.sent);
                chart_lines(&mut columns[0], &[
                    (&self.history.received, accent),
                    (&self.history.sent, Color32::from_rgb(82, 173, 155)),
                ], network_max);
                columns[0].label(RichText::new(tf("Rx Accent  ·  Tx Green  ·  scale {}", &[&(format::rate(network_max as u64))])).small().weak());
                columns[1].label(RichText::new(t("Block devices")).strong());
                columns[1].label(tf("Read  {}", &[&(format::rate(snapshot.rates.disk_read_per_second))]));
                columns[1].label(tf("Write  {}", &[&(format::rate(snapshot.rates.disk_write_per_second))]));
                let disk_max = graph_max(&self.history.disk_read, &self.history.disk_write);
                chart_lines(&mut columns[1], &[
                    (&self.history.disk_read, accent),
                    (&self.history.disk_write, Color32::from_rgb(82, 173, 155)),
                ], disk_max);
                columns[1].label(RichText::new(tf("Read accent  ·  Write green  ·  scale {}", &[&(format::rate(disk_max as u64))])).small().weak());
            });
            ui.add_space(12.0);
            ui.label(RichText::new(t("The first sample has no rate baseline. Network totals can include virtual interfaces; disk data represents block-layer traffic, not filesystem-only I/O.")).small().weak());
            ui.add_space(18.0);
            self.gpu_telemetry_ui(ui);
            ui.add_space(18.0);
            self.power_telemetry_ui(ui);
            ui.add_space(18.0);
            self.pressure_telemetry_ui(ui);
        });
    }

    fn details_page(&mut self, ui: &mut egui::Ui) {
        if self.settings.theme == Theme::Windows10 {
            // Windows 10 draws Details as its own list view (or the older dense report).
            rices::processes(self, ui);
            return;
        }
        if self.settings.theme == Theme::XpLuna {
            rices::xp_details(self, ui);
            return;
        }
        ui.heading(t("Process details"));
        ui.add_space(10.0);
        let Some(process) = self.selected_process().cloned() else {
            ui.label(t(
                "Select a process from the Processes page to view its details.",
            ));
            if ui.button(t("Go to Processes")).clicked() {
                self.page = Page::Processes;
            }
            return;
        };
        ui.heading(&process.name);
        ui.label(RichText::new(&process.command).weak());
        self.process_follow_controls(ui);
        self.pss_inspection_controls(ui);
        self.cgroup_inspection_controls(ui);
        ui.add_space(8.0);
        egui::Grid::new("process-details")
            .num_columns(2)
            .spacing([30.0, 9.0])
            .show(ui, |ui| {
                for (name, value) in [
                    ("PID", process.pid.to_string()),
                    (t("Parent PID"), process.parent_pid.to_string()),
                    (
                        t("User"),
                        self.users
                            .get(&process.user_id)
                            .cloned()
                            .unwrap_or_else(|| process.user_id.to_string()),
                    ),
                    (t("State"), state_name(process.state).to_owned()),
                    (t("Nice (leader)"), process.nice.to_string()),
                    (
                        t("CPUs allowed (leader)"),
                        process
                            .cpus_allowed_list
                            .clone()
                            .unwrap_or_else(|| t("Unavailable").into()),
                    ),
                    (
                        t("Started (local)"),
                        format::local_timestamp(process.start_unix_seconds),
                    ),
                    (t("Runtime"), format::process_age(process.elapsed_seconds)),
                    ("CPU", format!("{:.1}%", process.cpu_percent)),
                    (t("Resident memory"), format::bytes(process.resident_bytes)),
                    (t("Virtual memory"), format::bytes(process.virtual_bytes)),
                    (t("Threads"), process.threads.to_string()),
                    (
                        t("Disk read (cumulative)"),
                        format_process_io(process.io_accessible, process.read_bytes, false),
                    ),
                    (
                        t("Disk read / second"),
                        format_process_io(process.io_accessible, process.read_per_second, true),
                    ),
                    (
                        t("Disk written (cumulative)"),
                        format_process_io(process.io_accessible, process.written_bytes, false),
                    ),
                    (
                        t("Disk written / second"),
                        format_process_io(process.io_accessible, process.written_per_second, true),
                    ),
                ] {
                    ui.label(RichText::new(name).weak());
                    ui.label(value);
                    ui.end_row();
                }
            });
        if let Some(totals) = self
            .snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.tree_summary(process.pid, process.start_ticks))
        {
            ui.add_space(13.0);
            ui.label(RichText::new(t("OBSERVED PROCESS TREE")).strong());
            ui.label(tf(
                "{} observed processes · combined CPU {}% · sum of RSS {}",
                &[
                    &(totals.process_count),
                    &format!("{:.1}", totals.cpu_percent),
                    &(format::bytes(totals.summed_rss_bytes)),
                ],
            ));
            ui.label(RichText::new(t("Includes the selected PID and visible descendants only. RSS may count shared pages more than once; this is not unique physical memory.")).small().weak());
        }
        ui.add_space(18.0);
        ui.label(RichText::new(t("PROCESS ACTIONS")).strong());
        ui.label(
            RichText::new(t(
                "Signals are sent as your current user. Root-owned processes may reject them.",
            ))
            .small()
            .weak(),
        );
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            for action in [
                SignalAction::Terminate,
                SignalAction::Stop,
                SignalAction::Continue,
                SignalAction::ForceKill,
            ] {
                if ui
                    .add_enabled(
                        can_signal_process(&process),
                        egui::Button::new(action.label()),
                    )
                    .clicked()
                {
                    self.queue_action(action);
                }
            }
        });
    }

    fn preferences_page(&mut self, ui: &mut egui::Ui) {
        if rices::supports(self.settings.theme) {
            let xp = self.settings.theme == Theme::XpLuna;
            egui::Frame::new()
                .fill(if self.settings.theme == Theme::Windows98 {
                    Color32::from_rgb(192, 192, 192)
                } else if xp {
                    Color32::from_rgb(246, 244, 231)
                } else {
                    Color32::WHITE
                })
                .stroke(Stroke::new(
                    1.0_f32,
                    if self.settings.theme == Theme::Windows98 {
                        Color32::from_rgb(128, 128, 128)
                    } else if xp {
                        Color32::from_rgb(158, 156, 138)
                    } else {
                        Color32::from_rgb(218, 218, 218)
                    },
                ))
                .inner_margin(egui::Margin::same(12))
                .show(ui, |ui| self.preferences_contents(ui));
        } else {
            self.preferences_contents(ui);
        }
    }

    pub(super) fn preferences_contents(&mut self, ui: &mut egui::Ui) {
        let xp = matches!(self.settings.theme, Theme::XpLuna | Theme::Windows98);
        let title_family = egui::TextStyle::Heading.resolve(ui.style()).family;
        ui.label(
            RichText::new(if xp {
                t("Taskotto Properties")
            } else if self.settings.theme == Theme::Windows10 {
                t("Taskotto Settings")
            } else if self.settings.theme == Theme::Windows7 {
                t("Taskotto Options")
            } else if self.settings.theme == Theme::Macos {
                t("Taskotto Preferences")
            } else {
                t("Preferences")
            })
            .font(FontId::new(if xp { 17.0 } else { 24.0 }, title_family))
            .strong(),
        );
        ui.label(
            RichText::new(t(
                "Taskotto appearance and monitoring controls · no background service",
            ))
            .small()
            .weak(),
        );
        if let Some(name) = &self.settings.launch_ricepack_name {
            ui.label(
                RichText::new(tf("RicePack active: {} · appearance overrides are session-only; other settings can still be saved", &[&(name)]))
                .small(),
            );
            if let Some(watcher) = &self.ricepack_watcher {
                ui.label(
                    RichText::new(tf(
                        "Watching {} for changes (about every 2 seconds)",
                        &[&(watcher.path.display())],
                    ))
                    .small()
                    .weak(),
                );
            }
        }
        ui.add_space(if xp { 8.0 } else { 14.0 });
        let mut changed = false;
        egui::ScrollArea::vertical().show(ui, |ui| {
            self.ricepack_library_controls(ui, xp);
            ui.add_space(18.0);
            preference_section(ui, t("Appearance"), xp);
            ui.horizontal(|ui| {
                ui.label(t("Rice profile"));
                egui::ComboBox::from_id_salt("theme-choice")
                    .selected_text(self.settings.theme.label())
                    .show_ui(ui, |ui| {
                        let current = self.settings.theme;
                        let hidden_current = (!Theme::OFFERED.contains(&current)).then_some(current);
                        for theme in Theme::OFFERED.into_iter().chain(hidden_current) {
                            if ui.selectable_value(&mut self.settings.theme, theme, theme.label()).changed() {
                                self.settings.launch_theme_original = None;
                                if self.settings.theme == Theme::Windows98 {
                                    self.page = Page::Applications;
                                } else if self.page == Page::Applications {
                                    self.page = Page::Processes;
                                }
                                changed = true;
                            }
                        }
                    });
            });
            ui.horizontal(|ui| {
                ui.label(t("Language"));
                let selected_label = crate::i18n::language_menu_label(self.settings.language);
                egui::ComboBox::from_id_salt("language-choice")
                    .selected_text(selected_label)
                    .show_ui(ui, |ui| {
                        for lang in crate::config::Language::ALL {
                            let label = crate::i18n::language_menu_label(lang);
                            if ui
                                .selectable_value(&mut self.settings.language, lang, label)
                                .changed()
                            {
                                crate::i18n::set_language(lang);
                                changed = true;
                            }
                        }
                    });
            });
            ui.horizontal(|ui| {
                ui.label(t("Density"));
                changed |= ui.radio_value(&mut self.settings.density, Density::Compact, t("Compact")).changed();
                changed |= ui.radio_value(&mut self.settings.density, Density::Comfortable, t("Comfortable")).changed();
            });
            ui.horizontal(|ui| {
                ui.label(t("Navigation"));
                egui::ComboBox::from_id_salt("layout-choice")
                    .selected_text(match self.settings.layout_mode {
                        LayoutMode::Auto => t("Automatic"),
                        LayoutMode::Sidebar => t("Sidebar"),
                        LayoutMode::TopTabs => t("Top tabs"),
                    })
                    .show_ui(ui, |ui| {
                        changed |= ui.selectable_value(&mut self.settings.layout_mode, LayoutMode::Auto, t("Automatic per profile")).changed();
                        changed |= ui.selectable_value(&mut self.settings.layout_mode, LayoutMode::Sidebar, t("Sidebar")).changed();
                        changed |= ui.selectable_value(&mut self.settings.layout_mode, LayoutMode::TopTabs, t("Top tabs")).changed();
                    });
            });
            changed |= ui.add(egui::Slider::new(&mut self.settings.font_scale, 0.8..=1.5).text(t("Font scale"))).changed();
            changed |= ui.add(egui::Slider::new(&mut self.settings.ui_spacing, 3.0..=16.0).text(t("Widget spacing"))).changed();
            changed |= ui.add(egui::Slider::new(&mut self.settings.chart_scale, 0.75..=1.5).text(t("Chart size"))).changed();
            let mut radius = self.settings.corner_radius.unwrap_or_else(|| ThemeStyle::from_settings(&self.settings).rounding);
            if ui.add(egui::Slider::new(&mut radius, 0..=16).text(t("Corner radius"))).changed() {
                self.settings.corner_radius = Some(radius);
                changed = true;
            }
            if self.settings.corner_radius.is_some() && ui.small_button(t("Use profile's default corners")).clicked() {
                self.settings.corner_radius = None;
                changed = true;
            }
            ui.horizontal(|ui| {
                ui.label(t("Accent color (optional #RRGGBB)"));
                let response = ui.add(egui::TextEdit::singleline(&mut self.theme_accent_input).desired_width(130.0));
                if response.lost_focus() {
                    if self.theme_accent_input.is_empty() || is_hex_color(&self.theme_accent_input) {
                        self.settings.accent_hex = if self.theme_accent_input.is_empty() { None } else { Some(self.theme_accent_input.clone()) };
                        changed = true;
                    } else {
                        self.notification = Some(t("Accent must be a #RRGGBB color, e.g. #4D8CFF").to_owned());
                    }
                }
            });
            for (label, input, destination) in [
                (t("Surface color (optional #RRGGBB)"), &mut self.theme_surface_input, &mut self.settings.surface_hex),
                (t("Text color (optional #RRGGBB)"), &mut self.theme_text_input, &mut self.settings.text_hex),
            ] {
                ui.horizontal(|ui| {
                    ui.label(label);
                    let response = ui.add(egui::TextEdit::singleline(input).desired_width(130.0));
                    if response.lost_focus() {
                        if input.is_empty() || is_hex_color(input) {
                            *destination = if input.is_empty() { None } else { Some(input.clone()) };
                            changed = true;
                        } else {
                            self.notification = Some(tf("{} must be a #RRGGBB color", &[&(label)]));
                        }
                    }
                });
            }
            ui.label(RichText::new(t("Low-contrast text colors automatically fall back to a readable color.")).small().weak());
            ui.add_space(18.0);
            preference_section(ui, t("Component colors"), xp);
            ui.label(RichText::new(t("Optional overrides for controls, borders, tables and selection. Reset each color to keep the rice's original design.")).small().weak());
            let defaults = ui.visuals().clone();
            let components = &mut self.settings.components;
            changed |= component_color_picker(ui, t("Controls"), &mut components.control, defaults.widgets.inactive.bg_fill);
            changed |= component_color_picker(ui, t("Hover"), &mut components.hover, defaults.widgets.hovered.bg_fill);
            changed |= component_color_picker(ui, t("Borders"), &mut components.border, defaults.widgets.inactive.bg_stroke.color);
            changed |= component_color_picker(ui, t("Table background"), &mut components.table, defaults.extreme_bg_color);
            changed |= component_color_picker(ui, t("Selection"), &mut components.selection, defaults.selection.bg_fill);
            ui.add_space(18.0);
            preference_section(ui, t("Process table"), xp);
            let mut frozen = self.frozen_sort_order.is_some();
            if ui.checkbox(&mut frozen, t("Freeze process order (this session)")).on_hover_text(t("Ctrl+Shift+Space. Newly observed processes appear at the end; restarting resets the order.")).changed() {
                self.set_sort_frozen(frozen);
            }
            changed |= ui.checkbox(&mut self.settings.show_io_column, t("Show I/O rate (wide windows)")).changed();
            changed |= ui.checkbox(&mut self.settings.show_user_column, t("Show user (wide windows)")).changed();
            let mut row_height = self.settings.table_row_height.unwrap_or(if self.settings.density == Density::Compact { 26.0 } else { 34.0 });
            if ui.add(egui::Slider::new(&mut row_height, 22.0..=48.0).text(t("Row height"))).changed() {
                self.settings.table_row_height = Some(row_height);
                changed = true;
            }
            if self.settings.table_row_height.is_some() && ui.small_button(t("Use default row height")).clicked() {
                self.settings.table_row_height = None;
                changed = true;
            }
            ui.add_space(18.0);
            preference_section(ui, t("Process follow · this session"), xp);
            self.process_follow_controls(ui);
            ui.label(RichText::new(t("Only a deliberately followed process is recorded. Its PID and start time must both match; samples are bounded to 120, and tracking stops after three missed samples. No file is written.")).small().weak());
            ui.add_space(18.0);
            preference_section(ui, t("Proportional memory · on demand"), xp);
            self.pss_inspection_controls(ui);
            ui.add_space(18.0);
            preference_section(ui, t("Linux cgroup v2 · on demand"), xp);
            self.cgroup_inspection_controls(ui);
            ui.add_space(18.0);
            preference_section(ui, t("GPU sensors · read only"), xp);
            self.gpu_telemetry_ui(ui);
            ui.add_space(18.0);
            preference_section(ui, t("Battery and external power · read only"), xp);
            self.power_telemetry_ui(ui);
            ui.add_space(18.0);
            preference_section(ui, t("Linux pressure stalls · PSI"), xp);
            self.pressure_telemetry_ui(ui);
            ui.add_space(18.0);
            preference_section(ui, t("Session-only history · explicit export"), xp);
            ui.label(RichText::new(tf("{} system samples visible to this Linux sampler held in RAM (maximum 120). Nothing is saved unless you explicitly export it. No PID, process name or command is included.", &[&(self.history.sampled_at_unix_ms.len())])).small().weak());
            ui.horizontal_wrapped(|ui| {
                ui.label(t("New CSV or JSON file"));
                ui.add(egui::TextEdit::singleline(&mut self.history_export_path)
                    .desired_width(350.0).hint_text("/absolute/path/to/taskotto-session.csv"));
                if ui.button(t("Export session history")).clicked() {
                    let path = PathBuf::from(self.history_export_path.trim());
                    match history_export::write_new(&self.history, &path, self.settings.effective_refresh_ms()) {
                        Ok(count) => self.notification = Some(tf("Exported {} session samples: {}", &[&(count), &(path.display())])),
                        Err(error) => self.notification = Some(tf("Session export failed: {}", &[&(error)])),
                    }
                }
            });
            ui.label(RichText::new(t("The file is created with user-only permissions and never overwrites an existing path. Timestamps mark GUI receipt, not exact kernel read times; the interval is nominal. Containers may have restricted system visibility. Missing PSI is blank/null, not zero.")).small().weak());
            ui.add_space(18.0);
            preference_section(ui, t("Monitoring"), xp);
            changed |= ui.add(egui::Slider::new(&mut self.settings.refresh_ms, 500..=10_000).text(t("Refresh interval (ms)"))).changed();
            changed |= ui.checkbox(&mut self.settings.low_overhead, t("Low-overhead mode (fewer samples, reduced motion)")).changed();
            if self.settings.low_overhead {
                ui.label(RichText::new(tf("Effective monitoring interval: {} ms (at least 3000 ms). Your configured interval is preserved when switching this off. All monitors and process actions remain available.", &[&(self.settings.effective_refresh_ms())])).small().weak());
            }
            changed |= ui.checkbox(&mut self.settings.only_my_processes, t("Show only my processes")).changed();
            changed |= ui.checkbox(&mut self.settings.show_kernel_threads, t("Show kernel threads")).changed();
            ui.add_space(12.0);
            ui.label(RichText::new(t("The UI samples only while the application is open. Longer intervals reduce idle CPU use.")).small().weak());
            ui.add_space(18.0);
            if ui.button(t("Reset to defaults")).clicked() {
                self.ricepack_library.preview = None;
                self.ricepack_library.editor_layout = None;
                self.ricepack_library.editor_error = None;
                self.ricepack_watcher = None;
                self.settings = Settings::default();
                self.theme_accent_input.clear();
                self.theme_surface_input.clear();
                self.theme_text_input.clear();
                changed = true;
            }
            ui.add_space(10.0);
            if let Ok(path) = crate::config::config_file() {
                ui.label(RichText::new(tf("Configuration: {}", &[&(path.display())])).small().weak());
            }
        });
        if changed {
            self.save_preferences(ui.ctx());
        }
    }

    fn pressure_telemetry_ui(&self, ui: &mut egui::Ui) {
        let Some(snapshot) = &self.snapshot else {
            ui.label(RichText::new(t("Pressure stalls: waiting for Linux system sample…")).weak());
            return;
        };
        let pressure = &snapshot.pressure;
        if pressure.is_empty() {
            ui.label(
                RichText::new(t("Kernel PSI counters unavailable in /proc/pressure."))
                    .small()
                    .weak(),
            );
            return;
        }
        ui.label(
            RichText::new(t("Share of elapsed time that tasks waited for a resource"))
                .small()
                .weak(),
        );
        let rows = [
            (t("CPU · some stalled"), pressure.cpu_some.as_ref()),
            (t("Memory · some stalled"), pressure.memory_some.as_ref()),
            (t("Memory · full stalled"), pressure.memory_full.as_ref()),
            (t("I/O · some stalled"), pressure.io_some.as_ref()),
            (t("I/O · full stalled"), pressure.io_full.as_ref()),
        ];
        if ui.available_width() < 700.0 {
            for (name, metric) in rows {
                ui.label(RichText::new(name).strong());
                if let Some(metric) = metric {
                    ui.label(format!(
                        "10s {:.2}% · 60s {:.2}% · 300s {:.2}%",
                        metric.avg10_percent, metric.avg60_percent, metric.avg300_percent
                    ));
                    ui.label(
                        RichText::new(tf(
                            "Total {}s",
                            &[&format!(
                                "{:.1}",
                                metric.total_stall_usec as f64 / 1_000_000.0
                            )],
                        ))
                        .small()
                        .weak(),
                    );
                } else {
                    ui.label(t("Unavailable"));
                }
                ui.add_space(4.0);
            }
        } else {
            egui::Grid::new("linux-psi-pressure")
                .num_columns(3)
                .spacing([20.0, 7.0])
                .show(ui, |ui| {
                    for (name, metric) in rows {
                        ui.label(RichText::new(name).weak());
                        if let Some(metric) = metric {
                            ui.label(format!(
                                "10s {:.2}% · 60s {:.2}% · 300s {:.2}%",
                                metric.avg10_percent, metric.avg60_percent, metric.avg300_percent
                            ));
                            ui.label(tf(
                                "Total {}s",
                                &[&format!(
                                    "{:.1}",
                                    metric.total_stall_usec as f64 / 1_000_000.0
                                )],
                            ));
                        } else {
                            ui.label(t("Unavailable"));
                            ui.label("—");
                        }
                        ui.end_row();
                    }
                });
        }
        let accent = accent_color(&self.settings);
        if self.history.psi_cpu_some.len() >= 2 {
            ui.add_space(8.0);
            ui.label(
                RichText::new(t("CPU SOME · recent 10s rolling pressure samples"))
                    .small()
                    .strong(),
            );
            chart_lines(
                ui,
                &[(&self.history.psi_cpu_some, accent)],
                graph_max(&self.history.psi_cpu_some, &VecDeque::new()).max(1.0),
            );
        }
        if self.history.psi_memory_some.len() >= 2 || self.history.psi_memory_full.len() >= 2 {
            ui.add_space(8.0);
            ui.label(
                RichText::new(t("Memory stalls · SOME accent / FULL teal"))
                    .small()
                    .strong(),
            );
            chart_lines(
                ui,
                &[
                    (&self.history.psi_memory_some, accent),
                    (
                        &self.history.psi_memory_full,
                        Color32::from_rgb(82, 173, 155),
                    ),
                ],
                graph_max(&self.history.psi_memory_some, &self.history.psi_memory_full).max(1.0),
            );
        }
        if self.history.psi_io_some.len() >= 2 || self.history.psi_io_full.len() >= 2 {
            ui.add_space(8.0);
            ui.label(
                RichText::new(t("I/O stalls · SOME accent / FULL teal"))
                    .small()
                    .strong(),
            );
            chart_lines(
                ui,
                &[
                    (&self.history.psi_io_some, accent),
                    (&self.history.psi_io_full, Color32::from_rgb(82, 173, 155)),
                ],
                graph_max(&self.history.psi_io_some, &self.history.psi_io_full).max(1.0),
            );
        }
        let hints = diagnostics::analyze(&self.history, pressure, snapshot.cpu_percent);
        if !hints.is_empty() {
            ui.add_space(10.0);
            ui.label(
                RichText::new(t(
                    "Pressure investigation hints · hypotheses, not diagnoses",
                ))
                .strong(),
            );
            for hint in hints {
                ui.label(RichText::new(hint.label).strong());
                ui.label(RichText::new(hint.evidence).small());
                ui.label(RichText::new(hint.next_step).small().weak());
                ui.add_space(5.0);
            }
            ui.label(RichText::new(t("Conservative display thresholds: repeated readings across 8 consecutive samples, with supporting 60s pressure. These are not kernel alert limits or proof of cause; validate with a controlled workload.")).small().weak());
        }
        if self.history.psi_cpu_some.len() >= 2 {
            ui.label(RichText::new(t("Each point is a kernel-provided rolling 10-second average at the GUI's sampling interval. Disconnected/missing measurements are not replaced with zero; trends do not prove causality.")).small().weak());
        }
        ui.label(RichText::new(t("PSI is stalled-task time, not CPU usage, RAM usage, disk throughput or a diagnosis on its own. System-level CPU FULL is deliberately omitted; totals are cumulative since kernel start and may have different scopes in containers.")).small().weak());
    }

    fn power_telemetry_ui(&self, ui: &mut egui::Ui) {
        let Some(snapshot) = &self.snapshot else {
            ui.label(RichText::new(t("Power sensors: waiting for Linux system sample…")).weak());
            return;
        };
        let power = &snapshot.power;
        if power.is_empty() {
            ui.label(
                RichText::new(t("No power_supply battery or adapter sensors available."))
                    .small()
                    .weak(),
            );
            return;
        }
        if let Some(online) = power.external_power_online {
            ui.label(if online {
                t("External power: connected")
            } else {
                t("External power: disconnected")
            });
        }
        for battery in &power.batteries {
            ui.label(RichText::new(tf("Battery · {}", &[&(battery.name)])).strong());
            let unknown = || t("Unavailable").to_owned();
            let rows = [
                (
                    t("Status"),
                    battery
                        .status
                        .as_deref()
                        .map_or_else(unknown, battery_status),
                ),
                (
                    t("Charge"),
                    battery
                        .capacity_percent
                        .map(|value| tf("{}%", &[&(value)]))
                        .unwrap_or_else(unknown),
                ),
                (
                    t("Stored energy"),
                    match (battery.energy_now_wh, battery.energy_full_wh) {
                        (Some(now), Some(full)) => tf(
                            "{} / {} Wh",
                            &[&format!("{:.1}", now), &format!("{:.1}", full)],
                        ),
                        (Some(now), None) => tf(
                            "{} Wh (full capacity unavailable)",
                            &[&format!("{:.1}", now)],
                        ),
                        _ => unknown(),
                    },
                ),
                (
                    t("Power rate"),
                    battery
                        .power_watts
                        .map(|value| format!("{value:.1} W"))
                        .unwrap_or_else(unknown),
                ),
            ];
            egui::Grid::new(("battery-power", &battery.name))
                .num_columns(2)
                .spacing([20.0, 6.0])
                .show(ui, |ui| {
                    for (name, value) in rows {
                        ui.label(RichText::new(name).weak());
                        ui.label(value);
                        ui.end_row();
                    }
                });
            ui.add_space(8.0);
        }
        ui.label(RichText::new(t("Linux energy fields use Wh, current capacity uses %. Charge-based sensors use different units and are never mislabeled as Wh. Missing hardware readings are not zero; no synthetic battery runtime is calculated.")).small().weak());
    }

    fn gpu_telemetry_ui(&self, ui: &mut egui::Ui) {
        let Some(snapshot) = &self.snapshot else {
            ui.label(RichText::new(t("GPU sensors: waiting for Linux system sample…")).weak());
            return;
        };
        if snapshot.gpus.is_empty() {
            ui.label(
                RichText::new(t(
                    "No DRM GPU device found in /sys/class/drm (or sysfs is unavailable).",
                ))
                .small()
                .weak(),
            );
            return;
        }
        for gpu in &snapshot.gpus {
            ui.label(
                RichText::new(format!(
                    "{} · {} · {}",
                    gpu.card,
                    gpu.vendor,
                    gpu.driver.as_deref().unwrap_or(t("driver unavailable"))
                ))
                .strong(),
            );
            let unknown = || t("Unavailable (driver capability)").to_string();
            let fields = [
                (
                    t("GPU busy"),
                    gpu.utilization_percent
                        .map(|value| tf("{}%", &[&(value)]))
                        .unwrap_or_else(unknown),
                ),
                (
                    t("VRAM used / total"),
                    match (gpu.vram_used_bytes, gpu.vram_total_bytes) {
                        (Some(used), Some(total)) => {
                            format!("{} / {}", format::bytes(used), format::bytes(total))
                        }
                        _ => unknown(),
                    },
                ),
                (
                    t("Temperature"),
                    gpu.temperature_celsius
                        .map(|value| format!("{value:.1} °C"))
                        .unwrap_or_else(unknown),
                ),
                (
                    t("Power"),
                    gpu.power_watts
                        .map(|value| format!("{value:.1} W"))
                        .unwrap_or_else(unknown),
                ),
                (
                    t("Core clock"),
                    gpu.core_clock_mhz
                        .map(|value| format!("{value:.0} MHz"))
                        .unwrap_or_else(unknown),
                ),
            ];
            egui::Grid::new(("gpu-telemetry", &gpu.card))
                .num_columns(2)
                .spacing([20.0, 6.0])
                .show(ui, |ui| {
                    for (name, value) in fields {
                        ui.label(RichText::new(name).weak());
                        ui.label(value);
                        ui.end_row();
                    }
                });
            ui.add_space(8.0);
        }
        ui.label(RichText::new(t("AMDGPU reports the load of the whole card and its VRAM. Intel and nouveau load is the busiest engine across your own programs. The proprietary NVIDIA driver is not supported. Missing fields are not zero. Some AMD APU power sensors include CPU power.")).small().weak());
    }

    fn cgroup_inspection_controls(&mut self, ui: &mut egui::Ui) {
        let selected = self.selected_process().map(|p| (p.pid, p.start_ticks));
        let loading = self
            .history
            .cgroup_inspection
            .as_ref()
            .is_some_and(|inspection| matches!(inspection.state, CgroupState::Loading(_)));
        if ui.add_enabled(selected.is_some() && !loading, egui::Button::new(t("Inspect cgroup v2")))
            .on_hover_text(t("Read selected PID's cgroup v2 resource counters once, asynchronously; no process/container control"))
            .clicked()
            && let Some(target) = selected
        {
            let previous = self.history.cgroup_inspection.as_ref().and_then(|inspection| {
                if inspection.target != target {
                    return None;
                }
                match &inspection.state {
                    CgroupState::Ready(Ok(report)) => Some(report.clone()),
                    CgroupState::Ready(Err(_)) => inspection.previous.clone(),
                    _ => None,
                }
            });
            let (tx, rx) = mpsc::channel();
            let ctx = ui.ctx().clone();
            thread::spawn(move || {
                let result = crate::monitor::cgroup::inspect(target.0, target.1);
                let _ = tx.send(result);
                ctx.request_repaint();
            });
            self.history.cgroup_inspection = Some(CgroupInspection {
                target,
                previous,
                state: CgroupState::Loading(rx),
            });
        }
        let Some(inspection) = &self.history.cgroup_inspection else {
            return;
        };
        if selected != Some(inspection.target) {
            ui.label(
                RichText::new(tf(
                    "Last inspection was for PID {} (different from selection)",
                    &[&(inspection.target.0)],
                ))
                .small()
                .weak(),
            );
        }
        match &inspection.state {
            CgroupState::Loading(_) => {
                ui.spinner();
                ui.label(t("Reading cgroup v2 counters…"));
            }
            CgroupState::Ready(Err(error)) => {
                ui.label(
                    RichText::new(tf("Cgroup unavailable: {}", &[&(error)]))
                        .small()
                        .weak(),
                );
            }
            CgroupState::Ready(Ok(report)) => {
                ui.label(
                    RichText::new(tf("Cgroup: {}", &[&(report.path)]))
                        .small()
                        .strong(),
                );
                if !report.associations.is_empty() {
                    ui.label(
                        RichText::new(t(
                            "Possible service / container associations · from path names only",
                        ))
                        .small()
                        .strong(),
                    );
                    for hint in &report.associations {
                        ui.label(format!("{}: {}", hint.category, hint.detail));
                    }
                    ui.label(RichText::new(t("These are unverified cgroup naming conventions, NOT confirmed systemd/Flatpak/Docker/Podman identities. No runtime API, service control or container access is used.")).small().weak());
                }
                let available_bytes = |value: Option<u64>| {
                    value
                        .map(format::bytes)
                        .unwrap_or_else(|| t("Unavailable").into())
                };
                let available_usec = |value: Option<u64>| {
                    value
                        .map(|us| format!("{:.2} s", us as f64 / 1_000_000.0))
                        .unwrap_or_else(|| t("Unavailable").into())
                };
                let limit = match report.memory_limit {
                    crate::monitor::cgroup::MemoryLimit::Bytes(bytes) => format::bytes(bytes),
                    crate::monitor::cgroup::MemoryLimit::Unlimited => t("No cgroup limit").into(),
                    crate::monitor::cgroup::MemoryLimit::Unavailable => t("Unavailable").into(),
                };
                let rows = [
                    (
                        t("CPU usage (cumulative)"),
                        available_usec(report.cpu_usage_usec),
                    ),
                    (
                        t("CPU throttle time"),
                        available_usec(report.cpu_throttled_usec),
                    ),
                    (
                        t("CPU throttle events"),
                        report
                            .cpu_throttled_events
                            .map(|v| v.to_string())
                            .unwrap_or_else(|| t("Unavailable").into()),
                    ),
                    (t("Memory current"), available_bytes(report.memory_bytes)),
                    (t("Memory max"), limit),
                    (
                        t("I/O read (cumulative)"),
                        available_bytes(report.io_read_bytes),
                    ),
                    (
                        t("I/O written (cumulative)"),
                        available_bytes(report.io_write_bytes),
                    ),
                ];
                egui::Grid::new("cgroup-inspection-fields")
                    .num_columns(2)
                    .spacing([20.0, 6.0])
                    .show(ui, |ui| {
                        for (name, value) in rows {
                            ui.label(RichText::new(name).weak());
                            ui.label(value);
                            ui.end_row();
                        }
                    });
                if let Some(earlier) = &inspection.previous {
                    ui.add_space(8.0);
                    if let Some(rates) = crate::monitor::cgroup::compare_rates(earlier, report) {
                        let cpu = rates.cpu_core_percent.map_or_else(
                            || t("Unavailable").to_owned(),
                            |percent| tf("{}% of one logical core", &[&format!("{:.1}", percent)]),
                        );
                        let bytes_per_second = |value: Option<f64>| {
                            value.map_or_else(
                                || t("Unavailable").to_owned(),
                                |value| format!("{:.1} KiB/s", value / 1024.0),
                            )
                        };
                        ui.label(
                            RichText::new(tf(
                                "Between two explicit inspections ({}s):",
                                &[&format!("{:.2}", rates.elapsed_seconds)],
                            ))
                            .strong(),
                        );
                        ui.label(tf(
                            "CPU use: {} · I/O read: {} · I/O write: {}",
                            &[
                                &(cpu),
                                &(bytes_per_second(rates.io_read_bytes_per_second)),
                                &(bytes_per_second(rates.io_write_bytes_per_second)),
                            ],
                        ));
                    } else {
                        ui.label(RichText::new(t("Rates unavailable: group identity changed, a counter reset or less than 0.25 s elapsed.")).small().weak());
                    }
                } else {
                    ui.label(RichText::new(t("Re-inspect the same selected process to compare CPU/I/O rates without continuous background polling.")).small().weak());
                }
                ui.add_space(8.0);
                ui.collapsing(t("Parent and immediate child cgroups · one-time snapshot"), |ui| {
                    let show_neighbor = |ui: &mut egui::Ui,
                                         relation: &str,
                                         neighbor: &crate::monitor::cgroup::CgroupNeighbor| {
                        ui.label(RichText::new(tf("{}: {}", &[&(relation), &(neighbor.path)])).strong());
                        ui.label(tf("CPU cumulative: {} · Memory current: {}", &[&(available_usec(neighbor.cpu_usage_usec)), &(available_bytes(neighbor.memory_bytes))]));
                    };
                    if let Some(parent) = &report.neighborhood.parent {
                        show_neighbor(ui, t("Parent"), parent);
                    } else {
                        ui.label(RichText::new(t("No accessible parent within this mounted hierarchy.")).small().weak());
                    }
                    match &report.neighborhood.children {
                        Some(children) if children.is_empty() => {
                            ui.label(t("No immediate child cgroups observed."));
                        }
                        Some(children) => {
                            for child in children {
                                show_neighbor(ui, t("Child"), child);
                            }
                        }
                        None => {
                            ui.label(t("Child enumeration unavailable (permissions or hierarchy)."));
                        }
                    }
                    if report.neighborhood.truncated {
                        ui.label(RichText::new(t("Child list incomplete: inspected at most 128 entries and displayed at most 16 cgroups.")).small().weak());
                    }
                    ui.label(RichText::new(t("Each value is a separate, potentially nested cumulative cgroup counter. Parent and child values overlap and must never be summed. No process/container ownership is inferred from paths.")).small().weak());
                });
                if !report.pressure.is_empty() {
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(t("Cgroup-local stalled-task pressure · actual PSI"))
                            .strong(),
                    );
                    for (name, metric) in [
                        ("CPU SOME", report.pressure.cpu_some.as_ref()),
                        ("CPU FULL", report.pressure.cpu_full.as_ref()),
                        (t("Memory SOME"), report.pressure.memory_some.as_ref()),
                        (t("Memory FULL"), report.pressure.memory_full.as_ref()),
                        ("I/O SOME", report.pressure.io_some.as_ref()),
                        ("I/O FULL", report.pressure.io_full.as_ref()),
                    ] {
                        if let Some(metric) = metric {
                            ui.label(tf(
                                "{} · 10s {}% / 60s {}% / 300s {}% · total {}s",
                                &[
                                    &(name),
                                    &format!("{:.2}", metric.avg10_percent),
                                    &format!("{:.2}", metric.avg60_percent),
                                    &format!("{:.2}", metric.avg300_percent),
                                    &format!("{:.2}", metric.total_stall_usec as f64 / 1_000_000.0),
                                ],
                            ));
                        }
                    }
                    ui.label(RichText::new(t("Cgroup PSI reflects task stalls in this hierarchy, NOT host-wide PSI or CPU utilization. CPU FULL is meaningful for a cgroup even though Taskotto omits system-level CPU FULL. Unsupported controllers are not reported as 0.")).small().weak());
                } else {
                    ui.label(RichText::new(t("Cgroup-local PSI unavailable (kernel, permissions or controller support).")).small().weak());
                }
                ui.label(RichText::new(t("These are cumulative counters for this Linux cgroup, potentially including other processes and nested cgroups. They are not per-PID or container-API values; collection is a non-atomic snapshot.")).small().weak());
            }
        }
    }

    fn pss_inspection_controls(&mut self, ui: &mut egui::Ui) {
        let selected = self.selected_process().map(|p| (p.pid, p.start_ticks));
        let loading = self
            .history
            .pss_inspection
            .as_ref()
            .is_some_and(|inspection| matches!(inspection.state, PssState::Loading(_)));
        if ui
            .add_enabled(selected.is_some() && !loading, egui::Button::new(t("Measure PSS now")))
            .on_hover_text(t("Read selected process and observed descendants from /proc/*/smaps_rollup on a background worker. No persistent sampling."))
            .clicked()
            && let (Some(target), Some(snapshot)) = (selected, self.snapshot.clone())
        {
            let (tx, rx) = mpsc::channel();
            let ctx = ui.ctx().clone();
            thread::spawn(move || {
                let result = crate::monitor::pss::inspect_tree(&snapshot, target);
                let _ = tx.send(result);
                ctx.request_repaint();
            });
            self.history.pss_inspection = Some(PssInspection {
                target,
                state: PssState::Loading(rx),
            });
        }
        let Some(inspection) = &self.history.pss_inspection else {
            return;
        };
        if selected != Some(inspection.target) {
            ui.label(
                RichText::new(tf(
                    "Last PSS inspection: PID {} (different from current selection)",
                    &[&(inspection.target.0)],
                ))
                .small()
                .weak(),
            );
        }
        match &inspection.state {
            PssState::Loading(_) => {
                ui.spinner();
                ui.label(t("Reading proportional memory asynchronously…"));
            }
            PssState::Ready(Ok(report)) => {
                if report.complete() {
                    ui.label(tf(
                        "Observed tree PSS: {} across {} processes",
                        &[
                            &(format::bytes(report.proportional_bytes)),
                            &(report.observed),
                        ],
                    ));
                } else {
                    ui.label(tf("Incomplete PSS: {} from {} of {} observed processes; missing values unavailable (not zero)", &[&(format::bytes(report.proportional_bytes)), &(report.readable), &(report.observed)]));
                }
                ui.label(RichText::new(t("PSS is each process's proportional share of its resident pages, not unique RAM owned by this tree. Memory maps may change during collection; permission restrictions and exiting PIDs can make results incomplete.")).small().weak());
            }
            PssState::Ready(Err(error)) => {
                ui.label(
                    RichText::new(tf("PSS unavailable: {}", &[&(error)]))
                        .small()
                        .weak(),
                );
            }
        }
    }

    fn process_follow_controls(&mut self, ui: &mut egui::Ui) {
        let selected = self.selected_process().cloned();
        let following_selected = self.history.process_follow.as_ref().is_some_and(|follow| {
            follow.active
                && selected.as_ref().is_some_and(|process| {
                    (process.pid, process.start_ticks) == (follow.pid, follow.start_ticks)
                })
        });
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    selected.is_some(),
                    egui::Button::new(if following_selected {
                        t("Stop following")
                    } else {
                        t("Follow selected process")
                    }),
                )
                .on_hover_text(t(
                    "Remember up to 120 live CPU and RSS samples for this exact Linux process",
                ))
                .clicked()
            {
                self.history.process_follow = if following_selected {
                    None
                } else {
                    selected.as_ref().map(ProcessFollow::new)
                };
            }
            if self.history.process_follow.is_some()
                && ui.small_button(t("Clear history")).clicked()
            {
                self.history.process_follow = None;
            }
        });
        let Some(follow) = &mut self.history.process_follow else {
            return;
        };
        let state = if !follow.active {
            t("Ended: 3 missed samples (no automatic PID reattach)")
        } else if follow.missed > 0 {
            t("Temporarily unavailable: waiting for a matching sample")
        } else {
            t("Following live process")
        };
        ui.label(
            RichText::new(tf(
                "{} · PID {} · {}",
                &[&(follow.name), &(follow.pid), &(state)],
            ))
            .small(),
        );
        ui.horizontal_wrapped(|ui| {
            ui.label(t("Show last"));
            for (duration, label) in [
                (Some(30), t("30 seconds")),
                (Some(120), t("2 minutes")),
                (None, t("All samples")),
            ] {
                ui.selectable_value(&mut follow.view_seconds, duration, label);
            }
        });
        ui.label(RichText::new(t("Time windows are relative to the latest matching process sample; an ended process keeps its last measured history.")).small().weak());
        if follow.cpu.is_empty() {
            ui.label(
                RichText::new(t("Waiting for the next sample…"))
                    .small()
                    .weak(),
            );
            return;
        }
        let accent = accent_color(&self.settings);
        let cpu_values =
            within_window(&follow.cpu, &follow.sampled_at_unix_ms, follow.view_seconds);
        let mem_values = within_window(
            &follow.rss_mib,
            &follow.sampled_at_unix_ms,
            follow.view_seconds,
        );
        let positions = window_positions(&follow.sampled_at_unix_ms, follow.view_seconds);
        if cpu_values.is_empty() || mem_values.is_empty() {
            ui.label(
                RichText::new(t("Timestamps unavailable for this history window."))
                    .small()
                    .weak(),
            );
            return;
        }
        let cpu_peak = graph_max(&cpu_values, &VecDeque::new());
        let mem_peak = graph_max(&mem_values, &VecDeque::new());
        let cpu_max = cpu_peak.max(100.0);
        let mem_max = mem_peak.max(1.0);
        let draw_cpu = |ui: &mut egui::Ui| {
            ui.label(tf(
                "CPU · latest {}% · peak {}%",
                &[
                    &format!("{:.1}", follow.cpu.back().unwrap_or(&0.0)),
                    &format!("{:.1}", cpu_peak),
                ],
            ));
            chart_with_positions(ui, &cpu_values, cpu_max, accent, positions.as_deref());
        };
        let draw_mem = |ui: &mut egui::Ui| {
            ui.label(tf(
                "RSS · latest {} MiB · peak {} MiB",
                &[
                    &format!("{:.1}", follow.rss_mib.back().unwrap_or(&0.0)),
                    &format!("{:.1}", mem_peak),
                ],
            ));
            chart_with_positions(
                ui,
                &mem_values,
                mem_max,
                Color32::from_rgb(82, 173, 155),
                positions.as_deref(),
            );
        };
        if ui.available_width() < 640.0 {
            draw_cpu(ui);
            ui.add_space(7.0);
            draw_mem(ui);
        } else {
            ui.columns(2, |columns| {
                draw_cpu(&mut columns[0]);
                draw_mem(&mut columns[1]);
            });
        }
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(t("Export followed process"));
            ui.add(
                egui::TextEdit::singleline(&mut follow.export_path)
                    .desired_width(330.0)
                    .hint_text("/absolute/path/to/process.csv"),
            );
            if ui.button(t("Save CSV / JSON")).clicked() {
                let path = PathBuf::from(follow.export_path.trim());
                match history_export::write_process_new(
                    follow,
                    &path,
                    self.settings.effective_refresh_ms(),
                ) {
                    Ok(count) => {
                        self.notification = Some(tf(
                            "Exported {} followed-process samples: {}",
                            &[&(count), &(path.display())],
                        ))
                    }
                    Err(error) => {
                        self.notification =
                            Some(tf("Process-follow export failed: {}", &[&(error)]))
                    }
                }
            }
        });
        ui.label(RichText::new(t("Explicit export includes the selected PID and start ticks, CPU and RSS but no command/name. A new owner-readable file is created; existing files are never overwritten.")).small().weak());
    }

    fn confirmation_dialog(&mut self, ctx: &egui::Context) {
        let Some(pending) = &self.pending else { return };
        let mut cancel = false;
        let mut confirm = false;
        egui::Window::new(t("Confirm process action"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.set_min_width(350.0);
                ui.label(tf(
                    "{} — PID {}",
                    &[&(pending.target.name), &(pending.target.pid)],
                ));
                ui.label(tf("Action: {}", &[&(pending.action.label())]));
                ui.add_space(8.0);
                if pending.action == SignalAction::ForceKill {
                    ui.colored_label(
                        Color32::from_rgb(220, 96, 86),
                        t("SIGKILL prevents the process from cleaning up or saving data."),
                    );
                } else if pending.action == SignalAction::Terminate {
                    ui.label(t(
                        "SIGTERM gives the application a chance to exit gracefully.",
                    ));
                }
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    if ui.button(t("Cancel")).clicked() {
                        cancel = true;
                    }
                    if ui.button(t("Confirm action")).clicked() {
                        confirm = true;
                    }
                });
            });
        if confirm {
            if let Some(pending) = self.pending.take() {
                match send_signal(&pending.target, pending.action) {
                    Ok(()) => {
                        self.notification = Some(tf(
                            "{} sent to PID {}",
                            &[&(pending.action.label()), &(pending.target.pid)],
                        ))
                    }
                    Err(err) => {
                        self.notification = Some(tf(
                            "Action failed for PID {}: {}",
                            &[&(pending.target.pid), &(err)],
                        ))
                    }
                }
                let _ = self.worker.commands.send(Command::Refresh);
            }
        } else if cancel || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.pending = None;
        }
    }

    fn new_task_dialog(&mut self, ctx: &egui::Context) {
        if !self.new_task.open {
            return;
        }
        let mut open = true;
        let mut run = false;
        egui::Window::new(t("Create New Task"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(
                egui::Frame::window(&ctx.style())
                    .fill(if self.settings.theme == Theme::Windows98 {
                        Color32::from_rgb(192, 192, 192)
                    } else if self.settings.theme == Theme::XpLuna {
                        Color32::from_rgb(236, 233, 216)
                    } else {
                        Color32::WHITE
                    })
                    .stroke(Stroke::new(
                        2.0_f32,
                        if self.settings.theme == Theme::Windows98 {
                            Color32::from_rgb(128, 128, 128)
                        } else if self.settings.theme == Theme::XpLuna {
                            Color32::from_rgb(51, 94, 169)
                        } else {
                            Color32::from_rgb(168, 168, 168)
                        },
                    )),
            )
            .open(&mut open)
            .show(ctx, |ui| {
                ui.set_min_width(340.0);
                ui.label(t("Type the name of a program or command to open."));
                ui.add_space(7.0);
                ui.horizontal(|ui| {
                    ui.label(t("Open:"));
                    let response = ui.add(
                        egui::TextEdit::singleline(&mut self.new_task.command).desired_width(280.0),
                    );
                    if response.lost_focus()
                        && ui.input(|input| input.key_pressed(egui::Key::Enter))
                    {
                        run = true;
                    }
                });
                if let Some(message) = &self.new_task.error {
                    ui.colored_label(Color32::from_rgb(156, 65, 24), message);
                }
                ui.label(
                    RichText::new(t(
                        "Runs as your current Linux user; no administrator elevation.",
                    ))
                    .small()
                    .weak(),
                );
                ui.horizontal(|ui| {
                    if ui.button(t("Run")).clicked() {
                        run = true;
                    }
                    if ui.button(t("Cancel")).clicked() {
                        self.new_task.open = false;
                    }
                });
            });
        if run {
            let command = self.new_task.command.trim();
            match launch_user_task(command) {
                Ok(()) => {
                    self.new_task.error = None;
                    self.new_task.open = false;
                }
                Err(err) => self.new_task.error = Some(tf("Could not start task: {}", &[&(err)])),
            }
        } else {
            self.new_task.open &= open;
        }
    }

    fn draw_contents(&mut self, ctx: &egui::Context) {
        rices::sync_frame(self, ctx);
        rices::sync_fonts(self, ctx);
        rices::caption(self, ctx);
        self.topbar(ctx);
        self.nav(ctx);
        if rices::supports(self.settings.theme) {
            rices::statusbar(self, ctx);
        }
        let phantom = rices::phantom_active(self);
        if phantom
            && matches!(self.page, Page::Processes | Page::Performance)
            && self.settings.custom_layout.is_none()
        {
            rices::phantom_statusbar(self, ctx);
        }
        let win10 = rices::win10_modern(self);
        let central = if phantom {
            // Bright canvas in both colour schemes.
            egui::Frame::NONE
                .fill(Color32::WHITE)
                .inner_margin(egui::Margin::symmetric(20, 8))
        } else if win10 {
            let paint = crate::theme::ComponentPaint::from_settings(&self.settings);
            egui::Frame::NONE.fill(paint.table(paint.ten().table))
        } else {
            egui::Frame::central_panel(&ctx.style())
        };
        egui::CentralPanel::default()
            .frame(central)
            .show(ctx, |ui| {
                ui.add_space(if win10 || phantom {
                    0.0
                } else if rices::supports(self.settings.theme) {
                    3.0
                } else {
                    14.0
                });
                if self.settings.theme == Theme::Windows98
                    && self.settings.layout_mode.resolve(self.settings.theme) == LayoutMode::TopTabs
                    && self.page != Page::Applications
                {
                    rices::classic98_navigation(self, ui);
                }
                if let Some(message) = self.notification.clone() {
                    ui.horizontal_wrapped(|ui| {
                        let warning_color = if phantom {
                            Color32::from_rgb(10, 10, 12)
                        } else if rices::supports(self.settings.theme) {
                            Color32::from_rgb(155, 69, 16)
                        } else {
                            Color32::from_rgb(226, 147, 74)
                        };
                        ui.colored_label(warning_color, message);
                        if ui.small_button(t("Dismiss ×")).clicked() {
                            self.notification = None;
                        }
                    });
                    ui.separator();
                }
                match self.page {
                    Page::Applications => rices::applications(self, ui),
                    Page::Processes => self.processes_page(ui),
                    Page::Performance => self.performance_page(ui),
                    Page::AppHistory => rices::app_history(self, ui),
                    Page::Startup => rices::startup(self, ui),
                    Page::Networking => rices::networking(self, ui),
                    Page::Users => rices::users(self, ui),
                    Page::Details if self.settings.theme == Theme::Windows7 => {
                        self.processes_page(ui)
                    }
                    Page::Details if rices::phantom_active(self) => {
                        rices::phantom_details(self, ui);
                    }
                    Page::Details => self.details_page(ui),
                    Page::Services => rices::services(self, ui),
                    Page::MacEnergy => rices::mac_energy(self, ui),
                    Page::MacDisk => rices::mac_disk(self, ui),
                    Page::Preferences if rices::phantom_active(self) => {
                        rices::phantom_preferences(self, ui);
                    }
                    Page::Preferences => self.preferences_page(ui),
                }
            });
        if self.settings.theme == Theme::Windows7 && self.page == Page::Details {
            rices::seven_properties_dialog(self, ctx);
        }
        if self.settings.theme == Theme::Macos && self.mac_info_open {
            rices::mac_info_dialog(self, ctx);
        }
        self.confirmation_dialog(ctx);
        self.new_task_dialog(ctx);
        rices::frame_edges(self, ctx);
    }
}

impl eframe::App for TaskottoApp {
    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        if rices::own_frame(self.settings.theme) && rices::rounded(self.settings.theme) {
            // Rounded corners let the desktop shine through.
            return [0.0; 4];
        }
        visuals.panel_fill.to_normalized_gamma_f32()
    }

    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        if std::mem::take(&mut self.frame.release_primary) {
            // The compositor swallowed the release of a window move/resize.
            raw_input.events.push(egui::Event::PointerButton {
                pos: egui::Pos2::new(-10_000.0, -10_000.0),
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::default(),
            });
        }
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Some platforms report None; keep normal sampling if the window
        // manager cannot provide reliable minimized state.
        if let Some(minimized) = ctx.input(|input| input.viewport().minimized)
            && self.worker.minimized != minimized
        {
            self.worker.minimized = minimized;
            let _ = self.worker.commands.send(Command::SetMinimized(minimized));
        }
        if self
            .scheme_watcher
            .as_ref()
            .and_then(|watcher| watcher.take_change())
            .is_some()
        {
            apply_theme(ctx, &self.settings);
        }
        self.follow_live_rice(ctx);
        self.accept_snapshots();
        self.maybe_reload_ricepack(ctx);
        ctx.input(|input| {
            if input.key_pressed(egui::Key::F5) {
                let _ = self.worker.commands.send(Command::Refresh);
            }
            if input.modifiers.command && input.key_pressed(egui::Key::F) {
                if self.settings.theme != Theme::Macos {
                    self.page = Page::Processes;
                }
                self.focus_search = true;
            }
            if input.modifiers.command
                && input.modifiers.shift
                && input.key_pressed(egui::Key::Space)
            {
                self.set_sort_frozen(self.frozen_sort_order.is_none());
            }
            if input.key_pressed(egui::Key::Escape) && self.pending.is_none() {
                if self.settings.theme == Theme::Macos && self.mac_info_open {
                    self.mac_info_open = false;
                } else if self.settings.theme == Theme::Windows7 && self.page == Page::Details {
                    self.page = Page::Processes;
                } else {
                    self.query.clear();
                }
            }
        });
        self.draw_contents(ctx);
        // The sampler wakes the GUI. Only live RicePack sessions use a 2s check.
    }
}

fn append_tree(
    pid: i32,
    depth: usize,
    processes: &mut HashMap<i32, usize>,
    children: &HashMap<i32, Vec<i32>>,
    snapshot: &Arc<Snapshot>,
    result: &mut Vec<ProcessRow>,
) {
    // Removing each index also guards against malformed cyclic parent trees.
    if let Some(index) = processes.remove(&pid) {
        result.push(ProcessRow {
            process: ProcessHandle {
                snapshot: Arc::clone(snapshot),
                index,
            },
            depth,
        });
        if let Some(child_ids) = children.get(&pid) {
            for child in child_ids {
                append_tree(*child, depth + 1, processes, children, snapshot, result);
            }
        }
    }
}

fn is_kernel_thread(process: &Process) -> bool {
    process.pid == 2 || process.parent_pid == 2
}

fn can_signal_process(process: &Process) -> bool {
    process.pid > 1 && process.pid != std::process::id() as i32
}

fn process_io_rate(process: &Process) -> u64 {
    process
        .read_per_second
        .saturating_add(process.written_per_second)
}

fn compare_process_order(
    a: &Process,
    b: &Process,
    sort_by: SortBy,
    descending: bool,
    frozen: Option<&HashMap<(i32, u64), usize>>,
) -> std::cmp::Ordering {
    if let Some(order) = frozen {
        // Unknown/new processes go to the end in deterministic PID order;
        // reused PIDs never inherit a stale process identity's position.
        let a_rank = order.get(&(a.pid, a.start_ticks));
        let b_rank = order.get(&(b.pid, b.start_ticks));
        return match (a_rank, b_rank) {
            (Some(a), Some(b)) => a.cmp(b),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => a.pid.cmp(&b.pid),
        };
    }
    let order = match sort_by {
        SortBy::Cpu => a.cpu_percent.total_cmp(&b.cpu_percent),
        SortBy::Memory => a.resident_bytes.cmp(&b.resident_bytes),
        SortBy::Io => process_io_rate(a).cmp(&process_io_rate(b)),
        SortBy::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
        SortBy::Pid => a.pid.cmp(&b.pid),
    };
    (if descending { order.reverse() } else { order }).then(a.pid.cmp(&b.pid))
}

/// Card, load, video memory and temperature in one line, with only the values
/// the driver really reports.
fn gpu_summary(snapshot: &Snapshot) -> String {
    let Some(gpu) = snapshot.main_gpu() else {
        return t("No graphics card found").to_owned();
    };
    let mut parts = vec![gpu_name(gpu)];
    match gpu.utilization_percent {
        Some(load) => parts.push(format!("{load}%")),
        None => parts.push(t("Load not reported by the driver").to_owned()),
    }
    if let (Some(used), Some(total)) = (gpu.vram_used_bytes, gpu.vram_total_bytes) {
        parts.push(format!(
            "VRAM {} / {}",
            format::bytes(used),
            format::bytes(total)
        ));
    }
    if let Some(celsius) = gpu.temperature_celsius {
        parts.push(format!("{celsius:.0} °C"));
    }
    parts.join(" · ")
}

fn gpu_name(gpu: &crate::monitor::Gpu) -> String {
    match &gpu.driver {
        Some(driver) => format!("{} ({driver})", gpu.vendor),
        None => gpu.vendor.clone(),
    }
}

fn format_process_io(accessible: bool, value: u64, per_second: bool) -> String {
    if !accessible {
        t("Unavailable (permissions)").to_string()
    } else if per_second {
        format::rate(value)
    } else {
        format::bytes(value)
    }
}

/// Sysfs battery states, translated for display only.
fn battery_status(status: &str) -> String {
    match status {
        "Charging" => t("Charging"),
        "Discharging" => t("Discharging"),
        "Full" => t("Full"),
        "Not charging" => t("Not charging"),
        _ => t("Unknown"),
    }
    .to_owned()
}

fn state_name(state: char) -> &'static str {
    match state {
        'R' => t("Running"),
        'S' => t("Sleeping"),
        'D' => t("Disk sleep"),
        'T' | 't' => t("Stopped"),
        'Z' => t("Zombie"),
        'I' => t("Idle"),
        'X' | 'x' => t("Dead"),
        _ => t("Other"),
    }
}

fn load_users() -> HashMap<u32, String> {
    let mut users = HashMap::new();
    if let Ok(passwd) = std::fs::read_to_string("/etc/passwd") {
        for line in passwd.lines() {
            let columns = line.split(':').collect::<Vec<_>>();
            if columns.len() >= 3
                && let Ok(uid) = columns[2].parse()
            {
                users.insert(uid, columns[0].to_owned());
            }
        }
    }
    users
}

fn chart(ui: &mut egui::Ui, values: &VecDeque<f32>, max_value: f32, color: Color32) {
    chart_lines(ui, &[(values, color)], max_value);
}

fn chart_lines(ui: &mut egui::Ui, series: &[(&VecDeque<f32>, Color32)], max_value: f32) {
    chart_lines_positioned(ui, series, max_value, None);
}

fn chart_with_positions(
    ui: &mut egui::Ui,
    values: &VecDeque<f32>,
    max_value: f32,
    color: Color32,
    positions: Option<&[f32]>,
) {
    chart_lines_positioned(ui, &[(values, color)], max_value, positions);
}

fn chart_lines_positioned(
    ui: &mut egui::Ui,
    series: &[(&VecDeque<f32>, Color32)],
    max_value: f32,
    positions: Option<&[f32]>,
) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 120.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, 6.0, ui.visuals().faint_bg_color);
    for line in [0.25, 0.5, 0.75] {
        let y = rect.bottom() - rect.height() * line;
        ui.painter().line_segment(
            [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
            Stroke::new(0.5_f32, ui.visuals().widgets.noninteractive.bg_stroke.color),
        );
    }
    for &(values, color) in series {
        if values.len() >= 2 {
            let points = match positions {
                Some(xs) if xs.len() == values.len() => {
                    chart_points_at(values, rect, max_value, xs)
                }
                Some(_) => continue, // Missing timing metadata must not fake uniform spacing.
                None => chart_points(values, rect, max_value),
            };
            ui.painter()
                .add(egui::Shape::line(points, Stroke::new(2.0_f32, color)));
        }
    }
}

fn chart_points_at(
    values: &VecDeque<f32>,
    rect: egui::Rect,
    max_value: f32,
    positions: &[f32],
) -> Vec<egui::Pos2> {
    values
        .iter()
        .zip(positions)
        .map(|(&value, &position)| {
            egui::pos2(
                rect.left() + rect.width() * position.clamp(0.0, 1.0),
                rect.bottom() - rect.height() * (value / max_value).clamp(0.0, 1.0),
            )
        })
        .collect()
}

fn chart_points(values: &VecDeque<f32>, rect: egui::Rect, max_value: f32) -> Vec<egui::Pos2> {
    let denominator = (values.len().saturating_sub(1)).max(1) as f32;
    values
        .iter()
        .enumerate()
        .map(|(index, value)| {
            egui::pos2(
                rect.left() + rect.width() * index as f32 / denominator,
                rect.bottom() - rect.height() * (*value / max_value).clamp(0.0, 1.0),
            )
        })
        .collect()
}

fn graph_max(first: &VecDeque<f32>, second: &VecDeque<f32>) -> f32 {
    first
        .iter()
        .chain(second.iter())
        .copied()
        .filter(|value| value.is_finite())
        .fold(1.0, f32::max)
}

fn within_window(
    values: &VecDeque<f32>,
    times: &VecDeque<Option<u64>>,
    seconds: Option<u64>,
) -> VecDeque<f32> {
    let Some(seconds) = seconds else {
        return values.clone();
    };
    if values.len() != times.len() {
        return VecDeque::new();
    }
    let Some(end) = times.back().copied().flatten() else {
        return VecDeque::new();
    };
    let start = end.saturating_sub(seconds.saturating_mul(1000));
    values
        .iter()
        .zip(times)
        .filter_map(|(value, timestamp)| {
            timestamp
                .filter(|stamp| *stamp >= start && *stamp <= end)
                .map(|_| *value)
        })
        .collect()
}

fn window_positions(times: &VecDeque<Option<u64>>, seconds: Option<u64>) -> Option<Vec<f32>> {
    let duration = seconds?.saturating_mul(1000);
    let end = times.back().copied().flatten()?;
    let start = end.saturating_sub(duration);
    Some(
        times
            .iter()
            .filter_map(|timestamp| {
                timestamp
                    .filter(|stamp| *stamp >= start && *stamp <= end)
                    .map(|stamp| (stamp - start) as f32 / (end - start).max(1) as f32)
            })
            .collect(),
    )
}

fn preference_section(ui: &mut egui::Ui, title: &str, xp: bool) {
    if xp {
        ui.label(RichText::new(title).size(13.0).strong());
        ui.separator();
    } else {
        // The heading family, so a look with a display face can set it.
        let family = egui::TextStyle::Heading.resolve(ui.style()).family;
        ui.label(
            RichText::new(title)
                .font(FontId::new(18.0, family))
                .strong(),
        );
        ui.add_space(3.0);
    }
}

fn component_color_picker(
    ui: &mut egui::Ui,
    label: &str,
    destination: &mut Option<String>,
    fallback: Color32,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.add_sized([112.0, 20.0], egui::Label::new(label));
        let mut color = destination
            .as_deref()
            .and_then(crate::theme::parse_hex)
            .unwrap_or(fallback);
        if ui.color_edit_button_srgba(&mut color).changed() {
            *destination = Some(format!(
                "#{:02X}{:02X}{:02X}",
                color.r(),
                color.g(),
                color.b()
            ));
            changed = true;
        }
        if ui
            .add_enabled(destination.is_some(), egui::Button::new(t("Use preset")))
            .clicked()
        {
            *destination = None;
            changed = true;
        }
    });
    changed
}

fn accent_color(settings: &Settings) -> Color32 {
    ThemeStyle::from_settings(settings).accent
}

fn apply_theme(ctx: &egui::Context, settings: &Settings) {
    ThemeStyle::from_settings(settings).apply(ctx, settings);
}

#[cfg(test)]
mod captures;
mod diagnostics;
mod history_export;
mod layout_editor;
mod rices;

/// Whether `theme` draws its own caption, window buttons and border.
pub fn own_window_frame(theme: Theme) -> bool {
    rices::own_frame(theme)
}

/// The window title the original of `theme` shows.
pub fn window_title(theme: Theme) -> &'static str {
    rices::window_title(theme)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minimized_sampling_throttles_without_changing_user_interval() {
        assert_eq!(sampler_period(500, false), 500);
        assert_eq!(sampler_period(1_500, false), 1_500);
        assert_eq!(sampler_period(500, true), 5_000);
        assert_eq!(sampler_period(3_000, true), 5_000);
        assert_eq!(sampler_period(10_000, true), 10_000);
        assert_eq!(sampler_period(1_500, false), 1_500);
    }

    fn dark_component_tokens() -> crate::config::ComponentColors {
        crate::config::ComponentColors {
            control: Some("#304761".to_owned()),
            hover: Some("#416387".to_owned()),
            border: Some("#63809E".to_owned()),
            table: Some("#182639".to_owned()),
            selection: Some("#DDEAF8".to_owned()),
        }
    }

    #[test]
    fn new_task_requires_explicit_command_and_uses_regular_user_launcher() {
        assert!(launch_user_task("   ").is_err());
        assert!(launch_user_task("/bin/true").is_ok());
    }

    #[test]
    fn missing_user_data_does_not_crash() {
        assert_eq!(state_name('Z'), "Zombie");
        assert_eq!(state_name('?'), "Other");
        assert_eq!(
            format_process_io(false, 0, true),
            "Unavailable (permissions)"
        );
    }

    #[test]
    fn protected_pids_are_not_actionable_in_rice_controls() {
        assert!(!can_signal_process(&Process {
            pid: 1,
            ..Process::default()
        }));
        assert!(!can_signal_process(&Process {
            pid: std::process::id() as i32,
            ..Process::default()
        }));
        assert!(can_signal_process(&Process {
            pid: i32::MAX,
            ..Process::default()
        }));
    }

    #[test]
    fn frozen_process_order_survives_live_metrics_pid_reuse_and_unfreeze() {
        let ctx = egui::Context::default();
        let mut app = TaskottoApp {
            scheme_watcher: None,
            settings: Settings::default(),
            worker: Worker::start(10_000, ctx),
            snapshot: Some(Arc::new(Snapshot {
                processes: vec![
                    Process {
                        pid: 42,
                        start_ticks: 100,
                        name: "first".into(),
                        cpu_percent: 80.0,
                        ..Process::default()
                    },
                    Process {
                        pid: 7,
                        start_ticks: 200,
                        name: "second".into(),
                        cpu_percent: 40.0,
                        ..Process::default()
                    },
                ],
                cpu_percent: 0.0,
                cores_percent: vec![],
                memory: Default::default(),
                rates: Default::default(),
                uptime_seconds: 0.0,
                logical_cpus: 1,
                gpus: vec![],
                power: Default::default(),
                pressure: Default::default(),
            })),
            history: History::default(),
            history_export_path: String::new(),
            page: Page::Processes,
            process_order_cache: RefCell::new(None),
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
            users: HashMap::new(),
            system_pages: rices::SystemPages::default(),
            new_task: NewTaskDialog::default(),
            mac_info_open: false,
            frame: rices::FrameState::default(),
            mac_segments_in_toolbar: false,
            ricepack_watcher: None,
            active_theme_watcher: None,
            ricepack_library: RicePackLibraryUi::default(),
        };
        let pids = |app: &TaskottoApp| {
            app.processes()
                .iter()
                .map(|row| (row.process.pid, row.process.start_ticks))
                .collect::<Vec<_>>()
        };
        assert_eq!(pids(&app), [(42, 100), (7, 200)]);
        assert!(Arc::ptr_eq(
            &app.processes()[0].process.snapshot,
            app.snapshot.as_ref().unwrap()
        ));
        let cached_rows = app
            .process_order_cache
            .borrow()
            .as_ref()
            .unwrap()
            .rows
            .as_ptr();
        assert_eq!(pids(&app), [(42, 100), (7, 200)]);
        assert_eq!(
            app.process_order_cache
                .borrow()
                .as_ref()
                .unwrap()
                .rows
                .as_ptr(),
            cached_rows,
            "unchanged repaints should reuse the process order"
        );
        assert_eq!(Arc::strong_count(app.snapshot.as_ref().unwrap()), 1);

        app.settings.sort_by = SortBy::Name;
        app.settings.descending = false;
        assert_eq!(pids(&app), [(42, 100), (7, 200)]);
        app.settings.descending = true;
        assert_eq!(pids(&app), [(7, 200), (42, 100)]);
        app.query = "second".into();
        assert_eq!(pids(&app), [(7, 200)]);
        app.query.clear();
        app.settings.sort_by = SortBy::Cpu;
        assert_eq!(pids(&app), [(42, 100), (7, 200)]);
        app.set_sort_frozen(true);
        assert_eq!(app.frozen_sort_order.as_ref().map(HashMap::len), Some(2));

        let snapshot = Arc::get_mut(app.snapshot.as_mut().unwrap()).unwrap();
        snapshot.processes[0].cpu_percent = 1.0;
        snapshot.processes[1].cpu_percent = 99.0;
        // PID 42 has exited; a different process acquired the same numeric PID.
        snapshot.processes[0].start_ticks = 300;
        snapshot.processes.push(Process {
            pid: 200,
            start_ticks: 400,
            cpu_percent: 55.0,
            ..Process::default()
        });
        assert_eq!(pids(&app), [(7, 200), (42, 300), (200, 400)]);
        app.set_sort_frozen(false);
        assert_eq!(pids(&app), [(7, 200), (200, 400), (42, 300)]);

        app.settings.tree_view = true;
        app.set_sort_frozen(true);
        Arc::get_mut(app.snapshot.as_mut().unwrap())
            .unwrap()
            .processes[0]
            .parent_pid = 7;
        // Tree view still preserves the hierarchy; it never sacrifices it
        // just to reproduce a flat frozen row index.
        let rows = app.processes();
        assert_eq!(rows.len(), 3);
        assert_eq!(
            rows.iter().map(|row| row.process.pid).collect::<Vec<_>>(),
            [7, 42, 200]
        );
        assert_eq!(rows[1].depth, 1);
    }

    #[test]
    fn explicit_process_follow_is_bounded_and_never_reattaches_reused_pid() {
        let process = Process {
            pid: 77,
            start_ticks: 300,
            name: "watched".into(),
            cpu_percent: 12.5,
            resident_bytes: 4 * 1024 * 1024,
            ..Process::default()
        };
        let mut history = History::default();
        let mut snapshot = Snapshot {
            processes: vec![process.clone()],
            cpu_percent: 0.0,
            cores_percent: vec![],
            memory: Default::default(),
            rates: Default::default(),
            uptime_seconds: 0.0,
            logical_cpus: 1,
            gpus: vec![],
            power: Default::default(),
            pressure: Default::default(),
        };
        history.process_follow = Some(ProcessFollow::new(&process));
        for _ in 0..200 {
            history.record(&snapshot);
        }
        let trail = history.process_follow.as_ref().unwrap();
        assert_eq!(trail.cpu.len(), ProcessFollow::LIMIT);
        assert_eq!(trail.sampled_at_unix_ms.len(), ProcessFollow::LIMIT);
        assert_eq!(trail.rss_mib.len(), ProcessFollow::LIMIT);
        assert_eq!(trail.cpu.back(), Some(&12.5));
        assert_eq!(trail.rss_mib.back(), Some(&4.0));
        assert_eq!(trail.view_seconds, None);

        // Reused numeric PID with a different start tick must not be recorded.
        snapshot.processes[0].start_ticks = 301;
        snapshot.processes[0].cpu_percent = 99.0;
        for _ in 0..3 {
            history.record(&snapshot);
        }
        let trail = history.process_follow.as_ref().unwrap();
        assert!(!trail.active);
        assert_eq!(trail.cpu.back(), Some(&12.5));
        snapshot.processes[0] = process;
        history.record(&snapshot);
        assert!(!history.process_follow.as_ref().unwrap().active);
        assert_eq!(history.process_follow.as_ref().unwrap().cpu.len(), 120);
    }

    #[test]
    fn history_stays_bounded() {
        let mut history = History::default();
        let mut snapshot = Snapshot {
            cpu_percent: 33.0,
            cores_percent: vec![18.0, 55.0],
            memory: Default::default(),
            rates: Default::default(),
            uptime_seconds: 0.0,
            processes: vec![],
            logical_cpus: 1,
            gpus: vec![],
            power: Default::default(),
            pressure: Default::default(),
        };
        snapshot.pressure.cpu_some = Some(crate::monitor::PressureMetric {
            avg10_percent: 7.5,
            avg60_percent: 2.0,
            avg300_percent: 1.0,
            total_stall_usec: 123,
        });
        for _ in 0..200 {
            history.record(&snapshot);
        }
        assert_eq!(history.cpu.len(), 120);
        assert_eq!(history.sampled_at_unix_ms.len(), 120);
        assert_eq!(history.disk_read.len(), 120);
        assert_eq!(history.cores.len(), 2);
        assert_eq!(history.cores[0].len(), 120);
        assert_eq!(history.cores[1].back().copied(), Some(55.0));
        assert_eq!(history.psi_cpu_some.len(), 120);
        assert_eq!(history.psi_ticks.len(), 120);
        assert_eq!(history.psi_cpu_some.back().copied(), Some(7.5));
        snapshot.cores_percent = vec![10.0];
        snapshot.pressure.cpu_some = None;
        history.record(&snapshot);
        assert_eq!(history.cores.len(), 1);
        assert_eq!(history.cores[0].len(), 120);
        assert_eq!(history.psi_cpu_some.len(), 120);
        assert_eq!(history.psi_cpu_some.back().copied(), Some(7.5));
        assert!(history.psi_ticks.back().unwrap()[0].is_none());
    }

    #[test]
    fn process_follow_window_selects_only_recent_observations_without_mutating_retention() {
        let values = VecDeque::from_iter((0..120).map(|v| v as f32));
        let mut timestamps = VecDeque::from_iter((0..120).map(|v| Some(v * 1000)));
        let newest_30 = within_window(&values, &timestamps, Some(30));
        assert_eq!(newest_30.len(), 31); // includes the exact 30 s boundary
        assert_eq!(newest_30.front().copied(), Some(89.0));
        assert_eq!(newest_30.back().copied(), Some(119.0));
        assert_eq!(graph_max(&newest_30, &VecDeque::new()), 119.0);
        assert_eq!(within_window(&values, &timestamps, Some(120)), values);
        assert_eq!(within_window(&values, &timestamps, None), values);
        timestamps[100] = None;
        assert_eq!(within_window(&values, &timestamps, Some(30)).len(), 30);
        timestamps.pop_back();
        assert!(within_window(&values, &timestamps, Some(30)).is_empty());
    }

    #[test]
    fn throughput_scale_handles_idle_and_nonfinite_samples() {
        assert_eq!(graph_max(&VecDeque::new(), &VecDeque::new()), 1.0);
        assert_eq!(
            graph_max(&VecDeque::from([f32::NAN, 3.0]), &VecDeque::from([5.0])),
            5.0
        );
    }

    #[test]
    fn chart_history_uses_full_width_even_before_120_samples() {
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(320.0, 120.0));
        let values = VecDeque::from([0.0, 50.0, 100.0]);
        let points = chart_points(&values, rect, 100.0);
        assert_eq!(points.first().unwrap().x, rect.left());
        assert_eq!(points.last().unwrap().x, rect.right());
        assert_eq!(points.last().unwrap().y, rect.top());
    }

    #[test]
    fn timed_chart_uses_observed_x_positions_and_preserves_gaps() {
        let times = VecDeque::from([Some(0), Some(1_000), None, Some(30_000)]);
        let values = VecDeque::from([10.0, 20.0, 30.0, 40.0]);
        let filtered = within_window(&values, &times, Some(30));
        let positions = window_positions(&times, Some(30)).unwrap();
        assert_eq!(filtered, VecDeque::from([10.0, 20.0, 40.0]));
        assert_eq!(positions.len(), filtered.len());
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(300.0, 100.0));
        let points = chart_points_at(&filtered, rect, 100.0, &positions);
        assert_eq!(points[0].x, 0.0);
        assert!((points[1].x - 10.0).abs() < 0.01);
        assert_eq!(points[2].x, 300.0);
        assert_eq!(window_positions(&times, None), None);
    }

    #[test]
    fn worker_does_not_accumulate_unbounded_pending_snapshots() {
        let worker = Worker::start(500, egui::Context::default());
        // An occluded/minimized GUI may not poll for an arbitrarily long time.
        std::thread::sleep(Duration::from_millis(1_250));
        assert!(worker.snapshots.try_iter().count() <= 1);
    }

    #[test]
    fn tree_walker_handles_parent_cycles_without_duplicate_rows() {
        let snapshot = Arc::new(Snapshot {
            processes: vec![
                Process {
                    pid: 11,
                    parent_pid: 12,
                    ..Process::default()
                },
                Process {
                    pid: 12,
                    parent_pid: 11,
                    ..Process::default()
                },
            ],
            cpu_percent: 0.0,
            cores_percent: Vec::new(),
            memory: Default::default(),
            rates: Default::default(),
            uptime_seconds: 0.0,
            logical_cpus: 1,
            gpus: Vec::new(),
            power: Default::default(),
            pressure: Default::default(),
        });
        let mut processes = HashMap::from([(11, 0), (12, 1)]);
        let children = HashMap::from([(11, vec![12]), (12, vec![11])]);
        let mut result = Vec::new();
        append_tree(11, 0, &mut processes, &children, &snapshot, &mut result);
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].depth, 0);
        assert_eq!(result[1].depth, 1);
    }

    #[test]
    fn theme_application_supports_light_and_dark() {
        let ctx = egui::Context::default();
        let mut settings = Settings::default();
        apply_theme(&ctx, &settings);
        assert!(ctx.style().visuals.dark_mode);
        settings.theme = Theme::Windows98;
        apply_theme(&ctx, &settings);
        assert!(!ctx.style().visuals.dark_mode);
    }

    #[test]
    fn pages_can_layout_without_a_display_server() {
        let ctx = egui::Context::default();
        let settings = Settings::default();
        let mut app = TaskottoApp {
            scheme_watcher: None,
            worker: Worker::start(settings.effective_refresh_ms(), ctx.clone()),
            settings,
            snapshot: Some(Arc::new(Snapshot {
                cpu_percent: 12.5,
                cores_percent: vec![25.0, 0.0],
                memory: crate::monitor::Memory {
                    total: 1024,
                    available: 512,
                    swap_total: 0,
                    swap_free: 0,
                },
                rates: Default::default(),
                uptime_seconds: 100.0,
                processes: vec![Process {
                    pid: 456,
                    name: "test-app".into(),
                    command: "test-app --debug".into(),
                    resident_bytes: 4096,
                    ..Process::default()
                }],
                logical_cpus: 2,
                gpus: vec![],
                power: Default::default(),
                pressure: Default::default(),
            })),
            history: History::default(),
            history_export_path: String::new(),
            page: Page::Processes,
            process_order_cache: RefCell::new(None),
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
            users: HashMap::new(),
            system_pages: rices::SystemPages::default(),
            new_task: NewTaskDialog::default(),
            mac_info_open: false,
            frame: rices::FrameState::default(),
            mac_segments_in_toolbar: false,
            ricepack_watcher: None,
            active_theme_watcher: None,
            ricepack_library: RicePackLibraryUi::default(),
        };
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                Vec2::new(1100.0, 720.0),
            )),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                app.processes_page(ui);
                app.performance_page(ui);
                app.details_page(ui);
                app.preferences_page(ui);
            });
        });
    }

    #[test]
    fn live_ricepack_reload_keeps_last_valid_pack_and_restores_missing_tokens() {
        use std::time::{SystemTime, UNIX_EPOCH};
        let path = std::env::temp_dir().join(format!(
            "taskotto-live-ricepack-{}-{}.toml",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let initial =
            RicePack::from_toml(include_str!("../examples/ricepacks/sea-glass.toml")).unwrap();
        std::fs::write(&path, include_str!("../examples/ricepacks/sea-glass.toml")).unwrap();
        let ctx = egui::Context::default();
        let mut saved = Settings {
            theme: Theme::Windows7,
            accent_hex: Some("#456789".to_owned()),
            refresh_ms: 4_000,
            ..Settings::default()
        };
        initial.apply(&mut saved);
        let mut app = TaskottoApp {
            scheme_watcher: None,
            worker: Worker::start(10_000, ctx.clone()),
            settings: saved,
            snapshot: None,
            history: History::default(),
            history_export_path: String::new(),
            page: Page::Processes,
            process_order_cache: RefCell::new(None),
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
            users: HashMap::new(),
            system_pages: rices::SystemPages::default(),
            new_task: NewTaskDialog::default(),
            mac_info_open: false,
            frame: rices::FrameState::default(),
            mac_segments_in_toolbar: false,
            ricepack_watcher: Some(RicePackWatcher {
                path: path.clone(),
                applied: initial,
                forced_theme: None,
                next_check: Instant::now(),
                last_error: None,
            }),
            active_theme_watcher: None,
            ricepack_library: RicePackLibraryUi::default(),
        };

        std::fs::write(&path, "format_version = 1\n[broken\n").unwrap();
        app.maybe_reload_ricepack(&ctx);
        assert_eq!(app.settings.theme, Theme::FrutigerAero);
        assert_eq!(app.settings.accent_hex.as_deref(), Some("#159DA4"));
        assert!(
            app.notification
                .as_deref()
                .unwrap()
                .contains("reload failed")
        );

        std::fs::write(
            &path,
            "format_version = 1\nname = 'New Look'\nbase_theme = 'windows98'\n",
        )
        .unwrap();
        app.ricepack_watcher.as_mut().unwrap().next_check = Instant::now();
        app.maybe_reload_ricepack(&ctx);
        assert_eq!(app.settings.theme, Theme::Windows98);
        assert_eq!(app.settings.accent_hex.as_deref(), Some("#456789"));
        assert_eq!(app.settings.refresh_ms, 4_000);
        assert_eq!(app.page, Page::Applications);
        assert_eq!(
            app.settings.launch_ricepack_name.as_deref(),
            Some("New Look")
        );
        assert!(
            app.notification
                .as_deref()
                .unwrap()
                .contains("Reloaded RicePack")
        );

        app.ricepack_watcher.as_mut().unwrap().forced_theme = Some(Theme::Windows10);
        app.ricepack_watcher.as_mut().unwrap().next_check = Instant::now();
        std::fs::write(
            &path,
            "format_version = 1\nname = 'Another Look'\nbase_theme = 'macos'\n",
        )
        .unwrap();
        app.maybe_reload_ricepack(&ctx);
        assert_eq!(app.settings.theme, Theme::Windows10);
        assert_eq!(app.page, Page::Processes);

        // RiceBowl rewrites its session pack on every rice switch: no toast.
        app.notification = None;
        app.ricepack_watcher.as_mut().unwrap().next_check = Instant::now();
        std::fs::write(
            &path,
            "format_version = 1\nname = 'RiceBowl: Meridian'\nbase_theme = 'macos'\n",
        )
        .unwrap();
        app.maybe_reload_ricepack(&ctx);
        assert_eq!(
            app.settings.launch_ricepack_name.as_deref(),
            Some("RiceBowl: Meridian")
        );
        assert!(app.notification.is_none());
        app.ricepack_watcher.as_mut().unwrap().next_check = Instant::now();
        std::fs::write(
            &path,
            "format_version = 1\nname = 'Another Look'\nbase_theme = 'macos'\n",
        )
        .unwrap();
        app.maybe_reload_ricepack(&ctx);

        app.ricepack_library.source_path = path.display().to_string();
        app.preview_ricepack(&ctx);
        assert_eq!(app.settings.theme, Theme::Macos);
        assert!(app.ricepack_watcher.is_none());
        assert!(app.ricepack_library.preview.is_some());
        app.settings.refresh_ms = 5_000;
        app.settings.startup_ricepack = Some(path.clone());
        app.restore_ricepack_preview(&ctx);
        assert_eq!(app.settings.theme, Theme::Windows10);
        assert_eq!(app.settings.refresh_ms, 5_000);
        assert_eq!(
            app.settings.startup_ricepack.as_deref(),
            Some(path.as_path())
        );
        assert_eq!(app.ricepack_watcher.as_ref().unwrap().path, path);

        app.preview_ricepack(&ctx);
        app.keep_ricepack_preview();
        assert_eq!(app.settings.theme, Theme::Windows10); // Existing CLI override wins.
        assert_eq!(
            app.ricepack_watcher.as_ref().unwrap().applied.name,
            "Another Look"
        );
        assert!(app.ricepack_library.preview.is_none());

        app.settings.reset_ricepack_appearance();
        assert_eq!(app.settings.theme, Theme::Windows7);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn all_rice_profiles_layout_at_minimum_and_desktop_sizes() {
        let ctx = egui::Context::default();
        let mut settings = Settings::default();
        let mut app = TaskottoApp {
            scheme_watcher: None,
            worker: Worker::start(10_000, ctx.clone()),
            settings: settings.clone(),
            snapshot: None,
            history: History::default(),
            history_export_path: String::new(),
            page: Page::Processes,
            process_order_cache: RefCell::new(None),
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
            users: HashMap::new(),
            system_pages: rices::SystemPages::default(),
            new_task: NewTaskDialog::default(),
            mac_info_open: false,
            frame: rices::FrameState::default(),
            mac_segments_in_toolbar: false,
            ricepack_watcher: None,
            active_theme_watcher: None,
            ricepack_library: RicePackLibraryUi::default(),
        };
        for theme in Theme::ALL {
            for dimensions in [(650.0, 420.0), (1440.0, 900.0)] {
                settings.theme = theme;
                app.settings = settings.clone();
                apply_theme(&ctx, &app.settings);
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        Vec2::new(dimensions.0, dimensions.1),
                    )),
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| {
                    app.draw_contents(ctx);
                });
            }
        }

        // A dark AI-authored surface can be used without optional per-widget
        // colors; light legacy menu/status bars still need readable captions.
        settings.surface_hex = Some("#101B2B".into());
        settings.text_hex = Some("#FFFFFF".into());
        for theme in Theme::ALL {
            settings.theme = theme;
            app.settings = settings.clone();
            apply_theme(&ctx, &app.settings);
            for (width, height) in [(650.0, 420.0), (1280.0, 800.0)] {
                let output = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            Vec2::new(width, height),
                        )),
                        ..Default::default()
                    },
                    |ctx| app.draw_contents(ctx),
                );
                assert!(
                    !output.shapes.is_empty(),
                    "dark surface {theme:?} did not paint"
                );
            }
        }
    }

    #[test]
    fn historical_windows_rices_do_not_draw_duplicate_window_captions() {
        let ctx = egui::Context::default();
        let mut app = TaskottoApp {
            scheme_watcher: None,
            worker: Worker::start(10_000, ctx.clone()),
            settings: Settings::default(),
            snapshot: None,
            history: History::default(),
            history_export_path: String::new(),
            page: Page::Processes,
            process_order_cache: RefCell::new(None),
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
            users: HashMap::new(),
            system_pages: rices::SystemPages::default(),
            new_task: NewTaskDialog::default(),
            mac_info_open: false,
            frame: rices::FrameState::default(),
            mac_segments_in_toolbar: false,
            ricepack_watcher: None,
            active_theme_watcher: None,
            ricepack_library: RicePackLibraryUi::default(),
        };
        for theme in [Theme::XpLuna, Theme::Windows7, Theme::Windows10] {
            app.settings.theme = theme;
            apply_theme(&ctx, &app.settings);
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(1100.0, 720.0),
                )),
                ..Default::default()
            };
            let mut menu_bottom = 0.0;
            let _ = ctx.run(input, |ctx| {
                rices::topbar(&mut app, ctx);
                menu_bottom = ctx.available_rect().top();
            });
            assert!(
                menu_bottom < 33.0,
                "{theme:?} consumed {menu_bottom}px above its menu: +                 the window caption must come from RiceBowl/the WM"
            );
        }
    }

    #[test]
    fn frutiger_aero_live_pages_render_at_two_sizes_and_both_navigations() {
        let ctx = egui::Context::default();
        let snapshot = Snapshot {
            cpu_percent: 32.0,
            cores_percent: vec![32.0, 8.0],
            memory: crate::monitor::Memory {
                total: 8 * 1024 * 1024 * 1024,
                available: 4 * 1024 * 1024 * 1024,
                swap_total: 0,
                swap_free: 0,
            },
            rates: Default::default(),
            uptime_seconds: 1_500.0,
            processes: vec![Process {
                pid: 5678,
                name: "sample-service".into(),
                command: "sample-service --foreground".into(),
                user_id: 1000,
                resident_bytes: 20 * 1024 * 1024,
                cpu_percent: 12.0,
                start_ticks: 77,
                ..Process::default()
            }],
            logical_cpus: 2,
            gpus: vec![],
            power: Default::default(),
            pressure: Default::default(),
        };
        let mut history = History::default();
        for _ in 0..4 {
            history.record(&snapshot);
        }
        let settings = Settings {
            theme: Theme::FrutigerAero,
            ..Settings::default()
        };
        let mut app = TaskottoApp {
            scheme_watcher: None,
            worker: Worker::start(10_000, ctx.clone()),
            settings,
            snapshot: Some(snapshot.into()),
            history,
            history_export_path: String::new(),
            page: Page::Processes,
            process_order_cache: RefCell::new(None),
            performance_focus: PerformanceFocus::Cpu,
            query: String::new(),
            focus_search: false,
            frozen_sort_order: None,
            selected: Some((5678, 77)),
            pending: None,
            notification: None,
            theme_accent_input: String::new(),
            theme_surface_input: String::new(),
            theme_text_input: String::new(),
            my_uid: 1000,
            users: HashMap::new(),
            system_pages: rices::SystemPages::default(),
            new_task: NewTaskDialog::default(),
            mac_info_open: false,
            frame: rices::FrameState::default(),
            mac_segments_in_toolbar: false,
            ricepack_watcher: None,
            active_theme_watcher: None,
            ricepack_library: RicePackLibraryUi::default(),
        };
        assert_eq!(app.processes().len(), 1);
        app.query = "not-there".into();
        assert!(app.processes().is_empty());
        app.query.clear();
        for layout in [LayoutMode::TopTabs, LayoutMode::Sidebar] {
            app.settings.layout_mode = layout;
            apply_theme(&ctx, &app.settings);
            for page in [
                Page::Processes,
                Page::Performance,
                Page::Networking,
                Page::Users,
                Page::Services,
                Page::Details,
                Page::Preferences,
            ] {
                app.page = page;
                for dimensions in [(650.0, 420.0), (1280.0, 800.0)] {
                    let input = egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            Vec2::new(dimensions.0, dimensions.1),
                        )),
                        ..Default::default()
                    };
                    let _ = ctx.run(input, |ctx| app.draw_contents(ctx));
                }
            }
        }
        app.settings.components = dark_component_tokens();
        apply_theme(&ctx, &app.settings);
        for page in [Page::Processes, Page::Performance, Page::Networking] {
            app.page = page;
            for dimensions in [(650.0, 420.0), (1280.0, 800.0)] {
                let output = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            Vec2::new(dimensions.0, dimensions.1),
                        )),
                        ..Default::default()
                    },
                    |ctx| app.draw_contents(ctx),
                );
                assert!(
                    !output.shapes.is_empty(),
                    "dark Aero {page:?} did not paint"
                );
            }
        }
        assert!(app.pending.is_none());
    }

    #[test]
    fn macos_five_views_and_process_info_layout_at_two_sizes() {
        let ctx = egui::Context::default();
        let mut app = TaskottoApp {
            scheme_watcher: None,
            worker: Worker::start(10_000, ctx.clone()),
            settings: Settings {
                theme: Theme::Macos,
                ..Settings::default()
            },
            snapshot: Some(Arc::new(Snapshot {
                cpu_percent: 24.0,
                cores_percent: vec![24.0, 5.0],
                memory: crate::monitor::Memory {
                    total: 8 * 1024 * 1024 * 1024,
                    available: 4 * 1024 * 1024 * 1024,
                    swap_total: 0,
                    swap_free: 0,
                },
                rates: Default::default(),
                uptime_seconds: 100.0,
                processes: vec![Process {
                    pid: 3300,
                    parent_pid: 1,
                    name: "example-worker".into(),
                    command: "/usr/bin/example-worker --test".into(),
                    resident_bytes: 90 * 1024 * 1024,
                    cpu_percent: 12.0,
                    ..Process::default()
                }],
                logical_cpus: 2,
                gpus: vec![],
                power: Default::default(),
                pressure: Default::default(),
            })),
            history: History::default(),
            history_export_path: String::new(),
            page: Page::Processes,
            process_order_cache: RefCell::new(None),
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
            users: HashMap::new(),
            system_pages: rices::SystemPages::default(),
            new_task: NewTaskDialog::default(),
            mac_info_open: false,
            frame: rices::FrameState::default(),
            mac_segments_in_toolbar: false,
            ricepack_watcher: None,
            active_theme_watcher: None,
            ricepack_library: RicePackLibraryUi::default(),
        };
        for layout in [LayoutMode::TopTabs, LayoutMode::Sidebar] {
            app.settings.layout_mode = layout;
            apply_theme(&ctx, &app.settings);
            for page in [
                Page::Processes,
                Page::Performance,
                Page::MacEnergy,
                Page::MacDisk,
                Page::Networking,
            ] {
                app.page = page;
                app.selected = Some((3300, 0));
                app.mac_info_open = page == Page::Processes;
                for (width, height) in [(650.0, 420.0), (1280.0, 800.0)] {
                    let output = ctx.run(
                        egui::RawInput {
                            screen_rect: Some(egui::Rect::from_min_size(
                                egui::Pos2::ZERO,
                                Vec2::new(width, height),
                            )),
                            ..Default::default()
                        },
                        |ctx| app.draw_contents(ctx),
                    );
                    assert!(
                        !output.shapes.is_empty(),
                        "missing macOS {page:?} {layout:?} paint commands"
                    );
                }
            }
        }

        // The secondary Activity Monitor panes and process inspector must
        // remain paintable with a generator-supplied dark table surface.
        app.settings.components = dark_component_tokens();
        apply_theme(&ctx, &app.settings);
        for page in [Page::Processes, Page::Performance, Page::Networking] {
            app.page = page;
            app.mac_info_open = page == Page::Processes;
            app.selected = Some((3300, 0));
            for (width, height) in [(650.0, 420.0), (1280.0, 800.0)] {
                let output = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            Vec2::new(width, height),
                        )),
                        ..Default::default()
                    },
                    |ctx| app.draw_contents(ctx),
                );
                assert!(
                    !output.shapes.is_empty(),
                    "dark macOS {page:?} did not paint"
                );
            }
        }
    }

    #[test]
    fn windows_rices_real_data_pages_layout_at_minimum_and_desktop_sizes() {
        let ctx = egui::Context::default();
        let settings = Settings::default();
        let mut app = TaskottoApp {
            scheme_watcher: None,
            worker: Worker::start(10_000, ctx.clone()),
            settings,
            snapshot: Some(Arc::new(Snapshot {
                cpu_percent: 23.0,
                cores_percent: (0..24).map(|index| index as f32).collect(),
                memory: crate::monitor::Memory {
                    total: 16 * 1024 * 1024 * 1024,
                    available: 9 * 1024 * 1024 * 1024,
                    swap_total: 0,
                    swap_free: 0,
                },
                rates: Default::default(),
                uptime_seconds: 10_000.0,
                processes: vec![Process {
                    pid: 3300,
                    parent_pid: 1,
                    name: "example-worker".into(),
                    command: "/usr/bin/example-worker --test".into(),
                    resident_bytes: 90 * 1024 * 1024,
                    cpu_percent: 23.0,
                    ..Process::default()
                }],
                logical_cpus: 24,
                gpus: vec![],
                power: Default::default(),
                pressure: Default::default(),
            })),
            history: History::default(),
            history_export_path: String::new(),
            page: Page::Processes,
            process_order_cache: RefCell::new(None),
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
            users: HashMap::new(),
            system_pages: rices::SystemPages::default(),
            new_task: NewTaskDialog::default(),
            mac_info_open: false,
            frame: rices::FrameState::default(),
            mac_segments_in_toolbar: false,
            ricepack_watcher: None,
            active_theme_watcher: None,
            ricepack_library: RicePackLibraryUi::default(),
        };
        for theme in [
            Theme::Windows98,
            Theme::XpLuna,
            Theme::Windows7,
            Theme::Windows10,
            Theme::Chromeos,
        ] {
            for &navigation in if theme == Theme::Chromeos {
                &[LayoutMode::Auto, LayoutMode::TopTabs, LayoutMode::Sidebar][..]
            } else if matches!(theme, Theme::Windows98 | Theme::Windows10) {
                &[LayoutMode::TopTabs, LayoutMode::Sidebar][..]
            } else {
                &[LayoutMode::TopTabs][..]
            } {
                app.settings.theme = theme;
                app.settings.layout_mode = navigation;
                apply_theme(&ctx, &app.settings);
                for page in [
                    Page::Applications,
                    Page::Processes,
                    Page::Performance,
                    Page::AppHistory,
                    Page::Startup,
                    Page::Networking,
                    Page::Users,
                    Page::Details,
                    Page::Services,
                    Page::Preferences,
                ] {
                    app.page = page;
                    app.selected = if page == Page::Details {
                        Some((3300, 0))
                    } else {
                        None
                    };
                    for focus in [
                        PerformanceFocus::Cpu,
                        PerformanceFocus::Memory,
                        PerformanceFocus::Disk,
                        PerformanceFocus::Network,
                        PerformanceFocus::Gpu,
                    ] {
                        app.performance_focus = focus;
                        let sizes: &[(f32, f32)] = if theme == Theme::Windows98 {
                            &[(490.0, 340.0), (650.0, 450.0), (1280.0, 800.0)]
                        } else {
                            &[(650.0, 420.0), (1280.0, 800.0)]
                        };
                        for &(width, height) in sizes {
                            let output = ctx.run(
                                egui::RawInput {
                                    screen_rect: Some(egui::Rect::from_min_size(
                                        egui::Pos2::ZERO,
                                        Vec2::new(width, height),
                                    )),
                                    ..Default::default()
                                },
                                |ctx| app.draw_contents(ctx),
                            );
                            assert!(
                                !output.shapes.is_empty(),
                                "missing {theme:?} {page:?} paint commands"
                            );
                        }
                    }
                }
            }
        }

        // A completely new two-screen monitor is data-driven from TOML and
        // paints real procfs statistics without adding a theme-specific UI.
        let generated =
            RicePack::from_toml(include_str!("../examples/ricepacks/diagnostic-studio.toml"))
                .expect("validated declarative example");
        generated.apply(&mut app.settings);
        app.page = Page::Processes;
        apply_theme(&ctx, &app.settings);
        for screen in 0..2 {
            ctx.data_mut(|data| {
                data.insert_temp(egui::Id::new("taskotto-declarative-screen"), screen)
            });
            for (width, height) in [(650.0, 420.0), (1280.0, 800.0)] {
                let output = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            Vec2::new(width, height),
                        )),
                        ..Default::default()
                    },
                    |ctx| app.draw_contents(ctx),
                );
                assert!(
                    !output.shapes.is_empty(),
                    "declarative screen {screen} did not paint"
                );
            }
        }

        // Keyboard Ctrl+F must focus a genuine process search field on both
        // authored toolbars and lean AI layouts without a toolbar widget.
        for with_toolbar in [true, false] {
            let mut pack = generated.clone();
            if !with_toolbar {
                let layout = pack.layout.as_mut().unwrap();
                for page in &mut layout.pages {
                    page.widgets
                        .retain(|widget| !matches!(widget, crate::layout::Widget::Toolbar { .. }));
                    page.compact_widgets
                        .retain(|widget| !matches!(widget, crate::layout::Widget::Toolbar { .. }));
                }
            }
            pack.apply(&mut app.settings);
            app.focus_search = true;
            ctx.data_mut(|data| {
                data.insert_temp(egui::Id::new("taskotto-declarative-screen"), 0_usize)
            });
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        Vec2::new(1280.0, 800.0),
                    )),
                    ..Default::default()
                },
                |ctx| app.draw_contents(ctx),
            );
            assert!(!app.focus_search, "Ctrl+F ignored in generated layout");
            assert!(
                ctx.memory(|memory| memory.focused().is_some()),
                "Ctrl+F did not focus a text input with_toolbar={with_toolbar}"
            );
        }

        // Secondary reports, performance metric tiles and the Windows 7
        // properties sheet should work with custom RicePack component colors.
        app.settings.components = dark_component_tokens();
        for theme in [
            Theme::Windows98,
            Theme::XpLuna,
            Theme::Windows7,
            Theme::Windows10,
        ] {
            app.settings.theme = theme;
            apply_theme(&ctx, &app.settings);
            for page in [
                Page::Performance,
                Page::Networking,
                Page::Users,
                Page::Services,
                Page::Details,
            ] {
                app.page = page;
                app.selected = Some((3300, 0));
                for (width, height) in [(650.0, 420.0), (1280.0, 800.0)] {
                    let output = ctx.run(
                        egui::RawInput {
                            screen_rect: Some(egui::Rect::from_min_size(
                                egui::Pos2::ZERO,
                                Vec2::new(width, height),
                            )),
                            ..Default::default()
                        },
                        |ctx| app.draw_contents(ctx),
                    );
                    assert!(
                        !output.shapes.is_empty(),
                        "dark {theme:?} {page:?} did not paint"
                    );
                }
            }
        }
    }
}
