// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! The Steelbore palette family (Standard §11): role colors for each
//! registered theme, looked up by slug.

use std::collections::{BTreeMap, HashMap};
use std::sync::LazyLock;

use ratatui::style::Color;
use serde::Deserialize;

/// The project's own palette, used when nothing else is declared.
pub const DEFAULT: &str = "steelbore";
/// The palette-independent theme that uses only the terminal's own colors.
pub const MONO: &str = "steelbore-mono";

const HIGH_CONTRAST: &str = "-high-contrast";

/// Role colors of one theme (Standard §11.1).
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(from = "Roles")]
pub struct Palette {
    pub background: Color,
    pub surface: Color,
    pub surface_alt: Color,
    pub foreground: Color,
    pub accent: Color,
    pub structure: Color,
    pub success: Color,
    pub error: Color,
    pub warning: Color,
    pub focus: Color,
    pub border: Color,
    /// Only Classic has this role.
    pub info: Option<Color>,
}

/// Roles as declared. Classic predates the optional ones (Standard §11.2).
#[derive(Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
struct Roles {
    background: Color,
    surface: Option<Color>,
    surface_alt: Option<Color>,
    foreground: Color,
    accent: Color,
    structure: Option<Color>,
    success: Color,
    error: Color,
    warning: Option<Color>,
    focus: Option<Color>,
    border: Option<Color>,
    info: Option<Color>,
}

impl From<Roles> for Palette {
    fn from(roles: Roles) -> Self {
        let structure = roles.structure.unwrap_or(roles.accent);
        Self {
            background: roles.background,
            surface: roles.surface.unwrap_or(roles.background),
            surface_alt: roles.surface_alt.unwrap_or(roles.background),
            foreground: roles.foreground,
            accent: roles.accent,
            structure,
            success: roles.success,
            error: roles.error,
            warning: roles.warning.unwrap_or(roles.error),
            focus: roles.focus.unwrap_or(roles.accent),
            border: roles.border.unwrap_or(structure),
            info: roles.info,
        }
    }
}

impl Palette {
    /// `steelbore-mono`: the terminal's own 16 colors.
    pub const fn mono() -> Self {
        Self {
            background: Color::Reset,
            surface: Color::Reset,
            surface_alt: Color::Reset,
            foreground: Color::Reset,
            accent: Color::White,
            structure: Color::Blue,
            success: Color::Green,
            error: Color::Red,
            warning: Color::Yellow,
            focus: Color::Reset,
            border: Color::Reset,
            info: None,
        }
    }

    pub fn find(slug: &str) -> Option<Self> {
        if slug == MONO {
            return Some(Self::mono());
        }
        FAMILY.themes.get(slug).copied()
    }
}

#[derive(Deserialize)]
struct Family {
    themes: BTreeMap<String, Palette>,
    cvd: HashMap<String, String>,
    pair: HashMap<String, String>,
}

static FAMILY: LazyLock<Family> = LazyLock::new(|| {
    toml::from_str(include_str!("palettes.toml"))
        .expect("the embedded palette data is checked by tests")
});

/// Every registered slug.
pub fn slugs() -> impl Iterator<Item = &'static str> {
    FAMILY.themes.keys().map(String::as_str).chain([MONO])
}

/// The sibling for color-vision deficiency, which may be `slug` itself.
pub fn cvd_sibling(slug: &str) -> Option<&'static str> {
    FAMILY.cvd.get(slug).map(String::as_str)
}

pub fn high_contrast_sibling(slug: &str) -> Option<&'static str> {
    let sibling = format!("{slug}{HIGH_CONTRAST}");
    FAMILY
        .themes
        .get_key_value(&sibling)
        .map(|(key, _)| key.as_str())
}

/// The light palette of a dark one, and the reverse.
pub fn counterpart(slug: &str) -> Option<&'static str> {
    FAMILY.pair.get(slug).map(String::as_str)
}

/// Whether `slug` names a variant rather than a base palette. Some base
/// palettes end in `-cvd` because they need no sibling.
pub fn is_variant(slug: &str) -> bool {
    slug == MONO
        || slug.ends_with(HIGH_CONTRAST)
        || (slug.ends_with("-cvd") && cvd_sibling(slug) != Some(slug))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn required_themes_are_registered() {
        for base in [
            "steelbore",
            "steelbore-blue",
            "steelbore-magnetar",
            "steelbore-biolume",
            "steelbore-navywhite",
            "tokyonight",
            "steelbore-hanzosteel",
            "steelbore-blackpinkpanther",
            "steelbore-green",
            "steelbore-greenalt",
            "steelbore-umbra-cvd",
        ] {
            assert!(Palette::find(base).is_some(), "{base}");
            assert!(high_contrast_sibling(base).is_some(), "{base}");
        }
        assert!(Palette::find(MONO).is_some());
        assert!(Palette::find("solarized-dark").is_none());
    }

    #[test]
    fn relations_point_at_registered_themes() {
        for target in FAMILY.cvd.values().chain(FAMILY.pair.values()) {
            assert!(Palette::find(target).is_some(), "{target}");
        }
    }

    #[test]
    fn variants_are_told_from_bases() {
        for slug in [
            "steelbore-mono",
            "steelbore-cvd",
            "steelbore-cvd-high-contrast",
            "steelbore-umbra-cvd-high-contrast",
        ] {
            assert!(is_variant(slug), "{slug}");
        }
        for slug in ["steelbore", "steelbore-umbra-cvd", "steelbore-dawn"] {
            assert!(!is_variant(slug), "{slug}");
        }
    }
}
