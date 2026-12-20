//! Data-driven UI tokens. RiceBowl or a generated theme can write these
//! settings as TOML without patching application widgets.
use crate::config::{Density, Settings, Theme};
use eframe::egui::{self, Color32, FontId, TextStyle, Vec2};

#[derive(Clone, Debug)]
pub struct ThemeStyle {
    pub accent: Color32,
    pub surface: Color32,
    pub text: Color32,
    pub dark: bool,
    pub rounding: u8,
    pub spacing: f32,
    pub font_scale: f32,
}

/// Parsed optional semantic RicePack colors for custom-drawn rice widgets.
/// `None` intentionally preserves each preset's original surface, rather than
/// globally replacing historical artwork with a generic UI appearance.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ComponentPaint {
    pub control: Option<Color32>,
    pub hover: Option<Color32>,
    pub border: Option<Color32>,
    pub table: Option<Color32>,
    pub selection: Option<Color32>,
    /// Windows 10 / macOS skins only: use their dark palette as fallback.
    pub dark: bool,
}

impl ComponentPaint {
    pub fn from_settings(settings: &Settings) -> Self {
        let components = &settings.components;
        Self {
            control: components.control.as_deref().and_then(parse_hex),
            hover: components.hover.as_deref().and_then(parse_hex),
            border: components.border.as_deref().and_then(parse_hex),
            table: components.table.as_deref().and_then(parse_hex),
            selection: components.selection.as_deref().and_then(parse_hex),
            dark: ThemeStyle::skin_dark(settings),
        }
    }

    /// Palette of the Windows 10 look (light values equal the old constants).
    pub fn ten(self) -> TenPalette {
        ten_palette(self.dark)
    }
    /// Palette of the macOS Activity Monitor look.
    pub fn mac(self) -> MacPalette {
        mac_palette(self.dark)
    }

    pub fn control(self, fallback: Color32) -> Color32 {
        self.control.unwrap_or(fallback)
    }
    pub fn hover(self, fallback: Color32) -> Color32 {
        self.hover.unwrap_or(fallback)
    }
    pub fn border(self, fallback: Color32) -> Color32 {
        self.border.unwrap_or(fallback)
    }
    pub fn table(self, fallback: Color32) -> Color32 {
        self.table.unwrap_or(fallback)
    }
    pub fn selection(self, fallback: Color32) -> Color32 {
        self.selection.unwrap_or(fallback)
    }
    pub fn on_table(self, original_ink: Color32) -> Color32 {
        self.table.map(readable_text).unwrap_or(original_ink)
    }
    pub fn on_control(self, fallback_fill: Color32, original_ink: Color32) -> Color32 {
        self.control
            .map(|_| readable_text(self.control(fallback_fill)))
            .unwrap_or(original_ink)
    }
    pub fn on_selection(self, fallback_fill: Color32, original_ink: Color32) -> Color32 {
        self.selection
            .map(|_| readable_text(self.selection(fallback_fill)))
            .unwrap_or(original_ink)
    }
}

impl ThemeStyle {
    /// Only the Windows 10 and macOS looks have a dark variant; XP Luna and
    /// the other historical skins stay light whatever the desktop prefers.
    pub(crate) fn skin_dark(settings: &Settings) -> bool {
        match settings.theme {
            Theme::Windows10 | Theme::Macos | Theme::Phantom => {
                match settings.surface_hex.as_deref().and_then(parse_hex) {
                    Some(surface) => luminance(surface) < 0.18,
                    None => settings.prefers_dark(),
                }
            }
            _ => false,
        }
    }

    pub fn from_settings(settings: &Settings) -> Self {
        let skin_dark = matches!(
            settings.theme,
            Theme::Windows10 | Theme::Macos | Theme::Phantom
        ) && Self::skin_dark(settings);
        let (dark, surface, text, accent, rounding) = match settings.theme {
            Theme::Windows10 if skin_dark => {
                (true, (32, 32, 32), (255, 255, 255), (0, 120, 215), 0)
            }
            Theme::Phantom if skin_dark => (true, (10, 10, 12), (255, 255, 255), (217, 4, 22), 0),
            Theme::Phantom => (false, (245, 245, 245), (10, 10, 12), (217, 4, 22), 0),
            Theme::Macos if skin_dark => (true, (30, 30, 30), (230, 230, 230), (10, 132, 255), 9),
            Theme::System => (true, (25, 36, 51), (231, 237, 247), (130, 180, 255), 8),
            Theme::Windows98 => (false, (192, 192, 192), (0, 0, 0), (0, 0, 128), 0),
            Theme::XpLuna => (false, (236, 233, 216), (29, 29, 29), (42, 99, 198), 0),
            Theme::Windows7 => (false, (222, 238, 248), (29, 44, 65), (43, 138, 195), 6),
            Theme::Windows10 => (false, (250, 250, 250), (32, 32, 32), (0, 120, 215), 0),
            Theme::FrutigerAero => (false, (226, 243, 238), (23, 57, 48), (37, 149, 114), 9),
            Theme::Chromeos => (false, (246, 248, 252), (35, 49, 65), (25, 103, 210), 12),
            Theme::Macos => (false, (241, 242, 245), (34, 37, 44), (24, 118, 238), 9),
        };
        let default_surface = rgb(surface);
        let custom_surface = settings.surface_hex.as_deref().and_then(parse_hex);
        let surface = custom_surface.unwrap_or(default_surface);
        // Generated ricepacks may switch light/dark regardless of preset name.
        let dark = if custom_surface.is_some() {
            luminance(surface) < 0.18
        } else {
            dark
        };
        let requested_text = settings
            .text_hex
            .as_deref()
            .and_then(parse_hex)
            .unwrap_or_else(|| rgb(text));
        // User-generated palettes may otherwise create unreadable dialogs.
        let text = if contrast_ratio(requested_text, surface) >= 4.5 {
            requested_text
        } else {
            readable_text(surface)
        };
        let accent = settings
            .accent_hex
            .as_deref()
            .and_then(parse_hex)
            .unwrap_or_else(|| rgb(accent));
        Self {
            accent,
            surface,
            text,
            dark,
            rounding: if settings.theme == Theme::Phantom {
                0 // Hard corners are part of the look.
            } else {
                settings.corner_radius.unwrap_or(rounding).min(16)
            },
            spacing: settings.ui_spacing.clamp(3.0, 16.0),
            font_scale: settings.font_scale.clamp(0.8, 1.5),
        }
    }

    pub fn apply(&self, ctx: &egui::Context, settings: &Settings) {
        let mut visuals = if self.dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        visuals.panel_fill = self.surface;
        visuals.window_fill = self.surface;
        visuals.override_text_color = Some(self.text);
        visuals.selection.bg_fill = self.accent;
        visuals.selection.stroke.color = readable_text(self.accent);
        visuals.hyperlink_color = if contrast_ratio(self.accent, self.surface) >= 4.5 {
            self.accent
        } else {
            self.text
        };
        visuals.widgets.active.bg_fill = self.accent;
        match settings.theme {
            Theme::Windows98 => {
                visuals.extreme_bg_color = Color32::WHITE;
                visuals.faint_bg_color = Color32::from_rgb(224, 224, 224);
                visuals.widgets.noninteractive.bg_fill = self.surface;
                visuals.widgets.inactive.bg_fill = self.surface;
                visuals.widgets.inactive.bg_stroke.color = Color32::from_rgb(128, 128, 128);
                visuals.widgets.noninteractive.bg_stroke.color = Color32::from_rgb(128, 128, 128);
                visuals.widgets.hovered.bg_fill = Color32::from_rgb(212, 212, 212);
                visuals.widgets.active.bg_fill = Color32::from_rgb(164, 164, 164);
            }
            Theme::XpLuna => {
                // Raised rectangular controls on the warm, classic task-manager
                // surface. All tones are original recreations, not OS assets.
                visuals.extreme_bg_color = Color32::WHITE;
                visuals.faint_bg_color = Color32::from_rgb(248, 247, 238);
                visuals.widgets.inactive.bg_fill = Color32::from_rgb(242, 240, 226);
                visuals.widgets.inactive.bg_stroke.color = Color32::from_rgb(145, 144, 130);
                visuals.widgets.noninteractive.bg_stroke.color = Color32::from_rgb(137, 136, 123);
                visuals.widgets.hovered.bg_fill = Color32::from_rgb(251, 249, 237);
                visuals.widgets.active.bg_fill = self.accent;
            }
            Theme::Phantom => {
                // Original noir-comic look: hard contours, flat fills, red accent.
                let (card, border, muted) = if self.dark {
                    (
                        Color32::from_rgb(20, 20, 24),
                        Color32::WHITE,
                        Color32::from_rgb(184, 184, 192),
                    )
                } else {
                    (
                        Color32::WHITE,
                        Color32::from_rgb(10, 10, 12),
                        Color32::from_rgb(74, 74, 82),
                    )
                };
                let hover = Color32::from_rgb(255, 31, 51);
                visuals.override_text_color = None;
                visuals.weak_text_color = Some(muted);
                visuals.extreme_bg_color = card;
                visuals.faint_bg_color = card;
                visuals.window_stroke = egui::Stroke::new(2.0_f32, border);
                visuals.selection.bg_fill = self.accent;
                visuals.selection.stroke = egui::Stroke::new(1.0_f32, Color32::WHITE);
                let w = &mut visuals.widgets;
                w.noninteractive.bg_fill = self.surface;
                w.noninteractive.weak_bg_fill = self.surface;
                w.noninteractive.bg_stroke = egui::Stroke::new(1.0_f32, border);
                w.noninteractive.fg_stroke = egui::Stroke::new(1.0_f32, self.text);
                w.inactive.bg_fill = card;
                w.inactive.weak_bg_fill = card;
                w.inactive.bg_stroke = egui::Stroke::new(1.5_f32, border);
                w.inactive.fg_stroke = egui::Stroke::new(1.0_f32, self.text);
                w.open.bg_fill = card;
                w.open.weak_bg_fill = card;
                w.open.bg_stroke = egui::Stroke::new(1.5_f32, border);
                w.open.fg_stroke = egui::Stroke::new(1.0_f32, self.text);
                w.hovered.bg_fill = hover;
                w.hovered.weak_bg_fill = hover;
                w.hovered.bg_stroke = egui::Stroke::new(2.0_f32, border);
                w.hovered.fg_stroke = egui::Stroke::new(1.5_f32, Color32::WHITE);
                w.active.bg_fill = self.accent;
                w.active.weak_bg_fill = self.accent;
                w.active.bg_stroke = egui::Stroke::new(2.0_f32, border);
                w.active.fg_stroke = egui::Stroke::new(1.5_f32, Color32::WHITE);
            }
            Theme::Windows10 if self.dark => {
                let p = ten_palette(true);
                visuals.extreme_bg_color = p.table;
                visuals.faint_bg_color = p.table_alt;
                visuals.widgets.noninteractive.bg_fill = self.surface;
                visuals.widgets.inactive.bg_fill = p.table;
                visuals.widgets.inactive.bg_stroke.color = p.border_strong;
                visuals.widgets.noninteractive.bg_stroke.color = p.border;
                visuals.widgets.hovered.bg_fill = p.hover;
                visuals.widgets.active.bg_fill = self.accent;
            }
            Theme::Macos if self.dark => {
                let p = mac_palette(true);
                visuals.extreme_bg_color = p.white;
                visuals.faint_bg_color = p.row_alt;
                visuals.widgets.noninteractive.bg_fill = self.surface;
                visuals.widgets.inactive.bg_fill = p.field;
                visuals.widgets.inactive.bg_stroke.color = p.segment_border;
                visuals.widgets.noninteractive.bg_stroke.color = p.border;
                visuals.widgets.hovered.bg_fill = p.hover;
                visuals.widgets.active.bg_fill = self.accent;
            }
            Theme::Windows10 => {
                visuals.extreme_bg_color = Color32::WHITE;
                visuals.faint_bg_color = Color32::from_rgb(245, 249, 252);
                visuals.widgets.inactive.bg_fill = Color32::from_rgb(246, 246, 246);
                visuals.widgets.inactive.bg_stroke.color = Color32::from_rgb(200, 200, 200);
                visuals.widgets.noninteractive.bg_stroke.color = Color32::from_rgb(223, 223, 223);
                visuals.widgets.hovered.bg_fill = Color32::from_rgb(232, 241, 249);
                visuals.widgets.active.bg_fill = self.accent;
            }
            Theme::Windows7 => {
                visuals.extreme_bg_color = Color32::WHITE;
                visuals.faint_bg_color = Color32::from_rgb(240, 246, 250);
                visuals.widgets.inactive.bg_fill = Color32::from_rgb(239, 245, 249);
                visuals.widgets.inactive.bg_stroke.color = Color32::from_rgb(151, 169, 184);
                visuals.widgets.noninteractive.bg_stroke.color = Color32::from_rgb(163, 180, 195);
                visuals.widgets.hovered.bg_fill = Color32::from_rgb(218, 236, 247);
                visuals.widgets.active.bg_fill = self.accent;
            }
            Theme::Chromeos => {
                visuals.extreme_bg_color = if self.dark {
                    self.surface
                } else {
                    Color32::WHITE
                };
                visuals.faint_bg_color = self.surface;
                visuals.widgets.inactive.bg_fill = self.surface;
                visuals.widgets.inactive.bg_stroke.color = if self.dark {
                    self.text.gamma_multiply(0.35)
                } else {
                    Color32::from_rgb(212, 219, 229)
                };
                visuals.widgets.noninteractive.bg_stroke.color = if self.dark {
                    self.text.gamma_multiply(0.28)
                } else {
                    Color32::from_rgb(223, 227, 234)
                };
                visuals.widgets.hovered.bg_fill = if self.dark {
                    self.accent.gamma_multiply(0.4)
                } else {
                    Color32::from_rgb(232, 239, 251)
                };
                visuals.widgets.active.bg_fill = self.accent;
            }
            Theme::FrutigerAero => {
                // A light, aquatic application surface. The parent window's
                // borders and caption are the compositor's responsibility.
                visuals.extreme_bg_color = Color32::WHITE;
                visuals.faint_bg_color = Color32::from_rgb(239, 251, 247);
                visuals.widgets.noninteractive.bg_fill = Color32::from_rgb(241, 252, 249);
                visuals.widgets.inactive.bg_fill = Color32::from_rgb(235, 249, 247);
                visuals.widgets.inactive.bg_stroke.color = Color32::from_rgb(155, 200, 193);
                visuals.widgets.noninteractive.bg_stroke.color = Color32::from_rgb(177, 211, 205);
                visuals.widgets.hovered.bg_fill = Color32::from_rgb(208, 244, 238);
                visuals.widgets.active.bg_fill = self.accent;
            }
            Theme::Macos => {
                visuals.extreme_bg_color = Color32::WHITE;
                visuals.faint_bg_color = Color32::from_rgb(246, 247, 249);
                visuals.widgets.inactive.bg_fill = Color32::from_rgb(244, 245, 248);
                visuals.widgets.inactive.bg_stroke.color = Color32::from_rgb(187, 192, 203);
                visuals.widgets.noninteractive.bg_stroke.color = Color32::from_rgb(218, 221, 226);
                visuals.widgets.hovered.bg_fill = Color32::from_rgb(229, 236, 250);
                visuals.widgets.active.bg_fill = self.accent;
            }
            _ => {}
        }
        // Component-level RicePack tokens are applied *after* a preset's
        // semantic defaults. Missing fields retain the original rice styling.
        let components = &settings.components;
        if let Some(color) = components.control.as_deref().and_then(parse_hex) {
            visuals.widgets.inactive.bg_fill = color;
            visuals.widgets.open.bg_fill = color;
            visuals.widgets.inactive.fg_stroke.color = readable_text(color);
            visuals.widgets.open.fg_stroke.color = readable_text(color);
        }
        if let Some(color) = components.hover.as_deref().and_then(parse_hex) {
            visuals.widgets.hovered.bg_fill = color;
            visuals.widgets.hovered.fg_stroke.color = readable_text(color);
        }
        if let Some(color) = components.border.as_deref().and_then(parse_hex) {
            visuals.widgets.inactive.bg_stroke.color = color;
            visuals.widgets.noninteractive.bg_stroke.color = color;
            visuals.widgets.open.bg_stroke.color = color;
        }
        if let Some(color) = components.table.as_deref().and_then(parse_hex) {
            // Table text in historical client widgets inherits the global
            // foreground; keep it legible instead of honoring an unsafe fill.
            if contrast_ratio(self.text, color) >= 4.5 {
                visuals.extreme_bg_color = color;
                visuals.faint_bg_color = color;
            }
        }
        if let Some(color) = components.selection.as_deref().and_then(parse_hex) {
            visuals.selection.bg_fill = color;
            visuals.selection.stroke.color = readable_text(color);
        }
        let rounding = egui::CornerRadius::same(self.rounding);
        if settings.theme == Theme::Phantom {
            visuals.window_corner_radius = egui::CornerRadius::ZERO;
            visuals.menu_corner_radius = egui::CornerRadius::ZERO;
        }
        visuals.widgets.noninteractive.corner_radius = rounding;
        visuals.widgets.inactive.corner_radius = rounding;
        visuals.widgets.hovered.corner_radius = rounding;
        visuals.widgets.active.corner_radius = rounding;
        visuals.widgets.open.corner_radius = rounding;
        ctx.set_visuals(visuals);
        let mut style = (*ctx.style()).clone();
        style.animation_time = if settings.low_overhead {
            0.0
        } else {
            egui::Style::default().animation_time
        };
        let spacing = if settings.density == Density::Compact {
            self.spacing * 0.65
        } else {
            self.spacing
        };
        style.spacing.item_spacing = Vec2::new(spacing, spacing * 0.75);
        style.spacing.button_padding = Vec2::new(spacing, spacing * 0.6);
        style.text_styles.insert(
            TextStyle::Heading,
            FontId::proportional(20.0 * self.font_scale),
        );
        style.text_styles.insert(
            TextStyle::Body,
            FontId::proportional(
                match settings.theme {
                    Theme::Windows98 => 13.0,
                    // Task Manager's 9 pt UI font.
                    Theme::Windows10 => 12.0,
                    _ => 14.0,
                } * self.font_scale,
            ),
        );
        style.text_styles.insert(
            TextStyle::Button,
            FontId::proportional(
                match settings.theme {
                    Theme::Windows98 => 13.0,
                    // Task Manager's 9 pt UI font.
                    Theme::Windows10 => 12.0,
                    _ => 14.0,
                } * self.font_scale,
            ),
        );
        style.text_styles.insert(
            TextStyle::Small,
            FontId::proportional(11.0 * self.font_scale),
        );
        ctx.set_style(style);
    }
}

/// Windows 10 Task Manager colours. The light values are the original
/// constants of the renderers, so light mode is pixel-identical.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TenPalette {
    pub dark: bool,
    pub table: Color32,
    pub table_alt: Color32,
    pub ink: Color32,
    pub ink_muted: Color32,
    pub ink_sort: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub header_v: Color32,
    pub header_h: Color32,
    pub hover: Color32,
    pub selected: Color32,
    pub selected_ink: Color32,
    pub section: Color32,
    pub section_ink: Color32,
    pub metric_fill: Color32,
    pub metric_ink: Color32,
    pub tile_selected: Color32,
    pub chart_fill: Color32,
    pub chart_grid: Color32,
    pub icon_inner: Color32,
    /// Menu strip, tabs and status bar behind the table.
    pub bar: Color32,
    pub nav_side: Color32,
    pub nav_selected: Color32,
    pub nav_hover: Color32,
    pub tab_selected: Color32,
}

pub(crate) fn ten_palette(dark: bool) -> TenPalette {
    let c = Color32::from_rgb;
    if dark {
        TenPalette {
            dark,
            table: c(0x2B, 0x2B, 0x2B),
            table_alt: c(0x27, 0x27, 0x27),
            ink: Color32::WHITE,
            ink_muted: c(0xA0, 0xA0, 0xA0),
            ink_sort: c(0xD0, 0xD0, 0xD0),
            border: c(0x3F, 0x3F, 0x3F),
            border_strong: c(0x5A, 0x5A, 0x5A),
            header_v: c(0x3F, 0x3F, 0x3F),
            header_h: c(0x4A, 0x4A, 0x4A),
            hover: c(0x38, 0x38, 0x38),
            // #0078D7 at about 40 % over the row colour, kept opaque.
            selected: c(26, 74, 112),
            selected_ink: Color32::WHITE,
            section: c(0x33, 0x33, 0x33),
            section_ink: c(0xE6, 0xE6, 0xE6),
            metric_fill: c(0x4A, 0x40, 0x1C),
            metric_ink: c(0xFF, 0xE0, 0x82),
            tile_selected: c(0x33, 0x3D, 0x47),
            chart_fill: c(0x1C, 0x1F, 0x22),
            chart_grid: c(0x3F, 0x4A, 0x52),
            icon_inner: c(0x2B, 0x2B, 0x2B),
            bar: c(0x20, 0x20, 0x20),
            nav_side: c(0x25, 0x25, 0x25),
            nav_selected: c(0x3A, 0x3A, 0x3A),
            nav_hover: c(0x33, 0x33, 0x33),
            tab_selected: c(0x2B, 0x2B, 0x2B),
        }
    } else {
        TenPalette {
            dark,
            table: Color32::WHITE,
            table_alt: c(250, 250, 250),
            ink: c(37, 37, 37),
            ink_muted: c(91, 91, 91),
            ink_sort: c(70, 70, 70),
            border: c(218, 218, 218),
            border_strong: c(173, 173, 173),
            header_v: c(235, 235, 235),
            header_h: c(216, 216, 216),
            hover: c(234, 247, 253),
            selected: c(203, 230, 247),
            selected_ink: c(37, 37, 37),
            section: c(245, 247, 250),
            section_ink: c(48, 64, 80),
            metric_fill: c(255, 249, 225),
            metric_ink: c(17, 86, 142),
            tile_selected: c(234, 244, 251),
            chart_fill: c(252, 254, 255),
            chart_grid: c(197, 222, 237),
            icon_inner: Color32::WHITE,
            bar: Color32::WHITE,
            nav_side: c(248, 249, 250),
            nav_selected: c(222, 236, 246),
            nav_hover: c(236, 240, 243),
            tab_selected: c(242, 249, 254),
        }
    }
}

/// macOS Activity Monitor colours; light values equal the old constants.
#[derive(Clone, Copy, Debug)]
pub(crate) struct MacPalette {
    pub white: Color32,
    pub ink: Color32,
    pub muted: Color32,
    pub border: Color32,
    pub toolbar: Color32,
    pub blue: Color32,
    pub green: Color32,
    pub orange: Color32,
    pub window: Color32,
    pub row_alt: Color32,
    pub hover: Color32,
    pub selected: Color32,
    pub header: Color32,
    pub dialog: Color32,
    pub field: Color32,
    pub segment_bg: Color32,
    pub segment_border: Color32,
    pub pill: Color32,
    pub row_line: Color32,
}

pub(crate) fn mac_palette(dark: bool) -> MacPalette {
    let c = Color32::from_rgb;
    if dark {
        MacPalette {
            white: c(0x28, 0x28, 0x28),
            ink: c(0xE6, 0xE6, 0xE6),
            muted: c(0x9A, 0x9A, 0x9A),
            border: c(0x3A, 0x3A, 0x3A),
            toolbar: c(0x2B, 0x2B, 0x2B),
            blue: c(0x0A, 0x84, 0xFF),
            green: c(0x32, 0xD7, 0x4B),
            orange: c(0xFF, 0x9F, 0x0A),
            window: c(0x1E, 0x1E, 0x1E),
            row_alt: c(0x2D, 0x2D, 0x2D),
            hover: c(0x36, 0x3F, 0x4E),
            selected: c(0x00, 0x60, 0xDF),
            header: c(0x32, 0x32, 0x32),
            dialog: c(0x2C, 0x2C, 0x2C),
            field: c(0x3C, 0x3C, 0x3C),
            segment_bg: c(0x3A, 0x3A, 0x3A),
            segment_border: c(0x4A, 0x4A, 0x4A),
            pill: c(0x63, 0x63, 0x66),
            row_line: c(0x32, 0x32, 0x32),
        }
    } else {
        MacPalette {
            white: Color32::WHITE,
            ink: c(37, 43, 51),
            muted: c(96, 105, 119),
            border: c(204, 210, 219),
            toolbar: c(238, 241, 246),
            blue: c(48, 126, 218),
            green: c(45, 170, 115),
            orange: c(224, 151, 57),
            window: c(246, 247, 250),
            row_alt: c(247, 248, 250),
            hover: c(231, 240, 253),
            selected: c(47, 119, 212),
            header: c(243, 245, 248),
            dialog: c(248, 249, 251),
            field: c(226, 229, 234),
            segment_bg: c(222, 225, 230),
            segment_border: c(196, 200, 207),
            pill: Color32::WHITE,
            row_line: c(232, 235, 241),
        }
    }
}

fn rgb((r, g, b): (u8, u8, u8)) -> Color32 {
    Color32::from_rgb(r, g, b)
}

pub(crate) fn parse_hex(hex: &str) -> Option<Color32> {
    if !crate::config::is_hex_color(hex) {
        return None;
    }
    Some(Color32::from_rgb(
        u8::from_str_radix(&hex[1..3], 16).ok()?,
        u8::from_str_radix(&hex[3..5], 16).ok()?,
        u8::from_str_radix(&hex[5..7], 16).ok()?,
    ))
}

pub(crate) fn luminance(color: Color32) -> f32 {
    let linear = |component: u8| {
        let value = component as f32 / 255.0;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    linear(color.r()) * 0.2126 + linear(color.g()) * 0.7152 + linear(color.b()) * 0.0722
}

pub(crate) fn contrast_ratio(first: Color32, second: Color32) -> f32 {
    let a = luminance(first);
    let b = luminance(second);
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

pub(crate) fn readable_text(background: Color32) -> Color32 {
    let black = Color32::BLACK;
    let white = Color32::WHITE;
    if contrast_ratio(black, background) >= contrast_ratio(white, background) {
        black
    } else {
        white
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_preset_has_legible_text() {
        for theme in Theme::ALL {
            let settings = Settings {
                theme,
                ..Settings::default()
            };
            let tokens = ThemeStyle::from_settings(&settings);
            assert!(
                contrast_ratio(tokens.text, tokens.surface) >= 4.5,
                "{}",
                theme.label()
            );
        }
    }

    #[test]
    fn generated_colors_have_accessible_fallback() {
        let settings = Settings {
            surface_hex: Some("#FFFFFF".into()),
            text_hex: Some("#EEEEEE".into()),
            accent_hex: Some("#3355EE".into()),
            ..Settings::default()
        };
        let tokens = ThemeStyle::from_settings(&settings);
        assert_eq!(tokens.surface, Color32::WHITE);
        assert_eq!(tokens.text, Color32::BLACK);
        assert_eq!(tokens.accent, Color32::from_rgb(51, 85, 238));
        assert!(!tokens.dark);
    }

    #[test]
    fn component_tokens_override_widgets_and_keep_selection_readable() {
        let settings = Settings {
            theme: Theme::Windows7,
            components: crate::config::ComponentColors {
                control: Some("#112233".into()),
                hover: Some("#223344".into()),
                border: Some("#334455".into()),
                table: Some("#E5F1F2".into()),
                selection: Some("#F5F5F5".into()),
            },
            ..Settings::default()
        };
        let ctx = egui::Context::default();
        ThemeStyle::from_settings(&settings).apply(&ctx, &settings);
        let visuals = &ctx.style().visuals;
        assert_eq!(
            visuals.widgets.inactive.bg_fill,
            Color32::from_rgb(17, 34, 51)
        );
        assert_eq!(
            visuals.widgets.hovered.bg_fill,
            Color32::from_rgb(34, 51, 68)
        );
        assert_eq!(
            visuals.widgets.inactive.bg_stroke.color,
            Color32::from_rgb(51, 68, 85)
        );
        assert_eq!(visuals.extreme_bg_color, Color32::from_rgb(229, 241, 242));
        assert_eq!(visuals.widgets.inactive.fg_stroke.color, Color32::WHITE);
        assert_eq!(visuals.selection.stroke.color, Color32::BLACK);

        let mut unreadable = settings.clone();
        unreadable.components.table = Some("#223344".into());
        ThemeStyle::from_settings(&unreadable).apply(&ctx, &unreadable);
        assert_ne!(
            ctx.style().visuals.extreme_bg_color,
            Color32::from_rgb(34, 51, 68)
        );
    }

    #[test]
    fn custom_clients_share_component_tokens_without_changing_legacy_defaults() {
        let unchanged = ComponentPaint::from_settings(&Settings::default());
        let white = Color32::WHITE;
        let ink = Color32::from_rgb(37, 43, 51);
        assert_eq!(unchanged.table(white), white);
        assert_eq!(unchanged.border(ink), ink);
        assert_eq!(unchanged.on_selection(ink, white), white);

        let mut settings = Settings::default();
        settings.components.table = Some("#202A3B".to_owned());
        settings.components.selection = Some("#E4F1F2".to_owned());
        settings.components.control = Some("#132A4C".to_owned());
        let custom = ComponentPaint::from_settings(&settings);
        assert_eq!(custom.on_table(ink), white);
        assert_eq!(custom.on_selection(ink, white), Color32::BLACK);
        assert_eq!(custom.on_control(white, ink), white);
    }

    #[test]
    fn low_overhead_mode_disables_style_animation_and_restores_default() {
        let ctx = egui::Context::default();
        let mut settings = Settings {
            low_overhead: true,
            ..Settings::default()
        };
        ThemeStyle::from_settings(&settings).apply(&ctx, &settings);
        assert_eq!(ctx.style().animation_time, 0.0);
        settings.low_overhead = false;
        ThemeStyle::from_settings(&settings).apply(&ctx, &settings);
        assert_eq!(
            ctx.style().animation_time,
            egui::Style::default().animation_time
        );
    }

    #[test]
    fn task_manager_presets_have_distinct_platform_tokens() {
        let xp = ThemeStyle::from_settings(&Settings {
            theme: Theme::XpLuna,
            ..Settings::default()
        });
        let modern = ThemeStyle::from_settings(&Settings {
            theme: Theme::Windows10,
            ..Settings::default()
        });
        assert_ne!(xp.surface, modern.surface);
        assert!(!xp.dark && !modern.dark);
        assert_eq!(xp.rounding, 0);
        assert_eq!(modern.rounding, 0);
        assert!(luminance(modern.surface) > luminance(xp.surface));
        assert_eq!(
            crate::config::LayoutMode::Auto.resolve(Theme::Windows10),
            crate::config::LayoutMode::TopTabs
        );
    }

    fn dark_settings(theme: Theme) -> Settings {
        Settings {
            theme,
            color_mode: crate::config::ColorMode::Dark,
            ..Settings::default()
        }
    }

    #[test]
    fn dark_mode_only_affects_windows10_macos_and_phantom() {
        for theme in Theme::ALL {
            let style = ThemeStyle::from_settings(&dark_settings(theme));
            let expected = matches!(theme, Theme::Windows10 | Theme::Macos | Theme::Phantom);
            // The System preset is dark by design, independent of the mode.
            if theme != Theme::System {
                assert_eq!(style.dark, expected, "{}", theme.label());
            }
            assert_eq!(ThemeStyle::skin_dark(&dark_settings(theme)), expected);
        }
        let light = Settings {
            theme: Theme::Windows10,
            color_mode: crate::config::ColorMode::Light,
            ..Settings::default()
        };
        assert!(!ThemeStyle::from_settings(&light).dark);
    }

    #[test]
    fn color_mode_resolves_env_only_for_auto() {
        use crate::config::ColorMode::*;
        assert!(!Auto.resolve(None));
        assert!(!Auto.resolve(Some("prefer-light")));
        assert!(Auto.resolve(Some("prefer-dark")));
        assert!(!Light.resolve(Some("prefer-dark")));
        assert!(Dark.resolve(None));
    }

    #[test]
    fn dark_palettes_are_legible() {
        let t = ten_palette(true);
        for (ink, bg) in [
            (t.ink, t.table),
            (t.ink, t.table_alt),
            (t.ink, t.hover),
            (t.ink_muted, t.table),
            (t.ink_sort, t.table),
            (t.selected_ink, t.selected),
            (t.section_ink, t.section),
            (t.metric_ink, t.metric_fill),
            (t.ink, t.tile_selected),
        ] {
            assert!(contrast_ratio(ink, bg) >= 4.5, "{ink:?} on {bg:?}");
        }
        let m = mac_palette(true);
        for (ink, bg) in [
            (m.ink, m.white),
            (m.ink, m.row_alt),
            (m.ink, m.window),
            (m.ink, m.toolbar),
            (m.ink, m.header),
            (m.ink, m.dialog),
            (m.ink, m.field),
            (m.ink, m.hover),
            (m.ink, m.pill),
            (m.muted, m.white),
            (m.muted, m.window),
            (m.muted, m.toolbar),
            (Color32::WHITE, m.selected),
        ] {
            assert!(contrast_ratio(ink, bg) >= 4.5, "{ink:?} on {bg:?}");
        }
        assert_eq!(m.blue, Color32::from_rgb(10, 132, 255));
    }

    #[test]
    fn palette_follows_the_dark_flag_and_light_is_unchanged() {
        let light = ComponentPaint::from_settings(&Settings {
            theme: Theme::Windows10,
            color_mode: crate::config::ColorMode::Light,
            ..Settings::default()
        });
        assert!(!light.dark);
        assert_eq!(light.ten().table, Color32::WHITE);
        assert_eq!(light.mac().ink, Color32::from_rgb(37, 43, 51));
        let dark = ComponentPaint::from_settings(&dark_settings(Theme::Macos));
        assert!(dark.dark);
        assert_eq!(dark.mac().window, Color32::from_rgb(30, 30, 30));
        assert_eq!(dark.ten().table, Color32::from_rgb(43, 43, 43));
        // XP stays light under the same request.
        assert!(!ComponentPaint::from_settings(&dark_settings(Theme::XpLuna)).dark);
        // A component override still wins over the dark fallback.
        let mut custom = dark_settings(Theme::Windows10);
        custom.components.table = Some("#102030".into());
        let paint = ComponentPaint::from_settings(&custom);
        assert_eq!(
            paint.table(paint.ten().table),
            Color32::from_rgb(16, 32, 48)
        );
    }

    #[test]
    fn dark_visuals_are_dark_for_the_two_skins() {
        let ctx = egui::Context::default();
        for theme in [Theme::Windows10, Theme::Macos] {
            let s = dark_settings(theme);
            ThemeStyle::from_settings(&s).apply(&ctx, &s);
            let v = ctx.style().visuals.clone();
            assert!(v.dark_mode);
            assert!(luminance(v.extreme_bg_color) < 0.1);
            assert!(luminance(v.panel_fill) < 0.05);
        }
        let xp = dark_settings(Theme::XpLuna);
        ThemeStyle::from_settings(&xp).apply(&ctx, &xp);
        assert!(!ctx.style().visuals.dark_mode);
    }

    #[test]
    fn phantom_visuals_are_hard_edged_and_red() {
        let ctx = egui::Context::default();
        let mut dark = dark_settings(Theme::Phantom);
        dark.corner_radius = Some(12);
        ThemeStyle::from_settings(&dark).apply(&ctx, &dark);
        let v = ctx.style().visuals.clone();
        assert!(v.dark_mode);
        assert_eq!(v.panel_fill, Color32::from_rgb(10, 10, 12));
        assert_eq!(v.extreme_bg_color, Color32::from_rgb(20, 20, 24));
        assert_eq!(v.selection.bg_fill, Color32::from_rgb(217, 4, 22));
        assert_eq!(v.widgets.active.bg_fill, Color32::from_rgb(217, 4, 22));
        assert_eq!(v.widgets.hovered.bg_fill, Color32::from_rgb(255, 31, 51));
        assert_eq!(v.widgets.active.bg_stroke.color, Color32::WHITE);
        assert_eq!(v.widgets.inactive.corner_radius, egui::CornerRadius::ZERO);
        assert_eq!(v.window_corner_radius, egui::CornerRadius::ZERO);
        let mut light = dark_settings(Theme::Phantom);
        light.color_mode = crate::config::ColorMode::Light;
        ThemeStyle::from_settings(&light).apply(&ctx, &light);
        let v = ctx.style().visuals.clone();
        assert!(!v.dark_mode);
        assert_eq!(v.panel_fill, Color32::from_rgb(245, 245, 245));
        assert_eq!(v.extreme_bg_color, Color32::WHITE);
        assert_eq!(v.widgets.active.bg_fill, Color32::from_rgb(217, 4, 22));
        assert_eq!(
            v.widgets.inactive.bg_stroke.color,
            Color32::from_rgb(10, 10, 12)
        );
    }
}
