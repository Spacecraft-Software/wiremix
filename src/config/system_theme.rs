// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Chooses the theme (Standard §11.6): first a palette, from the first source
//! that names a usable one, then a variant of that palette.
//!
//! A bad declaration is never an error. It is noted, and the next source
//! decides.

use std::env;
use std::fmt;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::config::palette::{self, Palette};

const ENV_VAR: &str = "SPACECRAFT_THEME";
const SYSTEM_FILE: &str = "/etc/steelbore/theme.toml";

/// The `[theme]` table of a declaration file.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Declaration {
    active: Option<String>,
    dark: Option<String>,
    light: Option<String>,
    follow_color_scheme: Option<bool>,
    high_contrast: Option<bool>,
    cvd: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DeclarationFile {
    theme: Declaration,
    #[serde(default, rename = "meta")]
    _meta: Meta,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Meta {
    #[serde(rename = "standard")]
    _standard: Option<String>,
    #[serde(rename = "source")]
    _source: Option<String>,
}

/// The desktop's light or dark preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorScheme {
    Dark,
    Light,
}

/// Everything outside wiremix's own configuration that affects the theme.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Signals {
    user: Declaration,
    env: Option<String>,
    system: Declaration,
    /// Known only to the desktop app; a terminal has no way to ask.
    pub platform: Option<ColorScheme>,
    /// The desktop asks for more contrast. Desktop app only, like `platform`.
    pub high_contrast: bool,
    no_color: bool,
    /// Accessible mode, which calls for the high-contrast variant.
    pub accessible: bool,
    warnings: Vec<String>,
}

impl Signals {
    /// Read the declaration files and the environment. `no_color` is whether
    /// a flag or variable turned color off.
    pub fn detect(no_color: bool) -> Self {
        let mut warnings = Vec::new();
        let user = config_home()
            .map(|dir| read(&dir.join("steelbore/theme.toml"), &mut warnings))
            .unwrap_or_default();
        let system = read(Path::new(SYSTEM_FILE), &mut warnings);
        Self {
            user,
            env: env::var(ENV_VAR).ok().filter(|slug| !slug.is_empty()),
            system,
            platform: None,
            high_contrast: false,
            no_color,
            accessible: false,
            warnings,
        }
    }

    /// A setting from the user's file or, if absent there, the system's.
    fn setting<T>(&self, get: impl Fn(&Declaration) -> Option<T>) -> Option<T> {
        get(&self.user).or_else(|| get(&self.system))
    }

    /// The theme for the desktop's light or dark preference.
    fn for_platform(&self) -> Option<String> {
        if self.setting(|d| d.follow_color_scheme) == Some(false) {
            return None;
        }
        match self.platform? {
            ColorScheme::Dark => self
                .setting(|d| d.dark.clone())
                .or_else(|| Some(palette::DEFAULT.to_string())),
            ColorScheme::Light => {
                self.setting(|d| d.light.clone()).or_else(|| {
                    palette::counterpart(palette::DEFAULT).map(String::from)
                })
            }
        }
    }
}

/// The user's configuration directory.
pub fn config_home() -> Option<PathBuf> {
    let set = |key| env::var_os(key).filter(|value| !value.is_empty());
    set("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| set("HOME").map(|home| PathBuf::from(home).join(".config")))
}

fn read(path: &Path, warnings: &mut Vec<String>) -> Declaration {
    let parsed = match fs::read_to_string(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => {
            return Declaration::default();
        }
        Err(e) => Err(e.to_string()),
        Ok(text) => toml::from_str::<DeclarationFile>(&text)
            .map_err(|e| e.message().to_string()),
    };
    match parsed {
        Ok(file) => file.theme,
        Err(reason) => {
            warnings.push(format!(
                "theme declaration `{}` was ignored: {reason}",
                path.display()
            ));
            Declaration::default()
        }
    }
}

/// Which source named the palette.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Source {
    InApp,
    User,
    Environment,
    System,
    Platform,
    #[default]
    Default,
}

impl fmt::Display for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Source::InApp => "`--theme` or the configuration file",
            Source::User => "the per-user theme declaration",
            Source::Environment => "`SPACECRAFT_THEME`",
            Source::System => "the system theme declaration",
            Source::Platform => "the desktop's color scheme",
            Source::Default => "the built-in default",
        })
    }
}

/// Which signal picked the variant.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Overlay {
    #[default]
    None,
    Pinned,
    NoColor,
    Cvd,
    HighContrast,
}

/// The chosen theme, and why.
#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    /// A palette slug, or the name of a theme in the configuration file.
    pub name: String,
    pub source: Source,
    pub overlay: Overlay,
    /// Whether color may be used at all.
    pub color: bool,
    /// Declarations that could not be used.
    pub warnings: Vec<String>,
    /// Requests that had no effect, for `--verbose`.
    pub notes: Vec<String>,
    pub signals: Signals,
    /// The palette before a variant was picked.
    base: String,
    /// Whether `base` is a theme from the configuration file.
    custom: bool,
}

impl Default for Choice {
    fn default() -> Self {
        Self::resolve(Signals::default(), None, |_| false)
    }
}

impl Choice {
    /// Pick a theme. `in_app` is the user's choice within wiremix, which may
    /// also be a theme that `is_custom` recognizes.
    pub fn resolve(
        signals: Signals,
        in_app: Option<&str>,
        is_custom: impl Fn(&str) -> bool,
    ) -> Self {
        let mut warnings = signals.warnings.clone();
        let mut notes = Vec::new();

        let candidates = [
            (Source::InApp, in_app.map(String::from)),
            (Source::User, signals.user.active.clone()),
            (Source::Environment, signals.env.clone()),
            (Source::System, signals.system.active.clone()),
            (Source::Platform, signals.for_platform()),
        ];
        let (source, base) = candidates
            .into_iter()
            .filter_map(|(source, slug)| Some((source, slug?)))
            .find(|(source, slug)| {
                let usable = Palette::find(slug).is_some()
                    || (*source == Source::InApp && is_custom(slug));
                if !usable {
                    warnings.push(format!(
                        "theme `{slug}` from {source} does not exist"
                    ));
                }
                usable
            })
            .unwrap_or((Source::Default, palette::DEFAULT.to_string()));

        let custom = Palette::find(&base).is_none()
            || (source == Source::InApp && is_custom(&base));
        let (overlay, name) = if palette::is_variant(&base) {
            (Overlay::Pinned, base.clone())
        } else if custom {
            // The user's own theme has no variants.
            (Overlay::None, base.clone())
        } else {
            overlay(&signals, base.clone(), &mut notes)
        };

        Self {
            name,
            source,
            overlay,
            color: !signals.no_color || overlay == Overlay::Pinned,
            warnings,
            notes,
            signals,
            base,
            custom,
        }
    }

    /// Choose again with the same in-app choice but other signals.
    pub fn with_signals(&self, signals: Signals) -> Self {
        let in_app =
            (self.source == Source::InApp).then_some(self.base.as_str());
        Self::resolve(signals, in_app, |_| self.custom)
    }

    /// The theme's colors. A theme from the configuration file has no roles,
    /// so it gets the terminal's own colors.
    pub fn palette(&self) -> Palette {
        Palette::find(&self.name).unwrap_or(Palette::mono())
    }
}

/// Pick the variant of `base`.
fn overlay(
    signals: &Signals,
    base: String,
    notes: &mut Vec<String>,
) -> (Overlay, String) {
    if signals.no_color {
        return (Overlay::NoColor, palette::MONO.to_string());
    }
    let high_contrast = signals.accessible
        || signals.high_contrast
        || signals.setting(|d| d.high_contrast) == Some(true);
    if signals.setting(|d| d.cvd) == Some(true) {
        if let Some(sibling) = palette::cvd_sibling(&base) {
            let lifted = high_contrast
                .then(|| palette::high_contrast_sibling(sibling))
                .flatten();
            return (Overlay::Cvd, lifted.unwrap_or(sibling).to_string());
        }
        notes.push(format!(
            "`cvd` had no effect because `{base}` has no such variant"
        ));
    }
    if high_contrast {
        if let Some(sibling) = palette::high_contrast_sibling(&base) {
            return (Overlay::HighContrast, sibling.to_string());
        }
    }
    (Overlay::None, base)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn declare(toml: &str) -> Declaration {
        toml::from_str(toml).unwrap()
    }

    fn resolve(signals: &Signals, in_app: Option<&str>) -> Choice {
        Choice::resolve(signals.clone(), in_app, |name| name == "mine")
    }

    #[test]
    fn sources_are_tried_in_order() {
        let mut signals = Signals {
            user: declare("active = 'steelbore-blue'"),
            env: Some(String::from("tokyonight")),
            system: declare("active = 'steelbore-green'"),
            platform: Some(ColorScheme::Light),
            ..Default::default()
        };
        let choice = resolve(&signals, Some("steelbore-magnetar"));
        assert_eq!(choice.name, "steelbore-magnetar");
        assert_eq!(resolve(&signals, None).name, "steelbore-blue");
        signals.user = Declaration::default();
        assert_eq!(resolve(&signals, None).name, "tokyonight");
        signals.env = None;
        assert_eq!(resolve(&signals, None).name, "steelbore-green");
        signals.system = Declaration::default();
        assert_eq!(resolve(&signals, None).name, "steelbore-dawn");
        signals.platform = None;
        let choice = resolve(&signals, None);
        assert_eq!(choice.name, "steelbore");
        assert_eq!(choice.source, Source::Default);
    }

    #[test]
    fn unusable_names_are_skipped_with_a_warning() {
        let signals = Signals {
            // Custom themes count only inside wiremix.
            env: Some(String::from("mine")),
            system: declare("active = 'steelbore-green'"),
            ..Default::default()
        };
        let choice = resolve(&signals, Some("typo"));
        assert_eq!(choice.name, "steelbore-green");
        assert_eq!(choice.warnings.len(), 2);
        assert_eq!(resolve(&signals, Some("mine")).name, "mine");
    }

    #[test]
    fn desktop_preference_uses_declared_themes() {
        let mut signals = Signals {
            user: declare("light = 'tokyonight-light'"),
            platform: Some(ColorScheme::Light),
            ..Default::default()
        };
        assert_eq!(resolve(&signals, None).name, "tokyonight-light");
        signals.system = declare("follow-color-scheme = false");
        assert_eq!(resolve(&signals, None).name, "steelbore");
    }

    #[test]
    fn variants_follow_the_signals() {
        let mut signals = Signals {
            system: declare("high-contrast = true"),
            ..Default::default()
        };
        let name = |s: &Signals, slug| resolve(s, Some(slug)).name;
        assert_eq!(name(&signals, "steelbore"), "steelbore-high-contrast");
        signals.user = declare("cvd = true");
        assert_eq!(name(&signals, "steelbore"), "steelbore-cvd-high-contrast");
        assert_eq!(
            name(&signals, "steelbore-umbra-cvd"),
            "steelbore-umbra-cvd-high-contrast"
        );
        let classic = resolve(&signals, Some("steelbore-classic"));
        assert_eq!(classic.name, "steelbore-classic-high-contrast");
        assert_eq!(classic.notes.len(), 1);

        signals.no_color = true;
        let mono = resolve(&signals, Some("steelbore"));
        assert_eq!((mono.name.as_str(), mono.color), ("steelbore-mono", false));
        let pinned = resolve(&signals, Some("steelbore-high-contrast"));
        assert_eq!(pinned.name, "steelbore-high-contrast");
        assert!(pinned.color);
        assert!(!resolve(&signals, Some("mine")).color);
    }

    #[test]
    fn accessible_mode_raises_contrast_but_not_over_no_color() {
        let mut signals = Signals {
            accessible: true,
            ..Default::default()
        };
        assert_eq!(resolve(&signals, None).name, "steelbore-high-contrast");
        signals.no_color = true;
        assert_eq!(resolve(&signals, None).name, "steelbore-mono");
    }

    #[test]
    fn new_signals_keep_the_choice() {
        let contrast = Signals {
            high_contrast: true,
            ..Default::default()
        };
        let again = |name| {
            resolve(&Signals::default(), Some(name))
                .with_signals(contrast.clone())
                .name
        };
        assert_eq!(again("tokyonight"), "tokyonight-high-contrast");
        assert_eq!(again("mine"), "mine");
    }

    #[test]
    fn declaration_files_reject_unknown_keys() {
        let good = "[theme]\nactive = 'steelbore'\n[meta]\nstandard = '11.6'";
        assert!(toml::from_str::<DeclarationFile>(good).is_ok());
        let bad = "[theme]\nactive = 'steelbore'\ncolor = '#fff'";
        assert!(toml::from_str::<DeclarationFile>(bad).is_err());
    }

    #[test]
    fn unreadable_files_are_ignored_with_a_warning() {
        let mut warnings = Vec::new();
        let missing = Path::new("/nonexistent/theme.toml");
        assert_eq!(read(missing, &mut warnings), Declaration::default());
        assert!(warnings.is_empty());
        // A directory cannot be read as a file.
        assert_eq!(read(Path::new("/"), &mut warnings), Declaration::default());
        assert_eq!(warnings.len(), 1);
    }
}
