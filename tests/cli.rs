// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests for the CLI. None of them needs a PipeWire server.

use std::os::unix::process::CommandExt;
use std::process::{Command, Output};

use serde_json::{json, Value};

use wiremix::cli::envelope::{self, Response};
use wiremix::cli::error::{AppError, ErrorCode, ExitCode};
use wiremix::cli::output::{self, Format, Mode, Resolved};
use wiremix::cli::schema;

#[test]
fn resolve_explicit_json_wins() {
    assert_eq!(output::resolve(true, None), Resolved::Output(Mode::Json));
}

#[test]
fn resolve_explicit_format() {
    assert_eq!(
        output::resolve(false, Some(Format::Jsonl)),
        Resolved::Output(Mode::Jsonl)
    );
    assert_eq!(output::resolve(false, Some(Format::Explore)), Resolved::Tui);
}

#[test]
fn fields_projection_keeps_only_requested() {
    let mut value = json!([
        { "a": 1, "b": 2, "c": 3 },
        { "a": 4, "b": 5 },
    ]);
    output::project_fields(&mut value, &[String::from("a"), String::from("c")]);
    assert_eq!(value, json!([{ "a": 1, "c": 3 }, { "a": 4 }]));
}

#[test]
fn exit_code_mapping() {
    // Verifies: WMX-SRS-003
    assert_eq!(ExitCode::NotFound.code(), 3);
    assert_eq!(ErrorCode::NotFound.exit(), ExitCode::NotFound);
    assert_eq!(AppError::not_found("x").exit_code().code(), 3);
    assert_eq!(AppError::usage("x").exit_code().code(), 2);
    assert_eq!(AppError::unavailable("x").exit_code().code(), 1);
}

#[test]
fn timestamp_is_iso8601_utc_seconds() {
    // Verifies: WMX-SRS-005
    let stamp = envelope::now();
    assert_eq!(
        stamp.len(),
        20,
        "expected YYYY-MM-DDTHH:MM:SSZ, got {stamp}"
    );
    assert!(stamp.ends_with('Z'));
    assert!(stamp.contains('T'));
}

#[test]
fn envelope_attribution() {
    // Verifies: WMX-SRS-001
    let response = Response::new("wiremix server info", json!({ "ok": true }))
        .with_attribution();
    assert_eq!(response.metadata.tool, "wiremix");
    assert!(response.metadata.maintainer.is_some());
    assert!(response.metadata.website.is_some());
}

#[test]
fn schema_is_draft_2020_12() {
    let schema = schema::schema();
    assert_eq!(
        schema["$schema"],
        "https://json-schema.org/draft/2020-12/schema"
    );
    assert_eq!(schema["oneOf"].as_array().expect("oneOf array").len(), 19);
}

#[test]
fn describe_lists_every_command() {
    // Verifies: WMX-SRS-007
    let describe = schema::describe();
    assert_eq!(describe["tool"], "wiremix");
    assert_eq!(
        describe["commands"]
            .as_array()
            .expect("commands array")
            .len(),
        19
    );
}

/// Runs wiremix as an agent would, where no PipeWire server can be found.
fn run_as_agent(args: &[&str]) -> Output {
    run_as_agent_named("wiremix", args)
}

fn run_as_agent_named(name: &str, args: &[&str]) -> Output {
    let empty = env!("CARGO_TARGET_TMPDIR");
    Command::new(env!("CARGO_BIN_EXE_wiremix"))
        .arg0(name)
        .args(args)
        .env_clear()
        .env("AI_AGENT", "some-agent_1.0")
        .env("XDG_RUNTIME_DIR", empty)
        .env("XDG_CONFIG_HOME", empty)
        .env("HOME", empty)
        .output()
        .expect("wiremix starts")
}

/// Checks that a command only reported an error, and returns it.
fn only_error(output: &Output, exit_code: i32) -> Value {
    assert_eq!(output.status.code(), Some(exit_code));
    assert!(output.stdout.is_empty(), "errors do not belong on stdout");
    let mut report: Value =
        serde_json::from_slice(&output.stderr).expect("one JSON document");
    let error = report["error"].take();
    assert_eq!(error["exit_code"], exit_code);
    assert!(error["hint"].as_str().is_some_and(|hint| !hint.is_empty()));
    error
}

#[test]
fn agents_get_an_error_instead_of_a_question() {
    // Verifies: WMX-SRS-002, WMX-SRS-004, WMX-SRS-006
    let error = only_error(&run_as_agent(&["node", "mute"]), 2);
    assert_eq!(error["code"], "MISSING_ARGUMENT");
    only_error(&run_as_agent(&["--interactive"]), 2);
}

#[test]
fn a_missing_server_is_an_error() {
    // Verifies: WMX-SRS-002, WMX-SRS-004, WMX-SRS-009
    only_error(&run_as_agent(&["node", "list"]), 1);
}

/// The packages install the command under a second name.
#[test]
fn the_second_name_does_not_change_the_output() {
    let error =
        only_error(&run_as_agent_named("audio-mixer", &["node", "bogus"]), 2);
    assert_eq!(error["command"], "wiremix node");
    assert_eq!(error["hint"], "wiremix node --help");
}

/// Steelbore Standard §3.2.2: without overflow checks, the other tests cannot
/// notice arithmetic that wraps around.
#[test]
fn overflow_checks_are_on() {
    // Verifies: WMX-SRS-020
    let wrapped = std::panic::catch_unwind(|| {
        std::hint::black_box(u8::MAX) + std::hint::black_box(1u8)
    });
    assert!(wrapped.is_err(), "overflow checks are off in this build");
}
