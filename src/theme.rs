//! 主题配色 token 体系（按配色方案 HTML 的语义色板定义）
//!
//! 每套主题用一组 CSS 颜色 token 描述，渲染层只消费解析后的 `ThemeTokens`，
//! 不再散落硬编码的霓虹色常量。当前先实现第一套主题作为原型。

#[derive(Clone, Copy, Debug)]
pub struct Rgba {
    pub r: f64,
    pub g: f64,
    pub b: f64,
    pub a: f64,
}

impl Rgba {
    pub const fn rgb(self) -> (f64, f64, f64) {
        (self.r, self.g, self.b)
    }
}

/// 主题专属视觉特效类型（对应配色方案 HTML 中的 fxClass）
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FxKind {
    None,
    Scanlines,
    Holo,
    Crimson,
    Guochao,
}

/// 发光强度档位（对应 HTML「发光强度」：护眼微光 / 标准炫酷 / 高能赛博）
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GlowLevel {
    Soft,
    Normal,
    High,
}

impl GlowLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Soft => "soft",
            Self::Normal => "normal",
            Self::High => "high",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s {
            "soft" => Self::Soft,
            "high" => Self::High,
            _ => Self::Normal,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Soft => "护眼微光",
            Self::Normal => "标准炫酷",
            Self::High => "高能赛博",
        }
    }

    /// HTML 中 --p-glow-px 对应的像素半径（2 / 7 / 14）
    pub fn px(self) -> f64 {
        match self {
            Self::Soft => 2.0,
            Self::Normal => 7.0,
            Self::High => 14.0,
        }
    }
}

/// 解析 `#RRGGBB`
pub fn parse_color(s: &str) -> Rgba {
    let s = s.trim();
    if let Some(hex) = s.strip_prefix('#') {
        let b = u32::from_str_radix(hex, 16).unwrap_or(0);
        return Rgba {
            r: ((b >> 16) & 0xff) as f64 / 255.0,
            g: ((b >> 8) & 0xff) as f64 / 255.0,
            b: (b & 0xff) as f64 / 255.0,
            a: 1.0,
        };
    }
    let inner = s
        .strip_prefix("rgba(")
        .or_else(|| s.strip_prefix("rgb("))
        .and_then(|x| x.strip_suffix(')'))
        .unwrap_or("");
    let mut parts = inner
        .split(',')
        .map(|p| p.trim().parse::<f64>().unwrap_or(0.0));
    let r = parts.next().unwrap_or(0.0) / 255.0;
    let g = parts.next().unwrap_or(0.0) / 255.0;
    let b = parts.next().unwrap_or(0.0) / 255.0;
    let a = parts.next().unwrap_or(1.0);
    Rgba { r, g, b, a }
}

#[derive(Clone, Copy)]
pub struct ThemeTokens {
    pub bg_start: Rgba,
    pub bg_mid: Rgba,
    pub bg_end: Rgba,
    pub ambient1: Rgba,
    pub ambient2: Rgba,
    pub ambient3: Rgba,
    pub grid: Rgba,
    pub hud1: Rgba,
    pub hud2: Rgba,
    pub primary: Rgba,
    pub primary_soft: Rgba,
    pub primary_glow: Rgba,
    pub secondary: Rgba,
    pub secondary_soft: Rgba,
    pub secondary_glow: Rgba,
    pub tertiary: Rgba,
    pub weekend: Rgba,
    pub today_bg: Rgba,
    pub watermark: Rgba,
    pub clock_text: Rgba,
    pub clock_glow: Rgba,
    pub text_primary: Rgba,
    pub text_secondary: Rgba,
    pub text_muted: Rgba,
    pub btn_ink_primary: Rgba,
    pub btn_ink_secondary: Rgba,
    pub forecast_border: Rgba,
    pub forecast_bg: Rgba,
    pub forecast_today_border: Rgba,
    pub forecast_today_bg: Rgba,
    pub forecast_today_glow: Rgba,
    pub curve_high: Rgba,
    pub curve_low: Rgba,
    pub zodiac_border: Rgba,
    pub zodiac_bg: Rgba,
    pub zodiac_active_border: Rgba,
    pub zodiac_active_bg: Rgba,
    pub zodiac_active_glow: Rgba,
    pub card_bg: Rgba,
    pub card_border_primary: Rgba,
    pub card_glow_primary: Rgba,
    pub card_border_secondary: Rgba,
    pub card_glow_secondary: Rgba,
    pub card_border_idle: Rgba,
    pub ctrl_bg: Rgba,
    pub ctrl_border: Rgba,
    pub track_bg: Rgba,
}

/// 原始 CSS token 字符串，首次使用时解析并缓存
struct RawTokens {
    bg_start: &'static str,
    bg_mid: &'static str,
    bg_end: &'static str,
    ambient1: &'static str,
    ambient2: &'static str,
    ambient3: &'static str,
    grid: &'static str,
    hud1: &'static str,
    hud2: &'static str,
    primary: &'static str,
    primary_soft: &'static str,
    primary_glow: &'static str,
    secondary: &'static str,
    secondary_soft: &'static str,
    secondary_glow: &'static str,
    tertiary: &'static str,
    weekend: &'static str,
    today_bg: &'static str,
    watermark: &'static str,
    clock_text: &'static str,
    clock_glow: &'static str,
    text_primary: &'static str,
    text_secondary: &'static str,
    text_muted: &'static str,
    btn_ink_primary: &'static str,
    btn_ink_secondary: &'static str,
    forecast_border: &'static str,
    forecast_bg: &'static str,
    forecast_today_border: &'static str,
    forecast_today_bg: &'static str,
    forecast_today_glow: &'static str,
    curve_high: &'static str,
    curve_low: &'static str,
    zodiac_border: &'static str,
    zodiac_bg: &'static str,
    zodiac_active_border: &'static str,
    zodiac_active_bg: &'static str,
    zodiac_active_glow: &'static str,
    card_bg: &'static str,
    card_border_primary: &'static str,
    card_glow_primary: &'static str,
    card_border_secondary: &'static str,
    card_glow_secondary: &'static str,
    card_border_idle: &'static str,
    ctrl_bg: &'static str,
    ctrl_border: &'static str,
    track_bg: &'static str,
}

impl RawTokens {
    fn parse(&self) -> ThemeTokens {
        let p = parse_color;
        ThemeTokens {
            bg_start: p(self.bg_start),
            bg_mid: p(self.bg_mid),
            bg_end: p(self.bg_end),
            ambient1: p(self.ambient1),
            ambient2: p(self.ambient2),
            ambient3: p(self.ambient3),
            grid: p(self.grid),
            hud1: p(self.hud1),
            hud2: p(self.hud2),
            primary: p(self.primary),
            primary_soft: p(self.primary_soft),
            primary_glow: p(self.primary_glow),
            secondary: p(self.secondary),
            secondary_soft: p(self.secondary_soft),
            secondary_glow: p(self.secondary_glow),
            tertiary: p(self.tertiary),
            weekend: p(self.weekend),
            today_bg: p(self.today_bg),
            watermark: p(self.watermark),
            clock_text: p(self.clock_text),
            clock_glow: p(self.clock_glow),
            text_primary: p(self.text_primary),
            text_secondary: p(self.text_secondary),
            text_muted: p(self.text_muted),
            btn_ink_primary: p(self.btn_ink_primary),
            btn_ink_secondary: p(self.btn_ink_secondary),
            forecast_border: p(self.forecast_border),
            forecast_bg: p(self.forecast_bg),
            forecast_today_border: p(self.forecast_today_border),
            forecast_today_bg: p(self.forecast_today_bg),
            forecast_today_glow: p(self.forecast_today_glow),
            curve_high: p(self.curve_high),
            curve_low: p(self.curve_low),
            zodiac_border: p(self.zodiac_border),
            zodiac_bg: p(self.zodiac_bg),
            zodiac_active_border: p(self.zodiac_active_border),
            zodiac_active_bg: p(self.zodiac_active_bg),
            zodiac_active_glow: p(self.zodiac_active_glow),
            card_bg: p(self.card_bg),
            card_border_primary: p(self.card_border_primary),
            card_glow_primary: p(self.card_glow_primary),
            card_border_secondary: p(self.card_border_secondary),
            card_glow_secondary: p(self.card_glow_secondary),
            card_border_idle: p(self.card_border_idle),
            ctrl_bg: p(self.ctrl_bg),
            ctrl_border: p(self.ctrl_border),
            track_bg: p(self.track_bg),
        }
    }
}

pub struct Theme {
    pub id: &'static str,
    pub name: &'static str,
    pub en: &'static str,
    pub fx: FxKind,
    raw: RawTokens,
    cache: std::sync::OnceLock<ThemeTokens>,
}

impl Theme {
    pub fn tokens(&'static self) -> &'static ThemeTokens {
        self.cache.get_or_init(|| self.raw.parse())
    }
}

/// 夜之城 2077 · Night City HUD
pub static NIGHTCITY: Theme = Theme {
    id: "nightcity",
    name: "夜之城 2077",
    en: "Night City HUD",
    fx: FxKind::Scanlines,
    raw: RawTokens {
        bg_start: "#06070C",
        bg_mid: "#0C0F1A",
        bg_end: "#07121B",
        ambient1: "rgba(252, 238, 10, 0.13)",
        ambient2: "rgba(0, 240, 255, 0.15)",
        ambient3: "rgba(255, 0, 60, 0.11)",
        grid: "rgba(0, 240, 255, 0.20)",
        hud1: "#FCEE0A",
        hud2: "#00F0FF",
        primary: "#FCEE0A",
        primary_soft: "rgba(252, 238, 10, 0.20)",
        primary_glow: "rgba(252, 238, 10, 0.42)",
        secondary: "#00F0FF",
        secondary_soft: "rgba(0, 240, 255, 0.22)",
        secondary_glow: "rgba(0, 240, 255, 0.38)",
        tertiary: "#FF003C",
        weekend: "#00F0FF",
        today_bg: "rgba(252, 238, 10, 0.18)",
        watermark: "rgba(252, 238, 10, 0.09)",
        clock_text: "#FFFCE0",
        clock_glow: "rgba(252, 238, 10, 0.42)",
        text_primary: "#F7FAFF",
        text_secondary: "#A8CAD6",
        text_muted: "#657C8C",
        btn_ink_primary: "#090A0F",
        btn_ink_secondary: "#041418",
        forecast_border: "rgba(0, 240, 255, 0.38)",
        forecast_bg: "rgba(9, 14, 24, 0.52)",
        forecast_today_border: "#FCEE0A",
        forecast_today_bg: "rgba(252, 238, 10, 0.11)",
        forecast_today_glow: "rgba(252, 238, 10, 0.18)",
        curve_high: "#FCEE0A",
        curve_low: "#00F0FF",
        zodiac_border: "rgba(0, 240, 255, 0.30)",
        zodiac_bg: "rgba(10, 16, 28, 0.62)",
        zodiac_active_border: "#FCEE0A",
        zodiac_active_bg: "rgba(252, 238, 10, 0.22)",
        zodiac_active_glow: "rgba(252, 238, 10, 0.38)",
        card_bg: "rgba(10, 12, 20, 0.80)",
        card_border_primary: "rgba(252, 238, 10, 0.60)",
        card_glow_primary: "rgba(252, 238, 10, 0.18)",
        card_border_secondary: "rgba(0, 240, 255, 0.56)",
        card_glow_secondary: "rgba(0, 240, 255, 0.18)",
        card_border_idle: "rgba(140, 175, 195, 0.22)",
        ctrl_bg: "rgba(255, 255, 255, 0.04)",
        ctrl_border: "rgba(0, 240, 255, 0.22)",
        track_bg: "rgba(255, 255, 255, 0.09)",
    },
    cache: std::sync::OnceLock::new(),
};

/// 全息幻彩 · Holo Prism
pub static HOLO: Theme = Theme {
    id: "holo",
    name: "全息幻彩",
    en: "Holo Prism",
    fx: FxKind::Holo,
    raw: RawTokens {
        bg_start: "#060817",
        bg_mid: "#100D2A",
        bg_end: "#08182C",
        ambient1: "rgba(34, 245, 229, 0.17)",
        ambient2: "rgba(192, 108, 255, 0.19)",
        ambient3: "rgba(255, 79, 216, 0.15)",
        grid: "rgba(192, 108, 255, 0.22)",
        hud1: "#22F5E5",
        hud2: "#FF4FD8",
        primary: "#22F5E5",
        primary_soft: "rgba(34, 245, 229, 0.22)",
        primary_glow: "rgba(34, 245, 229, 0.40)",
        secondary: "#C06CFF",
        secondary_soft: "rgba(192, 108, 255, 0.26)",
        secondary_glow: "rgba(192, 108, 255, 0.42)",
        tertiary: "#FF4FD8",
        weekend: "#C06CFF",
        today_bg: "rgba(34, 245, 229, 0.18)",
        watermark: "rgba(192, 108, 255, 0.11)",
        clock_text: "#F4FAFF",
        clock_glow: "rgba(192, 108, 255, 0.45)",
        text_primary: "#F7F9FF",
        text_secondary: "#C2C6EB",
        text_muted: "#787CA8",
        btn_ink_primary: "#031918",
        btn_ink_secondary: "#FFFFFF",
        forecast_border: "rgba(192, 108, 255, 0.40)",
        forecast_bg: "rgba(14, 14, 42, 0.46)",
        forecast_today_border: "#22F5E5",
        forecast_today_bg: "rgba(34, 245, 229, 0.11)",
        forecast_today_glow: "rgba(34, 245, 229, 0.18)",
        curve_high: "#FF4FD8",
        curve_low: "#22F5E5",
        zodiac_border: "rgba(192, 108, 255, 0.34)",
        zodiac_bg: "rgba(16, 14, 44, 0.56)",
        zodiac_active_border: "#22F5E5",
        zodiac_active_bg: "rgba(34, 245, 229, 0.20)",
        zodiac_active_glow: "rgba(34, 245, 229, 0.38)",
        card_bg: "rgba(13, 12, 34, 0.72)",
        card_border_primary: "rgba(34, 245, 229, 0.54)",
        card_glow_primary: "rgba(34, 245, 229, 0.18)",
        card_border_secondary: "rgba(192, 108, 255, 0.56)",
        card_glow_secondary: "rgba(192, 108, 255, 0.20)",
        card_border_idle: "rgba(175, 165, 230, 0.22)",
        ctrl_bg: "rgba(220, 215, 255, 0.05)",
        ctrl_border: "rgba(192, 108, 255, 0.26)",
        track_bg: "rgba(220, 215, 255, 0.09)",
    },
    cache: std::sync::OnceLock::new(),
};

/// 血月赤刃 · Crimson Katana
pub static CRIMSON: Theme = Theme {
    id: "crimson",
    name: "血月赤刃",
    en: "Crimson Katana",
    fx: FxKind::Crimson,
    raw: RawTokens {
        bg_start: "#060407",
        bg_mid: "#110509",
        bg_end: "#1B050C",
        ambient1: "rgba(255, 30, 66, 0.16)",
        ambient2: "rgba(200, 220, 240, 0.09)",
        ambient3: "rgba(255, 30, 66, 0.12)",
        grid: "rgba(255, 30, 66, 0.20)",
        hud1: "#FF1E42",
        hud2: "#C8DCF0",
        primary: "#FF1E42",
        primary_soft: "rgba(255, 30, 66, 0.24)",
        primary_glow: "rgba(255, 30, 66, 0.46)",
        secondary: "#C8DCF0",
        secondary_soft: "rgba(200, 220, 240, 0.18)",
        secondary_glow: "rgba(200, 220, 240, 0.30)",
        tertiary: "#FF7A3D",
        weekend: "#FF5470",
        today_bg: "rgba(255, 30, 66, 0.24)",
        watermark: "rgba(255, 30, 66, 0.10)",
        clock_text: "#FFF5F7",
        clock_glow: "rgba(255, 30, 66, 0.44)",
        text_primary: "#FFF5F7",
        text_secondary: "#C8BDC2",
        text_muted: "#7C6B73",
        btn_ink_primary: "#FFFFFF",
        btn_ink_secondary: "#0A0D12",
        forecast_border: "rgba(200, 220, 240, 0.28)",
        forecast_bg: "rgba(18, 7, 11, 0.54)",
        forecast_today_border: "#FF1E42",
        forecast_today_bg: "rgba(255, 30, 66, 0.13)",
        forecast_today_glow: "rgba(255, 30, 66, 0.20)",
        curve_high: "#FF1E42",
        curve_low: "#C8DCF0",
        zodiac_border: "rgba(255, 84, 112, 0.28)",
        zodiac_bg: "rgba(20, 8, 12, 0.62)",
        zodiac_active_border: "#FF1E42",
        zodiac_active_bg: "rgba(255, 30, 66, 0.28)",
        zodiac_active_glow: "rgba(255, 30, 66, 0.44)",
        card_bg: "rgba(14, 6, 9, 0.80)",
        card_border_primary: "rgba(255, 30, 66, 0.62)",
        card_glow_primary: "rgba(255, 30, 66, 0.20)",
        card_border_secondary: "rgba(200, 220, 240, 0.40)",
        card_glow_secondary: "rgba(200, 220, 240, 0.14)",
        card_border_idle: "rgba(170, 140, 150, 0.20)",
        ctrl_bg: "rgba(255, 235, 240, 0.04)",
        ctrl_border: "rgba(255, 110, 130, 0.22)",
        track_bg: "rgba(255, 235, 240, 0.08)",
    },
    cache: std::sync::OnceLock::new(),
};

/// 赛博山海 · Cyber Guochao
pub static GUOCHAO: Theme = Theme {
    id: "guochao",
    name: "赛博山海",
    en: "Cyber Guochao",
    fx: FxKind::Guochao,
    raw: RawTokens {
        bg_start: "#060C12",
        bg_mid: "#0A1721",
        bg_end: "#190D12",
        ambient1: "rgba(24, 224, 193, 0.14)",
        ambient2: "rgba(255, 59, 48, 0.14)",
        ambient3: "rgba(245, 196, 81, 0.10)",
        grid: "rgba(24, 224, 193, 0.16)",
        hud1: "#FF3B30",
        hud2: "#18E0C1",
        primary: "#FF3B30",
        primary_soft: "rgba(255, 59, 48, 0.24)",
        primary_glow: "rgba(255, 59, 48, 0.42)",
        secondary: "#18E0C1",
        secondary_soft: "rgba(24, 224, 193, 0.22)",
        secondary_glow: "rgba(24, 224, 193, 0.34)",
        tertiary: "#F5C451",
        weekend: "#18E0C1",
        today_bg: "rgba(255, 59, 48, 0.26)",
        watermark: "rgba(245, 196, 81, 0.09)",
        clock_text: "#FAF6ED",
        clock_glow: "rgba(245, 196, 81, 0.32)",
        text_primary: "#FAF6EE",
        text_secondary: "#BDD4D0",
        text_muted: "#728B8C",
        btn_ink_primary: "#FFFFFF",
        btn_ink_secondary: "#041614",
        forecast_border: "rgba(24, 224, 193, 0.36)",
        forecast_bg: "rgba(9, 22, 30, 0.50)",
        forecast_today_border: "#FF3B30",
        forecast_today_bg: "rgba(255, 59, 48, 0.12)",
        forecast_today_glow: "rgba(255, 59, 48, 0.18)",
        curve_high: "#F5C451",
        curve_low: "#18E0C1",
        zodiac_border: "rgba(245, 196, 81, 0.28)",
        zodiac_bg: "rgba(11, 24, 32, 0.60)",
        zodiac_active_border: "#FF3B30",
        zodiac_active_bg: "rgba(255, 59, 48, 0.28)",
        zodiac_active_glow: "rgba(255, 59, 48, 0.42)",
        card_bg: "rgba(9, 18, 24, 0.78)",
        card_border_primary: "rgba(255, 59, 48, 0.56)",
        card_glow_primary: "rgba(255, 59, 48, 0.18)",
        card_border_secondary: "rgba(24, 224, 193, 0.50)",
        card_glow_secondary: "rgba(24, 224, 193, 0.16)",
        card_border_idle: "rgba(180, 195, 185, 0.20)",
        ctrl_bg: "rgba(250, 246, 238, 0.04)",
        ctrl_border: "rgba(24, 224, 193, 0.22)",
        track_bg: "rgba(250, 246, 238, 0.08)",
    },
    cache: std::sync::OnceLock::new(),
};

/// 极光终端 · Aurora Matrix
pub static AURORA: Theme = Theme {
    id: "aurora",
    name: "极光终端",
    en: "Aurora Matrix",
    fx: FxKind::None,
    raw: RawTokens {
        bg_start: "#050D0D",
        bg_mid: "#07171C",
        bg_end: "#09111E",
        ambient1: "rgba(0, 245, 160, 0.14)",
        ambient2: "rgba(0, 217, 245, 0.14)",
        ambient3: "rgba(0, 245, 160, 0.09)",
        grid: "rgba(0, 245, 160, 0.16)",
        hud1: "#00F5A0",
        hud2: "#00D9F5",
        primary: "#00F5A0",
        primary_soft: "rgba(0, 245, 160, 0.22)",
        primary_glow: "rgba(0, 245, 160, 0.36)",
        secondary: "#00D9F5",
        secondary_soft: "rgba(0, 217, 245, 0.22)",
        secondary_glow: "rgba(0, 217, 245, 0.34)",
        tertiary: "#D4FF3F",
        weekend: "#00D9F5",
        today_bg: "rgba(0, 245, 160, 0.18)",
        watermark: "rgba(0, 245, 160, 0.09)",
        clock_text: "#ECFFF8",
        clock_glow: "rgba(0, 245, 160, 0.30)",
        text_primary: "#F0FFF9",
        text_secondary: "#9FD3CE",
        text_muted: "#638C8B",
        btn_ink_primary: "#041410",
        btn_ink_secondary: "#041418",
        forecast_border: "rgba(0, 217, 245, 0.36)",
        forecast_bg: "rgba(6, 22, 26, 0.42)",
        forecast_today_border: "#00F5A0",
        forecast_today_bg: "rgba(0, 245, 160, 0.10)",
        forecast_today_glow: "rgba(0, 245, 160, 0.16)",
        curve_high: "#00F5A0",
        curve_low: "#00D9F5",
        zodiac_border: "rgba(0, 217, 245, 0.28)",
        zodiac_bg: "rgba(7, 24, 28, 0.56)",
        zodiac_active_border: "#00F5A0",
        zodiac_active_bg: "rgba(0, 245, 160, 0.22)",
        zodiac_active_glow: "rgba(0, 245, 160, 0.35)",
        card_bg: "rgba(6, 18, 22, 0.72)",
        card_border_primary: "rgba(0, 245, 160, 0.52)",
        card_glow_primary: "rgba(0, 245, 160, 0.16)",
        card_border_secondary: "rgba(0, 217, 245, 0.50)",
        card_glow_secondary: "rgba(0, 217, 245, 0.15)",
        card_border_idle: "rgba(130, 175, 175, 0.22)",
        ctrl_bg: "rgba(255, 255, 255, 0.04)",
        ctrl_border: "rgba(140, 200, 195, 0.20)",
        track_bg: "rgba(255, 255, 255, 0.08)",
    },
    cache: std::sync::OnceLock::new(),
};

/// 熔岩机甲 · Mecha Amber
pub static MECHA: Theme = Theme {
    id: "mecha",
    name: "熔岩机甲",
    en: "Mecha Amber",
    fx: FxKind::None,
    raw: RawTokens {
        bg_start: "#0C0807",
        bg_mid: "#180D09",
        bg_end: "#200B0E",
        ambient1: "rgba(255, 107, 26, 0.16)",
        ambient2: "rgba(255, 184, 48, 0.12)",
        ambient3: "rgba(255, 42, 75, 0.12)",
        grid: "rgba(255, 107, 26, 0.18)",
        hud1: "#FF6B1A",
        hud2: "#FFB830",
        primary: "#FF6B1A",
        primary_soft: "rgba(255, 107, 26, 0.24)",
        primary_glow: "rgba(255, 107, 26, 0.42)",
        secondary: "#FFB830",
        secondary_soft: "rgba(255, 184, 48, 0.22)",
        secondary_glow: "rgba(255, 184, 48, 0.34)",
        tertiary: "#FF2A4B",
        weekend: "#FFB830",
        today_bg: "rgba(255, 107, 26, 0.24)",
        watermark: "rgba(255, 140, 66, 0.10)",
        clock_text: "#FFF4EA",
        clock_glow: "rgba(255, 107, 26, 0.38)",
        text_primary: "#FFF6EE",
        text_secondary: "#D8B49E",
        text_muted: "#8F6A59",
        btn_ink_primary: "#1A0802",
        btn_ink_secondary: "#1A1002",
        forecast_border: "rgba(255, 184, 48, 0.34)",
        forecast_bg: "rgba(26, 13, 10, 0.46)",
        forecast_today_border: "#FF6B1A",
        forecast_today_bg: "rgba(255, 107, 26, 0.12)",
        forecast_today_glow: "rgba(255, 107, 26, 0.18)",
        curve_high: "#FF6B1A",
        curve_low: "#FFB830",
        zodiac_border: "rgba(255, 150, 80, 0.28)",
        zodiac_bg: "rgba(28, 14, 11, 0.56)",
        zodiac_active_border: "#FF6B1A",
        zodiac_active_bg: "rgba(255, 107, 26, 0.26)",
        zodiac_active_glow: "rgba(255, 107, 26, 0.38)",
        card_bg: "rgba(20, 11, 9, 0.76)",
        card_border_primary: "rgba(255, 107, 26, 0.58)",
        card_glow_primary: "rgba(255, 107, 26, 0.18)",
        card_border_secondary: "rgba(255, 184, 48, 0.48)",
        card_glow_secondary: "rgba(255, 184, 48, 0.14)",
        card_border_idle: "rgba(210, 150, 120, 0.20)",
        ctrl_bg: "rgba(255, 220, 190, 0.05)",
        ctrl_border: "rgba(255, 165, 110, 0.22)",
        track_bg: "rgba(255, 220, 190, 0.09)",
    },
    cache: std::sync::OnceLock::new(),
};

/// 雷霆冰蓝 · Arc Reactor
pub static ARC: Theme = Theme {
    id: "arc",
    name: "雷霆冰蓝",
    en: "Arc Reactor",
    fx: FxKind::None,
    raw: RawTokens {
        bg_start: "#030816",
        bg_mid: "#071530",
        bg_end: "#0B1D42",
        ambient1: "rgba(30, 167, 255, 0.18)",
        ambient2: "rgba(92, 230, 255, 0.15)",
        ambient3: "rgba(110, 92, 255, 0.14)",
        grid: "rgba(92, 230, 255, 0.18)",
        hud1: "#1EA7FF",
        hud2: "#5CE6FF",
        primary: "#1EA7FF",
        primary_soft: "rgba(30, 167, 255, 0.24)",
        primary_glow: "rgba(30, 167, 255, 0.44)",
        secondary: "#5CE6FF",
        secondary_soft: "rgba(92, 230, 255, 0.22)",
        secondary_glow: "rgba(92, 230, 255, 0.34)",
        tertiary: "#8B7BFF",
        weekend: "#5CE6FF",
        today_bg: "rgba(30, 167, 255, 0.24)",
        watermark: "rgba(92, 230, 255, 0.10)",
        clock_text: "#F0F9FF",
        clock_glow: "rgba(30, 167, 255, 0.42)",
        text_primary: "#F2FAFF",
        text_secondary: "#A8D0F0",
        text_muted: "#6386AD",
        btn_ink_primary: "#031224",
        btn_ink_secondary: "#031224",
        forecast_border: "rgba(92, 230, 255, 0.38)",
        forecast_bg: "rgba(7, 22, 48, 0.45)",
        forecast_today_border: "#5CE6FF",
        forecast_today_bg: "rgba(30, 167, 255, 0.14)",
        forecast_today_glow: "rgba(92, 230, 255, 0.20)",
        curve_high: "#5CE6FF",
        curve_low: "#8B7BFF",
        zodiac_border: "rgba(92, 230, 255, 0.28)",
        zodiac_bg: "rgba(8, 25, 56, 0.54)",
        zodiac_active_border: "#5CE6FF",
        zodiac_active_bg: "rgba(30, 167, 255, 0.28)",
        zodiac_active_glow: "rgba(92, 230, 255, 0.40)",
        card_bg: "rgba(6, 18, 42, 0.72)",
        card_border_primary: "rgba(30, 167, 255, 0.58)",
        card_glow_primary: "rgba(30, 167, 255, 0.18)",
        card_border_secondary: "rgba(92, 230, 255, 0.52)",
        card_glow_secondary: "rgba(92, 230, 255, 0.16)",
        card_border_idle: "rgba(130, 175, 225, 0.22)",
        ctrl_bg: "rgba(180, 225, 255, 0.05)",
        ctrl_border: "rgba(110, 190, 255, 0.22)",
        track_bg: "rgba(180, 225, 255, 0.09)",
    },
    cache: std::sync::OnceLock::new(),
};

/// 落日蒸汽波 · Sunset Overdrive
pub static SUNSET: Theme = Theme {
    id: "sunset",
    name: "落日蒸汽波",
    en: "Sunset Overdrive",
    fx: FxKind::None,
    raw: RawTokens {
        bg_start: "#0D0920",
        bg_mid: "#1C0E2E",
        bg_end: "#2B1024",
        ambient1: "rgba(255, 46, 147, 0.17)",
        ambient2: "rgba(255, 159, 46, 0.15)",
        ambient3: "rgba(56, 232, 255, 0.10)",
        grid: "rgba(255, 46, 147, 0.22)",
        hud1: "#FF2E93",
        hud2: "#FF9F2E",
        primary: "#FF2E93",
        primary_soft: "rgba(255, 46, 147, 0.25)",
        primary_glow: "rgba(255, 46, 147, 0.42)",
        secondary: "#FF9F2E",
        secondary_soft: "rgba(255, 159, 46, 0.22)",
        secondary_glow: "rgba(255, 159, 46, 0.36)",
        tertiary: "#38E8FF",
        weekend: "#FF9F2E",
        today_bg: "rgba(255, 46, 147, 0.24)",
        watermark: "rgba(255, 159, 46, 0.10)",
        clock_text: "#FFF4FA",
        clock_glow: "rgba(255, 46, 147, 0.36)",
        text_primary: "#FFF5FB",
        text_secondary: "#DEC0D8",
        text_muted: "#8F6E8B",
        btn_ink_primary: "#FFFFFF",
        btn_ink_secondary: "#1D0E02",
        forecast_border: "rgba(255, 159, 46, 0.36)",
        forecast_bg: "rgba(28, 13, 40, 0.46)",
        forecast_today_border: "#FF2E93",
        forecast_today_bg: "rgba(255, 46, 147, 0.12)",
        forecast_today_glow: "rgba(255, 46, 147, 0.18)",
        curve_high: "#FF9F2E",
        curve_low: "#38E8FF",
        zodiac_border: "rgba(255, 110, 175, 0.28)",
        zodiac_bg: "rgba(30, 14, 42, 0.56)",
        zodiac_active_border: "#FF9F2E",
        zodiac_active_bg: "rgba(255, 159, 46, 0.22)",
        zodiac_active_glow: "rgba(255, 159, 46, 0.36)",
        card_bg: "rgba(20, 10, 32, 0.74)",
        card_border_primary: "rgba(255, 46, 147, 0.56)",
        card_glow_primary: "rgba(255, 46, 147, 0.18)",
        card_border_secondary: "rgba(255, 159, 46, 0.50)",
        card_glow_secondary: "rgba(255, 159, 46, 0.15)",
        card_border_idle: "rgba(200, 150, 195, 0.22)",
        ctrl_bg: "rgba(255, 215, 240, 0.05)",
        ctrl_border: "rgba(255, 150, 200, 0.22)",
        track_bg: "rgba(255, 215, 240, 0.09)",
    },
    cache: std::sync::OnceLock::new(),
};

/// 黑金奢华 · Obsidian Gold
pub static OBSIDIAN: Theme = Theme {
    id: "obsidian",
    name: "黑金奢华",
    en: "Obsidian Gold",
    fx: FxKind::None,
    raw: RawTokens {
        bg_start: "#08080A",
        bg_mid: "#121216",
        bg_end: "#1A1610",
        ambient1: "rgba(232, 190, 98, 0.13)",
        ambient2: "rgba(130, 200, 229, 0.10)",
        ambient3: "rgba(232, 190, 98, 0.08)",
        grid: "rgba(232, 190, 98, 0.13)",
        hud1: "#E8BE62",
        hud2: "#9EC5D8",
        primary: "#E8BE62",
        primary_soft: "rgba(232, 190, 98, 0.20)",
        primary_glow: "rgba(232, 190, 98, 0.34)",
        secondary: "#82C8E5",
        secondary_soft: "rgba(130, 200, 229, 0.20)",
        secondary_glow: "rgba(130, 200, 229, 0.28)",
        tertiary: "#E57A54",
        weekend: "#E8BE62",
        today_bg: "rgba(232, 190, 98, 0.20)",
        watermark: "rgba(232, 190, 98, 0.08)",
        clock_text: "#FCF8F0",
        clock_glow: "rgba(232, 190, 98, 0.26)",
        text_primary: "#FAF6EE",
        text_secondary: "#C8C2B8",
        text_muted: "#7E7A72",
        btn_ink_primary: "#171207",
        btn_ink_secondary: "#07141C",
        forecast_border: "rgba(232, 190, 98, 0.30)",
        forecast_bg: "rgba(22, 20, 18, 0.52)",
        forecast_today_border: "#E8BE62",
        forecast_today_bg: "rgba(232, 190, 98, 0.10)",
        forecast_today_glow: "rgba(232, 190, 98, 0.14)",
        curve_high: "#E8BE62",
        curve_low: "#82C8E5",
        zodiac_border: "rgba(220, 200, 165, 0.24)",
        zodiac_bg: "rgba(24, 22, 20, 0.62)",
        zodiac_active_border: "#E8BE62",
        zodiac_active_bg: "rgba(232, 190, 98, 0.22)",
        zodiac_active_glow: "rgba(232, 190, 98, 0.30)",
        card_bg: "rgba(17, 17, 20, 0.78)",
        card_border_primary: "rgba(232, 190, 98, 0.52)",
        card_glow_primary: "rgba(232, 190, 98, 0.14)",
        card_border_secondary: "rgba(130, 200, 229, 0.44)",
        card_glow_secondary: "rgba(130, 200, 229, 0.12)",
        card_border_idle: "rgba(180, 175, 165, 0.20)",
        ctrl_bg: "rgba(255, 250, 240, 0.04)",
        ctrl_border: "rgba(220, 200, 165, 0.20)",
        track_bg: "rgba(255, 250, 240, 0.08)",
    },
    cache: std::sync::OnceLock::new(),
};

/// 酸性初号机 · Acid Biohazard
pub static ACID: Theme = Theme {
    id: "acid",
    name: "酸性初号机",
    en: "Acid Biohazard",
    fx: FxKind::None,
    raw: RawTokens {
        bg_start: "#0A0614",
        bg_mid: "#120A22",
        bg_end: "#081014",
        ambient1: "rgba(168, 85, 247, 0.20)",
        ambient2: "rgba(184, 255, 0, 0.12)",
        ambient3: "rgba(0, 255, 209, 0.10)",
        grid: "rgba(168, 85, 247, 0.22)",
        hud1: "#B8FF00",
        hud2: "#A855F7",
        primary: "#B8FF00",
        primary_soft: "rgba(184, 255, 0, 0.20)",
        primary_glow: "rgba(184, 255, 0, 0.36)",
        secondary: "#A855F7",
        secondary_soft: "rgba(168, 85, 247, 0.26)",
        secondary_glow: "rgba(168, 85, 247, 0.42)",
        tertiary: "#00FFD1",
        weekend: "#C084FC",
        today_bg: "rgba(184, 255, 0, 0.18)",
        watermark: "rgba(168, 85, 247, 0.12)",
        clock_text: "#F6FFE0",
        clock_glow: "rgba(184, 255, 0, 0.32)",
        text_primary: "#F7F5FF",
        text_secondary: "#C8B8E6",
        text_muted: "#7B6A9C",
        btn_ink_primary: "#0D1400",
        btn_ink_secondary: "#FFFFFF",
        forecast_border: "rgba(168, 85, 247, 0.42)",
        forecast_bg: "rgba(18, 10, 34, 0.50)",
        forecast_today_border: "#B8FF00",
        forecast_today_bg: "rgba(184, 255, 0, 0.10)",
        forecast_today_glow: "rgba(184, 255, 0, 0.16)",
        curve_high: "#B8FF00",
        curve_low: "#00FFD1",
        zodiac_border: "rgba(168, 85, 247, 0.34)",
        zodiac_bg: "rgba(20, 11, 38, 0.58)",
        zodiac_active_border: "#B8FF00",
        zodiac_active_bg: "rgba(184, 255, 0, 0.20)",
        zodiac_active_glow: "rgba(184, 255, 0, 0.34)",
        card_bg: "rgba(15, 9, 28, 0.76)",
        card_border_primary: "rgba(184, 255, 0, 0.52)",
        card_glow_primary: "rgba(184, 255, 0, 0.15)",
        card_border_secondary: "rgba(168, 85, 247, 0.58)",
        card_glow_secondary: "rgba(168, 85, 247, 0.20)",
        card_border_idle: "rgba(168, 130, 220, 0.24)",
        ctrl_bg: "rgba(210, 185, 255, 0.05)",
        ctrl_border: "rgba(168, 85, 247, 0.28)",
        track_bg: "rgba(210, 185, 255, 0.09)",
    },
    cache: std::sync::OnceLock::new(),
};

pub static THEMES: &[&Theme] = &[
    &NIGHTCITY, &HOLO, &CRIMSON, &GUOCHAO, &AURORA, &MECHA, &ARC, &SUNSET, &OBSIDIAN, &ACID,
];

pub fn by_id(id: &str) -> &'static Theme {
    THEMES
        .iter()
        .copied()
        .find(|t| t.id == id)
        .unwrap_or(THEMES[0])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_hex_and_rgba() {
        let c = parse_color("#FCEE0A");
        assert!((c.r - 252.0 / 255.0).abs() < 1e-6);
        assert!((c.g - 238.0 / 255.0).abs() < 1e-6);
        assert!((c.b - 10.0 / 255.0).abs() < 1e-6);
        assert_eq!(c.a, 1.0);
        let a = parse_color("rgba(0, 240, 255, 0.20)");
        assert!((a.g - 240.0 / 255.0).abs() < 1e-6);
        assert!((a.a - 0.20).abs() < 1e-6);
    }

    #[test]
    fn all_ten_themes_complete_and_unique() {
        assert_eq!(THEMES.len(), 10);
        let mut ids = std::collections::HashSet::new();
        for t in THEMES {
            assert!(ids.insert(t.id), "duplicate theme id {}", t.id);
            let tk = t.tokens();
            assert!(tk.text_primary.a > 0.9);
            assert!(tk.bg_mid.a > 0.9);
            assert!(tk.primary.a > 0.9);
        }
        assert_eq!(by_id("holo").fx, FxKind::Holo);
        assert_eq!(by_id("nightcity").fx, FxKind::Scanlines);
        assert_eq!(by_id("unknown").id, "nightcity");
    }

    #[test]
    fn nightcity_tokens_available() {
        let t = NIGHTCITY.tokens();
        assert!((t.primary.r - 252.0 / 255.0).abs() < 1e-6);
        assert!((t.secondary.b - 1.0).abs() < 1e-6);
    }
}
