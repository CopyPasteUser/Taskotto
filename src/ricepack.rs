//! Declarative, untrusted, *data-only* Taskotto appearance packs.
//!
//! RiceBowl and generative tools can select an existing client layout and
//! override its supported tokens without loading executable code or assets.
use crate::config::{
    ColorMode, ComponentColors, Density, LayoutMode, Settings, Theme, is_hex_color,
};
use crate::layout::LayoutSpec;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

const MAX_RICEPACK_BYTES: u64 = 64 * 1024;
pub const FORMAT_VERSION: u32 = 1;
const MAX_LIBRARY_ENTRIES: usize = 128;

#[derive(Clone, Debug)]
pub struct LibraryEntry {
    pub path: PathBuf,
    pub name: String,
    pub error: Option<String>,
}

/// User-owned, non-recursive pack library. No RiceBowl installation is needed.
pub fn library_dir() -> io::Result<PathBuf> {
    Ok(crate::config::config_file()?
        .parent()
        .ok_or_else(|| io::Error::other("invalid Taskotto config directory"))?
        .join("ricepacks"))
}

/// Enumerate at most 128 files, including broken packs with a visible error.
/// Symlinks and non-TOML files are ignored, and all file reads stay bounded.
pub fn discover_in(dir: &Path) -> io::Result<Vec<LibraryEntry>> {
    let iter = match fs::read_dir(dir) {
        Ok(iter) => iter,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut entries = Vec::new();
    for entry in iter {
        let entry = entry?;
        if !entry.file_type()?.is_file() || entry.path().extension().is_none_or(|ext| ext != "toml")
        {
            continue;
        }
        if entries.len() == MAX_LIBRARY_ENTRIES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "RicePack library exceeds 128 TOML files",
            ));
        }
        let path = entry.path();
        let (name, error) = match RicePack::load(&path) {
            Ok(pack) => (pack.name, None),
            Err(error) => (
                entry.file_name().to_string_lossy().into_owned(),
                Some(error.to_string()),
            ),
        };
        entries.push(LibraryEntry { path, name, error });
    }
    entries.sort_by(|a, b| a.name.cmp(&b.name).then(a.path.cmp(&b.path)));
    Ok(entries)
}

/// Import validated data, never overwrite an existing design or follow a
/// destination symlink. Reserve suffixes if two packs share the same name.
pub fn import_into(pack: &RicePack, dir: &Path) -> io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let slug: String = pack
        .name
        .chars()
        .filter_map(|character| {
            if character.is_ascii_alphanumeric() {
                Some(character.to_ascii_lowercase())
            } else if character == ' ' || character == '-' || character == '_' {
                Some('-')
            } else {
                None
            }
        })
        .take(48)
        .collect();
    let slug = slug.trim_matches('-');
    let slug = if slug.is_empty() { "design" } else { slug };
    for index in 1..=999 {
        let name = if index == 1 {
            format!("{slug}.toml")
        } else {
            format!("{slug}-{index}.toml")
        };
        let path = dir.join(name);
        match pack.write_new(&path) {
            Ok(()) => return Ok(path),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "RicePack library has no available name for this design",
    ))
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RicePack {
    pub format_version: u32,
    pub name: String,
    pub base_theme: Theme,
    #[serde(default)]
    pub appearance: Appearance,
    #[serde(default, skip_serializing_if = "ComponentColors::is_empty")]
    pub components: ComponentColors,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<LayoutSpec>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Appearance {
    pub accent: Option<String>,
    pub surface: Option<String>,
    pub text: Option<String>,
    pub density: Option<Density>,
    pub navigation: Option<LayoutMode>,
    pub font_scale: Option<f32>,
    pub spacing: Option<f32>,
    pub chart_scale: Option<f32>,
    pub corner_radius: Option<u8>,
    pub row_height: Option<f32>,
    /// "light", "dark" or "auto" (follow RICEBOWL_COLOR_SCHEME). Only the
    /// Windows 10 and macOS looks have a dark variant.
    pub mode: Option<ColorMode>,
}

impl RicePack {
    pub fn from_settings(settings: &Settings) -> Self {
        Self {
            format_version: FORMAT_VERSION,
            name: format!("{} Custom", settings.theme.label()),
            base_theme: settings.theme,
            appearance: Appearance {
                accent: settings.accent_hex.clone(),
                surface: settings.surface_hex.clone(),
                text: settings.text_hex.clone(),
                density: Some(settings.density),
                navigation: Some(settings.layout_mode),
                font_scale: Some(settings.font_scale),
                spacing: Some(settings.ui_spacing),
                chart_scale: Some(settings.chart_scale),
                corner_radius: settings.corner_radius,
                row_height: settings.table_row_height,
                mode: (settings.color_mode != ColorMode::Auto).then_some(settings.color_mode),
            },
            components: settings.components.clone(),
            layout: settings.custom_layout.clone(),
        }
    }

    /// Export only to a new path; never truncate an existing user's design.
    pub fn write_new(&self, path: &Path) -> io::Result<()> {
        let contents = toml::to_string_pretty(self).map_err(io::Error::other)?;
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(path)?;
        let result = file
            .write_all(contents.as_bytes())
            .and_then(|()| file.sync_all());
        if result.is_err() {
            let _ = std::fs::remove_file(path);
        }
        result
    }

    pub fn from_toml(source: &str) -> Result<Self, String> {
        // Diagnose incompatible schemas before unknown future widget keys
        // obscure the format error. Never silently migrate untrusted packs.
        let root: toml::Table = toml::from_str(source).map_err(|err| err.to_string())?;
        match root.get("format_version") {
            Some(toml::Value::Integer(version)) if *version == i64::from(FORMAT_VERSION) => {}
            Some(toml::Value::Integer(version)) => {
                return Err(format!(
                    "unsupported RicePack format_version {version}; this Taskotto supports format {FORMAT_VERSION}. No automatic migration is performed; re-export with a compatible Taskotto version"
                ));
            }
            Some(_) => {
                return Err("RicePack format_version must be the integer 1".into());
            }
            None => {
                return Err("RicePack has no format_version; expected format_version = 1. Re-export a compatible RicePack before importing".into());
            }
        }
        let pack: Self = toml::from_str(source).map_err(|err| err.to_string())?;
        if pack.format_version != FORMAT_VERSION {
            return Err(format!(
                "unsupported RicePack format_version {}; expected {FORMAT_VERSION}",
                pack.format_version
            ));
        }
        if pack.name.trim().is_empty()
            || pack.name.chars().count() > 64
            || pack.name.chars().any(char::is_control)
        {
            return Err("RicePack name must be 1–64 printable characters".to_owned());
        }
        for (label, value) in [
            ("accent", &pack.appearance.accent),
            ("surface", &pack.appearance.surface),
            ("text", &pack.appearance.text),
        ] {
            if value.as_deref().is_some_and(|value| !is_hex_color(value)) {
                return Err(format!("appearance.{label} must be #RRGGBB"));
            }
        }
        for (label, value, min, max) in [
            ("font_scale", pack.appearance.font_scale, 0.8, 1.5),
            ("spacing", pack.appearance.spacing, 3.0, 16.0),
            ("chart_scale", pack.appearance.chart_scale, 0.75, 1.5),
            ("row_height", pack.appearance.row_height, 22.0, 48.0),
        ] {
            if value.is_some_and(|value| !value.is_finite() || !(min..=max).contains(&value)) {
                return Err(format!(
                    "appearance.{label} must be between {min} and {max}"
                ));
            }
        }
        if pack
            .appearance
            .corner_radius
            .is_some_and(|value| value > 16)
        {
            return Err("appearance.corner_radius must be between 0 and 16".to_owned());
        }
        pack.components.validate()?;
        if let Some(layout) = &pack.layout {
            layout.validate()?;
        }
        Ok(pack)
    }

    pub fn load(path: &Path) -> io::Result<Self> {
        let file = File::open(path)?;
        let mut reader = file.take(MAX_RICEPACK_BYTES + 1);
        let mut source = String::new();
        reader.read_to_string(&mut source)?;
        if source.len() as u64 > MAX_RICEPACK_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "RicePack exceeds 64 KiB",
            ));
        }
        Self::from_toml(&source).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
    }

    /// Apply a temporary design. Other user preferences keep their persistence.
    pub fn apply(&self, settings: &mut Settings) {
        settings.record_ricepack_session(&self.name);
        settings.theme = self.base_theme;
        let appearance = &self.appearance;
        if let Some(value) = &appearance.accent {
            settings.accent_hex = Some(value.clone());
        }
        if let Some(value) = &appearance.surface {
            settings.surface_hex = Some(value.clone());
        }
        if let Some(value) = &appearance.text {
            settings.text_hex = Some(value.clone());
        }
        if let Some(value) = appearance.density {
            settings.density = value;
        }
        if let Some(value) = appearance.navigation {
            settings.layout_mode = value;
        }
        if let Some(value) = appearance.font_scale {
            settings.font_scale = value;
        }
        if let Some(value) = appearance.spacing {
            settings.ui_spacing = value;
        }
        if let Some(value) = appearance.chart_scale {
            settings.chart_scale = value;
        }
        if let Some(value) = appearance.corner_radius {
            settings.corner_radius = Some(value);
        }
        if let Some(value) = appearance.row_height {
            settings.table_row_height = Some(value);
        }
        if let Some(value) = appearance.mode {
            settings.color_mode = value;
        }
        settings.components.overlay(&self.components);
        settings.custom_layout = self.layout.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = include_str!("../examples/ricepacks/sea-glass.toml");

    #[test]
    fn declarative_layout_roundtrips_without_persisting_into_user_preferences() {
        let source = include_str!("../examples/ricepacks/diagnostic-studio.toml");
        let pack = RicePack::from_toml(source).expect("original two-page data layout is valid");
        assert_eq!(pack.layout.as_ref().unwrap().pages.len(), 2);
        let layout = pack.layout.as_ref().unwrap();
        assert_eq!(layout.compact_below, Some(720));
        assert_eq!(layout.pages[0].compact_widgets.len(), 6);
        assert_eq!(layout.pages[1].compact_widgets.len(), 4);
        let mut settings = Settings {
            refresh_ms: 5_000,
            ..Settings::default()
        };
        pack.apply(&mut settings);
        assert!(settings.custom_layout.is_some());
        assert_eq!(settings.refresh_ms, 5_000);
        assert!(!toml::to_string(&settings).unwrap().contains("layout.pages"));
        let exported = RicePack::from_settings(&settings);
        let encoded = toml::to_string_pretty(&exported).unwrap();
        assert_eq!(RicePack::from_toml(&encoded).unwrap().layout, pack.layout);
        settings.reset_ricepack_appearance();
        assert!(settings.custom_layout.is_none());

        let malicious = source.replace("binding = \"cpu-percent\"", "binding = \"run-command\"");
        assert!(RicePack::from_toml(&malicious).is_err());
        let unknown = source.replace("kind = \"heading\"", "kind = \"script\"");
        assert!(RicePack::from_toml(&unknown).is_err());
        let unsafe_breakpoint = source.replace("compact_below = 720", "compact_below = 400");
        assert!(RicePack::from_toml(&unsafe_breakpoint).is_err());
        let unknown_compact = source.replace(
            "text = \"Compact system pulse\"",
            "text = \"Okay\"\nscript = \"sudo rm\"",
        );
        assert!(RicePack::from_toml(&unknown_compact).is_err());
        let future = source
            .replace("format_version = 1", "format_version = 2")
            .replace(
                "compact_below = 720",
                "experimental_widget_scripting = true",
            );
        let error = RicePack::from_toml(&future).unwrap_err();
        assert!(error.contains("unsupported RicePack format_version 2"));
        assert!(error.contains("No automatic migration"));
        assert!(
            RicePack::from_toml(&source.replace("format_version = 1", "format_version = '1'"))
                .unwrap_err()
                .contains("must be the integer 1")
        );
        assert!(
            RicePack::from_toml(&source.replace("format_version = 1", ""))
                .unwrap_err()
                .contains("no format_version")
        );
    }

    #[test]
    fn library_import_discovers_packs_and_never_overwrites() {
        let directory = std::env::temp_dir().join(format!(
            "taskotto-ricepack-library-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let pack = RicePack::from_toml(SAMPLE).unwrap();
        assert!(discover_in(&directory).unwrap().is_empty());
        let first = import_into(&pack, &directory).unwrap();
        let second = import_into(&pack, &directory).unwrap();
        assert_ne!(first, second);
        assert_eq!(RicePack::load(&first).unwrap(), pack);
        fs::write(directory.join("invalid.toml"), "arbitrary = 1").unwrap();
        fs::write(directory.join("not-a-pack.txt"), "ignored").unwrap();
        let entries = discover_in(&directory).unwrap();
        assert_eq!(entries.len(), 3);
        assert_eq!(
            entries.iter().filter(|entry| entry.error.is_some()).count(),
            1
        );
        assert_eq!(RicePack::load(&second).unwrap(), pack);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn example_pack_parses_and_applies_without_changing_monitoring_options() {
        let pack = RicePack::from_toml(SAMPLE).unwrap();
        let mut settings = Settings {
            refresh_ms: 5_000,
            theme: Theme::XpLuna,
            ..Settings::default()
        };
        pack.apply(&mut settings);
        assert_eq!(settings.theme, Theme::FrutigerAero);
        assert_eq!(settings.layout_mode, LayoutMode::TopTabs);
        assert_eq!(settings.accent_hex.as_deref(), Some("#159DA4"));
        assert_eq!(settings.refresh_ms, 5_000);
        assert_eq!(settings.launch_ricepack_name.as_deref(), Some("Sea Glass"));
        assert_eq!(settings.components.control.as_deref(), Some("#D4F2EC"));
        assert_eq!(settings.components.selection.as_deref(), Some("#148E94"));
        let style = crate::theme::ThemeStyle::from_settings(&settings);
        assert_eq!(style.accent, eframe::egui::Color32::from_rgb(21, 157, 164));
    }

    #[test]
    fn invalid_pack_is_rejected_not_silently_clamped() {
        for source in [
            SAMPLE.replace("format_version = 1", "format_version = 2"),
            SAMPLE.replace("#159DA4", "#not-hex"),
            SAMPLE.replace("font_scale = 1.05", "font_scale = 500"),
            SAMPLE.replace("font_scale = 1.05", "font_scale = 1.05\nchart_scale = 9"),
            SAMPLE.replace("Sea Glass", ""),
            SAMPLE.replace("#B6EAE0", "#bad"),
            SAMPLE.replace(
                "selection = \"#148E94\"",
                "selection = \"#148E94\"\nunknown = \"#FFFFFF\"",
            ),
            format!("{SAMPLE}\nunknown = true"),
        ] {
            assert!(RicePack::from_toml(&source).is_err(), "{source}");
        }
    }

    #[test]
    fn chart_scale_is_optional_for_old_packs_and_strict_for_new_packs() {
        let old = RicePack::from_toml(SAMPLE).unwrap();
        assert_eq!(old.appearance.chart_scale, None);
        let custom = SAMPLE.replace("font_scale = 1.05", "font_scale = 1.05\nchart_scale = 1.25");
        let pack = RicePack::from_toml(&custom).unwrap();
        let mut settings = Settings::default();
        pack.apply(&mut settings);
        assert_eq!(settings.chart_scale, 1.25);
        assert!(RicePack::from_toml(&custom.replace("1.25", "nan")).is_err());
    }

    #[test]
    fn oversized_ricepack_is_rejected_before_parsing() {
        use std::time::{SystemTime, UNIX_EPOCH};
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "taskotto-oversized-ricepack-{}-{nonce}.toml",
            std::process::id()
        ));
        std::fs::write(&path, vec![b' '; MAX_RICEPACK_BYTES as usize + 1]).unwrap();
        let error = RicePack::load(&path).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(error.to_string().contains("64 KiB"));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn exported_settings_roundtrip_through_the_versioned_pack_schema() {
        let settings = Settings {
            theme: Theme::Windows7,
            accent_hex: Some("#123ABC".into()),
            layout_mode: LayoutMode::Sidebar,
            ui_spacing: 11.0,
            chart_scale: 1.3,
            components: ComponentColors {
                control: Some("#C0FFEE".into()),
                ..ComponentColors::default()
            },
            ..Settings::default()
        };
        let pack = RicePack::from_settings(&settings);
        let text = toml::to_string_pretty(&pack).unwrap();
        let loaded = RicePack::from_toml(&text).unwrap();
        assert_eq!(loaded.base_theme, Theme::Windows7);
        assert_eq!(loaded.appearance.accent.as_deref(), Some("#123ABC"));
        assert_eq!(loaded.appearance.navigation, Some(LayoutMode::Sidebar));
        assert_eq!(loaded.appearance.spacing, Some(11.0));
        assert_eq!(loaded.appearance.chart_scale, Some(1.3));
        assert_eq!(loaded.components.control.as_deref(), Some("#C0FFEE"));
        let mut restored = Settings::default();
        loaded.apply(&mut restored);
        assert_eq!(restored.theme, settings.theme);
        assert_eq!(restored.accent_hex, settings.accent_hex);
        assert_eq!(restored.chart_scale, settings.chart_scale);
        assert_eq!(restored.components, settings.components);
    }

    const MODE_PACK: &str = "format_version = 1\nname = \"Dark Ten\"\nbase_theme = \"windows10\"\n[appearance]\nmode = \"dark\"\n";

    #[test]
    fn appearance_mode_parses_and_rejects_unknown_values() {
        for (value, expected) in [
            ("light", ColorMode::Light),
            ("dark", ColorMode::Dark),
            ("auto", ColorMode::Auto),
        ] {
            let source = MODE_PACK.replace("\"dark\"\n", &format!("\"{value}\"\n"));
            let pack = RicePack::from_toml(&source).expect(value);
            assert_eq!(pack.appearance.mode, Some(expected));
        }
        assert!(
            RicePack::from_toml(&MODE_PACK.replace("mode = \"dark\"", "mode = \"night\"")).is_err()
        );
        assert!(RicePack::from_toml(&MODE_PACK.replace("mode = \"dark\"", "mode = true")).is_err());
        let missing = MODE_PACK.replace("mode = \"dark\"\n", "");
        assert_eq!(RicePack::from_toml(&missing).unwrap().appearance.mode, None);
    }

    #[test]
    fn appearance_mode_is_session_only_and_reset_by_reload() {
        let dark = RicePack::from_toml(MODE_PACK).unwrap();
        let plain = RicePack::from_toml(&MODE_PACK.replace("mode = \"dark\"\n", "")).unwrap();
        let mut settings = Settings::default();
        assert_eq!(settings.color_mode, ColorMode::Auto);
        dark.apply(&mut settings);
        assert_eq!(settings.color_mode, ColorMode::Dark);
        assert!(settings.prefers_dark());
        // The user's saved preferences never contain the session mode.
        assert!(!toml::to_string(&settings).unwrap().contains("dark"));
        // A live reload resets and applies the changed pack without restart.
        settings.reset_ricepack_appearance();
        plain.apply(&mut settings);
        assert_eq!(settings.color_mode, ColorMode::Auto);
        let light = RicePack::from_toml(&MODE_PACK.replace("dark", "light")).unwrap();
        settings.reset_ricepack_appearance();
        light.apply(&mut settings);
        assert!(!settings.prefers_dark());
        // The exported design keeps the explicit mode and roundtrips.
        let exported = RicePack::from_settings(&settings);
        assert_eq!(exported.appearance.mode, Some(ColorMode::Light));
        let encoded = toml::to_string_pretty(&exported).unwrap();
        assert_eq!(
            RicePack::from_toml(&encoded).unwrap().appearance.mode,
            Some(ColorMode::Light)
        );
    }
}
