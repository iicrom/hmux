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
    pub bg_thought: Color,
    pub backdrop: Color,
    pub border_subtle: Color,
    pub border_focus: Color,
    pub border_warn: Color,
    pub divider: Color,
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
                bg_app: Color::Rgb(7, 10, 18),
                bg_panel: Color::Rgb(13, 19, 34),
                bg_surface: Color::Rgb(29, 41, 66),
                bg_active: Color::Rgb(32, 37, 80),
                bg_code: Color::Rgb(8, 12, 20),
                bg_user_bubble: Color::Rgb(25, 25, 71),
                bg_thought: Color::Rgb(20, 18, 40),
                backdrop: Color::Rgb(4, 6, 12),
                border_subtle: Color::Rgb(35, 48, 75),
                border_focus: Color::Rgb(129, 140, 248),
                border_warn: Color::Rgb(245, 158, 11),
                divider: Color::Rgb(26, 36, 56),
                text_primary: Color::Rgb(248, 250, 252),
                text_secondary: Color::Rgb(226, 232, 240),
                text_muted: Color::Rgb(148, 163, 184),
                accent: Color::Rgb(129, 140, 248),
                accent_secondary: Color::Rgb(56, 189, 248),
                status_idle: Color::Rgb(74, 222, 128),
                status_running: Color::Rgb(56, 189, 248),
                status_warn: Color::Rgb(251, 191, 36),
                status_elicit: Color::Rgb(167, 139, 250),
                status_error: Color::Rgb(251, 113, 133),
                diff_add_bg: Color::Rgb(9, 38, 36),
                diff_add_fg: Color::Rgb(110, 231, 183),
                diff_del_bg: Color::Rgb(45, 18, 30),
                diff_del_fg: Color::Rgb(253, 164, 175),
                selection_bg: Color::Rgb(67, 56, 202),
                selection_fg: Color::Rgb(255, 255, 255),
            },
            (ThemeMode::Dark, ColorProfile::Ansi256) => Self {
                mode,
                profile,
                bg_app: Color::Indexed(232),
                bg_panel: Color::Indexed(233),
                bg_surface: Color::Indexed(236),
                bg_active: Color::Indexed(60),
                bg_code: Color::Indexed(232),
                bg_user_bubble: Color::Indexed(60),
                bg_thought: Color::Indexed(235),
                backdrop: Color::Indexed(232),
                border_subtle: Color::Indexed(238),
                border_focus: Color::Indexed(105),
                border_warn: Color::Indexed(214),
                divider: Color::Indexed(236),
                text_primary: Color::Indexed(255),
                text_secondary: Color::Indexed(252),
                text_muted: Color::Indexed(245),
                accent: Color::Indexed(105),
                accent_secondary: Color::Indexed(75),
                status_idle: Color::Indexed(78),
                status_running: Color::Indexed(75),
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
                bg_app: Color::Rgb(244, 246, 251),
                bg_panel: Color::Rgb(255, 255, 255),
                bg_surface: Color::Rgb(241, 245, 249),
                bg_active: Color::Rgb(237, 237, 252),
                bg_code: Color::Rgb(15, 23, 42),
                bg_user_bubble: Color::Rgb(224, 231, 255),
                bg_thought: Color::Rgb(245, 243, 255),
                backdrop: Color::Rgb(203, 210, 222),
                border_subtle: Color::Rgb(226, 232, 240),
                border_focus: Color::Rgb(99, 102, 241),
                border_warn: Color::Rgb(217, 119, 6),
                divider: Color::Rgb(232, 237, 245),
                text_primary: Color::Rgb(15, 23, 42),
                text_secondary: Color::Rgb(30, 41, 59),
                text_muted: Color::Rgb(71, 85, 105),
                accent: Color::Rgb(79, 70, 229),
                accent_secondary: Color::Rgb(2, 132, 199),
                status_idle: Color::Rgb(5, 150, 105),
                status_running: Color::Rgb(2, 132, 199),
                status_warn: Color::Rgb(217, 119, 6),
                status_elicit: Color::Rgb(124, 58, 237),
                status_error: Color::Rgb(225, 29, 72),
                diff_add_bg: Color::Rgb(222, 245, 237),
                diff_add_fg: Color::Rgb(6, 95, 70),
                diff_del_bg: Color::Rgb(253, 228, 232),
                diff_del_fg: Color::Rgb(159, 18, 57),
                selection_bg: Color::Rgb(79, 70, 229),
                selection_fg: Color::Rgb(255, 255, 255),
            },
            (ThemeMode::Light, ColorProfile::Ansi256) => Self {
                mode,
                profile,
                bg_app: Color::Indexed(254),
                bg_panel: Color::Indexed(231),
                bg_surface: Color::Indexed(255),
                bg_active: Color::Indexed(189),
                bg_code: Color::Indexed(235),
                bg_user_bubble: Color::Indexed(189),
                bg_thought: Color::Indexed(255),
                backdrop: Color::Indexed(252),
                border_subtle: Color::Indexed(252),
                border_focus: Color::Indexed(62),
                border_warn: Color::Indexed(172),
                divider: Color::Indexed(253),
                text_primary: Color::Indexed(234),
                text_secondary: Color::Indexed(238),
                text_muted: Color::Indexed(244),
                accent: Color::Indexed(62),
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
                selection_fg: Color::Indexed(231),
            },
        }
    }
}
