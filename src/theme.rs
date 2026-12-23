use eframe::egui::{self, Color32, CornerRadius, Margin, Stroke};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ThemeId {
    #[default]
    NeutralDark,
    NeutralLight,
    Gothic,
    Matcha,
    WarmStone,
}

impl ThemeId {
    pub const ALL: &'static [ThemeId] = &[
        ThemeId::NeutralDark,
        ThemeId::NeutralLight,
        ThemeId::Gothic,
        ThemeId::Matcha,
        ThemeId::WarmStone,
    ];

    pub fn id(self) -> &'static str {
        match self {
            ThemeId::NeutralDark => "neutral-dark",
            ThemeId::NeutralLight => "neutral-light",
            ThemeId::Gothic => "gothic",
            ThemeId::Matcha => "matcha",
            ThemeId::WarmStone => "warm-stone",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ThemeId::NeutralDark => "Neutral Dark",
            ThemeId::NeutralLight => "Neutral Light",
            ThemeId::Gothic => "Gothic",
            ThemeId::Matcha => "Matcha",
            ThemeId::WarmStone => "Warm Stone",
        }
    }

    pub fn from_id(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "neutral-light" => ThemeId::NeutralLight,
            "gothic" => ThemeId::Gothic,
            "matcha" => ThemeId::Matcha,
            "warm-stone" => ThemeId::WarmStone,
            _ => ThemeId::NeutralDark,
        }
    }
}

/// Astryx-inspired semantic design tokens separating intent from raw colors.
#[derive(Clone, Copy, Debug)]
pub struct ThemeTokens {
    pub is_dark: bool,
    pub bg_canvas: Color32,
    pub bg_sidebar: Color32,
    pub bg_surface: Color32,
    pub bg_elevated: Color32,
    pub bg_control: Color32,
    pub bg_control_hover: Color32,
    pub border_default: Color32,
    pub border_strong: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub accent: Color32,
    pub accent_fg: Color32,
    pub accent_soft: Color32,
    pub positive: Color32,
    pub positive_soft: Color32,
    pub warning: Color32,
    pub warning_soft: Color32,
    pub danger: Color32,
    pub danger_soft: Color32,
    pub bar_idle: Color32,
    pub bar_trimmed: Color32,
}

pub fn tokens_for(theme: ThemeId) -> ThemeTokens {
    match theme {
        ThemeId::NeutralDark => ThemeTokens {
            is_dark: true,
            bg_canvas: Color32::from_rgb(0x0E, 0x10, 0x15),
            bg_sidebar: Color32::from_rgb(0x13, 0x16, 0x1D),
            bg_surface: Color32::from_rgb(0x18, 0x1C, 0x24),
            bg_elevated: Color32::from_rgb(0x1F, 0x24, 0x2F),
            bg_control: Color32::from_rgb(0x23, 0x28, 0x34),
            bg_control_hover: Color32::from_rgb(0x2B, 0x32, 0x41),
            border_default: Color32::from_rgb(0x2C, 0x33, 0x42),
            border_strong: Color32::from_rgb(0x3D, 0x47, 0x5B),
            text_primary: Color32::from_rgb(0xF1, 0xF5, 0xF9),
            text_secondary: Color32::from_rgb(0x98, 0xA2, 0xB3),
            accent: Color32::from_rgb(0x3B, 0x82, 0xF6),
            accent_fg: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            accent_soft: Color32::from_rgb(0x17, 0x25, 0x54),
            positive: Color32::from_rgb(0x10, 0xB9, 0x81),
            positive_soft: Color32::from_rgb(0x0B, 0x2F, 0x25),
            warning: Color32::from_rgb(0xF5, 0x9E, 0x0B),
            warning_soft: Color32::from_rgb(0x3B, 0x2A, 0x0B),
            danger: Color32::from_rgb(0xEF, 0x44, 0x44),
            danger_soft: Color32::from_rgb(0x3B, 0x16, 0x18),
            bar_idle: Color32::from_rgb(0x47, 0x55, 0x69),
            bar_trimmed: Color32::from_rgb(0x25, 0x2C, 0x38),
        },
        ThemeId::NeutralLight => ThemeTokens {
            is_dark: false,
            bg_canvas: Color32::from_rgb(0xF4, 0xF6, 0xF9),
            bg_sidebar: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            bg_surface: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            bg_elevated: Color32::from_rgb(0xF8, 0xFA, 0xFC),
            bg_control: Color32::from_rgb(0xEC, 0xF0, 0xF5),
            bg_control_hover: Color32::from_rgb(0xE2, 0xE8, 0xF0),
            border_default: Color32::from_rgb(0xDC, 0xE3, 0xEC),
            border_strong: Color32::from_rgb(0xB8, 0xC4, 0xD4),
            text_primary: Color32::from_rgb(0x11, 0x18, 0x27),
            text_secondary: Color32::from_rgb(0x52, 0x60, 0x71),
            accent: Color32::from_rgb(0x25, 0x63, 0xEB),
            accent_fg: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            accent_soft: Color32::from_rgb(0xDB, 0xEA, 0xFE),
            positive: Color32::from_rgb(0x05, 0x96, 0x69),
            positive_soft: Color32::from_rgb(0xD1, 0xFA, 0xE5),
            warning: Color32::from_rgb(0xD9, 0x77, 0x06),
            warning_soft: Color32::from_rgb(0xFE, 0xF3, 0xC7),
            danger: Color32::from_rgb(0xDC, 0x26, 0x26),
            danger_soft: Color32::from_rgb(0xFE, 0xE2, 0xE2),
            bar_idle: Color32::from_rgb(0xCB, 0xD5, 0xE1),
            bar_trimmed: Color32::from_rgb(0xE8, 0xED, 0xF3),
        },
        ThemeId::Gothic => ThemeTokens {
            is_dark: true,
            bg_canvas: Color32::from_rgb(0x09, 0x09, 0x0B),
            bg_sidebar: Color32::from_rgb(0x0F, 0x0F, 0x13),
            bg_surface: Color32::from_rgb(0x14, 0x14, 0x19),
            bg_elevated: Color32::from_rgb(0x1C, 0x1B, 0x23),
            bg_control: Color32::from_rgb(0x21, 0x20, 0x2A),
            bg_control_hover: Color32::from_rgb(0x2B, 0x29, 0x36),
            border_default: Color32::from_rgb(0x2D, 0x2B, 0x38),
            border_strong: Color32::from_rgb(0x46, 0x41, 0x58),
            text_primary: Color32::from_rgb(0xF5, 0xF3, 0xFF),
            text_secondary: Color32::from_rgb(0xA1, 0x9C, 0xB5),
            accent: Color32::from_rgb(0xA8, 0x55, 0xF7),
            accent_fg: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            accent_soft: Color32::from_rgb(0x2E, 0x10, 0x4F),
            positive: Color32::from_rgb(0x2D, 0xD4, 0xBF),
            positive_soft: Color32::from_rgb(0x11, 0x2E, 0x2C),
            warning: Color32::from_rgb(0xFB, 0xBF, 0x24),
            warning_soft: Color32::from_rgb(0x3B, 0x2C, 0x0A),
            danger: Color32::from_rgb(0xFB, 0x71, 0x85),
            danger_soft: Color32::from_rgb(0x3B, 0x13, 0x1F),
            bar_idle: Color32::from_rgb(0x4C, 0x46, 0x5E),
            bar_trimmed: Color32::from_rgb(0x25, 0x22, 0x30),
        },
        ThemeId::Matcha => ThemeTokens {
            is_dark: true,
            bg_canvas: Color32::from_rgb(0x0E, 0x14, 0x11),
            bg_sidebar: Color32::from_rgb(0x13, 0x1B, 0x17),
            bg_surface: Color32::from_rgb(0x18, 0x22, 0x1D),
            bg_elevated: Color32::from_rgb(0x1F, 0x2C, 0x25),
            bg_control: Color32::from_rgb(0x24, 0x33, 0x2B),
            bg_control_hover: Color32::from_rgb(0x2D, 0x40, 0x36),
            border_default: Color32::from_rgb(0x2F, 0x41, 0x37),
            border_strong: Color32::from_rgb(0x42, 0x5C, 0x4E),
            text_primary: Color32::from_rgb(0xEC, 0xF5, 0xEF),
            text_secondary: Color32::from_rgb(0x95, 0xB0, 0xA0),
            accent: Color32::from_rgb(0x4A, 0xDE, 0x80),
            accent_fg: Color32::from_rgb(0x07, 0x1A, 0x0E),
            accent_soft: Color32::from_rgb(0x14, 0x36, 0x22),
            positive: Color32::from_rgb(0x34, 0xD3, 0x99),
            positive_soft: Color32::from_rgb(0x0F, 0x33, 0x26),
            warning: Color32::from_rgb(0xFA, 0xCC, 0x15),
            warning_soft: Color32::from_rgb(0x36, 0x2F, 0x0C),
            danger: Color32::from_rgb(0xF8, 0x71, 0x71),
            danger_soft: Color32::from_rgb(0x3A, 0x18, 0x18),
            bar_idle: Color32::from_rgb(0x44, 0x5C, 0x4E),
            bar_trimmed: Color32::from_rgb(0x22, 0x30, 0x28),
        },
        ThemeId::WarmStone => ThemeTokens {
            is_dark: true,
            bg_canvas: Color32::from_rgb(0x14, 0x12, 0x10),
            bg_sidebar: Color32::from_rgb(0x1A, 0x17, 0x14),
            bg_surface: Color32::from_rgb(0x21, 0x1E, 0x1A),
            bg_elevated: Color32::from_rgb(0x2A, 0x26, 0x21),
            bg_control: Color32::from_rgb(0x30, 0x2B, 0x25),
            bg_control_hover: Color32::from_rgb(0x3B, 0x35, 0x2E),
            border_default: Color32::from_rgb(0x3D, 0x36, 0x2E),
            border_strong: Color32::from_rgb(0x57, 0x4D, 0x42),
            text_primary: Color32::from_rgb(0xF7, 0xF3, 0xEE),
            text_secondary: Color32::from_rgb(0xB4, 0xA8, 0x9B),
            accent: Color32::from_rgb(0xF5, 0x9E, 0x0B),
            accent_fg: Color32::from_rgb(0x1A, 0x11, 0x02),
            accent_soft: Color32::from_rgb(0x3E, 0x29, 0x09),
            positive: Color32::from_rgb(0x4A, 0xDE, 0x80),
            positive_soft: Color32::from_rgb(0x14, 0x32, 0x21),
            warning: Color32::from_rgb(0xFB, 0xBF, 0x24),
            warning_soft: Color32::from_rgb(0x3E, 0x2D, 0x0B),
            danger: Color32::from_rgb(0xF8, 0x71, 0x71),
            danger_soft: Color32::from_rgb(0x3D, 0x18, 0x18),
            bar_idle: Color32::from_rgb(0x5A, 0x50, 0x45),
            bar_trimmed: Color32::from_rgb(0x2D, 0x28, 0x22),
        },
    }
}

pub fn apply_theme(ctx: &egui::Context, theme_id: ThemeId) -> ThemeTokens {
    let t = tokens_for(theme_id);
    let mut visuals = if t.is_dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    visuals.window_fill = t.bg_surface;
    visuals.panel_fill = t.bg_canvas;
    visuals.extreme_bg_color = t.bg_canvas;
    visuals.override_text_color = Some(t.text_primary);
    visuals.widgets.noninteractive.bg_fill = t.bg_surface;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, t.border_default);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, t.text_primary);
    visuals.widgets.inactive.bg_fill = t.bg_control;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, t.border_default);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, t.text_primary);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(8);
    visuals.widgets.hovered.bg_fill = t.bg_control_hover;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, t.accent);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, t.text_primary);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(8);
    visuals.widgets.active.bg_fill = t.accent_soft;
    visuals.widgets.active.bg_stroke = Stroke::new(1.2_f32, t.accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, t.accent);
    visuals.selection.bg_fill = t.accent_soft;
    visuals.selection.stroke = Stroke::new(1.0_f32, t.accent);
    visuals.window_corner_radius = CornerRadius::same(12);
    visuals.window_stroke = Stroke::new(1.0_f32, t.border_strong);
    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(10.0, 6.0);
    style.spacing.window_margin = Margin::same(16);
    ctx.set_style(style);

    t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_theme_id_roundtrip_and_fallback() {
        for &theme in ThemeId::ALL {
            assert_eq!(ThemeId::from_id(theme.id()), theme);
            assert!(!theme.label().is_empty());
        }
        assert_eq!(ThemeId::from_id("unknown-theme"), ThemeId::NeutralDark);
    }
}
