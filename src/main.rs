// SPDX-FileCopyrightText: 2025-2026 Thomas Sowell <tom@ldtlb.com>
// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

use std::io::stdout;
use std::sync::{mpsc, Arc};

use anyhow::Result;

use crossterm::{
    event::{DisableMouseCapture, EnableMouseCapture},
    terminal::{disable_raw_mode, enable_raw_mode},
    ExecutableCommand,
};

use wiremix::app;
use wiremix::cli::{
    self,
    diagnostic::Reporter,
    error::{AppError, ErrorCode},
    output::Mode,
};
use wiremix::config::{Config, Peaks};
use wiremix::event::Event;
use wiremix::input;
use wiremix::opt::Opt;
use wiremix::wirehose::Session;

/// Load the configuration, requiring the file to exist if the user named it.
fn load_config(opt: &Opt) -> Result<Config, AppError> {
    if let Some(path) = opt.config.as_deref().filter(|path| !path.exists()) {
        return Err(AppError::not_found(format!(
            "configuration file `{}` does not exist",
            path.display()
        ))
        .with_hint("wiremix --config /dev/null server info"));
    }
    let default_path = Config::default_path();
    let path = opt.config.as_deref().or(default_path.as_deref());
    Config::try_new(path, opt)
        .map_err(|e| AppError::new(ErrorCode::Config, format!("{e:#}")))
}

/// Run the line-by-line version of the TUI. It leaves the screen, cursor and
/// mouse alone, and only needs keys to arrive one at a time.
fn run_accessible(
    client: &Session,
    event_tx: Arc<mpsc::Sender<Event>>,
    event_rx: mpsc::Receiver<Event>,
    mut config: Config,
) -> Result<()> {
    // Never shown, so do not measure them.
    config.peaks = Peaks::Off;
    enable_raw_mode()?;
    let _raw_mode = scopeguard::guard((), |()| {
        // Nothing is left to do about a terminal that is gone.
        let _ = disable_raw_mode();
    });
    let _input_handle = input::spawn(event_tx);
    app::App::new(client, event_rx, config).run_linear(&mut stdout())
}

fn main() -> Result<()> {
    // Event channel for sending PipeWire and input events to the UI
    let (event_tx, event_rx) = mpsc::channel();
    let event_tx = Arc::new(event_tx);

    // Parse command-line arguments
    let args: Vec<_> = std::env::args_os().collect();
    let opt = cli::usage::parse(&args)
        .unwrap_or_else(|code| std::process::exit(code.code()));

    let config = cli::check_flags(&opt.global, opt.command.as_ref())
        .and_then(|()| match opt.global.interactive {
            true => cli::interactive::check_available(),
            false => Ok(()),
        })
        .and_then(|()| load_config(&opt))
        .unwrap_or_else(|err| {
            let code = cli::fail(&err, &opt.global, opt.command.as_ref());
            std::process::exit(code.code())
        });

    #[cfg(debug_assertions)]
    let dump_events = opt.dump_events;
    #[cfg(not(debug_assertions))]
    let dump_events = false;

    // One-shot machine CLI: a subcommand was given, or the TUI can't run here.
    // Runs, prints, and exits without ever starting the TUI. The connection is
    // dropped inside `run`.
    let global = opt.global;
    if global.interactive {
        let code = match opt.command {
            Some(command) => {
                cli::interactive::run_command(command, &global, &config)
            }
            None => cli::interactive::run(&global, &config),
        };
        std::process::exit(code.code());
    }
    let one_shot = match opt.command {
        Some(command) => Some((command, global.clone())),
        None if dump_events => None,
        None => cli::default_command(&global, &config),
    };
    if let Some((command, global)) = one_shot {
        let code = cli::run(command, &global, &config);
        std::process::exit(code.code());
    }

    // Handler for events from PipeWire - just wrap them and put them on the
    // event channel.
    let event_handler = {
        let event_tx = Arc::clone(&event_tx);
        move |event| event_tx.send(Event::Pipewire(event)).is_ok()
    };
    // Spawn the wirehose thread to monitor PipeWire
    let client = Session::spawn(config.remote.clone(), event_handler)?;

    #[cfg(debug_assertions)]
    if dump_events {
        // Event dumping mode for debugging the monitor code
        let _input_handle = input::spawn(Arc::clone(&event_tx));
        for received in event_rx {
            use wiremix::event::Event;
            match received {
                Event::Pipewire(event) => print!("{event:?}\r\n"),
                event => {
                    print!("{event:?}\r\n");
                }
            }
        }

        return Ok(());
    }

    // Normal UI mode
    let theme = &config.theme_choice;
    let reporter = Reporter::new(Mode::Human, cli::TOOL, &global, Some(theme));
    cli::report_theme(&reporter, theme);
    cli::report_accessibility(&reporter, &config.accessibility);
    if config.accessibility.enabled {
        return run_accessible(&client, event_tx, event_rx, config);
    }
    // crossterm reads NO_COLOR itself; the resolved theme takes precedence.
    crossterm::style::force_color_output(theme.color);
    let support_mouse = config.mouse;
    if support_mouse {
        stdout().execute(EnableMouseCapture)?;
    }
    let mut terminal = ratatui::try_init().inspect_err(|_| {
        if support_mouse {
            // Already failing; the original error is the one to report.
            let _ = stdout().execute(DisableMouseCapture);
        }
    })?;
    terminal.clear()?;
    // Start reading input only after clear(): it asks the terminal for the
    // cursor position, and a running input thread blocks the reply.
    let _input_handle = input::spawn(Arc::clone(&event_tx));
    let app_result =
        app::App::new(&client, event_rx, config).run(&mut terminal);
    ratatui::restore();
    if support_mouse {
        stdout().execute(DisableMouseCapture)?;
    }

    app_result
}
