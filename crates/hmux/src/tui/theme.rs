use ratatui::style::Color;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
}

impl ThemeMode {
    pub fn toggle(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::Dark,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Dark => "暗黑",
            Self::Light => "明亮",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorProfile {
    TrueColor,
    Ansi256,
}

impl ColorProfile {
    pub fn detect() -> Self {
        if let Ok(force) = std::env::var("HMUX_TRUECOLOR") {
            let f = force.trim().to_ascii_lowercase();
            if f == "1" || f == "true" || f == "yes" {
                return Self::TrueColor;
            }
            if f == "0" || f == "false" || f == "no" {
                return Self::Ansi256;
            }
        }
        if let Ok(ct) = std::env::var("COLORTERM") {
            let lower = ct.to_ascii_lowercase();
            if lower.contains("truecolor") || lower.contains("24bit") {
                return Self::TrueColor;
            }
        }
        Self::Ansi256
    }
}

#[derive(Debug, Clone)]
pub struct Theme {
    pub mode: ThemeMode,
    pub profile: ColorProfile,
    pub bg_app: Color,
    pub bg_panel: Color,
    pub bg_surface: Color,
    pub bg_active: Color,
    pub bg_code: Color,
    pub bg_user_bubble: Color,
    pub bg_assistant_bubble: Color,
    pub bg_thought: Color,
    pub border_subtle: Color,
    pub border_focus: Color,
    pub border_warn: Color,
    pub text_primary: Color,
    pub text_secondary: Color,
    pub text_muted: Color,
    pub accent: Color,
    pub accent_secondary: Color,
    pub status_idle: Color,
    pub status_running: Color,
    pub status_warn: Color,
    pub status_elicit: Color,
    pub status_error: Color,
    pub diff_add_bg: Color,
    pub diff_add_fg: Color,
    pub diff_del_bg: Color,
    pub diff_del_fg: Color,
    pub selection_bg: Color,
    pub selection_fg: Color,
}

impl Theme {
    pub fn from_mode(mode: ThemeMode, profile: ColorProfile) -> Self {
        match (mode, profile) {
            (ThemeMode::Dark, ColorProfile::TrueColor) => Self {
                mode,
                profile,
                bg_app: Color::Rgb(15, 23, 42),
                bg_panel: Color::Rgb(20, 29, 49),
                bg_surface: Color::Rgb(30, 41, 59),
                bg_active: Color::Rgb(49, 46, 129),
                bg_code: Color::Rgb(11, 17, 30),
                bg_user_bubble: Color::Rgb(37, 47, 94),
                bg_assistant_bubble: Color::Rgb(23, 33, 54),
                bg_thought: Color::Rgb(30, 27, 56),
                border_subtle: Color::Rgb(51, 65, 85),
                border_focus: Color::Rgb(99, 102, 241),
                border_warn: Color::Rgb(245, 158, 11),
                text_primary: Color::Rgb(241, 245, 249),
                text_secondary: Color::Rgb(203, 213, 225),
                text_muted: Color::Rgb(148, 163, 184),
                accent: Color::Rgb(129, 140, 248),
                accent_secondary: Color::Rgb(56, 189, 248),
                status_idle: Color::Rgb(34, 197, 94),
                status_running: Color::Rgb(56, 189, 248),
                status_warn: Color::Rgb(245, 158, 11),
                status_elicit: Color::Rgb(167, 139, 250),
                status_error: Color::Rgb(244, 63, 94),
                diff_add_bg: Color::Rgb(18, 54, 38),
                diff_add_fg: Color::Rgb(134, 239, 172),
                diff_del_bg: Color::Rgb(68, 24, 34),
                diff_del_fg: Color::Rgb(253, 164, 175),
                selection_bg: Color::Rgb(79, 70, 229),
                selection_fg: Color::Rgb(255, 255, 255),
            },
            (ThemeMode::Dark, ColorProfile::Ansi256) => Self {
                mode,
                profile,
                bg_app: Color::Indexed(234),
                bg_panel: Color::Indexed(235),
                bg_surface: Color::Indexed(237),
                bg_active: Color::Indexed(60),
                bg_code: Color::Indexed(233),
                bg_user_bubble: Color::Indexed(24),
                bg_assistant_bubble: Color::Indexed(236),
                bg_thought: Color::Indexed(53),
                border_subtle: Color::Indexed(240),
                border_focus: Color::Indexed(105),
                border_warn: Color::Indexed(214),
                text_primary: Color::Indexed(255),
                text_secondary: Color::Indexed(251),
                text_muted: Color::Indexed(245),
                accent: Color::Indexed(111),
                accent_secondary: Color::Indexed(81),
                status_idle: Color::Indexed(77),
                status_running: Color::Indexed(81),
                status_warn: Color::Indexed(214),
                status_elicit: Color::Indexed(141),
                status_error: Color::Indexed(204),
                diff_add_bg: Color::Indexed(22),
                diff_add_fg: Color::Indexed(120),
                diff_del_bg: Color::Indexed(52),
                diff_del_fg: Color::Indexed(217),
                selection_bg: Color::Indexed(62),
                selection_fg: Color::Indexed(255),
            },
            (ThemeMode::Light, ColorProfile::TrueColor) => Self {
                mode,
                profile,
                bg_app: Color::Rgb(248, 250, 252),
                bg_panel: Color::Rgb(241, 245, 249),
                bg_surface: Color::Rgb(226, 232, 240),
                bg_active: Color::Rgb(224, 231, 255),
                bg_code: Color::Rgb(30, 41, 59),
                bg_user_bubble: Color::Rgb(224, 231, 255),
                bg_assistant_bubble: Color::Rgb(255, 255, 255),
                bg_thought: Color::Rgb(243, 232, 255),
                border_subtle: Color::Rgb(203, 213, 225),
                border_focus: Color::Rgb(79, 70, 229),
                border_warn: Color::Rgb(217, 119, 6),
                text_primary: Color::Rgb(15, 23, 42),
                text_secondary: Color::Rgb(51, 65, 85),
                text_muted: Color::Rgb(100, 116, 139),
                accent: Color::Rgb(79, 70, 229),
                accent_secondary: Color::Rgb(2, 132, 199),
                status_idle: Color::Rgb(22, 163, 74),
                status_running: Color::Rgb(2, 132, 199),
                status_warn: Color::Rgb(217, 119, 6),
                status_elicit: Color::Rgb(124, 58, 237),
                status_error: Color::Rgb(225, 29, 72),
                diff_add_bg: Color::Rgb(220, 252, 231),
                diff_add_fg: Color::Rgb(22, 101, 52),
                diff_del_bg: Color::Rgb(255, 228, 230),
                diff_del_fg: Color::Rgb(159, 18, 57),
                selection_bg: Color::Rgb(79, 70, 229),
                selection_fg: Color::Rgb(255, 255, 255),
            },
            (ThemeMode::Light, ColorProfile::Ansi256) => Self {
                mode,
                profile,
                bg_app: Color::Indexed(255),
                bg_panel: Color::Indexed(254),
                bg_surface: Color::Indexed(252),
                bg_active: Color::Indexed(189),
                bg_code: Color::Indexed(236),
                bg_user_bubble: Color::Indexed(189),
                bg_assistant_bubble: Color::Indexed(231),
                bg_thought: Color::Indexed(225),
                border_subtle: Color::Indexed(249),
                border_focus: Color::Indexed(62),
                border_warn: Color::Indexed(172),
                text_primary: Color::Indexed(234),
                text_secondary: Color::Indexed(238),
                text_muted: Color::Indexed(244),
                accent: Color::Indexed(57),
                accent_secondary: Color::Indexed(32),
                status_idle: Color::Indexed(28),
                status_running: Color::Indexed(32),
                status_warn: Color::Indexed(172),
                status_elicit: Color::Indexed(92),
                status_error: Color::Indexed(160),
                diff_add_bg: Color::Indexed(194),
                diff_add_fg: Color::Indexed(22),
                diff_del_bg: Color::Indexed(224),
                diff_del_fg: Color::Indexed(88),
                selection_bg: Color::Indexed(62),
                selection_fg: Color::Indexed(255),
            },
        }
    }
}
