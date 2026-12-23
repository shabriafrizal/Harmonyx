#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const TRANSPARENT: Color = Color { r: 0, g: 0, b: 0, a: 0 };
    pub const WHITE: Color = Color { r: 255, g: 255, b: 255, a: 255 };

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub const fn with_alpha(self, a: u8) -> Self {
        Self { a, ..self }
    }

    pub fn lerp(self, other: Color, t: f32) -> Color {
        let t = t.clamp(0.0, 1.0);
        let inv = 1.0 - t;
        Color {
            r: (self.r as f32 * inv + other.r as f32 * t).round() as u8,
            g: (self.g as f32 * inv + other.g as f32 * t).round() as u8,
            b: (self.b as f32 * inv + other.b as f32 * t).round() as u8,
            a: (self.a as f32 * inv + other.a as f32 * t).round() as u8,
        }
    }

    #[inline]
    pub const fn to_xrgb(self) -> u32 {
        ((self.r as u32) << 16) | ((self.g as u32) << 8) | (self.b as u32)
    }

    #[inline]
    pub fn blend_over(dst: u32, src: Color, cov: u8) -> u32 {
        let alpha = ((src.a as u32) * (cov as u32) + 127) / 255;
        if alpha == 0 {
            return dst;
        }
        if alpha >= 255 {
            return src.to_xrgb();
        }
        let inv = 255 - alpha;
        let dr = (dst >> 16) & 0xFF;
        let dg = (dst >> 8) & 0xFF;
        let db = dst & 0xFF;
        let r = ((src.r as u32) * alpha + dr * inv + 127) / 255;
        let g = ((src.g as u32) * alpha + dg * inv + 127) / 255;
        let b = ((src.b as u32) * alpha + db * inv + 127) / 255;
        (r << 16) | (g << 8) | b
    }
}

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

#[derive(Clone, Copy, Debug)]
pub struct ThemeTokens {
    pub bg_canvas: Color,
    pub bg_sidebar: Color,
    pub bg_surface: Color,
    pub bg_elevated: Color,
    pub bg_control: Color,
    pub bg_control_hover: Color,
    pub border_default: Color,
    pub border_strong: Color,
    pub text_primary: Color,
    pub text_secondary: Color,
    pub accent: Color,
    pub accent_fg: Color,
    pub accent_soft: Color,
    pub positive: Color,
    pub positive_soft: Color,
    pub warning: Color,
    pub warning_soft: Color,
    pub danger: Color,
    pub danger_soft: Color,
    pub bar_idle: Color,
    pub bar_trimmed: Color,
}

pub fn tokens_for(theme: ThemeId) -> ThemeTokens {
    match theme {
        ThemeId::NeutralDark => ThemeTokens {
            bg_canvas: Color::rgb(0x0D, 0x0F, 0x14),
            bg_sidebar: Color::rgb(0x12, 0x15, 0x1C),
            bg_surface: Color::rgb(0x16, 0x1A, 0x23),
            bg_elevated: Color::rgb(0x1C, 0x21, 0x2E),
            bg_control: Color::rgb(0x1E, 0x24, 0x32),
            bg_control_hover: Color::rgb(0x27, 0x2F, 0x40),
            border_default: Color::rgb(0x26, 0x2C, 0x3A),
            border_strong: Color::rgb(0x38, 0x41, 0x56),
            text_primary: Color::rgb(0xF3, 0xF5, 0xF9),
            text_secondary: Color::rgb(0x8E, 0x97, 0xAB),
            accent: Color::rgb(0x4F, 0x7C, 0xFF),
            accent_fg: Color::WHITE,
            accent_soft: Color::rgb(0x1B, 0x28, 0x48),
            positive: Color::rgb(0x10, 0xB9, 0x81),
            positive_soft: Color::rgb(0x0E, 0x2B, 0x24),
            warning: Color::rgb(0xF5, 0x9E, 0x0B),
            warning_soft: Color::rgb(0x34, 0x26, 0x0D),
            danger: Color::rgb(0xEF, 0x44, 0x44),
            danger_soft: Color::rgb(0x35, 0x16, 0x1A),
            bar_idle: Color::rgb(0x43, 0x4E, 0x64),
            bar_trimmed: Color::rgb(0x22, 0x28, 0x36),
        },
        ThemeId::NeutralLight => ThemeTokens {
            bg_canvas: Color::rgb(0xF3, 0xF5, 0xF9),
            bg_sidebar: Color::rgb(0xFF, 0xFF, 0xFF),
            bg_surface: Color::rgb(0xFF, 0xFF, 0xFF),
            bg_elevated: Color::rgb(0xF8, 0xFA, 0xFC),
            bg_control: Color::rgb(0xEB, 0xEF, 0xF5),
            bg_control_hover: Color::rgb(0xDF, 0xE6, 0xF0),
            border_default: Color::rgb(0xDC, 0xE3, 0xEC),
            border_strong: Color::rgb(0xB8, 0xC4, 0xD4),
            text_primary: Color::rgb(0x11, 0x18, 0x27),
            text_secondary: Color::rgb(0x52, 0x60, 0x71),
            accent: Color::rgb(0x3B, 0x6E, 0xF6),
            accent_fg: Color::WHITE,
            accent_soft: Color::rgb(0xDB, 0xEA, 0xFE),
            positive: Color::rgb(0x05, 0x96, 0x69),
            positive_soft: Color::rgb(0xD1, 0xFA, 0xE5),
            warning: Color::rgb(0xD9, 0x77, 0x06),
            warning_soft: Color::rgb(0xFE, 0xF3, 0xC7),
            danger: Color::rgb(0xDC, 0x26, 0x26),
            danger_soft: Color::rgb(0xFE, 0xE2, 0xE2),
            bar_idle: Color::rgb(0xC5, 0xCF, 0xDC),
            bar_trimmed: Color::rgb(0xE8, 0xED, 0xF3),
        },
        ThemeId::Gothic => ThemeTokens {
            bg_canvas: Color::rgb(0x09, 0x09, 0x0B),
            bg_sidebar: Color::rgb(0x0F, 0x0F, 0x13),
            bg_surface: Color::rgb(0x14, 0x14, 0x19),
            bg_elevated: Color::rgb(0x1C, 0x1B, 0x23),
            bg_control: Color::rgb(0x21, 0x20, 0x2A),
            bg_control_hover: Color::rgb(0x2B, 0x29, 0x36),
            border_default: Color::rgb(0x2D, 0x2B, 0x38),
            border_strong: Color::rgb(0x46, 0x41, 0x58),
            text_primary: Color::rgb(0xF5, 0xF3, 0xFF),
            text_secondary: Color::rgb(0xA1, 0x9C, 0xB5),
            accent: Color::rgb(0xA8, 0x55, 0xF7),
            accent_fg: Color::WHITE,
            accent_soft: Color::rgb(0x2E, 0x10, 0x4F),
            positive: Color::rgb(0x2D, 0xD4, 0xBF),
            positive_soft: Color::rgb(0x11, 0x2E, 0x2C),
            warning: Color::rgb(0xFB, 0xBF, 0x24),
            warning_soft: Color::rgb(0x3B, 0x2C, 0x0A),
            danger: Color::rgb(0xFB, 0x71, 0x85),
            danger_soft: Color::rgb(0x3B, 0x13, 0x1F),
            bar_idle: Color::rgb(0x4C, 0x46, 0x5E),
            bar_trimmed: Color::rgb(0x25, 0x22, 0x30),
        },
        ThemeId::Matcha => ThemeTokens {
            bg_canvas: Color::rgb(0x0E, 0x14, 0x11),
            bg_sidebar: Color::rgb(0x13, 0x1B, 0x17),
            bg_surface: Color::rgb(0x18, 0x22, 0x1D),
            bg_elevated: Color::rgb(0x1F, 0x2C, 0x25),
            bg_control: Color::rgb(0x24, 0x33, 0x2B),
            bg_control_hover: Color::rgb(0x2D, 0x40, 0x36),
            border_default: Color::rgb(0x2F, 0x41, 0x37),
            border_strong: Color::rgb(0x42, 0x5C, 0x4E),
            text_primary: Color::rgb(0xEC, 0xF5, 0xEF),
            text_secondary: Color::rgb(0x95, 0xB0, 0xA0),
            accent: Color::rgb(0x4A, 0xDE, 0x80),
            accent_fg: Color::rgb(0x07, 0x1A, 0x0E),
            accent_soft: Color::rgb(0x14, 0x36, 0x22),
            positive: Color::rgb(0x34, 0xD3, 0x99),
            positive_soft: Color::rgb(0x0F, 0x33, 0x26),
            warning: Color::rgb(0xFA, 0xCC, 0x15),
            warning_soft: Color::rgb(0x36, 0x2F, 0x0C),
            danger: Color::rgb(0xF8, 0x71, 0x71),
            danger_soft: Color::rgb(0x3A, 0x18, 0x18),
            bar_idle: Color::rgb(0x44, 0x5C, 0x4E),
            bar_trimmed: Color::rgb(0x22, 0x30, 0x28),
        },
        ThemeId::WarmStone => ThemeTokens {
            bg_canvas: Color::rgb(0x14, 0x12, 0x10),
            bg_sidebar: Color::rgb(0x1A, 0x17, 0x14),
            bg_surface: Color::rgb(0x21, 0x1E, 0x1A),
            bg_elevated: Color::rgb(0x2A, 0x26, 0x21),
            bg_control: Color::rgb(0x30, 0x2B, 0x25),
            bg_control_hover: Color::rgb(0x3B, 0x35, 0x2E),
            border_default: Color::rgb(0x3D, 0x36, 0x2E),
            border_strong: Color::rgb(0x57, 0x4D, 0x42),
            text_primary: Color::rgb(0xF7, 0xF3, 0xEE),
            text_secondary: Color::rgb(0xB4, 0xA8, 0x9B),
            accent: Color::rgb(0xF5, 0x9E, 0x0B),
            accent_fg: Color::rgb(0x1A, 0x11, 0x02),
            accent_soft: Color::rgb(0x3E, 0x29, 0x09),
            positive: Color::rgb(0x4A, 0xDE, 0x80),
            positive_soft: Color::rgb(0x14, 0x32, 0x21),
            warning: Color::rgb(0xFB, 0xBF, 0x24),
            warning_soft: Color::rgb(0x3E, 0x2D, 0x0B),
            danger: Color::rgb(0xF8, 0x71, 0x71),
            danger_soft: Color::rgb(0x3D, 0x18, 0x18),
            bar_idle: Color::rgb(0x5A, 0x50, 0x45),
            bar_trimmed: Color::rgb(0x2D, 0x28, 0x22),
        },
    }
}

pub const CLIP_COLOR_PALETTE: &[(&str, [u8; 3])] = &[
    ("Blue", [0x4F, 0x7C, 0xFF]),
    ("Emerald", [0x10, 0xB9, 0x81]),
    ("Amber", [0xF5, 0x9E, 0x0B]),
    ("Rose", [0xF4, 0x3F, 0x5E]),
    ("Violet", [0x8B, 0x5C, 0xF6]),
    ("Cyan", [0x06, 0xB6, 0xD4]),
    ("Teal", [0x14, 0xB8, 0xA6]),
    ("Coral", [0xFB, 0x71, 0x85]),
];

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
