// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Everything the CLI writes to stderr: errors, and the warnings and notes
//! allowed by the severity floor (CLI Standard, Diagnostics §1-§5).

use serde_json::json;

use crate::cli::error::{AppError, ExitCode};
use crate::cli::output::{self, Mode};
use crate::cli::render::sanitize;
use crate::cli::{envelope, GlobalArgs, DOCS_URL};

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
}

impl<'a> Reporter<'a> {
    pub fn new(mode: Mode, command: &'a str, global: &GlobalArgs) -> Self {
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
            print_human(severity, message, hint);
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
            print_human(Severity::Error, &err.message, Some(&err.hint));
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
}

fn print_human(severity: Severity, message: &str, hint: Option<&str>) {
    let tag = severity.name().to_uppercase();
    eprintln!("[{tag}] {}", sanitize(message));
    if let Some(hint) = hint {
        eprintln!("  hint: {}", sanitize(hint));
    }
}
