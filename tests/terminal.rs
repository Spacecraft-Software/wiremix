// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Runs wiremix in a terminal, to check what it sends there and leaves behind.
//!
//! Instead of a PipeWire server there is a socket that never answers, so the
//! TUI opens and then waits.

use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::AsFd;
use std::os::unix::net::UnixListener;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus};
use std::time::{Duration, Instant};

use nix::libc;
use nix::poll::{poll, PollFd, PollFlags};
use nix::pty::{openpty, Winsize};
use nix::sys::signal::{kill, Signal};
use nix::sys::termios::{tcflow, tcgetattr, FlowArg, Termios};
use nix::unistd::Pid;

/// Generous, because the machine may be busy. No test waits this long unless it
/// fails.
const LIMIT: Duration = Duration::from_secs(20);

const SIGNALS: [Signal; 4] = [
    Signal::SIGTERM,
    Signal::SIGHUP,
    Signal::SIGINT,
    Signal::SIGQUIT,
];

const SCREEN_ON: &str = "\x1b[?1049h";
const POINTER_ON: &str = "\x1b]22;>default";

/// How the simulated terminal reacts to requests.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// Supports everything.
    Kitty,
    /// Answers only the request that every terminal answers.
    Plain,
    /// Never answers.
    Silent,
}

struct Terminal {
    kind: Kind,
    master: File,
    slave: File,
    before: Termios,
    child: Child,
    output: String,
    answered: usize,
    directory: PathBuf,
    _server: UnixListener,
}

impl Terminal {
    fn start(name: &str, kind: Kind, args: &[&str], term: &str) -> Self {
        Self::start_with(name, kind, args, &[("TERM", term)])
    }

    fn start_with(
        name: &str,
        kind: Kind,
        args: &[&str],
        env: &[(&str, &str)],
    ) -> Self {
        let id = std::process::id();
        // Socket paths have to be short, unlike those of the build directory.
        let directory = std::env::temp_dir().join(format!("wmx-{id}-{name}"));
        std::fs::create_dir_all(&directory).unwrap();
        let server = UnixListener::bind(directory.join("pipewire-0")).unwrap();

        let size = Winsize {
            ws_row: 30,
            ws_col: 100,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        let pty = openpty(&size, None).unwrap();
        let slave = File::from(pty.slave);
        let before = tcgetattr(&slave).unwrap();
        let mut command = Command::new(env!("CARGO_BIN_EXE_wiremix"));
        command
            .args(args)
            .env_clear()
            .env("XDG_RUNTIME_DIR", &directory)
            .env("XDG_CONFIG_HOME", &directory)
            .env("HOME", &directory)
            .envs(env.iter().copied())
            .stdin(slave.try_clone().unwrap())
            .stdout(slave.try_clone().unwrap())
            .stderr(slave.try_clone().unwrap());
        // SAFETY: both calls are async-signal-safe and touch no memory.
        unsafe {
            command.pre_exec(|| {
                nix::unistd::setsid()?;
                if libc::ioctl(0, libc::TIOCSCTTY, 0) == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        Self {
            kind,
            master: File::from(pty.master),
            slave,
            before,
            child: command.spawn().unwrap(),
            output: String::new(),
            answered: 0,
            directory,
            _server: server,
        }
    }

    /// Read what has arrived, and answer requests as the terminal would.
    fn pump(&mut self) -> bool {
        let mut fds = [PollFd::new(self.master.as_fd(), PollFlags::POLLIN)];
        if poll(&mut fds, 20u16).unwrap() == 0 {
            return false;
        }
        let mut buffer = [0; 4096];
        let count = self.master.read(&mut buffer).unwrap_or(0);
        self.output
            .push_str(&String::from_utf8_lossy(&buffer[..count]));
        if self.kind != Kind::Silent {
            while let Some(end) = self.output[self.answered..].find("\x1b[c") {
                let end = self.answered + end + 3;
                let request = self.output[self.answered..end].to_string();
                self.answered = end;
                let mut reply = String::new();
                if self.kind == Kind::Kitty {
                    if request.contains("\x1b[?u") {
                        reply.push_str("\x1b[?0u");
                    }
                    if request.contains("\x1b]22;?pointer") {
                        reply.push_str("\x1b]22;1\x1b\\");
                    }
                }
                reply.push_str("\x1b[?62;4c");
                self.master.write_all(reply.as_bytes()).unwrap();
            }
        }
        count > 0
    }

    fn wait_for(&mut self, text: &str) {
        let deadline = Instant::now() + LIMIT;
        while !self.output.contains(text) {
            assert!(Instant::now() < deadline, "no {text:?}: {self}");
            self.pump();
        }
    }

    fn wait(&mut self) -> ExitStatus {
        let deadline = Instant::now() + LIMIT;
        loop {
            self.pump();
            if let Some(status) = self.child.try_wait().unwrap() {
                while self.pump() {}
                return status;
            }
            assert!(Instant::now() < deadline, "still running: {self}");
        }
    }

    /// End wiremix with `signal`, and check that the terminal is as before.
    fn end_with(&mut self, signal: Signal) {
        assert_ne!(tcgetattr(&self.slave).unwrap(), self.before);
        self.kill_with(signal);
    }

    /// The same, at a moment when raw mode may be on or off.
    fn kill_with(&mut self, signal: Signal) {
        let pid = Pid::from_raw(self.child.id().try_into().unwrap());
        kill(pid, signal).unwrap();
        assert_eq!(self.wait().signal(), Some(signal as i32), "{self}");
        assert_eq!(tcgetattr(&self.slave).unwrap(), self.before, "{self}");
    }

    /// Check that `on` was sent, and `off` later.
    fn assert_undone(&self, on: &str, off: &str) {
        let start = self.output.find(on);
        let end = self.output.rfind(off);
        assert!(start.is_some() && start < end, "{on:?} {off:?}: {self}");
    }
}

impl std::fmt::Display for Terminal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}", self.output)
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}

#[test]
fn signals_leave_the_terminal_as_it_was() {
    // Verifies: WMX-SRS-022, WMX-SRS-024
    for signal in SIGNALS {
        let mut terminal =
            Terminal::start(signal.as_str(), Kind::Kitty, &[], "xterm-kitty");
        terminal.wait_for(POINTER_ON);
        terminal.end_with(signal);
        terminal.assert_undone(SCREEN_ON, "\x1b[?1049l");
        terminal.assert_undone("\x1b[?1000h", "\x1b[?1000l");
        terminal.assert_undone("\x1b[>1u", "\x1b[<1u");
        terminal.assert_undone(POINTER_ON, "\x1b]22;<");
        assert!(terminal.output.contains("\x1b[?25h"), "cursor: {terminal}");
    }
}

#[test]
fn the_accessible_tui_and_the_prompt_restore_the_terminal() {
    // Verifies: WMX-SRS-022
    let mut prompt = Terminal::start("prompt", Kind::Plain, &["-i"], "xterm");
    prompt.wait_for("wiremix> ");
    prompt.end_with(Signal::SIGTERM);

    let args = ["--accessible"];
    let mut linear = Terminal::start("linear", Kind::Plain, &args, "xterm");
    let deadline = Instant::now() + LIMIT;
    while tcgetattr(&linear.slave).unwrap() == linear.before {
        assert!(Instant::now() < deadline, "raw mode is never turned on");
        linear.pump();
    }
    linear.end_with(Signal::SIGTERM);
    assert!(!linear.output.contains('\x1b'), "{linear}");
}

#[test]
fn signals_while_asking_leave_the_terminal_as_it_was() {
    // Verifies: WMX-SRS-022
    for signal in SIGNALS {
        let name = format!("asking-{signal}");
        let mut terminal = Terminal::start(&name, Kind::Silent, &[], "xterm");
        // The program now waits for a reply that never comes.
        terminal.wait_for("\x1b[c");
        terminal.kill_with(signal);
        // The signal also ends the wait, so the TUI may open for a moment.
        if terminal.output.contains(SCREEN_ON) {
            terminal.assert_undone(SCREEN_ON, "\x1b[?1049l");
        }
    }
}

#[test]
fn blocked_output_does_not_prevent_restoring_the_settings() {
    // Verifies: WMX-SRS-022
    let mut terminal = Terminal::start("blocked", Kind::Plain, &[], "xterm");
    terminal.wait_for("\x1b[?1000h");
    tcflow(&terminal.slave, FlowArg::TCOOFF).unwrap();
    let pid = Pid::from_raw(terminal.child.id().try_into().unwrap());
    kill(pid, Signal::SIGTERM).unwrap();
    assert_eq!(terminal.wait().code(), Some(128 + Signal::SIGTERM as i32));
    assert_eq!(tcgetattr(&terminal.slave).unwrap(), terminal.before);
}

#[test]
fn signals_end_a_command_that_the_prompt_started() {
    let args = ["-i", "node", "watch"];
    let mut terminal = Terminal::start("command", Kind::Plain, &args, "xterm");
    // Nothing shows when the command starts to wait for the server, which it
    // does for longer than this.
    std::thread::sleep(Duration::from_secs(1));
    terminal.kill_with(Signal::SIGTERM);
}

#[test]
fn unsupported_protocols_are_not_used() {
    // Verifies: WMX-SRS-024
    for (name, kind) in [("plain", Kind::Plain), ("silent", Kind::Silent)] {
        let mut terminal = Terminal::start(name, kind, &[], "xterm");
        terminal.wait_for("\x1b[?1000h");
        // Whatever follows was sent together with it.
        terminal.pump();
        terminal.end_with(Signal::SIGTERM);
        for sequence in ["\x1b[>1u", "\x1b[<", "\x1b]22"] {
            assert!(!terminal.output.contains(sequence), "{terminal}");
        }
    }
}

#[test]
fn the_user_decides_about_protocols() {
    // Verifies: WMX-SRS-024
    let mut off = Terminal::start(
        "off",
        Kind::Kitty,
        &["--term-protocols=-all"],
        "xterm-kitty",
    );
    off.wait_for("\x1b[?1000h");
    off.end_with(Signal::SIGTERM);
    for sequence in ["\x1b[?u", "\x1b[>1u", "\x1b]22"] {
        assert!(!off.output.contains(sequence), "{off}");
    }

    // The flag beats the variable, which still decides about the rest.
    let mut mixed = Terminal::start_with(
        "mixed",
        Kind::Silent,
        &["--term-protocols", "+pointer"],
        &[
            ("TERM", "xterm"),
            ("SPACECRAFT_TERM_PROTOCOLS", "-pointer,+keyboard"),
        ],
    );
    mixed.wait_for(POINTER_ON);
    assert!(mixed.output.contains("\x1b[>1u"), "{mixed}");
    assert!(!mixed.output.contains("\x1b[?u"), "{mixed}");
    mixed.end_with(Signal::SIGTERM);
}

#[test]
fn nothing_is_sent_where_it_could_do_harm() {
    // Verifies: WMX-SRS-023
    let cases: [(&str, &[(&str, &str)]); 4] = [
        ("agent", &[("TERM", "xterm"), ("AI_AGENT", "some-agent")]),
        ("ci", &[("TERM", "xterm"), ("CI", "true")]),
        ("unset", &[]),
        ("empty", &[("TERM", "")]),
    ];
    let args = ["--term-protocols=+all"];
    // Started together, as each looks for the PipeWire server for a while.
    let terminals = cases
        .map(|(name, env)| Terminal::start_with(name, Kind::Kitty, &args, env));
    for mut terminal in terminals {
        terminal.wait_for("TUI_FALLBACK");
        assert!(terminal.wait().code().is_some());
        assert!(!terminal.output.contains('\x1b'), "{terminal}");
    }
}
