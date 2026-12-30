// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Decides whether accessible mode is on (Standard §18.1).

use std::env;
use std::fmt;

use serde::Deserialize;

const ENV_VAR: &str = "SPACECRAFT_A11Y";

/// The `[accessibility]` table of the configuration file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub enabled: Option<bool>,
}

/// What turned accessible mode on or off.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Source {
    Flag,
    Environment,
    Config,
    Hint,
    #[default]
    Default,
}

impl fmt::Display for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Source::Flag => "the command line",
            Source::Environment => "`SPACECRAFT_A11Y`",
            Source::Config => "the configuration file",
            Source::Hint => "the `TERM` or `GTK_MODULES` variable",
            Source::Default => "the built-in default",
        })
    }
}

/// Whether accessible mode is on, and why.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Accessibility {
    pub enabled: bool,
    pub source: Source,
    /// A setting that could not be used.
    pub warning: Option<String>,
}

impl Accessibility {
    /// Decide from the flags, the environment and the configuration file.
    pub fn detect(flag: Option<bool>, config: Option<bool>) -> Self {
        let raw = env::var_os(ENV_VAR).filter(|value| !value.is_empty());
        let env = raw
            .as_ref()
            .and_then(|value| parse(&value.to_string_lossy()));
        let warning = (raw.is_some() && env.is_none())
            .then(|| format!("`{ENV_VAR}` was ignored: use `1` or `0`"));
        // NO_COLOR is not a hint: many sighted people set it, and it would
        // take the full-screen TUI away from them.
        let hint = env::var_os("TERM").is_some_and(|term| term == "dumb")
            || env::var("GTK_MODULES").is_ok_and(|list| loads_bridge(&list));
        Self {
            warning,
            ..Self::resolve(flag, env, config, hint)
        }
    }

    /// The first source with an opinion decides.
    fn resolve(
        flag: Option<bool>,
        env: Option<bool>,
        config: Option<bool>,
        hint: bool,
    ) -> Self {
        let (source, enabled) = [
            (Source::Flag, flag),
            (Source::Environment, env),
            (Source::Config, config),
            (Source::Hint, hint.then_some(true)),
        ]
        .into_iter()
        .find_map(|(source, choice)| Some((source, choice?)))
        .unwrap_or_default();
        Self {
            enabled,
            source,
            warning: None,
        }
    }
}

fn parse(value: &str) -> Option<bool> {
    match value {
        "1" | "true" => Some(true),
        "0" | "false" => Some(false),
        _ => None,
    }
}

/// Whether a `GTK_MODULES` list loads the screen-reader bridge.
fn loads_bridge(list: &str) -> bool {
    let has = |name| list.split(':').any(|module| module == name);
    has("gail") && has("atk")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources_are_tried_in_order() {
        // Verifies: WMX-SRS-015
        let resolve = |flag, env, config, hint| {
            let result = Accessibility::resolve(flag, env, config, hint);
            (result.enabled, result.source)
        };
        let (on, off) = (Some(true), Some(false));
        assert_eq!(resolve(off, on, on, true), (false, Source::Flag));
        assert_eq!(resolve(None, off, on, true), (false, Source::Environment));
        assert_eq!(resolve(None, None, off, true), (false, Source::Config));
        assert_eq!(resolve(None, None, None, true), (true, Source::Hint));
        assert_eq!(resolve(None, None, None, false), (false, Source::Default));
    }

    #[test]
    fn values_are_read_strictly() {
        assert_eq!(parse("1"), Some(true));
        assert_eq!(parse("0"), Some(false));
        assert_eq!(parse("maybe"), None);
        assert!(loads_bridge("canberra:gail:atk"));
        assert!(!loads_bridge("gail"));
    }
}
