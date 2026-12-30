// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Everything the CLI writes to stderr: errors, and the warnings and notes
//! allowed by the severity floor (CLI Standard, Diagnostics §1-§5).

use ratatui::style::Color;
use serde_json::json;

use crate::cli::error::{AppError, ExitCode};
use crate::cli::output::{self, Mode};
use crate::cli::render::sanitize;
use crate::cli::{envelope, GlobalArgs, DOCS_URL};
use crate::config::palette::Palette;
use crate::config::system_theme::{Choice, Signals};

/// Message severity, lowest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Info,
    Ok,
    Warn,
    Error,
}

impl Severity {
    fn name(self) -> &'static str {
        match self {
            Severity::Info => "info",
            Severity::Ok => "ok",
            Severity::Warn => "warn",
            Severity::Error => "error",
        }
    }
}

/// Writes diagnostics for one command invocation.
#[derive(Debug)]
pub struct Reporter<'a> {
    pub mode: Mode,
    pub command: &'a str,
    floor: Severity,
    /// Colors for messages, if they are to be colored.
    palette: Option<Palette>,
}

impl<'a> Reporter<'a> {
    /// `theme` is the configured theme, if the configuration was read.
    pub fn new(
        mode: Mode,
        command: &'a str,
        global: &GlobalArgs,
        theme: Option<&Choice>,
    ) -> Self {
        let palette = (mode == Mode::Human && output::color_stderr(global))
            .then(|| match theme {
                Some(theme) => theme.palette(),
                None => {
                    Choice::resolve(Signals::detect(false), None, |_| false)
                        .palette()
                }
            });
        let floor = if global.quiet {
            Severity::Error
        } else if global.verbose {
            Severity::Info
        } else if output::agent_set() {
            Severity::Warn
        } else {
            Severity::Ok
        };
        Self {
            mode,
            command,
            floor,
            palette,
        }
    }

    /// Note something useful for debugging; shown with `--verbose`.
    pub fn info(&self, code: &str, message: &str) {
        self.emit(Severity::Info, code, message, None);
    }

    /// Warn that the result may not be what the caller asked for. `hint` is a
    /// runnable command.
    pub fn warn(&self, code: &str, message: &str, hint: &str) {
        self.emit(Severity::Warn, code, message, Some(hint));
    }

    fn emit(
        &self,
        severity: Severity,
        code: &str,
        message: &str,
        hint: Option<&str>,
    ) {
        if severity < self.floor {
            return;
        }
        if self.mode == Mode::Human {
            self.print_human(severity, message, hint);
            return;
        }
        let mut body = json!({
            "severity": severity.name(),
            "code": code,
            "message": message,
            "timestamp": envelope::now(),
            "command": self.command,
        });
        if let Some(hint) = hint {
            body["hint"] = json!(hint);
        }
        eprintln!("{}", json!({ "diagnostic": body }));
    }

    /// Report a failure. Never suppressed.
    pub fn error(&self, err: &AppError) -> ExitCode {
        if self.mode == Mode::Human {
            self.print_human(Severity::Error, &err.message, Some(&err.hint));
        } else {
            let object = json!({
                "error": {
                    "code": err.code,
                    "exit_code": err.exit_code().code(),
                    "message": err.message,
                    "hint": err.hint,
                    "timestamp": envelope::now(),
                    "command": self.command,
                    "docs_url": DOCS_URL,
                }
            });
            eprintln!("{object}");
        }
        err.exit_code()
    }

    fn print_human(
        &self,
        severity: Severity,
        message: &str,
        hint: Option<&str>,
    ) {
        let tag = format!("[{}]", severity.name().to_uppercase());
        let color = self.palette.map(|palette| match severity {
            Severity::Error => palette.error,
            Severity::Warn => palette.warning,
            Severity::Ok => palette.success,
            Severity::Info => palette.structure,
        });
        let bold = severity >= Severity::Warn;
        eprintln!("{} {}", paint(&tag, color, bold), sanitize(message));
        if let Some(hint) = hint {
            let hint = format!("hint: {}", sanitize(hint));
            let accent = self.palette.map(|palette| palette.accent);
            eprintln!("  {}", paint(&hint, accent, false));
        }
    }
}

/// Wrap `text` in the escape sequences for `color`.
fn paint(text: &str, color: Option<Color>, bold: bool) -> String {
    let Some(color) = color else {
        return text.to_string();
    };
    let code = match color {
        Color::Rgb(r, g, b) => format!("38;2;{r};{g};{b}"),
        Color::Red => String::from("31"),
        Color::Green => String::from("32"),
        Color::Yellow => String::from("33"),
        Color::Blue => String::from("34"),
        Color::White => String::from("97"),
        _ => String::from("39"),
    };
    let weight = if bold { "1;" } else { "" };
    format!("\u{1b}[{weight}{code}m{text}\u{1b}[0m")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paint_adds_escapes_only_with_a_color() {
        assert_eq!(paint("x", None, true), "x");
        assert_eq!(
            paint("x", Some(Color::Rgb(1, 2, 3)), true),
            "\u{1b}[1;38;2;1;2;3mx\u{1b}[0m"
        );
    }
}
