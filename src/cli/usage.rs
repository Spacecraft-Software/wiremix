// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Command-line parsing, with clap's own errors reported the same way as
//! every other CLI error (CLI Standard §4).

use std::ffi::OsString;

use clap::error::ErrorKind;
use clap::{CommandFactory, FromArgMatches, Parser, ValueEnum};
use serde_json::json;

use crate::cli::diagnostic::Reporter;
use crate::cli::envelope::Response;
use crate::cli::error::{AppError, ExitCode};
use crate::cli::output::{self, Format, Mode, Resolved};
use crate::cli::{schema, GlobalArgs, TOOL};
use crate::opt::Opt;

/// The argument parser, with examples added to each subcommand's help.
pub fn command() -> clap::Command {
    schema::with_examples(Opt::command())
}

/// A command typed at the interactive prompt.
#[derive(Parser, Debug)]
#[clap(name = "wiremix", about = "Commands of the interactive prompt")]
pub struct Line {
    #[command(subcommand)]
    pub command: super::Command,
    #[command(flatten)]
    pub global: GlobalArgs,
}

/// The parser of the interactive prompt.
pub fn line_command() -> clap::Command {
    schema::with_examples(Line::command())
}

/// Parse a line of the interactive prompt, preceded by the program name.
/// `format` is the session's, for errors in lines without their own.
///
/// # Errors
///
/// Returns the exit code like [`parse`].
pub fn parse_line(
    args: &[OsString],
    format: Option<Format>,
) -> Result<Line, ExitCode> {
    line_command()
        .try_get_matches_from(args)
        .and_then(|matches| Line::from_arg_matches(&matches))
        .map_err(|e| report(&e, args, explicit_format(args).or(format)))
}

/// Parse `args`, which include the program name.
///
/// # Errors
///
/// Returns the exit code when there is nothing left to run: after `--help` or
/// `--version` was printed, or after a usage error was reported.
pub fn parse(args: &[OsString]) -> Result<Opt, ExitCode> {
    command()
        .try_get_matches_from(args)
        .and_then(|matches| Opt::from_arg_matches(&matches))
        .map_err(|e| report(&e, args, explicit_format(args)))
}

fn report(
    err: &clap::Error,
    args: &[OsString],
    format: Option<Format>,
) -> ExitCode {
    match err.kind() {
        ErrorKind::DisplayVersion if format == Some(Format::Json) => {
            let version = env!("CARGO_PKG_VERSION");
            let response = Response::new(
                "wiremix --version",
                json!({ "name": TOOL, "version": version }),
            )
            .with_attribution();
            println!("{}", json!(response));
            return ExitCode::Success;
        }
        ErrorKind::DisplayHelp | ErrorKind::DisplayVersion => {
            // A closed stdout is the only failure, and leaves nobody to tell.
            let _ = err.print();
            return ExitCode::Success;
        }
        _ => {}
    }

    let mode = match output::resolve(false, format) {
        Resolved::Output(mode) => mode,
        Resolved::Tui => Mode::Human,
    };
    let command = command_path(args);
    let error =
        AppError::usage(message(err)).with_hint(format!("{command} --help"));
    Reporter::new(mode, &command, &GlobalArgs::default(), None).error(&error)
}

/// Reduce clap's multi-paragraph text to the sentence saying what is wrong.
fn message(err: &clap::Error) -> String {
    if err.kind() == ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand {
        return String::from("a subcommand is required");
    }
    let text = err.to_string();
    let first = text.split("\n\n").next().unwrap_or_default();
    first
        .trim_start_matches("error: ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// The `--json`/`--format` choice, read directly from the arguments because
/// parsing failed.
fn explicit_format(args: &[OsString]) -> Option<Format> {
    let args: Vec<&str> = args
        .iter()
        .filter_map(|arg| arg.to_str())
        .take_while(|arg| *arg != "--")
        .collect();
    if args.contains(&"--json") {
        return Some(Format::Json);
    }
    args.iter().enumerate().find_map(|(i, arg)| {
        let value = match arg.strip_prefix("--format")? {
            "" => args.get(i + 1).copied()?,
            rest => rest.strip_prefix('=')?,
        };
        Format::from_str(value, false).ok()
    })
}

/// The program and subcommands named in `args`, such as `wiremix node get`.
fn command_path(args: &[OsString]) -> String {
    let root = Opt::command();
    let mut current = &root;
    let mut path = String::from(TOOL);
    for arg in args.iter().skip(1) {
        if let Some(found) = current.find_subcommand(arg) {
            path.push(' ');
            path.push_str(found.get_name());
            current = found;
        }
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(line: &str) -> Vec<OsString> {
        line.split_whitespace().map(OsString::from).collect()
    }

    #[test]
    fn format_is_found_without_parsing() {
        for (line, expected) in [
            ("wiremix node list --bogus --json", Some(Format::Json)),
            ("wiremix --format yaml bogus", Some(Format::Yaml)),
            ("wiremix --format=csv bogus", Some(Format::Csv)),
            ("wiremix --format bogus", None),
            ("wiremix -- --json", None),
        ] {
            assert_eq!(explicit_format(&args(line)), expected, "{line}");
        }
    }

    #[test]
    fn errors_are_one_line_and_name_the_subcommand() {
        let line = args("wiremix node get --bogus");
        let err = command().try_get_matches_from(&line).unwrap_err();
        assert_eq!(message(&err), "unexpected argument '--bogus' found");
        assert_eq!(command_path(&line), "wiremix node get");
    }

    #[test]
    fn names_reject_control_characters_and_empty_text() {
        // Verifies: WMX-SRS-018
        for name in ["", "a\u{1b}b"] {
            let line = ["wiremix", "node", "get", "--name", name];
            assert!(command().try_get_matches_from(line).is_err());
        }
    }
}
