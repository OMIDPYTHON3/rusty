//! Terminal color themes. Every theme keeps a dark background and a
//! high-contrast accent pair, matching the Strata Monitor reference look.

use ratatui::style::Color;

#[derive(Debug, Clone, Copy)]
pub struct Theme {
    pub bg: Color,
    pub fg: Color,
    pub dim: Color,
    pub accent: Color,
    pub accent2: Color,
    pub warn: Color,
    pub error: Color,
    pub ok: Color,
    pub border: Color,
    pub border_focus: Color,
    pub gauge_bg: Color,
}

pub const THEME_NAMES: [&str; 5] = ["strata", "amber", "ocean", "mono", "magenta"];

pub fn get(name: &str) -> Theme {
    match name {
        "amber" => Theme {
            bg: Color::Rgb(12, 10, 6),
            fg: Color::Rgb(230, 220, 200),
            dim: Color::Rgb(90, 80, 60),
            accent: Color::Rgb(255, 176, 0),
            accent2: Color::Rgb(255, 220, 120),
            warn: Color::Rgb(255, 210, 80),
            error: Color::Rgb(255, 90, 70),
            ok: Color::Rgb(160, 255, 120),
            border: Color::Rgb(70, 60, 40),
            border_focus: Color::Rgb(255, 176, 0),
            gauge_bg: Color::Rgb(40, 34, 20),
        },
        "ocean" => Theme {
            bg: Color::Rgb(4, 10, 16),
            fg: Color::Rgb(210, 230, 240),
            dim: Color::Rgb(60, 90, 110),
            accent: Color::Rgb(0, 200, 255),
            accent2: Color::Rgb(120, 255, 220),
            warn: Color::Rgb(255, 200, 80),
            error: Color::Rgb(255, 90, 90),
            ok: Color::Rgb(80, 255, 180),
            border: Color::Rgb(30, 60, 80),
            border_focus: Color::Rgb(0, 200, 255),
            gauge_bg: Color::Rgb(12, 30, 42),
        },
        "mono" => Theme {
            bg: Color::Rgb(10, 10, 10),
            fg: Color::Rgb(220, 220, 220),
            dim: Color::Rgb(90, 90, 90),
            accent: Color::Rgb(240, 240, 240),
            accent2: Color::Rgb(180, 180, 180),
            warn: Color::Rgb(220, 220, 220),
            error: Color::Rgb(255, 255, 255),
            ok: Color::Rgb(200, 200, 200),
            border: Color::Rgb(70, 70, 70),
            border_focus: Color::Rgb(240, 240, 240),
            gauge_bg: Color::Rgb(35, 35, 35),
        },
        "magenta" => Theme {
            bg: Color::Rgb(12, 6, 14),
            fg: Color::Rgb(235, 220, 240),
            dim: Color::Rgb(90, 65, 100),
            accent: Color::Rgb(255, 90, 220),
            accent2: Color::Rgb(120, 220, 255),
            warn: Color::Rgb(255, 200, 100),
            error: Color::Rgb(255, 80, 100),
            ok: Color::Rgb(120, 255, 180),
            border: Color::Rgb(70, 40, 80),
            border_focus: Color::Rgb(255, 90, 220),
            gauge_bg: Color::Rgb(35, 18, 42),
        },
        _ => Theme {
            bg: Color::Rgb(3, 8, 6),
            fg: Color::Rgb(220, 240, 230),
            dim: Color::Rgb(60, 90, 75),
            accent: Color::Rgb(0, 255, 140),
            accent2: Color::Rgb(0, 220, 255),
            warn: Color::Rgb(255, 210, 80),
            error: Color::Rgb(255, 80, 90),
            ok: Color::Rgb(0, 255, 140),
            border: Color::Rgb(40, 70, 55),
            border_focus: Color::Rgb(0, 255, 140),
            gauge_bg: Color::Rgb(14, 34, 25),
        },
    }
}

pub fn next(name: &str) -> &'static str {
    let idx = THEME_NAMES.iter().position(|t| *t == name).unwrap_or(0);
    THEME_NAMES[(idx + 1) % THEME_NAMES.len()]
}

/// Color for a utilization value, used consistently across panels.
pub fn load_color(theme: &Theme, pct: f64) -> Color {
    if pct >= 90.0 {
        theme.error
    } else if pct >= 70.0 {
        theme.warn
    } else {
        theme.accent
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_resolves() {
        for name in THEME_NAMES {
            let theme = get(name);
            assert!(matches!(theme.accent, Color::Rgb(..)));
        }
    }

    #[test]
    fn cycles_through_all_themes() {
        let mut name = "strata";
        for _ in 0..THEME_NAMES.len() {
            name = next(name);
        }
        assert_eq!(name, "strata");
    }

    #[test]
    fn unknown_theme_falls_back() {
        assert_eq!(get("does-not-exist").accent, get("strata").accent);
    }
}
