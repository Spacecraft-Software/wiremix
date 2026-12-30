// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! The machine-readable noun-verb CLI (Spacecraft Software CLI Standard).
//!
//! This runs *alongside* the interactive TUI. `main` dispatches a subcommand
//! here as a one-shot command; with no subcommand it runs the TUI, or with
//! `--interactive` a prompt taking the same commands. Everything
//! is built on the existing [`wirehose`](crate::wirehose) layer and the
//! [`View`], so CLI and TUI agree on volume, routing, mute,
//! and defaults.

pub mod diagnostic;
pub mod dto;
pub mod envelope;
pub mod error;
pub mod interactive;
pub mod live;
pub mod oneshot;
pub mod output;
pub mod render;
pub mod schema;
pub mod usage;

use std::io::Write;
use std::str::FromStr;
use std::time::Duration;

use serde::Serialize;
use serde_json::{json, Value};

use crate::config::accessibility::Accessibility;
use crate::config::system_theme::Choice;
use crate::config::Config;
use crate::device_kind::DeviceKind;
use crate::terminal::Protocols;
use crate::view::{Node, Target, View, VolumeAdjustment};
use crate::wirehose::{media_class, ObjectId};

use diagnostic::Reporter;
use error::{AppError, ErrorCode, ExitCode};
use oneshot::Connection;
use output::{Mode, Resolved};

/// Tool identity and attribution (Standard §15).
pub const TOOL: &str = "wiremix";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const MAINTAINER: &str =
    "Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>";
pub const WEBSITE: &str = "https://Wiremix.SpacecraftSoftware.org/";
pub const DOCS_URL: &str = "https://Wiremix.SpacecraftSoftware.org/";

/// Global flags shared by every subcommand (CLI Standard §3). Flattened into
/// the top-level parser as `global = true` so they may appear before or after
/// the subcommand.
#[derive(clap::Args, Debug, Default, Clone)]
pub struct GlobalArgs {
    /// Machine-readable JSON output (alias for --format json).
    #[clap(long, global = true)]
    pub json: bool,

    /// Output format (explore = interactive TUI).
    #[clap(long, global = true, value_enum, value_name = "FORMAT")]
    pub format: Option<output::Format>,

    /// Restrict output records to these fields (comma-separated).
    #[clap(long, global = true, value_delimiter = ',', value_name = "FIELDS", value_parser = output::parse_text)]
    pub fields: Option<Vec<String>>,

    /// Emit the action plan as JSON and make no changes.
    #[clap(long, global = true)]
    pub dry_run: bool,

    /// Diagnostic output to stderr.
    #[clap(short = 'v', long, global = true)]
    pub verbose: bool,

    /// Suppress non-error stderr (cannot be combined with --verbose).
    #[clap(short = 'q', long, global = true)]
    pub quiet: bool,

    /// When to color messages and the TUI.
    #[clap(long, global = true, value_enum, value_name = "WHEN")]
    pub color: Option<output::ColorWhen>,

    /// Disable color.
    #[clap(long, global = true)]
    pub no_color: bool,

    /// Render absolute time (output is always ISO 8601 UTC regardless).
    #[clap(long, global = true)]
    pub absolute_time: bool,

    /// NUL-terminate output for filename-safe piping.
    #[clap(short = '0', long, global = true)]
    pub print0: bool,

    /// Open a command prompt, or ask for whatever the given command needs.
    #[clap(short = 'i', long, global = true)]
    pub interactive: bool,

    /// Never ask for anything, and list the nodes instead of starting the TUI.
    #[clap(long, global = true)]
    pub no_interactive: bool,

    /// Skip confirmation in non-TTY mode.
    #[clap(long, global = true)]
    pub yes: bool,

    /// Alias for --yes.
    #[clap(long, global = true)]
    pub force: bool,

    /// Turn on accessible mode: a line-by-line TUI for screen readers, lists
    /// instead of tables, and high contrast.
    #[clap(long, global = true)]
    pub accessible: bool,

    /// Turn off accessible mode, whatever the environment or configuration
    /// says.
    #[clap(long, global = true)]
    pub no_accessible: bool,
}

impl GlobalArgs {
    /// The accessible mode asked for on the command line, if any.
    pub fn accessible(&self) -> Option<bool> {
        match (self.no_accessible, self.accessible) {
            (true, _) => Some(false),
            (false, true) => Some(true),
            (false, false) => None,
        }
    }
}

/// The noun-verb command tree.
#[derive(clap::Subcommand, Debug)]
pub enum Command {
    /// Inspect and control nodes (streams and device endpoints).
    #[clap(subcommand)]
    Node(NodeCmd),
    /// Inspect and configure devices (profiles).
    #[clap(subcommand)]
    Device(DeviceCmd),
    /// Inspect links between nodes.
    #[clap(subcommand)]
    Link(LinkCmd),
    /// Inspect PipeWire metadata (e.g. defaults).
    #[clap(subcommand)]
    Metadata(MetadataCmd),
    /// Show server/session summary.
    #[clap(subcommand)]
    Server(ServerCmd),
    /// Print the JSON Schema of the CLI, or of one command.
    Schema {
        /// Limit the output to one command, such as `node list`.
        #[clap(num_args = 0..=2, value_name = "COMMAND")]
        command: Vec<String>,
    },
    /// Print a capability manifest of the CLI.
    Describe,
}

/// How to identify a node: a numeric id, or `--name`. `check_complete`
/// reports it when neither is given.
#[derive(clap::Args, Debug)]
#[group(multiple = false)]
pub struct NodeTarget {
    /// PipeWire object id (see `node list`).
    #[clap(value_name = "ID")]
    pub id: Option<ObjectId>,
    /// Match by name (case-insensitive substring of name/title), or a token
    /// `@DEFAULT_SINK@` / `@DEFAULT_SOURCE@`.
    #[clap(long, value_name = "NAME", value_parser = output::parse_text)]
    pub name: Option<String>,
}

/// How to identify a device: a numeric id, or `--name`.
#[derive(clap::Args, Debug)]
#[group(multiple = false)]
pub struct DeviceTarget {
    /// PipeWire object id (see `device list`).
    #[clap(value_name = "ID")]
    pub id: Option<ObjectId>,
    /// Match by name (case-insensitive substring of the device title).
    #[clap(long, value_name = "NAME", value_parser = output::parse_text)]
    pub name: Option<String>,
}

/// A target's id or name, and the value(s) that followed it.
type SplitTarget<T> = (Option<ObjectId>, Option<String>, T);

/// A target plus trailing values: `<ID> <VALUE>...` or
/// `--name <NAME> <VALUE>...`.
///
/// clap cannot express an optional positional before a required one, so all
/// positionals are collected here and `TargetValues::split` separates them.
#[derive(clap::Args, Debug)]
pub struct TargetValues {
    /// Match by name instead of id (case-insensitive substring). Nodes also
    /// accept the tokens `@DEFAULT_SINK@` / `@DEFAULT_SOURCE@`.
    #[clap(long, value_name = "NAME", value_parser = output::parse_text)]
    pub name: Option<String>,
    /// The PipeWire object id (omit it with `--name`), then the value(s).
    #[clap(
        num_args = 0..,
        allow_negative_numbers = true,
        value_name = "ID|VALUE"
    )]
    pub args: Vec<String>,
}

impl TargetValues {
    /// Separate the target from its values. The first positional is the id
    /// unless `--name` was given.
    fn split<T: FromStr>(
        self,
        value_name: &str,
    ) -> Result<SplitTarget<Vec<T>>, AppError> {
        let mut args = self.args.into_iter();
        let id = if self.name.is_none() {
            // `check_complete` guarantees at least one positional.
            let raw = args.next().unwrap_or_default();
            let id = raw.parse().map_err(|_| {
                AppError::usage(format!("invalid object id {raw:?}"))
            })?;
            Some(ObjectId::from_raw_id(id))
        } else {
            None
        };
        let values = args
            .map(|raw| {
                raw.parse().map_err(|_| {
                    AppError::usage(format!("invalid {value_name} {raw:?}"))
                })
            })
            .collect::<Result<Vec<T>, AppError>>()?;
        if values.is_empty() {
            return Err(AppError::usage(format!("missing {value_name}")));
        }
        Ok((id, self.name, values))
    }

    /// Like [`TargetValues::split`], for commands taking exactly one value.
    fn split_one<T: FromStr>(
        self,
        value_name: &str,
    ) -> Result<SplitTarget<T>, AppError> {
        let (id, name, values) = self.split(value_name)?;
        let count = values.len();
        let mut values = values.into_iter();
        match (values.next(), values.next()) {
            (Some(value), None) => Ok((id, name, value)),
            _ => Err(AppError::usage(format!(
                "expected one {value_name} but {count} were given"
            ))),
        }
    }
}

/// Reject NaN and infinities, which `f32` parsing accepts.
fn require_finite(value_name: &str, values: &[f32]) -> Result<(), AppError> {
    if values.iter().all(|value| value.is_finite()) {
        Ok(())
    } else {
        Err(AppError::usage(format!(
            "{value_name} must be a finite number"
        )))
    }
}

/// The TUI tab that a node belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Kind {
    Playback,
    Recording,
    Output,
    Input,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Playback => "playback",
            Kind::Recording => "recording",
            Kind::Output => "output",
            Kind::Input => "input",
        }
    }
}

/// Which nodes to show.
#[derive(clap::Args, Debug, Default)]
pub struct NodeFilter {
    /// Only this kind of node, as on the TUI's tabs.
    #[clap(long, value_enum, value_name = "KIND")]
    pub kind: Option<Kind>,
    /// Only nodes with this text in their name or title (ignoring case).
    #[clap(long, value_name = "TEXT", value_parser = output::parse_text)]
    pub name: Option<String>,
}

/// Which devices to show.
#[derive(clap::Args, Debug, Default)]
pub struct DeviceFilter {
    /// Only devices with this text in their title (ignoring case).
    #[clap(long, value_name = "TEXT", value_parser = output::parse_text)]
    pub name: Option<String>,
}

#[derive(clap::Subcommand, Debug)]
pub enum NodeCmd {
    /// List controllable nodes.
    List {
        #[clap(flatten)]
        filter: NodeFilter,
    },
    /// List nodes, then report every change until --duration or Ctrl+C.
    Watch {
        #[clap(flatten)]
        filter: NodeFilter,
        /// Stop after this many seconds.
        #[clap(long, value_name = "SECONDS", value_parser = live::parse_seconds)]
        duration: Option<Duration>,
    },
    /// Show a node's peak level until --duration or Ctrl+C.
    #[clap(override_usage = "wiremix node meter [OPTIONS] \
                              <ID|--name <NAME>>")]
    Meter {
        #[clap(flatten)]
        target: NodeTarget,
        /// Stop after this many seconds.
        #[clap(long, value_name = "SECONDS", value_parser = live::parse_seconds)]
        duration: Option<Duration>,
        /// Time between readings (default: 0.1, or 1 in accessible mode).
        #[clap(long, value_name = "SECONDS", value_parser = live::parse_seconds)]
        interval: Option<Duration>,
    },
    /// Show one node.
    #[clap(override_usage = "wiremix node get [OPTIONS] <ID|--name <NAME>>")]
    Get {
        #[clap(flatten)]
        target: NodeTarget,
    },
    /// Set a node's volume. One percentage sets all channels; pass one
    /// percentage per channel to set them independently.
    #[clap(override_usage = "wiremix node set-volume [OPTIONS] \
                              <ID|--name <NAME>> <PERCENT>...")]
    SetVolume {
        /// Change the volume by PERCENT, which may be negative.
        #[clap(long)]
        relative: bool,
        #[clap(flatten)]
        args: TargetValues,
    },
    /// Set a stereo node's balance (-1.0 left .. 0 center .. 1.0 right).
    #[clap(override_usage = "wiremix node balance [OPTIONS] \
                              <ID|--name <NAME>> <BALANCE>")]
    Balance {
        /// Shift the balance by BALANCE (negative is left).
        #[clap(long)]
        relative: bool,
        #[clap(flatten)]
        args: TargetValues,
    },
    /// Mute, unmute, or toggle a node (default: toggle).
    #[clap(override_usage = "wiremix node mute [OPTIONS] <ID|--name <NAME>>")]
    Mute {
        #[clap(flatten)]
        target: NodeTarget,
        /// Mute the node.
        #[clap(long, conflicts_with_all = ["off", "toggle"])]
        on: bool,
        /// Unmute the node.
        #[clap(long, conflicts_with_all = ["on", "toggle"])]
        off: bool,
        /// Toggle mute (the default).
        #[clap(long, conflicts_with_all = ["on", "off"])]
        toggle: bool,
    },
    /// Set a node as the default sink or source.
    #[clap(override_usage = "wiremix node set-default [OPTIONS] \
                              <ID|--name <NAME>>")]
    SetDefault {
        #[clap(flatten)]
        target: NodeTarget,
    },
    /// Route a stream to a node id or `default`, or switch a device node to
    /// one of its ports. `node get` lists the choices.
    #[clap(override_usage = "wiremix node set-target [OPTIONS] \
                              <ID|--name <NAME>> <TARGET>")]
    SetTarget {
        #[clap(flatten)]
        args: TargetValues,
    },
}

#[derive(clap::Subcommand, Debug)]
pub enum DeviceCmd {
    /// List devices.
    List {
        #[clap(flatten)]
        filter: DeviceFilter,
    },
    /// List devices, then report every change until --duration or Ctrl+C.
    Watch {
        #[clap(flatten)]
        filter: DeviceFilter,
        /// Stop after this many seconds.
        #[clap(long, value_name = "SECONDS", value_parser = live::parse_seconds)]
        duration: Option<Duration>,
    },
    /// Show one device.
    #[clap(override_usage = "wiremix device get [OPTIONS] \
                              <ID|--name <NAME>>")]
    Get {
        #[clap(flatten)]
        target: DeviceTarget,
    },
    /// Switch a device to a profile by index.
    #[clap(override_usage = "wiremix device set-profile [OPTIONS] \
                              <ID|--name <NAME>> <PROFILE>")]
    SetProfile {
        #[clap(flatten)]
        args: TargetValues,
    },
}

#[derive(clap::Subcommand, Debug)]
pub enum LinkCmd {
    /// List links.
    List,
}

#[derive(clap::Subcommand, Debug)]
pub enum MetadataCmd {
    /// List metadata objects.
    List,
    /// Show one metadata object by name (default: "default").
    Get {
        #[clap(long, default_value = "default", value_parser = output::parse_text)]
        name: String,
    },
}

#[derive(clap::Subcommand, Debug)]
pub enum ServerCmd {
    /// Show default sink/source, object counts, and remote.
    Info,
}

/// Run a one-shot CLI command and return the process exit code. The PipeWire
/// connection is dropped (cleanly shutting down its thread) before returning.
pub fn run(command: Command, global: &GlobalArgs, config: &Config) -> ExitCode {
    execute(command, global, config, true)
}

/// Run a command. `report_settings` is off for the commands of an interactive
/// session, which reports the theme and accessible mode once.
fn execute(
    command: Command,
    global: &GlobalArgs,
    config: &Config,
    report_settings: bool,
) -> ExitCode {
    let command_str = command_label(&command);
    let (mode, fallback) = match output::resolve(global.json, global.format) {
        Resolved::Output(mode) => (mode, None),
        Resolved::Tui => {
            match output::tui_blocker(true, config.accessibility.enabled) {
                Some(reason) => (Mode::Json, Some(reason)),
                None => {
                    let err = AppError::usage(
                        "`--format explore` is the interactive TUI and \
                         cannot be combined with a subcommand",
                    )
                    .with_hint("wiremix");
                    return Reporter::new(
                        Mode::Human,
                        &command_str,
                        global,
                        None,
                    )
                    .error(&err);
                }
            }
        }
    };

    let reporter =
        Reporter::new(mode, &command_str, global, Some(&config.theme_choice));
    if let Some(reason) = fallback {
        warn_no_tui(&reporter, reason);
    }
    reporter.info("OUTPUT_MODE", &format!("output mode is `{mode:?}`"));
    if report_settings {
        report_theme(&reporter, &config.theme_choice);
        report_accessibility(&reporter, &config.accessibility);
    }

    match dispatch(command, global, config, &reporter) {
        Ok(value) => {
            emit_ok(value, &reporter, global, config.accessibility.enabled)
        }
        Err(err) => reporter.error(&err),
    }
}

/// Say which theme is in use and which declarations were unusable.
pub fn report_theme(reporter: &Reporter, theme: &Choice) {
    // The theme does not affect machine-readable output.
    if reporter.mode == Mode::Human {
        for warning in &theme.warnings {
            reporter.warn("THEME_IGNORED", warning, "wiremix describe --json");
        }
    }
    for note in &theme.notes {
        reporter.info("THEME", note);
    }
    reporter.info(
        "THEME",
        &format!(
            "theme is `{}`, from {}, variant `{:?}`",
            theme.name, theme.source, theme.overlay
        ),
    );
}

/// Say whether accessible mode is on, and why.
pub fn report_accessibility(reporter: &Reporter, setting: &Accessibility) {
    if let Some(warning) = &setting.warning {
        reporter.warn("ACCESSIBILITY_IGNORED", warning, "wiremix --accessible");
    }
    let state = if setting.enabled { "on" } else { "off" };
    reporter.info(
        "ACCESSIBILITY",
        &format!("accessible mode is {state}, from {}", setting.source),
    );
}

/// Say which terminal protocols the TUI uses, and why.
pub fn report_protocols(
    reporter: &Reporter,
    protocols: &Protocols,
    warning: Option<&str>,
) {
    if let Some(warning) = warning {
        reporter.warn(
            "TERM_PROTOCOLS_IGNORED",
            warning,
            "wiremix --term-protocols=-all",
        );
    }
    reporter.info(
        "TERM_PROTOCOLS",
        &format!(
            "kitty keyboard protocol is {}, mouse pointer shapes are {}",
            protocols.keyboard, protocols.pointer
        ),
    );
}

fn warn_no_tui(reporter: &Reporter, reason: &str) {
    reporter.warn(
        "TUI_FALLBACK",
        &format!(
            "the interactive TUI is unavailable because {reason}; showing \
             `{}` as JSON",
            reporter.command
        ),
        &format!("{} --json", reporter.command),
    );
}

/// Decide what to run when no subcommand was given: `None` for the TUI, or a
/// command and its flags when a data format was requested or the TUI cannot
/// run here.
pub fn default_command(
    global: &GlobalArgs,
    config: &Config,
) -> Option<(Command, GlobalArgs)> {
    let command = Command::Node(NodeCmd::List {
        filter: NodeFilter::default(),
    });
    let explore = global.format == Some(output::Format::Explore);
    if global.no_interactive
        || global.json
        || (global.format.is_some() && !explore)
    {
        return Some((command, global.clone()));
    }
    let linear = config.accessibility.enabled;
    let reason = output::tui_blocker(explore, linear)?;
    let label = command_label(&command);
    warn_no_tui(&Reporter::new(Mode::Json, &label, global, None), reason);
    let global = GlobalArgs {
        json: true,
        format: None,
        ..global.clone()
    };
    Some((command, global))
}

/// Check flag combinations that clap cannot see when the flags are given on
/// both sides of a subcommand.
///
/// # Errors
///
/// Returns a usage error naming the conflicting flags.
pub fn check_flags(
    global: &GlobalArgs,
    command: Option<&Command>,
) -> Result<(), AppError> {
    if global.verbose && global.quiet {
        return Err(AppError::usage(
            "`--verbose` and `--quiet` cannot be used together",
        ));
    }
    if global.accessible && global.no_accessible {
        return Err(AppError::usage(
            "`--accessible` and `--no-accessible` cannot be used together",
        ));
    }
    if global.interactive && global.no_interactive {
        return Err(AppError::usage(
            "`--interactive` and `--no-interactive` cannot be used together",
        ));
    }
    let explore = global.format == Some(output::Format::Explore);
    if explore && (global.interactive || global.no_interactive) {
        return Err(AppError::usage(
            "`--format explore` is the TUI and cannot be combined with \
             `--interactive` or `--no-interactive`",
        ));
    }
    let schema_only = global.format.is_some_and(|f| f.is_schema_only());
    if schema_only && !matches!(command, Some(Command::Schema { .. })) {
        return Err(AppError::usage(
            "this `--format` value only works with `wiremix schema`",
        )
        .with_hint("wiremix schema --help"));
    }
    Ok(())
}

/// Report an error that happened before a command could run.
pub fn fail(
    err: &AppError,
    global: &GlobalArgs,
    command: Option<&Command>,
) -> ExitCode {
    let mode = match output::resolve(global.json, global.format) {
        Resolved::Output(mode) => mode,
        Resolved::Tui => Mode::Human,
    };
    let label = command.map_or_else(|| String::from(TOOL), command_label);
    Reporter::new(mode, &label, global, None).error(err)
}

fn command_label(command: &Command) -> String {
    let verb = match command {
        Command::Node(c) => match c {
            NodeCmd::List { .. } => "node list",
            NodeCmd::Watch { .. } => "node watch",
            NodeCmd::Meter { .. } => "node meter",
            NodeCmd::Get { .. } => "node get",
            NodeCmd::SetVolume { .. } => "node set-volume",
            NodeCmd::Balance { .. } => "node balance",
            NodeCmd::Mute { .. } => "node mute",
            NodeCmd::SetDefault { .. } => "node set-default",
            NodeCmd::SetTarget { .. } => "node set-target",
        },
        Command::Device(c) => match c {
            DeviceCmd::List { .. } => "device list",
            DeviceCmd::Watch { .. } => "device watch",
            DeviceCmd::Get { .. } => "device get",
            DeviceCmd::SetProfile { .. } => "device set-profile",
        },
        Command::Link(LinkCmd::List) => "link list",
        Command::Metadata(c) => match c {
            MetadataCmd::List => "metadata list",
            MetadataCmd::Get { .. } => "metadata get",
        },
        Command::Server(ServerCmd::Info) => "server info",
        Command::Schema { .. } => "schema",
        Command::Describe => "describe",
    };
    format!("wiremix {verb}")
}

/// What a command still needs before it can run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Missing {
    Node,
    Device,
    /// The value after the target, by name.
    Value(&'static str),
}

/// The first thing that `command` needs and was not given.
fn missing(command: &Command) -> Option<Missing> {
    let values = |args: &TargetValues, target, value| {
        let given = args.args.len() + usize::from(args.name.is_some());
        match given {
            0 => Some(target),
            1 => Some(Missing::Value(value)),
            _ => None,
        }
    };
    match command {
        Command::Node(cmd) => match cmd {
            NodeCmd::Get { target }
            | NodeCmd::Meter { target, .. }
            | NodeCmd::Mute { target, .. }
            | NodeCmd::SetDefault { target } => (target.id.is_none()
                && target.name.is_none())
            .then_some(Missing::Node),
            NodeCmd::SetVolume { args, .. } => {
                values(args, Missing::Node, "PERCENT")
            }
            NodeCmd::Balance { args, .. } => {
                values(args, Missing::Node, "BALANCE")
            }
            NodeCmd::SetTarget { args } => {
                values(args, Missing::Node, "TARGET")
            }
            NodeCmd::List { .. } | NodeCmd::Watch { .. } => None,
        },
        Command::Device(cmd) => match cmd {
            DeviceCmd::Get { target } => (target.id.is_none()
                && target.name.is_none())
            .then_some(Missing::Device),
            DeviceCmd::SetProfile { args } => {
                values(args, Missing::Device, "PROFILE")
            }
            DeviceCmd::List { .. } | DeviceCmd::Watch { .. } => None,
        },
        _ => None,
    }
}

/// Report a missing target or value. Commands never ask for one here: only
/// `--interactive` does, by filling in the command beforehand.
fn check_complete(command: &Command) -> Result<(), AppError> {
    let Some(missing) = missing(command) else {
        return Ok(());
    };
    let label = command_label(command);
    let value = match command {
        Command::Node(NodeCmd::SetVolume { .. }) => " <PERCENT>",
        Command::Node(NodeCmd::Balance { .. }) => " <BALANCE>",
        Command::Node(NodeCmd::SetTarget { .. }) => " <TARGET>",
        Command::Device(DeviceCmd::SetProfile { .. }) => " <PROFILE>",
        _ => "",
    };
    let what = match missing {
        Missing::Node => "a node id or `--name`",
        Missing::Device => "a device id or `--name`",
        Missing::Value(name) => name,
    };
    Err(AppError::new(
        ErrorCode::MissingArgument,
        format!("{what} is required"),
    )
    .with_hint(format!("{label} <ID>{value}")))
}

fn dispatch(
    command: Command,
    global: &GlobalArgs,
    config: &Config,
    reporter: &Reporter,
) -> Result<Value, AppError> {
    check_complete(&command)?;
    let command_str = reporter.command;
    match command {
        Command::Schema { command } => {
            schema::render(&command.join(" "), global.format)
        }
        Command::Describe => Ok(schema::describe()),
        Command::Node(cmd) => node(cmd, global, config, reporter),
        Command::Device(cmd) => device(cmd, global, config, reporter),
        Command::Link(LinkCmd::List) => link_list(config, command_str),
        Command::Metadata(cmd) => metadata(cmd, config, command_str),
        Command::Server(ServerCmd::Info) => server_info(config, command_str),
    }
}

// --- Reads & writes: nodes -------------------------------------------------

fn node(
    cmd: NodeCmd,
    global: &GlobalArgs,
    config: &Config,
    reporter: &Reporter,
) -> Result<Value, AppError> {
    let command_str = reporter.command;
    match cmd {
        NodeCmd::List { filter } => {
            let conn = Connection::open(config.remote.clone())?;
            let view = build_view(&conn, config);
            respond(command_str, list_nodes(&view, &filter), false)
        }
        NodeCmd::Watch { filter, duration } => {
            let stream = live::Stream::new(reporter, global, duration)?;
            live::watch(stream, config, |view| {
                live::records(list_nodes(view, &filter), |node| node.id)
            })
        }
        NodeCmd::Meter {
            target,
            duration,
            interval,
        } => {
            let stream = live::Stream::new(reporter, global, duration)?;
            live::meter(stream, config, &target, interval)
        }
        NodeCmd::Get { target } => {
            let conn = Connection::open(config.remote.clone())?;
            let view = build_view(&conn, config);
            let id = resolve_node(&view, &target)?;
            let node = view.nodes.get(&id).ok_or_else(|| node_not_found(id))?;
            respond(command_str, dto::NodeDto::with_targets(&view, node), false)
        }
        NodeCmd::SetVolume { relative, args } => {
            let (id, name, percent) = args
                .split::<f32>("percent")
                .map_err(|e| e.with_hint("wiremix node set-volume --help"))?;
            require_finite("percent", &percent)
                .map_err(|e| e.with_hint("wiremix node set-volume --help"))?;
            if relative && percent.len() != 1 {
                return Err(AppError::usage(
                    "`--relative` takes one percentage for all channels",
                )
                .with_hint("wiremix node set-volume --help"));
            }
            if !relative && percent.iter().any(|&p| p < 0.0) {
                return Err(AppError::usage(
                    "percent must not be negative without `--relative`",
                )
                .with_hint("wiremix node set-volume --help"));
            }
            let target = NodeTarget { id, name };
            if global.dry_run {
                return dry_run(
                    command_str,
                    json!({
                        "action": "node set-volume",
                        "target": target_json(&target),
                        "percent": percent,
                        "relative": relative,
                    }),
                );
            }
            let mut conn = Connection::open(config.remote.clone())?;
            let id = {
                let view = build_view(&conn, config);
                let id = resolve_node(&view, &target)?;
                if relative {
                    change_volume(&view, config, id, percent[0])?;
                } else {
                    set_volume(&conn, &view, config, id, &percent)?;
                }
                id
            };
            conn.settle();
            read_node(&conn, config, id, command_str)
        }
        NodeCmd::Balance { relative, args } => {
            let (id, name, balance) = args
                .split_one::<f32>("balance")
                .map_err(|e| e.with_hint("wiremix node balance --help"))?;
            require_finite("balance", &[balance])
                .map_err(|e| e.with_hint("wiremix node balance --help"))?;
            let target = NodeTarget { id, name };
            if global.dry_run {
                return dry_run(
                    command_str,
                    json!({
                        "action": "node balance",
                        "target": target_json(&target),
                        "balance": balance,
                        "relative": relative,
                    }),
                );
            }
            let mut conn = Connection::open(config.remote.clone())?;
            let id = {
                let view = build_view(&conn, config);
                let id = resolve_node(&view, &target)?;
                if !relative {
                    set_balance(&conn, &view, id, balance)?;
                } else if !view.adjust_balance(id, balance) {
                    return Err(AppError::new(
                        ErrorCode::Conflict,
                        format!(
                            "node {} is silent or not stereo, so its balance \
                             cannot be shifted",
                            u32::from(id)
                        ),
                    )
                    .with_hint(format!(
                        "wiremix node get {} --json",
                        u32::from(id)
                    )));
                }
                id
            };
            conn.settle();
            read_node(&conn, config, id, command_str)
        }
        NodeCmd::Mute {
            target, on, off, ..
        } => {
            if global.dry_run {
                let desired = mute_desired(on, off);
                return dry_run(
                    command_str,
                    json!({
                        "action": "node mute",
                        "target": target_json(&target),
                        "state": desired.map_or("toggle", |m| if m { "on" } else { "off" }),
                    }),
                );
            }
            let mut conn = Connection::open(config.remote.clone())?;
            let id = {
                let view = build_view(&conn, config);
                let id = resolve_node(&view, &target)?;
                let node =
                    view.nodes.get(&id).ok_or_else(|| node_not_found(id))?;
                let should_toggle = match mute_desired(on, off) {
                    Some(desired) => node.mute != desired,
                    None => true,
                };
                if should_toggle {
                    view.mute(id);
                }
                id
            };
            conn.settle();
            read_node(&conn, config, id, command_str)
        }
        NodeCmd::SetDefault { target } => {
            if global.dry_run {
                return dry_run(
                    command_str,
                    json!({
                        "action": "node set-default",
                        "target": target_json(&target),
                    }),
                );
            }
            let mut conn = Connection::open(config.remote.clone())?;
            let id = {
                let view = build_view(&conn, config);
                let id = resolve_node(&view, &target)?;
                let node =
                    view.nodes.get(&id).ok_or_else(|| node_not_found(id))?;
                let kind = if media_class::is_sink(&node.media_class) {
                    DeviceKind::Sink
                } else if media_class::is_source(&node.media_class) {
                    DeviceKind::Source
                } else {
                    return Err(AppError::usage(format!(
                        "node {} is not a sink or source; only devices can be \
                         set as default",
                        u32::from(id)
                    ))
                    .with_hint("wiremix node list --json"));
                };
                view.set_default(id, kind);
                id
            };
            conn.settle();
            read_node(&conn, config, id, command_str)
        }
        NodeCmd::SetTarget { args } => {
            let (id, name, choice) = args
                .split_one::<String>("target")
                .map_err(|e| e.with_hint("wiremix node set-target --help"))?;
            let target = NodeTarget { id, name };
            if global.dry_run {
                return dry_run(
                    command_str,
                    json!({
                        "action": "node set-target",
                        "target": target_json(&target),
                        "new_target": choice,
                    }),
                );
            }
            let mut conn = Connection::open(config.remote.clone())?;
            let id = {
                let view = build_view(&conn, config);
                let id = resolve_node(&view, &target)?;
                let new_target = view
                    .node_targets(id)
                    .into_iter()
                    .flat_map(|(targets, _)| targets)
                    .map(|(target, _)| target)
                    .find(|target| dto::target_value(target) == choice)
                    .ok_or_else(|| {
                        let id = u32::from(id);
                        AppError::not_found(format!(
                            "node {id} has no target {choice:?}"
                        ))
                        .with_hint(format!("wiremix node get {id} --json"))
                    })?;
                view.set_target(id, new_target);
                id
            };
            conn.settle();
            read_node(&conn, config, id, command_str)
        }
    }
}

fn read_node(
    conn: &Connection,
    config: &Config,
    id: ObjectId,
    command_str: &str,
) -> Result<Value, AppError> {
    let view = build_view(conn, config);
    let node = view.nodes.get(&id).ok_or_else(|| node_not_found(id))?;
    respond(command_str, dto::NodeDto::from(&view, node), false)
}

// --- Reads & writes: devices ----------------------------------------------

fn device(
    cmd: DeviceCmd,
    global: &GlobalArgs,
    config: &Config,
    reporter: &Reporter,
) -> Result<Value, AppError> {
    let command_str = reporter.command;
    match cmd {
        DeviceCmd::List { filter } => {
            let conn = Connection::open(config.remote.clone())?;
            let view = build_view(&conn, config);
            respond(command_str, list_devices(&view, &filter), false)
        }
        DeviceCmd::Watch { filter, duration } => {
            let stream = live::Stream::new(reporter, global, duration)?;
            live::watch(stream, config, |view| {
                live::records(list_devices(view, &filter), |device| device.id)
            })
        }
        DeviceCmd::Get { target } => {
            let conn = Connection::open(config.remote.clone())?;
            let view = build_view(&conn, config);
            let id = resolve_device(&view, &target)?;
            let device =
                view.devices.get(&id).ok_or_else(|| device_not_found(id))?;
            respond(command_str, dto::DeviceDto::from(device), false)
        }
        DeviceCmd::SetProfile { args } => {
            let (id, name, profile) =
                args.split_one::<i32>("profile index").map_err(|e| {
                    e.with_hint("wiremix device set-profile --help")
                })?;
            let target = DeviceTarget { id, name };
            if global.dry_run {
                return dry_run(
                    command_str,
                    json!({
                        "action": "device set-profile",
                        "target": device_target_json(&target),
                        "profile": profile,
                    }),
                );
            }
            let mut conn = Connection::open(config.remote.clone())?;
            let id = {
                let view = build_view(&conn, config);
                let id = resolve_device(&view, &target)?;
                let device = view
                    .devices
                    .get(&id)
                    .ok_or_else(|| device_not_found(id))?;
                let known = device.profiles.iter().any(|(target, _)| {
                    matches!(target, Target::Profile(_, index)
                        if *index == profile)
                });
                if !known {
                    return Err(AppError::not_found(format!(
                        "device {} has no profile index {profile}",
                        u32::from(id)
                    ))
                    .with_hint(format!(
                        "wiremix device get {} --json",
                        u32::from(id)
                    )));
                }
                conn.sender().device_set_profile(id, profile);
                id
            };
            conn.settle();
            let view = build_view(&conn, config);
            let device =
                view.devices.get(&id).ok_or_else(|| device_not_found(id))?;
            respond(command_str, dto::DeviceDto::from(device), false)
        }
    }
}

// --- Reads: links, metadata, server ---------------------------------------

fn link_list(config: &Config, command_str: &str) -> Result<Value, AppError> {
    let conn = Connection::open(config.remote.clone())?;
    let links: Vec<dto::LinkDto> = conn
        .state()
        .links
        .iter()
        .map(|(id, link)| dto::LinkDto {
            id: u32::from(*id),
            output_id: link.output_id.into(),
            input_id: link.input_id.into(),
        })
        .collect();
    respond(command_str, links, false)
}

fn metadata(
    cmd: MetadataCmd,
    config: &Config,
    command_str: &str,
) -> Result<Value, AppError> {
    let conn = Connection::open(config.remote.clone())?;
    match cmd {
        MetadataCmd::List => {
            let items: Vec<dto::MetadataDto> = conn
                .state()
                .metadatas
                .values()
                .map(dto::MetadataDto::from)
                .collect();
            respond(command_str, items, false)
        }
        MetadataCmd::Get { name } => {
            let metadata =
                conn.state().get_metadata_by_name(&name).ok_or_else(|| {
                    AppError::not_found(format!("no metadata named {name:?}"))
                        .with_hint("wiremix metadata list --json")
                })?;
            respond(command_str, dto::MetadataDto::from(metadata), false)
        }
    }
}

fn server_info(config: &Config, command_str: &str) -> Result<Value, AppError> {
    let conn = Connection::open(config.remote.clone())?;
    let view = build_view(&conn, config);
    let info =
        dto::ServerInfoDto::from(&view, conn.state(), config.remote.clone());
    respond(command_str, info, true)
}

// --- Helpers ---------------------------------------------------------------

fn build_view<'a>(conn: &'a Connection, config: &Config) -> View<'a> {
    // The CLI shows the full graph: filters are a TUI display preference.
    View::from(conn.sender(), conn.state(), &config.names, &[])
}

fn list_nodes(view: &View, filter: &NodeFilter) -> Vec<dto::NodeDto> {
    let needle = filter.name.as_deref().unwrap_or_default().to_lowercase();
    view.nodes_all
        .iter()
        .filter_map(|id| view.nodes.get(id))
        .filter(|node| node_matches(node, &needle))
        .map(|node| dto::NodeDto::from(view, node))
        .filter(|node| filter.kind.is_none_or(|kind| node.kind == kind.name()))
        .collect()
}

fn list_devices(view: &View, filter: &DeviceFilter) -> Vec<dto::DeviceDto> {
    let needle = filter.name.as_deref().unwrap_or_default().to_lowercase();
    view.devices_all
        .iter()
        .filter_map(|id| view.devices.get(id))
        .filter(|device| device.title.to_lowercase().contains(&needle))
        .map(dto::DeviceDto::from)
        .collect()
}

/// Whether a node's name or title contains `needle`, which is lowercase.
fn node_matches(node: &Node, needle: &str) -> bool {
    node.name.to_lowercase().contains(needle)
        || node.title.to_lowercase().contains(needle)
}

/// Resolve a [`NodeTarget`] (id, name substring, or default token) to an id.
fn resolve_node(
    view: &View,
    target: &NodeTarget,
) -> Result<ObjectId, AppError> {
    if let Some(id) = target.id {
        return if view.nodes.contains_key(&id) {
            Ok(id)
        } else {
            Err(node_not_found(id))
        };
    }

    let name = target.name.as_deref().unwrap_or_default();
    match name {
        "@DEFAULT_SINK@" => {
            return view.default_sink.and_then(|t| t.object_id()).ok_or_else(
                || {
                    AppError::not_found("no default sink is set")
                        .with_hint("wiremix server info --json")
                },
            );
        }
        "@DEFAULT_SOURCE@" => {
            return view.default_source.and_then(|t| t.object_id()).ok_or_else(
                || {
                    AppError::not_found("no default source is set")
                        .with_hint("wiremix server info --json")
                },
            );
        }
        _ => {}
    }

    let needle = name.to_lowercase();
    let mut hits = view
        .nodes_all
        .iter()
        .filter_map(|id| view.nodes.get(id))
        .filter(|node| node_matches(node, &needle))
        .map(|n| n.object_id);
    match (hits.next(), hits.next()) {
        (None, _) => Err(AppError::not_found(format!(
            "no node matches name {name:?}"
        ))
        .with_hint("wiremix node list --json")),
        (Some(id), None) => Ok(id),
        (Some(_), Some(_)) => Err(AppError::new(
            ErrorCode::Conflict,
            format!("multiple nodes match name {name:?}; use an id"),
        )
        .with_hint("wiremix node list --json")),
    }
}

/// Resolve a [`DeviceTarget`] (id or title substring) to an id.
fn resolve_device(
    view: &View,
    target: &DeviceTarget,
) -> Result<ObjectId, AppError> {
    if let Some(id) = target.id {
        return if view.devices.contains_key(&id) {
            Ok(id)
        } else {
            Err(device_not_found(id))
        };
    }

    let name = target.name.as_deref().unwrap_or_default();
    let needle = name.to_lowercase();
    let mut hits = view
        .devices_all
        .iter()
        .filter_map(|id| view.devices.get(id))
        .filter(|d| d.title.to_lowercase().contains(&needle))
        .map(|d| d.object_id);
    match (hits.next(), hits.next()) {
        (None, _) => Err(AppError::not_found(format!(
            "no device matches name {name:?}"
        ))
        .with_hint("wiremix device list --json")),
        (Some(id), None) => Ok(id),
        (Some(_), Some(_)) => Err(AppError::new(
            ErrorCode::Conflict,
            format!("multiple devices match name {name:?}; use an id"),
        )
        .with_hint("wiremix device list --json")),
    }
}

fn target_json(target: &NodeTarget) -> Value {
    match (target.id, &target.name) {
        (Some(id), _) => json!({ "id": u32::from(id) }),
        (None, Some(name)) => json!({ "name": name }),
        (None, None) => Value::Null,
    }
}

fn device_target_json(target: &DeviceTarget) -> Value {
    match (target.id, &target.name) {
        (Some(id), _) => json!({ "id": u32::from(id) }),
        (None, Some(name)) => json!({ "name": name }),
        (None, None) => Value::Null,
    }
}

/// Set a node's volume from one (uniform) or per-channel percentages.
fn set_volume(
    conn: &Connection,
    view: &View,
    config: &Config,
    id: ObjectId,
    percent: &[f32],
) -> Result<(), AppError> {
    let node = view.nodes.get(&id).ok_or_else(|| node_not_found(id))?;
    let channels = node.volumes.len();
    if channels == 0 {
        return Err(AppError::new(
            ErrorCode::Conflict,
            format!("node {} has no controllable channels", u32::from(id)),
        ));
    }

    let max = config
        .enforce_max_volume
        .then_some(config.max_volume_percent);
    if let Some(max) = max {
        if percent.iter().any(|&p| p > max) {
            return Err(AppError::new(
                ErrorCode::Conflict,
                format!("volume exceeds max-volume-percent {max}"),
            )
            .with_hint(format!(
                "wiremix node set-volume {} {max}",
                u32::from(id)
            )));
        }
    }

    if percent.len() == 1 {
        // Uniform: reuse the TUI's volume path for exact parity.
        let changed = view.volume(
            id,
            VolumeAdjustment::Absolute(percent[0] / 100.0),
            max,
        );
        if !changed {
            return Err(AppError::new(
                ErrorCode::Conflict,
                String::from("volume change rejected"),
            ));
        }
        return Ok(());
    }

    if percent.len() != channels {
        return Err(AppError::usage(format!(
            "node {} has {channels} channels but {} volumes were given",
            u32::from(id),
            percent.len()
        ))
        .with_hint(format!("wiremix node get {} --json", u32::from(id))));
    }

    let raws = percent
        .iter()
        .map(|&p| (p / 100.0).max(0.0).powi(3))
        .collect();
    issue_channel_volumes(conn, node, raws);
    Ok(())
}

/// Change a node's volume by `percent` points, as the TUI's keys do. A change
/// that would pass the maximum is refused, not shortened.
fn change_volume(
    view: &View,
    config: &Config,
    id: ObjectId,
    percent: f32,
) -> Result<(), AppError> {
    // Lowering the volume is allowed even when it is above the maximum.
    let max = (percent > 0.0 && config.enforce_max_volume)
        .then_some(config.max_volume_percent);
    let change = VolumeAdjustment::Relative(percent / 100.0);
    if view.volume(id, change, max) {
        return Ok(());
    }
    let id = u32::from(id);
    let (message, hint) = match max {
        Some(max) => (
            format!("volume would exceed max-volume-percent {max}"),
            format!("wiremix node set-volume {id} {max}"),
        ),
        None => (
            format!("node {id} has no controllable channels"),
            format!("wiremix node get {id} --json"),
        ),
    };
    Err(AppError::new(ErrorCode::Conflict, message).with_hint(hint))
}

/// Set a stereo node's left/right balance, preserving the loudest channel's
/// level (pavucontrol-style).
fn set_balance(
    conn: &Connection,
    view: &View,
    id: ObjectId,
    balance: f32,
) -> Result<(), AppError> {
    let node = view.nodes.get(&id).ok_or_else(|| node_not_found(id))?;
    if node.volumes.len() != 2 {
        return Err(AppError::usage(format!(
            "node {} is not stereo; balance needs a 2-channel node",
            u32::from(id)
        ))
        .with_hint(format!("wiremix node get {} --json", u32::from(id))));
    }
    let balance = balance.clamp(-1.0, 1.0);
    // Current loudest channel as a 0..1 fraction (cube root of raw amplitude).
    let level = node
        .volumes
        .iter()
        .map(|v| v.cbrt())
        .fold(0.0_f32, f32::max);
    let left = level * if balance > 0.0 { 1.0 - balance } else { 1.0 };
    let right = level * if balance < 0.0 { 1.0 + balance } else { 1.0 };
    let raws = vec![left.max(0.0).powi(3), right.max(0.0).powi(3)];
    issue_channel_volumes(conn, node, raws);
    Ok(())
}

/// Send per-channel volumes, routing to the device or the node directly as the
/// TUI would (based on the node's backing device route).
fn issue_channel_volumes(conn: &Connection, node: &Node, raws: Vec<f32>) {
    match node.device_info {
        Some((device_id, route_index, route_device)) => {
            conn.sender().device_volumes(
                device_id,
                route_index,
                route_device,
                raws,
            );
        }
        None => conn.sender().node_volumes(node.object_id, raws),
    }
}

fn mute_desired(on: bool, off: bool) -> Option<bool> {
    match (on, off) {
        (true, _) => Some(true),
        (_, true) => Some(false),
        _ => None,
    }
}

fn node_not_found(id: ObjectId) -> AppError {
    AppError::not_found(format!("no node with id {}", u32::from(id)))
        .with_hint("wiremix node list --json")
}

fn device_not_found(id: ObjectId) -> AppError {
    AppError::not_found(format!("no device with id {}", u32::from(id)))
        .with_hint("wiremix device list --json")
}

fn respond<T: Serialize>(
    command: &str,
    data: T,
    attribution: bool,
) -> Result<Value, AppError> {
    let response = envelope::Response::new(command, data);
    let response = if attribution {
        response.with_attribution()
    } else {
        response
    };
    serde_json::to_value(response).map_err(|e| {
        AppError::new(ErrorCode::Internal, format!("serialization failed: {e}"))
    })
}

fn dry_run(command: &str, plan: Value) -> Result<Value, AppError> {
    respond(command, json!({ "dry_run": true, "plan": plan }), false)
}

/// Columns shown in a terminal table. Machine formats carry every field.
fn table_columns(command: &str) -> &'static [&'static str] {
    match command {
        "wiremix node list" => &[
            "id",
            "kind",
            "title",
            "volume_percent",
            "muted",
            "is_default_sink",
            "is_default_source",
        ],
        "wiremix device list" => &["id", "title", "active_profile"],
        "wiremix link list" => &["id", "output_id", "input_id"],
        _ => &["id", "name"],
    }
}

/// Warn about `--fields` names that no record has, which would otherwise
/// just be missing from the output.
fn check_fields(data: &Value, fields: &[String], reporter: &Reporter) {
    let records = match data {
        Value::Array(items) => items.as_slice(),
        other => std::slice::from_ref(other),
    };
    if records.is_empty() {
        return;
    }
    for field in fields {
        if records.iter().all(|record| record.get(field).is_none()) {
            reporter.warn(
                "UNKNOWN_FIELD",
                &format!("no record has a field named `{field}`"),
                &format!("{} --json", reporter.command),
            );
        }
    }
}

fn emit_ok(
    mut value: Value,
    reporter: &Reporter,
    global: &GlobalArgs,
    accessible: bool,
) -> ExitCode {
    // A live command that has already written its output.
    if value.is_null() {
        return ExitCode::Success;
    }
    let fields = global.fields.as_deref();
    if let (Some(fields), Some(data)) = (fields, value.get_mut("data")) {
        check_fields(data, fields, reporter);
        output::project_fields(data, fields);
    }

    // `schema` and `describe` are documents without an envelope.
    let data = value.get("data").unwrap_or(&value);
    let text = match reporter.mode {
        Mode::Json => compact(&value),
        Mode::Yaml => render::yaml(&value),
        Mode::Csv => {
            if let (Some(metadata), false) =
                (value.get("metadata"), global.quiet)
            {
                eprintln!("{}", json!({ "metadata": metadata }));
            }
            render::csv(data, fields)
        }
        Mode::Jsonl => match data {
            Value::Array(items) => {
                let separator = if global.print0 { "\0" } else { "\n" };
                let lines: Vec<String> = items.iter().map(compact).collect();
                lines.join(separator)
            }
            other => compact(other),
        },
        // JSON Schema is only meaningful as JSON.
        Mode::Human if data.get("$schema").is_some() => {
            serde_json::to_string_pretty(data).unwrap_or_else(|_| compact(data))
        }
        Mode::Human => match data {
            Value::Array(items) => {
                let columns: Vec<&str> = match fields {
                    Some(fields) => fields.iter().map(String::as_str).collect(),
                    None => table_columns(reporter.command).to_vec(),
                };
                if accessible {
                    render::blocks(items, &columns)
                } else {
                    render::table(items, &columns)
                }
            }
            other => render::fields(other),
        },
    };

    let text = text.strip_suffix('\n').unwrap_or(&text);
    let empty = text.is_empty() && reporter.mode == Mode::Jsonl;
    if !empty {
        let terminator = if global.print0 { '\0' } else { '\n' };
        // A closed stdout is the only likely failure, as with `| head`.
        let mut stdout = std::io::stdout();
        let _ = write!(stdout, "{text}{terminator}");
        let _ = stdout.flush();
    }
    ExitCode::Success
}

fn compact(value: &Value) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| String::from("{}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::opt::Opt;
    use clap::{CommandFactory, Parser};

    /// Parse a command line and return its trailing-value arguments.
    fn target_values(line: &str) -> TargetValues {
        let opt = Opt::try_parse_from(line.split_whitespace())
            .unwrap_or_else(|e| panic!("{line}: {e}"));
        match opt.command {
            Some(Command::Node(
                NodeCmd::SetVolume { args, .. }
                | NodeCmd::Balance { args, .. }
                | NodeCmd::SetTarget { args },
            ))
            | Some(Command::Device(DeviceCmd::SetProfile { args })) => args,
            other => panic!("unexpected command {other:?}"),
        }
    }

    /// Runs clap's own checks over every subcommand, which otherwise only
    /// fire when that subcommand is used in a debug build.
    #[test]
    fn command_tree_is_valid() {
        Opt::command().debug_assert();
    }

    #[test]
    fn set_volume_by_id() {
        let (id, name, percent) =
            target_values("wiremix node set-volume 42 50 60.5")
                .split::<f32>("percent")
                .unwrap();
        assert_eq!(id, Some(ObjectId::from_raw_id(42)));
        assert_eq!(name, None);
        assert_eq!(percent, [50.0, 60.5]);
    }

    #[test]
    fn set_volume_by_name() {
        for line in [
            "wiremix node set-volume --name foo 50 60",
            "wiremix node set-volume 50 60 --name foo",
        ] {
            let (id, name, percent) =
                target_values(line).split::<f32>("percent").unwrap();
            assert_eq!(id, None);
            assert_eq!(name.as_deref(), Some("foo"));
            assert_eq!(percent, [50.0, 60.0]);
        }
    }

    #[test]
    fn balance_accepts_negative_values_before_flags() {
        for line in [
            "wiremix node balance 42 -0.3 --dry-run",
            "wiremix node balance --name foo -0.3 --dry-run",
        ] {
            let opt = Opt::try_parse_from(line.split_whitespace()).unwrap();
            assert!(opt.global.dry_run, "{line}");
            let (_, _, balance) =
                target_values(line).split_one::<f32>("balance").unwrap();
            assert_eq!(balance, -0.3);
        }
    }

    #[test]
    fn set_profile_by_id_and_name() {
        let (id, _, profile) = target_values("wiremix device set-profile 50 1")
            .split_one::<i32>("profile index")
            .unwrap();
        assert_eq!((id, profile), (Some(ObjectId::from_raw_id(50)), 1));

        let (id, name, profile) =
            target_values("wiremix device set-profile --name foo 1")
                .split_one::<i32>("profile index")
                .unwrap();
        assert_eq!((id, name.as_deref(), profile), (None, Some("foo"), 1));
    }

    #[test]
    fn set_target_accepts_an_id_or_default() {
        for (line, expected) in [
            ("wiremix node set-target 42 default", "default"),
            ("wiremix node set-target --name foo 50", "50"),
        ] {
            let (_, _, target) =
                target_values(line).split_one::<String>("target").unwrap();
            assert_eq!(target, expected);
        }
    }

    #[test]
    fn bad_target_values_are_usage_errors() {
        for line in [
            "wiremix node balance 42",
            "wiremix node balance foo 0.5",
            "wiremix node balance 42 loud",
            "wiremix node balance 42 0.1 0.2",
        ] {
            let err = target_values(line)
                .split_one::<f32>("balance")
                .expect_err(line);
            assert_eq!(err.exit_code(), ExitCode::Usage, "{line}");
        }
        assert!(require_finite("percent", &[50.0, f32::NAN]).is_err());
    }

    fn command(line: &str) -> Command {
        Opt::try_parse_from(line.split_whitespace())
            .unwrap_or_else(|e| panic!("{line}: {e}"))
            .command
            .unwrap()
    }

    #[test]
    fn missing_arguments_are_found_and_hinted() {
        for (line, hint) in [
            ("wiremix node get", "wiremix node get <ID>"),
            ("wiremix node mute --on", "wiremix node mute <ID>"),
            (
                "wiremix node set-volume",
                "wiremix node set-volume <ID> <PERCENT>",
            ),
            (
                "wiremix node balance --name foo",
                "wiremix node balance <ID> <BALANCE>",
            ),
            (
                "wiremix device set-profile 50",
                "wiremix device set-profile <ID> <PROFILE>",
            ),
        ] {
            let err = check_complete(&command(line)).expect_err(line);
            assert_eq!(err.exit_code(), ExitCode::Usage, "{line}");
            assert_eq!(err.hint, hint, "{line}");
        }
        for line in [
            "wiremix node list",
            "wiremix node get --name foo",
            "wiremix node set-volume 42 50",
            "wiremix node set-volume --name foo --relative -5",
        ] {
            assert!(check_complete(&command(line)).is_ok(), "{line}");
        }
    }

    #[test]
    fn conflicting_modes_are_usage_errors() {
        for line in [
            "wiremix -i --no-interactive",
            "wiremix -i --format explore",
            "wiremix --no-interactive --format explore",
        ] {
            let opt = Opt::try_parse_from(line.split_whitespace()).unwrap();
            assert!(check_flags(&opt.global, None).is_err(), "{line}");
        }
    }
}
