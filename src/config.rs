use crate::i18n::t;
use serde::{Deserialize, Serialize};
use std::{
    env, fs, io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Theme {
    #[default]
    System,
    Windows98,
    XpLuna,
    Windows7,
    Windows10,
    FrutigerAero,
    Chromeos,
    Macos,
    Phantom,
}

impl Theme {
    /// Offered in the picker: the released rices (RiceBowl Phase 2U) and the
    /// neutral System look. The others stay supported but hidden.
    pub const OFFERED: [Self; 5] = [
        Self::System,
        Self::XpLuna,
        Self::Windows10,
        Self::Macos,
        Self::Phantom,
    ];

    pub const ALL: [Self; 9] = [
        Self::System,
        Self::Windows98,
        Self::XpLuna,
        Self::Windows7,
        Self::Windows10,
        Self::FrutigerAero,
        Self::Chromeos,
        Self::Macos,
        Self::Phantom,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::System => "Taskotto dark",
            Self::Windows98 => "Classic 98",
            Self::XpLuna => "Luna",
            Self::Windows7 => "Seven",
            Self::Windows10 => "Modern 10",
            Self::FrutigerAero => "Frutiger Aero",
            Self::Chromeos => "ChromeOS",
            Self::Macos => "Mac",
            Self::Phantom => "Phantom",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        match name
            .trim()
            .to_ascii_lowercase()
            .replace(['_', ' '], "-")
            .as_str()
        {
            "system" | "default" | "taskotto" => Some(Self::System),
            "windows98" | "windows-98" | "win98" | "98" | "classic98" => Some(Self::Windows98),
            "xp" | "xp-luna" | "windows-xp" | "windowsxp" | "luna" => Some(Self::XpLuna),
            "windows7" | "windows-7" | "win7" | "7" => Some(Self::Windows7),
            "windows10" | "windows-10" | "win10" | "10" => Some(Self::Windows10),
            "frutiger-aero" | "frutigeraero" | "aero" => Some(Self::FrutigerAero),
            "chromeos" | "chrome-os" | "chrome" => Some(Self::Chromeos),
            "macos" | "mac-os" | "mac" | "macrice" => Some(Self::Macos),
            "phantom" | "noir" | "noir-comic" => Some(Self::Phantom),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Density {
    Compact,
    #[default]
    Comfortable,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum LayoutMode {
    #[default]
    Auto,
    Sidebar,
    TopTabs,
}

impl LayoutMode {
    pub fn resolve(self, theme: Theme) -> Self {
        match self {
            Self::Auto => match theme {
                Theme::Windows98
                | Theme::XpLuna
                | Theme::Windows7
                | Theme::Windows10
                | Theme::FrutigerAero
                | Theme::Macos
                | Theme::Phantom => Self::TopTabs,
                _ => Self::Sidebar,
            },
            mode => mode,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SortBy {
    #[default]
    Cpu,
    Memory,
    Io,
    Name,
    Pid,
}

impl SortBy {
    pub const ALL: [Self; 5] = [Self::Cpu, Self::Memory, Self::Io, Self::Name, Self::Pid];

    pub fn label(self) -> &'static str {
        match self {
            Self::Cpu => "CPU",
            Self::Memory => t("Memory"),
            Self::Io => t("I/O rate"),
            Self::Name => t("Name"),
            Self::Pid => "PID",
        }
    }
}

/// Optional semantic widget colors. Absent values keep each rice's own look.
/// These belong to appearance, not permissions or sampling configuration.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct ComponentColors {
    pub control: Option<String>,
    pub hover: Option<String>,
    pub border: Option<String>,
    pub table: Option<String>,
    pub selection: Option<String>,
}

impl ComponentColors {
    pub fn is_empty(&self) -> bool {
        self.control.is_none()
            && self.hover.is_none()
            && self.border.is_none()
            && self.table.is_none()
            && self.selection.is_none()
    }

    pub fn validate(&self) -> Result<(), String> {
        for (name, color) in [
            ("control", &self.control),
            ("hover", &self.hover),
            ("border", &self.border),
            ("table", &self.table),
            ("selection", &self.selection),
        ] {
            if color.as_deref().is_some_and(|color| !is_hex_color(color)) {
                return Err(format!("components.{name} must be #RRGGBB"));
            }
        }
        Ok(())
    }

    pub fn normalize(&mut self) {
        for color in [
            &mut self.control,
            &mut self.hover,
            &mut self.border,
            &mut self.table,
            &mut self.selection,
        ] {
            if color.as_deref().is_some_and(|value| !is_hex_color(value)) {
                *color = None;
            }
        }
    }

    /// A missing pack token does not erase a user's custom base token.
    pub fn overlay(&mut self, pack: &Self) {
        for (target, source) in [
            (&mut self.control, &pack.control),
            (&mut self.hover, &pack.hover),
            (&mut self.border, &pack.border),
            (&mut self.table, &pack.table),
            (&mut self.selection, &pack.selection),
        ] {
            if let Some(source) = source {
                *target = Some(source.clone());
            }
        }
    }
}

/// Light/dark request of a RicePack (`appearance.mode`). `Auto` follows the
/// desktop through `RICEBOWL_COLOR_SCHEME=prefer-dark` and is light otherwise.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ColorMode {
    Light,
    Dark,
    #[default]
    Auto,
}

impl ColorMode {
    /// Pure resolver so the environment lookup stays testable.
    pub fn resolve(self, scheme_env: Option<&str>) -> bool {
        match self {
            Self::Light => false,
            Self::Dark => true,
            Self::Auto => scheme_env.is_some_and(|v| v.trim().eq_ignore_ascii_case("prefer-dark")),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Language {
    #[default]
    Auto,
    English,
    German,
    Romanian,
    French,
    Spanish,
    Italian,
    Portuguese,
    Dutch,
    Polish,
}

impl Language {
    pub const ALL: [Self; 10] = [
        Self::Auto,
        Self::English,
        Self::German,
        Self::Romanian,
        Self::French,
        Self::Spanish,
        Self::Italian,
        Self::Portuguese,
        Self::Dutch,
        Self::Polish,
    ];

    pub const fn native_label(self) -> &'static str {
        match self {
            Self::Auto => "Automatic",
            Self::English => "English",
            Self::German => "Deutsch",
            Self::Romanian => "Română",
            Self::French => "Français",
            Self::Spanish => "Español",
            Self::Italian => "Italiano",
            Self::Portuguese => "Português",
            Self::Dutch => "Nederlands",
            Self::Polish => "Polski",
        }
    }

    pub const fn is_partial(self) -> bool {
        matches!(
            self,
            Self::French
                | Self::Spanish
                | Self::Italian
                | Self::Portuguese
                | Self::Dutch
                | Self::Polish
        )
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct Settings {
    pub theme: Theme,
    pub language: Language,
    pub density: Density,
    pub sort_by: SortBy,
    pub descending: bool,
    pub refresh_ms: u64,
    /// Optional sampling/animation tradeoff for battery-sensitive desktops.
    pub low_overhead: bool,
    pub tree_view: bool,
    pub only_my_processes: bool,
    pub show_kernel_threads: bool,
    pub show_io_column: bool,
    pub show_user_column: bool,
    pub table_row_height: Option<f32>,
    pub accent_hex: Option<String>,
    pub surface_hex: Option<String>,
    pub text_hex: Option<String>,
    pub layout_mode: LayoutMode,
    pub font_scale: f32,
    pub ui_spacing: f32,
    /// Scales drawn performance charts while preserving each rice's proportions.
    pub chart_scale: f32,
    pub corner_radius: Option<u8>,
    /// Windows 10 Task Manager look: show the compact "Fewer details" app list
    /// instead of the full tabbed view. Remembered across starts.
    pub fewer_details: bool,
    #[serde(skip_serializing_if = "ComponentColors::is_empty")]
    pub components: ComponentColors,
    /// Opt-in, user-local dashboard/design to load on the next GUI start.
    /// Only the path is persisted; the design itself remains a RicePack file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub startup_ricepack: Option<PathBuf>,
    /// A generated screen layout belongs to the active RicePack session only.
    #[serde(skip)]
    pub(crate) custom_layout: Option<crate::layout::LayoutSpec>,
    /// Session-only RiceBowl/CLI override; never replace the user's saved theme.
    /// Session-only RicePack light/dark request; never saved over preferences.
    #[serde(skip)]
    pub color_mode: ColorMode,
    #[serde(skip)]
    pub launch_theme_original: Option<Theme>,
    /// RicePack design overrides are transient and must not overwrite the user's config.
    #[serde(skip)]
    pub(crate) launch_ricepack_original: Option<Box<AppearanceBackup>>,
    #[serde(skip)]
    pub launch_ricepack_name: Option<String>,
}

#[derive(Clone, Debug)]
pub(crate) struct AppearanceBackup {
    theme: Theme,
    density: Density,
    layout_mode: LayoutMode,
    accent_hex: Option<String>,
    surface_hex: Option<String>,
    text_hex: Option<String>,
    font_scale: f32,
    ui_spacing: f32,
    chart_scale: f32,
    corner_radius: Option<u8>,
    table_row_height: Option<f32>,
    components: ComponentColors,
    custom_layout: Option<crate::layout::LayoutSpec>,
    color_mode: ColorMode,
}

impl Settings {
    /// Whether the desktop asks for a dark scheme (RicePack mode, then the portal value
    /// published by `system_scheme`, which also honours `RICEBOWL_COLOR_SCHEME`).
    pub fn prefers_dark(&self) -> bool {
        let scheme = crate::system_scheme::cached()
            .map(|dark| if dark { "prefer-dark" } else { "prefer-light" });
        self.color_mode.resolve(scheme)
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::System,
            language: Language::Auto,
            density: Density::Comfortable,
            sort_by: SortBy::Cpu,
            descending: true,
            refresh_ms: 1_500,
            low_overhead: false,
            tree_view: false,
            only_my_processes: false,
            show_kernel_threads: false,
            show_io_column: true,
            show_user_column: true,
            table_row_height: None,
            accent_hex: None,
            surface_hex: None,
            text_hex: None,
            layout_mode: LayoutMode::Auto,
            font_scale: 1.0,
            ui_spacing: 8.0,
            chart_scale: 1.0,
            corner_radius: None,
            fewer_details: false,
            components: ComponentColors::default(),
            startup_ricepack: None,
            custom_layout: None,
            color_mode: ColorMode::Auto,
            launch_theme_original: None,
            launch_ricepack_original: None,
            launch_ricepack_name: None,
        }
    }
}

impl Settings {
    /// Effective worker period without modifying the user's saved interval.
    /// The profile changes sampling cadence, not which monitors are enabled.
    pub(crate) fn effective_refresh_ms(&self) -> u64 {
        let interval = self.refresh_ms.clamp(500, 10_000);
        if self.low_overhead {
            interval.max(3_000)
        } else {
            interval
        }
    }

    pub(crate) fn record_ricepack_session(&mut self, name: &str) {
        if self.launch_ricepack_original.is_none() {
            self.launch_ricepack_original = Some(Box::new(AppearanceBackup {
                theme: self.theme,
                density: self.density,
                layout_mode: self.layout_mode,
                accent_hex: self.accent_hex.clone(),
                surface_hex: self.surface_hex.clone(),
                text_hex: self.text_hex.clone(),
                font_scale: self.font_scale,
                ui_spacing: self.ui_spacing,
                chart_scale: self.chart_scale,
                corner_radius: self.corner_radius,
                table_row_height: self.table_row_height,
                components: self.components.clone(),
                custom_layout: self.custom_layout.clone(),
                color_mode: self.color_mode,
            }));
        }
        self.launch_ricepack_name = Some(name.to_owned());
    }

    /// Restore the user's pre-pack appearance before applying a revised pack.
    /// Keep the backup so subsequent saves still persist the original design.
    pub(crate) fn reset_ricepack_appearance(&mut self) {
        if let Some(original) = &self.launch_ricepack_original {
            self.theme = original.theme;
            self.density = original.density;
            self.layout_mode = original.layout_mode;
            self.accent_hex.clone_from(&original.accent_hex);
            self.surface_hex.clone_from(&original.surface_hex);
            self.text_hex.clone_from(&original.text_hex);
            self.font_scale = original.font_scale;
            self.ui_spacing = original.ui_spacing;
            self.chart_scale = original.chart_scale;
            self.corner_radius = original.corner_radius;
            self.table_row_height = original.table_row_height;
            self.components.clone_from(&original.components);
            self.custom_layout.clone_from(&original.custom_layout);
            self.color_mode = original.color_mode;
        }
    }

    pub fn normalize(&mut self) {
        self.refresh_ms = self.refresh_ms.clamp(500, 10_000);
        if self
            .accent_hex
            .as_deref()
            .is_some_and(|hex| !is_hex_color(hex))
        {
            self.accent_hex = None;
        }
        for color in [&mut self.surface_hex, &mut self.text_hex] {
            if color.as_deref().is_some_and(|hex| !is_hex_color(hex)) {
                *color = None;
            }
        }
        self.font_scale = if self.font_scale.is_finite() {
            self.font_scale.clamp(0.8, 1.5)
        } else {
            1.0
        };
        self.ui_spacing = if self.ui_spacing.is_finite() {
            self.ui_spacing.clamp(3.0, 16.0)
        } else {
            8.0
        };
        self.chart_scale = if self.chart_scale.is_finite() {
            self.chart_scale.clamp(0.75, 1.5)
        } else {
            1.0
        };
        self.corner_radius = self.corner_radius.map(|radius| radius.min(16));
        self.table_row_height = self
            .table_row_height
            .filter(|value| value.is_finite())
            .map(|value| value.clamp(22.0, 48.0));
        self.components.normalize();
        // Pinned files must not depend on the launcher's working directory.
        self.startup_ricepack = self
            .startup_ricepack
            .take()
            .filter(|path| valid_startup_ricepack_path(path));
    }

    pub fn load() -> io::Result<Self> {
        let path = config_file()?;
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(err) => return Err(err),
        };
        let mut config: Self =
            toml::from_str(&text).map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
        config.normalize();
        Ok(config)
    }

    pub fn save(&self) -> io::Result<()> {
        let path = config_file()?;
        self.save_to(&path)
    }

    fn save_to(&self, path: &Path) -> io::Result<()> {
        let parent = path
            .parent()
            .ok_or_else(|| io::Error::other("invalid config path"))?;
        fs::create_dir_all(parent)?;
        let mut persistent = self.clone();
        if let Some(original) = &self.launch_ricepack_original {
            persistent.theme = original.theme;
            persistent.density = original.density;
            persistent.layout_mode = original.layout_mode;
            persistent.accent_hex.clone_from(&original.accent_hex);
            persistent.surface_hex.clone_from(&original.surface_hex);
            persistent.text_hex.clone_from(&original.text_hex);
            persistent.font_scale = original.font_scale;
            persistent.ui_spacing = original.ui_spacing;
            persistent.chart_scale = original.chart_scale;
            persistent.corner_radius = original.corner_radius;
            persistent.table_row_height = original.table_row_height;
            persistent.components.clone_from(&original.components);
        }
        if let Some(original) = self.launch_theme_original {
            persistent.theme = original;
        }
        let contents = toml::to_string_pretty(&persistent).map_err(io::Error::other)?;
        let identifier = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let temporary = parent.join(format!(".taskotto-{}-{identifier}.tmp", std::process::id()));
        let result = (|| {
            // A broken config must never be silently lost on the first change.
            match fs::read_to_string(path) {
                Ok(existing) if toml::from_str::<Self>(&existing).is_err() => {
                    let backup = parent.join(format!(
                        "config.invalid-{}-{identifier}.toml",
                        std::process::id()
                    ));
                    fs::copy(path, backup)?;
                }
                Ok(_) => {}
                Err(err) if err.kind() == io::ErrorKind::NotFound => {}
                Err(err) => return Err(err),
            }
            use std::io::Write;
            let mut options = fs::OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            let mut file = options.open(&temporary)?;
            file.write_all(contents.as_bytes())?;
            file.sync_all()?;
            fs::rename(&temporary, path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(temporary);
        }
        result
    }
}

/// Maps a RiceBowl recipe id to the matching look; unknown recipes say nothing.
pub fn theme_for_recipe(id: &str) -> Option<Theme> {
    match id {
        "win10" => Some(Theme::Windows10),
        "xp-luna-columns" | "xp-luna" => Some(Theme::XpLuna),
        "meridian" => Some(Theme::Macos),
        "phantom" => Some(Theme::Phantom),
        _ => None,
    }
}

/// Strictly parses the RiceBowl selection file and maps its `active` recipe.
pub(crate) fn theme_from_active_recipe(text: &str) -> Option<Theme> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    let id = value.as_object()?.get("active")?.as_str()?;
    let valid = (2..=32).contains(&id.len())
        && id.as_bytes()[0].is_ascii_lowercase()
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    if valid { theme_for_recipe(id) } else { None }
}

pub(crate) fn active_recipe_path() -> Option<PathBuf> {
    if let Some(base) = env::var_os("XDG_CONFIG_HOME").filter(|value| !value.is_empty()) {
        let base = PathBuf::from(base);
        if base.is_absolute() {
            return Some(base.join("ricebowl/recipes/.active-recipe"));
        }
    }
    let home = env::var_os("HOME")?;
    Some(PathBuf::from(home).join(".config/ricebowl/recipes/.active-recipe"))
}

/// Reads the selection file only if it is a private regular file of the
/// current user (no symlink, no group/other access, at most 2 KiB).
pub(crate) fn read_active_recipe_at(path: &Path) -> Option<String> {
    use std::io::Read;
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .ok()?;
    let meta = file.metadata().ok()?;
    // SAFETY: geteuid has no preconditions and cannot fail.
    let euid = unsafe { libc::geteuid() };
    if !meta.is_file() || meta.uid() != euid || meta.mode() & 0o077 != 0 || meta.len() > 2048 {
        return None;
    }
    let mut text = String::new();
    file.take(2049).read_to_string(&mut text).ok()?;
    (text.len() <= 2048).then_some(text)
}

/// Resolution for the `system` skin: explicit env first, then the live
/// RiceBowl selection file. Both sources are injectable for tests.
pub(crate) fn detect_theme_from(
    var: impl Fn(&str) -> Option<String>,
    read_active: impl Fn() -> Option<String>,
) -> Option<Theme> {
    // RiceBowl may opt in by exporting either of these when starting Taskotto.
    ["RICEBOWL_RICE", "RICEBOWL_THEME"]
        .iter()
        .find_map(|key| var(key).and_then(|value| Theme::parse(&value)))
        .or_else(|| read_active().as_deref().and_then(theme_from_active_recipe))
}

pub fn configured_theme() -> Option<Theme> {
    for key in ["RICEBOWL_RICE", "RICEBOWL_THEME"] {
        if let Ok(val) = env::var(key)
            && let Some(theme) = Theme::parse(&val)
        {
            return Some(theme);
        }
    }
    if let Some(active) = crate::active_theme::load()
        && let Some(theme) = Theme::parse(&active.base_theme)
    {
        return Some(theme);
    }
    detect_theme_from(
        |key| env::var(key).ok(),
        || read_active_recipe_at(&active_recipe_path()?),
    )
}

pub fn is_hex_color(text: &str) -> bool {
    text.len() == 7
        && text.starts_with('#')
        && text[1..].bytes().all(|byte| byte.is_ascii_hexdigit())
}

pub(crate) fn valid_startup_ricepack_path(path: &Path) -> bool {
    path.is_absolute()
        && path.as_os_str().len() <= 4_096
        && path.extension().is_some_and(|ext| ext == "toml")
}

pub fn config_file() -> io::Result<PathBuf> {
    if let Some(base) = env::var_os("XDG_CONFIG_HOME").filter(|value| !value.is_empty()) {
        let base = PathBuf::from(base);
        if base.is_absolute() {
            return Ok(base.join("taskotto/config.toml"));
        }
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "XDG_CONFIG_HOME must be absolute",
        ));
    }
    let home = env::var_os("HOME")
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "HOME is not set"))?;
    Ok(PathBuf::from(home).join(".config/taskotto/config.toml"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ricebowl_theme_aliases() {
        assert_eq!(Theme::parse("xp-luna"), Some(Theme::XpLuna));
        assert_eq!(Theme::parse("Frutiger_Aero"), Some(Theme::FrutigerAero));
        assert_eq!(Theme::parse("unknown"), None);
    }

    #[test]
    fn invalid_settings_are_clamped() {
        let mut config = Settings {
            refresh_ms: 1,
            accent_hex: Some("#nope".into()),
            surface_hex: Some("wrong".into()),
            font_scale: f32::INFINITY,
            ui_spacing: -100.0,
            chart_scale: f32::NAN,
            corner_radius: Some(255),
            table_row_height: Some(f32::NEG_INFINITY),
            components: ComponentColors {
                control: Some("invalid".into()),
                ..ComponentColors::default()
            },
            startup_ricepack: Some(PathBuf::from("relative/rice.toml")),
            ..Settings::default()
        };
        config.normalize();
        assert_eq!(config.refresh_ms, 500);
        assert!(config.accent_hex.is_none());
        assert!(config.surface_hex.is_none());
        assert_eq!(config.font_scale, 1.0);
        assert_eq!(config.ui_spacing, 3.0);
        assert_eq!(config.chart_scale, 1.0);
        assert_eq!(config.corner_radius, Some(16));
        assert!(config.table_row_height.is_none());
        assert!(config.components.control.is_none());
        assert!(config.startup_ricepack.is_none());
    }

    #[test]
    fn toml_settings_roundtrip() {
        let config = Settings {
            startup_ricepack: Some(PathBuf::from("/home/test/ricepacks/dashboard.toml")),
            ..Settings::default()
        };
        let encoded = toml::to_string(&config).unwrap();
        let decoded: Settings = toml::from_str(&encoded).unwrap();
        assert_eq!(decoded.refresh_ms, config.refresh_ms);
        assert_eq!(decoded.theme, config.theme);
        assert_eq!(decoded.startup_ricepack, config.startup_ricepack);
        let mut wrong_extension = decoded;
        wrong_extension.startup_ricepack = Some(PathBuf::from("/tmp/dashboard.sh"));
        wrong_extension.normalize();
        assert!(wrong_extension.startup_ricepack.is_none());
    }

    #[test]
    fn low_overhead_profile_clamps_effective_period_without_changing_preferences() {
        let mut settings = Settings::default();
        assert_eq!(settings.effective_refresh_ms(), 1_500);
        settings.low_overhead = true;
        assert_eq!(settings.effective_refresh_ms(), 3_000);
        settings.refresh_ms = 5_000;
        assert_eq!(settings.effective_refresh_ms(), 5_000);
        settings.refresh_ms = 500;
        assert_eq!(settings.effective_refresh_ms(), 3_000);
        let saved = toml::to_string(&settings).unwrap();
        let mut loaded: Settings = toml::from_str(&saved).unwrap();
        assert!(loaded.low_overhead);
        assert_eq!(loaded.refresh_ms, 500);
        loaded.low_overhead = false;
        assert_eq!(loaded.effective_refresh_ms(), 500);
        let legacy: Settings = toml::from_str("refresh_ms = 1200").unwrap();
        assert!(!legacy.low_overhead);
        assert_eq!(legacy.effective_refresh_ms(), 1200);
    }

    #[test]
    fn old_settings_are_backward_compatible() {
        let old = "theme = 'windows7'\nrefresh_ms = 3000\n";
        let settings: Settings = toml::from_str(old).unwrap();
        assert_eq!(
            settings.layout_mode.resolve(settings.theme),
            LayoutMode::TopTabs
        );
        assert_eq!(settings.font_scale, 1.0);
        assert_eq!(settings.chart_scale, 1.0);
    }

    #[test]
    fn chart_scale_is_bounded_for_saved_preferences() {
        let mut settings = Settings {
            chart_scale: 8.0,
            ..Settings::default()
        };
        settings.normalize();
        assert_eq!(settings.chart_scale, 1.5);
        settings.chart_scale = -1.0;
        settings.normalize();
        assert_eq!(settings.chart_scale, 0.75);
    }

    #[test]
    fn session_theme_does_not_overwrite_persistent_preference() {
        let test_dir = std::env::temp_dir().join(format!(
            "taskotto-theme-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&test_dir).unwrap();
        let path = test_dir.join("config.toml");
        let config = Settings {
            theme: Theme::XpLuna,
            launch_theme_original: Some(Theme::Windows10),
            ..Settings::default()
        };
        config.save_to(&path).unwrap();
        let loaded: Settings = toml::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(loaded.theme, Theme::Windows10);
        assert!(loaded.launch_theme_original.is_none());
        fs::remove_file(&path).unwrap();
        fs::remove_dir(&test_dir).unwrap();
    }

    #[test]
    fn ricepack_appearance_is_session_only_but_monitor_settings_are_saved() {
        let test_dir = std::env::temp_dir().join(format!(
            "taskotto-ricepack-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&test_dir).unwrap();
        let path = test_dir.join("config.toml");
        let mut config = Settings {
            theme: Theme::Windows10,
            accent_hex: Some("#2277CC".into()),
            components: ComponentColors {
                border: Some("#123456".into()),
                ..ComponentColors::default()
            },
            layout_mode: LayoutMode::Sidebar,
            chart_scale: 1.2,
            refresh_ms: 3_000,
            startup_ricepack: Some(PathBuf::from("/home/test/ricepacks/dashboard.toml")),
            ..Settings::default()
        };
        crate::ricepack::RicePack::from_toml(include_str!("../examples/ricepacks/sea-glass.toml"))
            .unwrap()
            .apply(&mut config);
        config.refresh_ms = 5_000;
        config.save_to(&path).unwrap();
        let loaded: Settings = toml::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(loaded.theme, Theme::Windows10);
        assert_eq!(loaded.layout_mode, LayoutMode::Sidebar);
        assert_eq!(loaded.chart_scale, 1.2);
        assert_eq!(loaded.accent_hex.as_deref(), Some("#2277CC"));
        assert_eq!(loaded.components.border.as_deref(), Some("#123456"));
        assert!(loaded.components.selection.is_none());
        assert_eq!(loaded.refresh_ms, 5_000);
        assert_eq!(loaded.startup_ricepack, config.startup_ricepack);
        assert!(loaded.launch_ricepack_name.is_none());
        fs::remove_file(path).unwrap();
        fs::remove_dir(test_dir).unwrap();
    }

    #[test]
    fn invalid_existing_config_is_backed_up_before_save() {
        let test_dir = std::env::temp_dir().join(format!(
            "taskotto-config-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&test_dir).unwrap();
        let path = test_dir.join("config.toml");
        fs::write(&path, "[broken\n").unwrap();
        Settings::default().save_to(&path).unwrap();
        let backups = fs::read_dir(&test_dir)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|file| {
                file.file_name()
                    .to_string_lossy()
                    .starts_with("config.invalid-")
            })
            .collect::<Vec<_>>();
        assert_eq!(backups.len(), 1);
        assert_eq!(fs::read_to_string(backups[0].path()).unwrap(), "[broken\n");
        assert!(toml::from_str::<Settings>(&fs::read_to_string(&path).unwrap()).is_ok());
        fs::remove_file(&path).unwrap();
        fs::remove_file(backups[0].path()).unwrap();
        fs::remove_dir(&test_dir).unwrap();
    }
}

#[cfg(test)]
mod offered_tests {
    use super::Theme;

    #[test]
    fn only_released_rices_are_offered_and_all_remain_known() {
        assert_eq!(
            Theme::OFFERED,
            [
                Theme::System,
                Theme::XpLuna,
                Theme::Windows10,
                Theme::Macos,
                Theme::Phantom
            ]
        );
        for theme in Theme::OFFERED {
            assert!(Theme::ALL.contains(&theme));
        }
    }
}

#[cfg(test)]
mod active_recipe_tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn json(active: &str) -> String {
        format!(r#"{{"schema_version":2,"active":"{active}","previous":"phantom"}}"#)
    }

    fn dir(tag: &str) -> PathBuf {
        let dir = env::temp_dir().join(format!(
            "taskotto-active-{tag}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        dir
    }

    #[test]
    fn phantom_parses_labels_and_roundtrips() {
        for name in ["phantom", "Noir", "noir_comic"] {
            assert_eq!(Theme::parse(name), Some(Theme::Phantom), "{name}");
        }
        assert_eq!(Theme::Phantom.label(), "Phantom");
        assert!(Theme::OFFERED.contains(&Theme::Phantom));
        let settings = Settings {
            theme: Theme::Phantom,
            ..Settings::default()
        };
        let text = toml::to_string(&settings).unwrap();
        assert!(text.contains("theme = \"phantom\""));
        let back: Settings = toml::from_str(&text).unwrap();
        assert_eq!(back.theme, Theme::Phantom);
    }

    #[test]
    fn recipe_ids_map_to_looks() {
        for (id, theme) in [
            ("phantom", Theme::Phantom),
            ("win10", Theme::Windows10),
            ("xp-luna", Theme::XpLuna),
            ("xp-luna-columns", Theme::XpLuna),
            ("meridian", Theme::Macos),
        ] {
            assert_eq!(theme_from_active_recipe(&json(id)), Some(theme), "{id}");
        }
        assert_eq!(theme_from_active_recipe(&json("other")), None);
        assert_eq!(theme_from_active_recipe(&json("Phantom")), None);
        assert_eq!(theme_from_active_recipe("{\"active\":1}"), None);
        assert_eq!(theme_from_active_recipe("not json"), None);
    }

    #[test]
    fn env_beats_file_and_file_is_the_live_source() {
        let file = || Some(json("phantom"));
        assert_eq!(detect_theme_from(|_| None, file), Some(Theme::Phantom));
        let env = |key: &str| (key == "RICEBOWL_RICE").then(|| "win10".to_string());
        assert_eq!(detect_theme_from(env, file), Some(Theme::Windows10));
        assert_eq!(detect_theme_from(|_| None, || None), None);
        assert_eq!(detect_theme_from(|_| None, || Some(json("zzz"))), None);
    }

    #[test]
    fn unsafe_files_are_ignored() {
        let dir = dir("files");
        let ok = dir.join("ok");
        fs::write(&ok, json("phantom")).unwrap();
        fs::set_permissions(&ok, fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(
            read_active_recipe_at(&ok)
                .as_deref()
                .and_then(theme_from_active_recipe),
            Some(Theme::Phantom)
        );
        let open = dir.join("open");
        fs::write(&open, json("phantom")).unwrap();
        fs::set_permissions(&open, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(read_active_recipe_at(&open).is_none());
        let big = dir.join("big");
        fs::write(&big, format!("{}{}", json("phantom"), " ".repeat(3000))).unwrap();
        fs::set_permissions(&big, fs::Permissions::from_mode(0o600)).unwrap();
        assert!(read_active_recipe_at(&big).is_none());
        let link = dir.join("link");
        std::os::unix::fs::symlink(&ok, &link).unwrap();
        assert!(read_active_recipe_at(&link).is_none());
        assert!(read_active_recipe_at(&dir.join("missing")).is_none());
        let _ = fs::remove_dir_all(dir);
    }
}
