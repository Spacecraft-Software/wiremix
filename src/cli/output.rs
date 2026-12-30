// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Output-mode detection and field projection (CLI Standard §5, §6, §8).

use std::collections::BTreeSet;
use std::io::IsTerminal;

use serde_json::Value;

use crate::cli::GlobalArgs;

/// The `--format` values accepted by every command.
///
/// `explore` is the TUI. The last four wrap `schema` output for a specific
/// tool-calling API and are only valid with that command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
#[clap(rename_all = "lowercase")]
pub enum Format {
    Json,
    Jsonl,
    Yaml,
    Csv,
    Explore,
    /// `schema` only: Anthropic tool definitions
    Anthropic,
    /// `schema` only: OpenAI strict function definitions
    Openai,
    /// `schema` only: Gemini function declarations
    Gemini,
    /// `schema` only: MCP `tools/list` result
    Mcp,
}

impl Format {
    /// Whether this format only applies to `wiremix schema`.
    pub fn is_schema_only(self) -> bool {
        matches!(
            self,
            Format::Anthropic | Format::Openai | Format::Gemini | Format::Mcp
        )
    }
}

/// `--color` control.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
#[clap(rename_all = "lowercase")]
pub enum ColorWhen {
    Never,
    Always,
    Auto,
}

/// Whether color was turned on or off by a flag or variable, first match wins
/// (CLI Standard, output modes §6). `None` leaves it to the output device.
pub fn color_setting(global: &GlobalArgs) -> Option<bool> {
    let set = |key| std::env::var_os(key).is_some_and(|v| !v.is_empty());
    if global.no_color || global.color == Some(ColorWhen::Never) {
        Some(false)
    } else if global.color == Some(ColorWhen::Always) || set("FORCE_COLOR") {
        Some(true)
    } else if set("NO_COLOR")
        || std::env::var_os("CLICOLOR").is_some_and(|v| v == "0")
    {
        Some(false)
    } else {
        None
    }
}

/// Whether text written to stderr should be colored.
pub fn color_stderr(global: &GlobalArgs) -> bool {
    color_setting(global)
        .unwrap_or_else(|| capable_term() && std::io::stderr().is_terminal())
}

/// The resolved rendering for a one-shot command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Human,
    Json,
    Jsonl,
    Yaml,
    Csv,
}

/// Outcome of the §5 detection cascade.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resolved {
    /// Run the interactive TUI (`--format explore`).
    Tui,
    /// Produce one-shot output in the given mode.
    Output(Mode),
}

/// Resolve the effective output mode (CLI Standard §5 cascade). First match
/// wins: explicit flag → agent env → stdout TTY → non-TTY → human fallback.
pub fn resolve(json: bool, format: Option<Format>) -> Resolved {
    if json {
        return Resolved::Output(Mode::Json);
    }
    if let Some(format) = format {
        return match format {
            Format::Json => Resolved::Output(Mode::Json),
            Format::Jsonl => Resolved::Output(Mode::Jsonl),
            Format::Yaml => Resolved::Output(Mode::Yaml),
            Format::Csv => Resolved::Output(Mode::Csv),
            Format::Explore => Resolved::Tui,
            Format::Anthropic
            | Format::Openai
            | Format::Gemini
            | Format::Mcp => Resolved::Output(Mode::Json),
        };
    }
    if agent_env() {
        return Resolved::Output(Mode::Json);
    }
    if std::io::stdout().is_terminal() {
        Resolved::Output(Mode::Human)
    } else {
        Resolved::Output(Mode::Json)
    }
}

/// Whether an agent/automation environment variable requests machine mode
/// (CLI Standard §5, Agentic CLI §4). `CLAUDECODE`/`CURSOR_AGENT`/`GEMINI_CLI`
/// are informational only and deliberately not consulted here.
pub fn agent_env() -> bool {
    agent_set() || ci_set()
}

/// Whether an agent is running us. Any non-empty value counts: agents set
/// these to a descriptive string, not to a boolean.
pub fn agent_set() -> bool {
    ["AI_AGENT", "AGENT"]
        .iter()
        .any(|key| std::env::var_os(key).is_some_and(|v| !v.is_empty()))
}

/// Whether `CI` is set to a true value.
fn ci_set() -> bool {
    std::env::var_os("CI")
        .is_some_and(|v| !v.is_empty() && v != "0" && v != "false")
}

/// Whether `TERM` names a terminal that understands escape sequences.
fn capable_term() -> bool {
    std::env::var_os("TERM")
        .is_some_and(|term| !term.is_empty() && term != "dumb")
}

/// Why the TUI cannot run here, if it cannot. `requested` is whether the user
/// asked for it with `--format explore`, which overrides `CI`. The accessible
/// version (`linear`) needs nothing a dumb terminal lacks.
pub fn tui_blocker(requested: bool, linear: bool) -> Option<&'static str> {
    if agent_set() {
        Some("an agent environment variable is set")
    } else if ci_set() && !requested {
        Some("`CI` is set")
    } else if !std::io::stdout().is_terminal() {
        Some("stdout is not a terminal")
    } else if !linear && !capable_term() {
        Some("`TERM` is `dumb` or not set")
    } else {
        None
    }
}

/// Parse a free-text argument, rejecting input no PipeWire name can match.
pub fn parse_text(text: &str) -> Result<String, String> {
    if text.is_empty() {
        Err(String::from("must not be empty"))
    } else if text.chars().any(char::is_control) {
        Err(String::from("must not contain control characters"))
    } else {
        Ok(text.to_string())
    }
}

/// Restrict every record in `value` to the requested field names
/// (`--fields`). Reduces token cost for agents (§8). Non-object values and
/// unknown field names are left untouched / dropped respectively.
pub fn project_fields(value: &mut Value, fields: &[String]) {
    let keep: BTreeSet<&str> = fields.iter().map(String::as_str).collect();
    match value {
        Value::Array(items) => {
            for item in items.iter_mut() {
                retain(item, &keep);
            }
        }
        other => retain(other, &keep),
    }
}

fn retain(value: &mut Value, keep: &BTreeSet<&str>) {
    if let Value::Object(map) = value {
        map.retain(|key, _| keep.contains(key.as_str()));
    }
}
