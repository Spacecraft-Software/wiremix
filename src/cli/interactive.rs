// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! The interactive CLI (`--interactive`): a prompt that takes the same
//! commands as the command line, and questions for whatever a command still
//! needs (the CLI Standard's Wizard Fallback pattern).
//!
//! It only fills in [`Command`]s and hands them to the one-shot code, so both
//! ways of working have the same features. Each command connects to PipeWire
//! by itself, which takes a few milliseconds and leaves no state to go stale.
//! Questions go to the terminal and stderr, never to stdout.

use std::ffi::OsString;
use std::io::IsTerminal;

use rustyline::completion::Completer;
use rustyline::error::ReadlineError;
use rustyline::highlight::Highlighter;
use rustyline::hint::Hinter;
use rustyline::history::MemHistory;
use rustyline::validate::Validator;
use rustyline::{Behavior, CompletionType, Context, Editor, Helper};

use crate::cli::diagnostic::Reporter;
use crate::cli::error::{AppError, ErrorCode, ExitCode};
use crate::cli::oneshot::Connection;
use crate::cli::output::{self, Mode};
use crate::cli::{
    build_view, check_flags, dto, execute, missing, report_accessibility,
    report_theme, resolve_device, resolve_node, schema, usage, Command,
    DeviceCmd, DeviceTarget, GlobalArgs, Missing, NodeCmd, NodeTarget,
    TargetValues, TOOL,
};
use crate::config::Config;
use crate::terminal::Session;
use crate::view::{Node, Target, View};
use crate::wirehose::{media_class, ObjectId};

const PROMPT: &str = "wiremix> ";

/// Something that can put a question to the user.
trait Ask {
    /// Returns `None` if the user backs out.
    fn ask(&mut self, question: &str) -> Option<String>;
}

/// Completes command words and flags.
struct Words {
    root: clap::Command,
    /// Off while asking a question.
    enabled: bool,
}

impl Helper for Words {}
impl Highlighter for Words {}
impl Validator for Words {}
impl Hinter for Words {
    type Hint = String;
}

impl Completer for Words {
    type Candidate = String;

    fn complete(
        &self,
        line: &str,
        pos: usize,
        _: &Context<'_>,
    ) -> rustyline::Result<(usize, Vec<String>)> {
        if !self.enabled {
            return Ok((pos, Vec::new()));
        }
        Ok(complete(&self.root, line.get(..pos).unwrap_or_default()))
    }
}

/// The start of the last word of `line`, and what it may be completed to.
fn complete(root: &clap::Command, line: &str) -> (usize, Vec<String>) {
    let start = line.rfind(char::is_whitespace).map_or(0, |i| i + 1);
    let (before, word) = line.split_at(start);

    let mut command = root;
    let mut top = true;
    for word in before.split_whitespace().filter(|word| *word != TOOL) {
        if let Some(found) = command.find_subcommand(word) {
            command = found;
            top = word == "help";
        }
    }
    let mut candidates: Vec<String> = if word.starts_with('-') {
        command
            .get_arguments()
            .chain(root.get_arguments())
            .filter_map(|arg| arg.get_long())
            .map(|name| format!("--{name}"))
            .collect()
    } else {
        let extra = ["exit", "help"].into_iter().filter(|_| top);
        command
            .get_subcommands()
            .map(clap::Command::get_name)
            .chain(extra)
            .map(String::from)
            .collect()
    };
    candidates.retain(|candidate| candidate.starts_with(word));
    candidates.sort();
    candidates.dedup();
    if let [only] = candidates.as_mut_slice() {
        only.push(' ');
    }
    (start, candidates)
}

struct Terminal(
    Editor<Words, MemHistory>,
    // Only there to restore the terminal.
    #[expect(dead_code, reason = "acts when dropped")] Session,
);

impl Terminal {
    fn new() -> Result<Self, AppError> {
        let config = rustyline::Config::builder()
            .behavior(Behavior::PreferTerm)
            .completion_type(CompletionType::List)
            .build();
        let mut editor = Editor::with_history(config, MemHistory::new())
            .map_err(|e| terminal_error(&e))?;
        editor.set_helper(Some(Words {
            root: usage::line_command(),
            enabled: true,
        }));
        let session = Session::watch()
            .map_err(|e| terminal_error(&ReadlineError::Io(e)))?;
        Ok(Self(editor, session))
    }
}

impl Ask for Terminal {
    fn ask(&mut self, question: &str) -> Option<String> {
        if let Some(words) = self.0.helper_mut() {
            words.enabled = false;
        }
        let answer = self.0.readline(question);
        if let Some(words) = self.0.helper_mut() {
            words.enabled = true;
        }
        let answer = answer.ok()?.trim().to_string();
        (!answer.is_empty()).then_some(answer)
    }
}

fn terminal_error(err: &ReadlineError) -> AppError {
    AppError::new(
        ErrorCode::Internal,
        format!("cannot read from the terminal: {err}"),
    )
}

/// Check that there is a person to ask.
///
/// # Errors
///
/// Returns a usage error if there is no terminal, or an agent or CI system is
/// running this program.
pub fn check_available() -> Result<(), AppError> {
    let reason = if output::agent_env() {
        "an agent or `CI` environment variable is set"
    } else if !std::io::stdin().is_terminal() {
        "stdin is not a terminal"
    } else if !std::io::stdout().is_terminal() {
        "stdout is not a terminal"
    } else {
        return Ok(());
    };
    Err(
        AppError::usage(format!("`--interactive` cannot be used: {reason}"))
            .with_hint("wiremix node list --json"),
    )
}

/// Ask for whatever `command` needs, then run it.
pub fn run_command(
    mut command: Command,
    global: &GlobalArgs,
    config: &Config,
) -> ExitCode {
    let filled = Terminal::new()
        .and_then(|mut terminal| fill(&mut command, config, &mut terminal));
    match filled {
        Ok(()) => execute(command, global, config, true),
        Err(err) => super::fail(&err, global, Some(&command)),
    }
}

/// Run commands from a prompt until the user leaves.
pub fn run(global: &GlobalArgs, config: &Config) -> ExitCode {
    let mut terminal = match Terminal::new() {
        Ok(terminal) => terminal,
        Err(err) => return super::fail(&err, global, None),
    };
    let theme = &config.theme_choice;
    let reporter = Reporter::new(Mode::Human, TOOL, global, Some(theme));
    report_theme(&reporter, theme);
    report_accessibility(&reporter, &config.accessibility);
    if !global.quiet {
        eprintln!(
            "Type a command, such as `node set-volume`. If something is \
             missing, you are asked for it.\nTab completes, `help` lists the \
             commands, `exit` leaves."
        );
    }
    loop {
        let line = match terminal.0.readline(PROMPT) {
            Ok(line) => line,
            // Ctrl+C drops the line, as in a shell.
            Err(ReadlineError::Interrupted) => continue,
            Err(ReadlineError::Eof) => return ExitCode::Success,
            Err(err) => return reporter.error(&terminal_error(&err)),
        };
        // An unusable history only costs the Up key.
        let _ = terminal.0.add_history_entry(line.as_str());
        match parse(&line, global) {
            Line::Nothing => {}
            Line::Exit => return ExitCode::Success,
            Line::Help => print!("{}", help()),
            Line::Bad(err) => {
                reporter.error(&err);
            }
            Line::Run(mut command, global) => {
                match fill(&mut command, config, &mut terminal) {
                    Ok(()) => {
                        execute(command, &global, config, false);
                    }
                    Err(err) if err.code == ErrorCode::Canceled => {
                        eprintln!("Canceled.");
                    }
                    Err(err) => {
                        super::fail(&err, &global, Some(&command));
                    }
                }
            }
        }
    }
}

/// What a line typed at the prompt asks for.
#[derive(Debug)]
enum Line {
    /// Nothing is left to do: it was empty, or clap printed the answer.
    Nothing,
    Exit,
    Help,
    Bad(AppError),
    Run(Command, GlobalArgs),
}

fn parse(line: &str, session: &GlobalArgs) -> Line {
    let Some(mut words) = shlex::split(line) else {
        return Line::Bad(
            AppError::usage("a quote is not closed").with_hint("help"),
        );
    };
    // Hints and examples start with the program name, so allow it.
    if words.first().is_some_and(|word| word == TOOL) {
        words.remove(0);
    }
    match words.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => return Line::Nothing,
        ["exit" | "quit"] => return Line::Exit,
        ["help" | "?"] => return Line::Help,
        _ => {}
    }
    let args: Vec<OsString> = std::iter::once(String::from(TOOL))
        .chain(words)
        .map(OsString::from)
        .collect();
    let format = if session.json {
        Some(output::Format::Json)
    } else {
        session.format
    };
    let Ok(line) = usage::parse_line(&args, format) else {
        return Line::Nothing;
    };
    if line.global.accessible().is_some() {
        return Line::Bad(
            AppError::usage("accessible mode can only be set at the start")
                .with_hint("wiremix --interactive --accessible"),
        );
    }
    let global = inherit(line.global, session);
    match check_flags(&global, Some(&line.command)) {
        Ok(()) => Line::Run(line.command, global),
        Err(err) => Line::Bad(err),
    }
}

/// Apply the flags that the session was started with, unless the line has its
/// own.
fn inherit(line: GlobalArgs, session: &GlobalArgs) -> GlobalArgs {
    let own_format = line.json || line.format.is_some();
    let own_floor = line.verbose || line.quiet;
    let own_color = line.no_color || line.color.is_some();
    GlobalArgs {
        json: line.json || (session.json && !own_format),
        format: line.format.or(session.format.filter(|_| !own_format)),
        fields: line.fields.or_else(|| session.fields.clone()),
        dry_run: line.dry_run || session.dry_run,
        verbose: line.verbose || (session.verbose && !own_floor),
        quiet: line.quiet || (session.quiet && !own_floor),
        color: line.color.or(session.color.filter(|_| !own_color)),
        no_color: line.no_color || (session.no_color && !own_color),
        absolute_time: line.absolute_time || session.absolute_time,
        print0: line.print0 || session.print0,
        yes: line.yes || session.yes,
        force: line.force || session.force,
        interactive: false,
        no_interactive: false,
        accessible: false,
        no_accessible: false,
    }
}

fn help() -> String {
    let mut text = String::new();
    for (name, summary) in schema::summaries() {
        text.push_str(&format!("{name}\n    {summary}\n"));
    }
    text.push_str(
        "exit\n    Leave, as does Ctrl+D.\n\n\
         `help node set-volume` explains one command. Flags such as --json \
         and --dry-run work too.\n",
    );
    text
}

fn canceled() -> AppError {
    AppError::new(ErrorCode::Canceled, "canceled")
}

/// Ask for everything that `command` needs and was not given.
fn fill(
    command: &mut Command,
    config: &Config,
    asker: &mut dyn Ask,
) -> Result<(), AppError> {
    if missing(command).is_none() {
        return Ok(());
    }
    let conn = Connection::open(config.remote.clone())?;
    let view = build_view(&conn, config);
    while let Some(missing) = missing(command) {
        match missing {
            Missing::Node => {
                let id = ask_node(command, &view, asker)?;
                set_target(command, id);
            }
            Missing::Device => {
                let id = ask_device(&view, asker)?;
                set_target(command, id);
            }
            Missing::Value(_) => {
                let values = ask_values(command, &view, asker)?;
                if let Some(args) = target_values(command) {
                    args.args.extend(values);
                }
            }
        }
    }
    Ok(())
}

fn target_values(command: &mut Command) -> Option<&mut TargetValues> {
    match command {
        Command::Node(
            NodeCmd::SetVolume { args, .. }
            | NodeCmd::Balance { args, .. }
            | NodeCmd::SetTarget { args },
        )
        | Command::Device(DeviceCmd::SetProfile { args }) => Some(args),
        _ => None,
    }
}

fn set_target(command: &mut Command, id: ObjectId) {
    match command {
        Command::Node(
            NodeCmd::Get { target }
            | NodeCmd::Meter { target, .. }
            | NodeCmd::Mute { target, .. }
            | NodeCmd::SetDefault { target },
        ) => target.id = Some(id),
        Command::Device(DeviceCmd::Get { target }) => target.id = Some(id),
        _ => {
            if let Some(args) = target_values(command) {
                args.args.insert(0, id.to_string());
            }
        }
    }
}

/// Whether `command` can do anything with `node`.
fn applies(command: &Command, view: &View, node: &Node) -> bool {
    match command {
        Command::Node(NodeCmd::SetVolume { .. }) => !node.volumes.is_empty(),
        Command::Node(NodeCmd::Balance { .. }) => node.volumes.len() == 2,
        Command::Node(NodeCmd::SetDefault { .. }) => {
            media_class::is_sink(&node.media_class)
                || media_class::is_source(&node.media_class)
        }
        Command::Node(NodeCmd::SetTarget { .. }) => view
            .node_targets(node.object_id)
            .is_some_and(|(targets, _)| !targets.is_empty()),
        _ => true,
    }
}

fn ask_node(
    command: &Command,
    view: &View,
    asker: &mut dyn Ask,
) -> Result<ObjectId, AppError> {
    let nodes: Vec<&Node> = view
        .nodes_all
        .iter()
        .filter_map(|id| view.nodes.get(id))
        .filter(|node| applies(command, view, node))
        .collect();
    let options: Vec<String> = nodes
        .iter()
        .map(|node| {
            let kind = dto::node_kind(view, node.object_id);
            let volume = dto::mean_percent(&node.volumes);
            let muted = if node.mute { ", muted" } else { "" };
            let default = if node.is_default_sink || node.is_default_source {
                ", default"
            } else {
                ""
            };
            format!("{} ({kind}, {volume}%{muted}{default})", node.title)
        })
        .collect();
    let index = choose("Which node?", &options, asker)?;
    Ok(nodes[index].object_id)
}

fn ask_device(view: &View, asker: &mut dyn Ask) -> Result<ObjectId, AppError> {
    let devices: Vec<_> = view
        .devices_all
        .iter()
        .filter_map(|id| view.devices.get(id))
        .collect();
    let options: Vec<String> = devices
        .iter()
        .map(|device| format!("{} ({})", device.title, device.target_title))
        .collect();
    let index = choose("Which device?", &options, asker)?;
    Ok(devices[index].object_id)
}

/// Ask for the value of a command whose target is known.
fn ask_values(
    command: &Command,
    view: &View,
    asker: &mut dyn Ask,
) -> Result<Vec<String>, AppError> {
    // `missing` made sure that the target is there.
    let target = |args: &TargetValues| -> Result<NodeTarget, AppError> {
        let (id, name) = parse_target(args)?;
        Ok(NodeTarget { id, name })
    };
    let node = |args| {
        let id = resolve_node(view, &target(args)?)?;
        view.nodes
            .get(&id)
            .ok_or_else(|| AppError::not_found("the node is gone"))
    };
    match command {
        Command::Node(NodeCmd::SetVolume { relative, args }) => {
            let now = dto::mean_percent(&node(args)?.volumes);
            let question = if *relative {
                format!("Change by how many percent (now {now})? ")
            } else {
                format!("Volume in percent (now {now})? ")
            };
            let answer = asker.ask(&question).ok_or_else(canceled)?;
            // Several values set the channels one by one.
            Ok(answer
                .split_whitespace()
                .map(|value| value.trim_end_matches('%').to_string())
                .collect())
        }
        Command::Node(NodeCmd::Balance { relative, args }) => {
            node(args)?;
            let question = if *relative {
                "Shift by how much (-0.1 is a little to the left)? "
            } else {
                "Balance from -1 (left) to 1 (right), 0 is centered? "
            };
            Ok(vec![asker.ask(question).ok_or_else(canceled)?])
        }
        Command::Node(NodeCmd::SetTarget { args }) => {
            let node = node(args)?;
            let targets = view
                .node_targets(node.object_id)
                .map_or_else(Vec::new, |(targets, _)| targets);
            choose_target("Which target?", &targets, node.target, asker)
        }
        Command::Device(DeviceCmd::SetProfile { args }) => {
            let (id, name) = parse_target(args)?;
            let id = resolve_device(view, &DeviceTarget { id, name })?;
            let device = view
                .devices
                .get(&id)
                .ok_or_else(|| AppError::not_found("the device is gone"))?;
            choose_target(
                "Which profile?",
                &device.profiles,
                device.target,
                asker,
            )
        }
        _ => Ok(Vec::new()),
    }
}

/// The id or name of a target that has no values yet.
fn parse_target(
    args: &TargetValues,
) -> Result<(Option<ObjectId>, Option<String>), AppError> {
    if args.name.is_some() {
        return Ok((None, args.name.clone()));
    }
    let raw = args.args.first().map_or("", String::as_str);
    let id = raw
        .parse()
        .map_err(|_| AppError::usage(format!("invalid object id {raw:?}")))?;
    Ok((Some(ObjectId::from_raw_id(id)), None))
}

fn choose_target(
    question: &str,
    targets: &[(Target, String)],
    active: Option<Target>,
    asker: &mut dyn Ask,
) -> Result<Vec<String>, AppError> {
    let options: Vec<String> = targets
        .iter()
        .map(|(target, title)| {
            let mark = if active == Some(*target) {
                " (now)"
            } else {
                ""
            };
            format!("{title}{mark}")
        })
        .collect();
    let index = choose(question, &options, asker)?;
    Ok(vec![dto::target_value(&targets[index].0)])
}

/// Show numbered options and return the index of the chosen one.
fn choose(
    question: &str,
    options: &[String],
    asker: &mut dyn Ask,
) -> Result<usize, AppError> {
    if options.is_empty() {
        return Err(AppError::not_found("there is nothing to choose from"));
    }
    for (number, option) in (1..).zip(options) {
        eprintln!("{number:>3}. {}", super::render::sanitize(option));
    }
    let count = options.len();
    loop {
        let answer = asker
            .ask(&format!("{question} 1-{count}, or Enter to cancel: "))
            .ok_or_else(canceled)?;
        match answer.parse::<usize>() {
            Ok(number) if (1..=count).contains(&number) => {
                return Ok(number - 1);
            }
            _ => eprintln!("Type a number from 1 to {count}."),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Answers questions from a list, then backs out.
    struct Script(Vec<&'static str>);

    impl Ask for Script {
        fn ask(&mut self, _: &str) -> Option<String> {
            (!self.0.is_empty()).then(|| self.0.remove(0).to_string())
        }
    }

    fn completions(line: &str) -> Vec<String> {
        complete(&usage::line_command(), line).1
    }

    #[test]
    fn completes_words_and_flags() {
        assert_eq!(completions("no"), ["node "]);
        assert_eq!(completions("wiremix no"), ["node "]);
        assert_eq!(completions("ex"), ["exit "]);
        assert_eq!(completions("node wa"), ["watch "]);
        assert_eq!(completions("node set-volume --rel"), ["--relative "]);
        assert_eq!(completions("node set-volume --dry"), ["--dry-run "]);
        assert_eq!(completions("node ex"), [""; 0]);
        assert_eq!(complete(&usage::line_command(), "node wa").0, 5);
    }

    #[test]
    fn choosing_repeats_until_valid_or_canceled() {
        let options = [String::from("a"), String::from("b")];
        let mut script = Script(vec!["0", "3", "x", "2"]);
        assert_eq!(choose("?", &options, &mut script).unwrap(), 1);
        let err = choose("?", &options, &mut Script(vec!["9"])).unwrap_err();
        assert_eq!(err.code, ErrorCode::Canceled);
        let err = choose("?", &[], &mut Script(vec!["1"])).unwrap_err();
        assert_eq!(err.code, ErrorCode::NotFound);
    }

    #[test]
    fn lines_are_parsed_like_the_command_line() {
        let session = GlobalArgs::default();
        for line in ["", "  ", "wiremix"] {
            assert!(matches!(parse(line, &session), Line::Nothing), "{line}");
        }
        assert!(matches!(parse("exit", &session), Line::Exit));
        assert!(matches!(parse("?", &session), Line::Help));
        assert!(matches!(parse("node get 'x", &session), Line::Bad(_)));
        let line = "wiremix node get --name 'a b' --json";
        match parse(line, &session) {
            Line::Run(
                Command::Node(NodeCmd::Get { target }),
                GlobalArgs { json: true, .. },
            ) => assert_eq!(target.name.as_deref(), Some("a b")),
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn session_flags_apply_unless_overridden() {
        let session = GlobalArgs {
            json: true,
            dry_run: true,
            quiet: true,
            ..GlobalArgs::default()
        };
        let global = |line| match parse(line, &session) {
            Line::Run(_, global) => global,
            other => panic!("unexpected {other:?}"),
        };
        let plain = global("node list");
        assert!(plain.json && plain.dry_run && plain.quiet);
        let own = global("node list --format csv --verbose");
        assert!(!own.json && !own.quiet && own.verbose && own.dry_run);
        assert_eq!(own.format, Some(output::Format::Csv));
    }
}
