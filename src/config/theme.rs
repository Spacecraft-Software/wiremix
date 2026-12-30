// SPDX-FileCopyrightText: 2025-2026 Thomas Sowell <tom@ldtlb.com>
// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;

use anyhow::Context;
use ratatui::style::{Color, Modifier, Style};
use serde::{de::Error, Deserialize};

use crate::config::palette::{self, Palette};
use crate::config::Theme;

// This is what actually gets parsed from the config.
#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct ThemeOverlay {
    inherit: Option<String>,
    base: Option<StyleDef>,
    default_device: Option<StyleDef>,
    default_stream: Option<StyleDef>,
    selector: Option<StyleDef>,
    tab: Option<StyleDef>,
    tab_selected: Option<StyleDef>,
    tab_marker: Option<StyleDef>,
    list_more: Option<StyleDef>,
    node_title: Option<StyleDef>,
    node_target: Option<StyleDef>,
    volume: Option<StyleDef>,
    volume_empty: Option<StyleDef>,
    volume_filled: Option<StyleDef>,
    meter_inactive: Option<StyleDef>,
    meter_active: Option<StyleDef>,
    meter_overload: Option<StyleDef>,
    meter_center_inactive: Option<StyleDef>,
    meter_center_active: Option<StyleDef>,
    config_device: Option<StyleDef>,
    config_profile: Option<StyleDef>,
    dropdown_icon: Option<StyleDef>,
    dropdown_border: Option<StyleDef>,
    dropdown_item: Option<StyleDef>,
    dropdown_selected: Option<StyleDef>,
    dropdown_more: Option<StyleDef>,
    help_border: Option<StyleDef>,
    help_item: Option<StyleDef>,
    help_more: Option<StyleDef>,
}

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
struct StyleDef {
    pub fg: Option<Color>,
    pub bg: Option<Color>,
    pub underline_color: Option<Color>,
    #[serde(default = "default_modifier")]
    pub add_modifier: Modifier,
    #[serde(default = "default_modifier")]
    pub sub_modifier: Modifier,
}

fn default_modifier() -> Modifier {
    Modifier::empty()
}

impl From<StyleDef> for Style {
    fn from(def: StyleDef) -> Self {
        Self {
            fg: def.fg,
            bg: def.bg,
            underline_color: def.underline_color,
            add_modifier: def.add_modifier,
            sub_modifier: def.sub_modifier,
        }
    }
}

impl TryFrom<ThemeOverlay> for Theme {
    type Error = anyhow::Error;

    fn try_from(overlay: ThemeOverlay) -> Result<Self, Self::Error> {
        let mut theme = match overlay.inherit.as_deref() {
            Some(name) => Theme::builtin(name)
                .with_context(|| format!("'{name}' is not a built-in theme"))?,
            None => Theme::default(),
        };

        macro_rules! set {
            ($field:ident) => {
                if let Some($field) = overlay.$field {
                    theme.$field = $field.into();
                }
            };
        }

        set!(base);
        set!(default_device);
        set!(default_stream);
        set!(selector);
        set!(tab);
        set!(tab_selected);
        set!(tab_marker);
        set!(list_more);
        set!(node_title);
        set!(node_target);
        set!(volume);
        set!(volume_empty);
        set!(volume_filled);
        set!(meter_inactive);
        set!(meter_active);
        set!(meter_overload);
        set!(meter_center_inactive);
        set!(meter_center_active);
        set!(config_device);
        set!(config_profile);
        set!(dropdown_icon);
        set!(dropdown_border);
        set!(dropdown_item);
        set!(dropdown_selected);
        set!(dropdown_more);
        set!(help_border);
        set!(help_item);
        set!(help_more);

        Ok(theme)
    }
}

impl From<&Palette> for Theme {
    fn from(palette: &Palette) -> Self {
        if let Some(info) = palette.info {
            return Theme::classic(palette, info);
        }
        let base = Style::default()
            .fg(palette.foreground)
            .bg(palette.background);
        // In some palettes the accent and focus colors lack the contrast for
        // text, so they are only used for symbols.
        let accent = base.fg(palette.accent);
        let structure = base.fg(palette.structure);
        let border = base.fg(palette.border);
        Self {
            base,
            default_device: base,
            default_stream: base,
            selector: base.fg(palette.focus),
            tab: base,
            tab_selected: base.add_modifier(Modifier::BOLD),
            tab_marker: accent.add_modifier(Modifier::BOLD),
            list_more: structure,
            node_title: base,
            node_target: structure,
            volume: base,
            volume_empty: structure,
            volume_filled: accent,
            meter_inactive: structure,
            meter_active: base.fg(palette.success),
            meter_overload: base.fg(palette.error),
            meter_center_inactive: structure,
            meter_center_active: base.fg(palette.success),
            config_device: base,
            config_profile: structure,
            dropdown_icon: structure,
            dropdown_border: border,
            dropdown_item: base,
            dropdown_selected: base.add_modifier(Modifier::REVERSED),
            dropdown_more: structure,
            help_border: border,
            help_item: base,
            help_more: structure,
        }
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            base: Style::default(),
            default_device: Style::default(),
            default_stream: Style::default(),
            selector: Style::default().fg(Color::LightCyan),
            tab: Style::default(),
            tab_selected: Style::default().fg(Color::LightCyan),
            tab_marker: Style::default().fg(Color::LightCyan),
            list_more: Style::default().fg(Color::DarkGray),
            node_title: Style::default(),
            node_target: Style::default(),
            volume: Style::default(),
            volume_empty: Style::default().fg(Color::DarkGray),
            volume_filled: Style::default().fg(Color::LightBlue),
            meter_inactive: Style::default().fg(Color::DarkGray),
            meter_active: Style::default().fg(Color::LightGreen),
            meter_overload: Style::default().fg(Color::Red),
            meter_center_inactive: Style::default().fg(Color::DarkGray),
            meter_center_active: Style::default().fg(Color::LightGreen),
            config_device: Style::default(),
            config_profile: Style::default(),
            dropdown_icon: Style::default(),
            dropdown_border: Style::default(),
            dropdown_item: Style::default(),
            dropdown_selected: Style::default()
                .fg(Color::LightCyan)
                .add_modifier(Modifier::REVERSED),
            dropdown_more: Style::default().fg(Color::DarkGray),
            help_border: Style::default(),
            help_item: Style::default(),
            help_more: Style::default().fg(Color::DarkGray),
        }
    }
}

impl Theme {
    /// The built-in themes that are not part of the palette family.
    pub fn defaults() -> HashMap<String, Theme> {
        HashMap::from([
            (String::from("default"), Theme::default()),
            (String::from("nocolor"), Theme::nocolor()),
            (String::from("plain"), Theme::plain()),
        ])
    }

    /// A built-in theme by name.
    pub fn builtin(name: &str) -> Option<Theme> {
        match name {
            "default" => Some(Theme::default()),
            "nocolor" => Some(Theme::nocolor()),
            "plain" => Some(Theme::plain()),
            palette::MONO => Some(Theme::mono()),
            slug => Palette::find(slug).map(|palette| Theme::from(&palette)),
        }
    }

    /// Lit and unlit symbols look alike, so without color the difference has
    /// to come from attributes.
    fn mono() -> Self {
        let palette = Palette::mono();
        let nocolor = Theme::nocolor();
        Self {
            tab_marker: nocolor.tab_marker.fg(palette.accent),
            node_target: nocolor.node_target.fg(palette.structure),
            volume_filled: nocolor.volume_filled.fg(palette.accent),
            meter_active: nocolor.meter_active.fg(palette.success),
            meter_overload: nocolor
                .meter_overload
                .fg(palette.error)
                .add_modifier(Modifier::REVERSED),
            meter_center_active: nocolor
                .meter_center_active
                .fg(palette.success),
            config_profile: nocolor.config_profile.fg(palette.structure),
            ..nocolor
        }
    }

    /// Steelbore Classic, whose six roles do not map onto the newer ones.
    fn classic(palette: &Palette, info: Color) -> Self {
        let base = Style::default()
            .fg(palette.foreground)
            .bg(palette.background);
        let accent = base.fg(palette.accent);
        Self {
            base,
            default_device: base,
            default_stream: base,
            selector: accent,
            tab: base,
            tab_selected: accent.add_modifier(Modifier::BOLD),
            tab_marker: accent,
            list_more: accent,
            node_title: base,
            node_target: base.fg(info),
            volume: base,
            volume_empty: accent,
            volume_filled: base,
            meter_inactive: accent,
            meter_active: base.fg(palette.success),
            meter_overload: base.fg(palette.error),
            meter_center_inactive: accent,
            meter_center_active: base.fg(palette.success),
            config_device: base,
            config_profile: base.fg(info),
            dropdown_icon: accent,
            dropdown_border: accent,
            dropdown_item: base,
            dropdown_selected: accent.add_modifier(Modifier::REVERSED),
            dropdown_more: accent,
            help_border: accent,
            help_item: base,
            help_more: accent,
        }
    }

    fn nocolor() -> Self {
        Self {
            base: Style::default(),
            default_device: Style::default(),
            default_stream: Style::default(),
            selector: Style::default().add_modifier(Modifier::BOLD),
            tab: Style::default(),
            tab_selected: Style::default().add_modifier(Modifier::BOLD),
            tab_marker: Style::default().add_modifier(Modifier::BOLD),
            list_more: Style::default(),
            node_title: Style::default(),
            node_target: Style::default(),
            volume: Style::default(),
            volume_empty: Style::default().add_modifier(Modifier::DIM),
            volume_filled: Style::default().add_modifier(Modifier::BOLD),
            meter_inactive: Style::default().add_modifier(Modifier::DIM),
            meter_active: Style::default().add_modifier(Modifier::BOLD),
            meter_overload: Style::default().add_modifier(Modifier::BOLD),
            meter_center_inactive: Style::default().add_modifier(Modifier::DIM),
            meter_center_active: Style::default().add_modifier(Modifier::BOLD),
            config_device: Style::default(),
            config_profile: Style::default(),
            dropdown_icon: Style::default(),
            dropdown_border: Style::default(),
            dropdown_item: Style::default(),
            dropdown_selected: Style::default()
                .add_modifier(Modifier::REVERSED | Modifier::BOLD),
            dropdown_more: Style::default(),
            help_border: Style::default(),
            help_item: Style::default(),
            help_more: Style::default(),
        }
    }

    fn plain() -> Self {
        Self {
            base: Style::default(),
            default_device: Style::default(),
            default_stream: Style::default(),
            selector: Style::default(),
            tab: Style::default(),
            tab_selected: Style::default(),
            tab_marker: Style::default(),
            list_more: Style::default(),
            node_title: Style::default(),
            node_target: Style::default(),
            volume: Style::default(),
            volume_empty: Style::default(),
            volume_filled: Style::default(),
            meter_inactive: Style::default(),
            meter_active: Style::default(),
            meter_overload: Style::default(),
            meter_center_inactive: Style::default(),
            meter_center_active: Style::default(),
            config_device: Style::default(),
            config_profile: Style::default(),
            dropdown_icon: Style::default(),
            dropdown_border: Style::default(),
            dropdown_item: Style::default(),
            dropdown_selected: Style::default(),
            dropdown_more: Style::default(),
            help_border: Style::default(),
            help_item: Style::default(),
            help_more: Style::default(),
        }
    }

    /// Merge deserialized themes with defaults
    pub fn merge<'de, D>(
        deserializer: D,
    ) -> Result<HashMap<String, Theme>, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let configured =
            HashMap::<String, ThemeOverlay>::deserialize(deserializer)?;
        let mut merged = configured
            .into_iter()
            .map(|(key, value)| {
                Theme::try_from(value)
                    .map_err(D::Error::custom)
                    .map(move |theme| (key, theme))
            })
            .collect::<Result<HashMap<String, Theme>, D::Error>>()?;
        for (name, theme) in Theme::defaults() {
            merged.entry(name).or_insert(theme);
        }
        Ok(merged)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_field_theme() {
        let config = r#"
        unknown = "unknown"
        "#;
        assert!(toml::from_str::<ThemeOverlay>(config).is_err());
    }

    #[test]
    fn unknown_field_style() {
        let config = r#"
        unknown = "unknown"
        "#;
        assert!(toml::from_str::<StyleDef>(config).is_err());
    }

    #[test]
    fn inherit_nonexistent() {
        let config = r#"
        inherit = "doesntexist"
        tab_selected = { }
        "#;

        let overlay = toml::from_str::<ThemeOverlay>(config).unwrap();
        let theme = Theme::try_from(overlay);
        assert!(theme.is_err());
    }

    #[test]
    fn inherit() {
        let names = palette::slugs().chain(["default", "nocolor", "plain"]);
        for builtin_key in names {
            let builtin = Theme::builtin(builtin_key).unwrap();
            let config = format!(
                r#"
            inherit = "{builtin_key}"
            tab_selected = {{ }}
            "#
            );

            let overlay = toml::from_str::<ThemeOverlay>(&config).unwrap();
            let theme = Theme::try_from(overlay).unwrap();
            assert_eq!(theme.tab_selected, Style::default());
            assert_eq!(theme.selector, builtin.selector);
        }
    }

    /// WCAG contrast ratio of two colors.
    fn contrast(a: Color, b: Color) -> f64 {
        let luminance = |color| {
            let Color::Rgb(r, g, b) = color else {
                panic!("{color} is not an RGB color")
            };
            let [r, g, b] = [r, g, b].map(|channel| {
                let c = f64::from(channel) / 255.0;
                if c <= 0.04045 {
                    c / 12.92
                } else {
                    ((c + 0.055) / 1.055).powf(2.4)
                }
            });
            0.2126 * r + 0.7152 * g + 0.0722 * b
        };
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn palette_themes_are_readable() {
        // Verifies: WMX-SRS-019
        for slug in palette::slugs().filter(|slug| *slug != palette::MONO) {
            let theme = Theme::builtin(slug).unwrap();
            let check = |style: Style, minimum: f64| {
                let ratio = contrast(style.fg.unwrap(), style.bg.unwrap());
                assert!(ratio >= minimum, "{slug}: {style:?} is {ratio:.2}");
            };
            for text in [
                theme.base,
                theme.tab,
                theme.tab_selected,
                theme.node_title,
                theme.node_target,
                theme.volume,
                theme.config_profile,
                theme.dropdown_item,
                theme.dropdown_selected,
                theme.help_item,
            ] {
                check(text, 4.5);
            }
            for symbol in [
                theme.selector,
                theme.tab_marker,
                theme.volume_empty,
                theme.volume_filled,
                theme.meter_inactive,
                theme.meter_active,
                theme.meter_overload,
                theme.dropdown_border,
                theme.help_border,
            ] {
                check(symbol, 3.0);
            }
        }
    }

    #[test]
    fn mono_meters_differ_without_color() {
        let theme = Theme::builtin(palette::MONO).unwrap();
        let attributes = [
            theme.meter_inactive.add_modifier,
            theme.meter_active.add_modifier,
            theme.meter_overload.add_modifier,
        ];
        assert_ne!(attributes[0], attributes[1]);
        assert_ne!(attributes[1], attributes[2]);
    }
}
