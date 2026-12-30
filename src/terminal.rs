// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Sets up the terminal, and puts it back however the program ends.
//!
//! [`Session`] turns modes on. They are turned off again when it is dropped,
//! on a panic, and on a signal that ends the program.
//!
//! Two protocols are used where the terminal has them: the kitty keyboard
//! protocol and mouse pointer shapes. [`Session::detect()`] asks the terminal
//! about them, and [`Overrides`] lets the user decide instead.

use std::env;
use std::fmt;
use std::fs::{File, OpenOptions};
use std::io::{self, stdout, Read, Write};
use std::os::fd::AsFd;
use std::sync::{Mutex, MutexGuard, Once, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use crossterm::cursor::Show;
use crossterm::event::{
    DisableMouseCapture, EnableMouseCapture, KeyCode, KeyEvent,
    KeyboardEnhancementFlags, PopKeyboardEnhancementFlags,
    PushKeyboardEnhancementFlags,
};
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen,
    LeaveAlternateScreen,
};
use crossterm::{execute, queue};
use nix::poll::{poll, PollFd, PollFlags, PollTimeout};
use nix::sys::termios::{tcgetattr, tcsetattr, SetArg, Termios};
use ratatui::backend::CrosstermBackend;
use ratatui::DefaultTerminal;
use signal_hook::consts::{SIGHUP, SIGINT, SIGQUIT, SIGTERM};
use signal_hook::iterator::Signals;

/// The environment variable that overrides detection.
pub const ENV_VAR: &str = "SPACECRAFT_TERM_PROTOCOLS";

/// Every name that [`ENV_VAR`] accepts, apart from `all`. Spacecraft Software
/// programs share the variable, so names that wiremix has no use for are valid.
const NAMES: [&str; 7] = [
    "keyboard",
    "graphics",
    "animation",
    "clipboard",
    "clipboard-rich",
    "progress",
    "pointer",
];

/// How long the terminal may take to say what it supports. Longer would delay
/// startup in a terminal that never answers.
const FIRST_REPLY: Duration = Duration::from_millis(200);

/// How long a terminal that has just answered may take to answer again. This is
/// only reached if the connection stalls.
const NEXT_REPLY: Duration = Duration::from_secs(1);

/// How long restoring the terminal may take after a signal. Writing to a
/// terminal blocks while its output is paused, which must not keep the program
/// alive.
const RESTORE_LIMIT: Duration = Duration::from_secs(1);

/// The user's choices, where `None` leaves it to detection.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Overrides {
    keyboard: Option<bool>,
    pointer: Option<bool>,
}

impl Overrides {
    /// Combine the command line with the environment. The command line wins.
    /// Also returns a warning if the variable could not be used.
    pub fn resolve(flag: Option<Self>) -> (Self, Option<String>) {
        let value = env::var_os(ENV_VAR).unwrap_or_default();
        let (env, warning) = match value.to_string_lossy().parse::<Self>() {
            Ok(env) => (env, None),
            Err(err) => (
                Self::default(),
                Some(format!("`{ENV_VAR}` was ignored: {err}")),
            ),
        };
        let flag = flag.unwrap_or_default();
        let overrides = Self {
            keyboard: flag.keyboard.or(env.keyboard),
            pointer: flag.pointer.or(env.pointer),
        };
        (overrides, warning)
    }
}

impl std::str::FromStr for Overrides {
    type Err = String;

    /// Parse a list such as `-pointer,+keyboard`. Later entries win.
    fn from_str(list: &str) -> Result<Self, String> {
        let mut overrides = Self::default();
        for entry in list.split(',').map(str::trim).filter(|e| !e.is_empty()) {
            let (on, name) = match entry.split_at_checked(1) {
                Some(("+", name)) => (true, name),
                Some(("-", name)) => (false, name),
                _ => {
                    return Err(format!(
                        "{entry:?} must start with `+` (on) or `-` (off)"
                    ))
                }
            };
            if name != "all" && !NAMES.contains(&name) {
                return Err(format!(
                    "{name:?} is not one of all, {}",
                    NAMES.join(", ")
                ));
            }
            if matches!(name, "all" | "keyboard") {
                overrides.keyboard = Some(on);
            }
            if matches!(name, "all" | "pointer") {
                overrides.pointer = Some(on);
            }
        }
        Ok(overrides)
    }
}

/// Whether a protocol is used, and why.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Decision {
    pub on: bool,
    forced: bool,
}

impl Decision {
    fn new(choice: Option<bool>, detected: bool) -> Self {
        Self {
            on: choice.unwrap_or(detected),
            forced: choice.is_some(),
        }
    }
}

impl fmt::Display for Decision {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match (self.on, self.forced) {
            (true, false) => "on",
            (false, false) => "off (not supported by the terminal)",
            (true, true) => "on (your choice)",
            (false, true) => "off (your choice)",
        })
    }
}

/// The protocols to use in this terminal.
#[derive(Debug, Clone)]
pub struct Protocols {
    pub keyboard: Decision,
    pub pointer: Decision,
    /// Keys that were pressed while the terminal was being asked.
    pub typed: Vec<KeyEvent>,
}

/// What the terminal answered.
#[derive(Debug, Default, PartialEq)]
struct Replies {
    keyboard: bool,
    pointer: bool,
    /// Whether the closing request, which every terminal answers, was.
    complete: bool,
    typed: Vec<KeyEvent>,
}

fn ask() -> io::Result<Replies> {
    let mut tty = tty()?;
    raw_mode()?;
    let _raw_mode = scopeguard::guard((), |()| {
        let _ = disable_raw_mode();
    });

    let mut replies = exchange(&mut tty, b"\x1b[?u\x1b[c", FIRST_REPLY)?;
    // Only a terminal known to answer in time is asked about the pointer. If
    // that reply came late, it would be read as keys, and digits set the volume.
    // No terminal is known to have pointer shapes without the kitty keyboard.
    if replies.complete && replies.keyboard {
        let query = b"\x1b]22;?pointer\x1b\\\x1b[c";
        let next = exchange(&mut tty, query, NEXT_REPLY)?;
        replies.pointer = next.pointer;
        replies.typed.extend(next.typed);
    }
    Ok(replies)
}

/// Send `query`, which must end with a request that every terminal answers, and
/// read until that answer or for `limit`.
fn exchange(
    tty: &mut File,
    query: &[u8],
    limit: Duration,
) -> io::Result<Replies> {
    /// How long the line has to be quiet before late replies are given up on.
    const QUIET: Duration = Duration::from_millis(20);

    tty.write_all(query)?;
    tty.flush()?;
    let deadline = Instant::now() + limit;
    let mut bytes = Vec::new();
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() || !read_within(tty, left, &mut bytes)? {
            break;
        }
        let replies = parse(&bytes);
        if replies.complete {
            return Ok(replies);
        }
    }
    read_within(tty, QUIET, &mut bytes)?;
    Ok(parse(&bytes))
}

/// Append what arrives within `limit` to `bytes`. Returns whether anything did.
fn read_within(
    tty: &mut File,
    limit: Duration,
    bytes: &mut Vec<u8>,
) -> io::Result<bool> {
    let limit = PollTimeout::try_from(limit).unwrap_or(PollTimeout::MAX);
    let mut fds = [PollFd::new(tty.as_fd(), PollFlags::POLLIN)];
    if poll(&mut fds, limit)? == 0 {
        return Ok(false);
    }
    let mut buffer = [0; 1024];
    let count = tty.read(&mut buffer)?;
    bytes.extend_from_slice(&buffer[..count]);
    Ok(count > 0)
}

fn tty() -> io::Result<File> {
    OpenOptions::new().read(true).write(true).open("/dev/tty")
}

/// Tell the terminal's replies from keys that were pressed meanwhile. Keys that
/// send escape sequences, such as the arrows, are dropped.
fn parse(bytes: &[u8]) -> Replies {
    let mut replies = Replies::default();
    let mut rest = bytes;
    while let Some((&first, tail)) = rest.split_first() {
        if first != 0x1b {
            if (b' '..=b'~').contains(&first) {
                let key = KeyCode::Char(char::from(first));
                replies.typed.push(key.into());
            }
            rest = tail;
            continue;
        }
        let end = match tail.first() {
            // A control sequence ends with a byte from `@` to `~`.
            Some(b'[') => tail
                .iter()
                .skip(1)
                .position(|byte| (b'@'..=b'~').contains(byte))
                .map(|i| i + 2),
            // An operating system command ends with BEL, or ESC and `\`.
            Some(b']') => tail
                .iter()
                .position(|&byte| byte == 7)
                .map(|i| i + 1)
                .or(tail
                    .windows(2)
                    .position(|w| w == b"\x1b\\")
                    .map(|i| i + 2)),
            // The two-byte form of some function keys.
            Some(b'O') => Some(tail.len().min(2)),
            // Nothing, or the start of the next sequence.
            None | Some(0x1b) => Some(0),
            // Alt and a key. Without Alt it could mean something else.
            Some(_) => Some(1),
        };
        let Some(end) = end else {
            // Incomplete so far.
            break;
        };
        let (sequence, after) = tail.split_at(end);
        match sequence {
            [b'[', b'?', .., b'u'] => replies.keyboard = true,
            [b'[', b'?', .., b'c'] => replies.complete = true,
            [b']', b'2', b'2', b';', b'1', 7]
            | [b']', b'2', b'2', b';', b'1', 0x1b, b'\\'] => {
                replies.pointer = true;
            }
            _ => {}
        }
        rest = after;
    }
    replies
}

/// Which modes are on.
#[derive(Debug, Default)]
struct Modes {
    raw: bool,
    screen: bool,
    mouse: bool,
    keyboard: bool,
    pointer: bool,
}

/// The terminal belongs to the whole process, and the panic hook and the signal
/// thread have to reach its state.
static MODES: Mutex<Modes> = Mutex::new(Modes {
    raw: false,
    screen: false,
    mouse: false,
    keyboard: false,
    pointer: false,
});

/// The settings to go back to. They have their own lock, held only briefly, so
/// that they can be restored even while output to the terminal is blocked.
static SETTINGS: Mutex<Option<Termios>> = Mutex::new(None);

fn settings() -> MutexGuard<'static, Option<Termios>> {
    SETTINGS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Put the settings back. The modes that the terminal itself keeps stay on.
fn restore_settings() {
    if let (Some(settings), Ok(tty)) = (settings().take(), tty()) {
        let _ = tcsetattr(&tty, SetArg::TCSANOW, &settings);
    }
}

impl Modes {
    /// Turn everything off, in the reverse order of turning it on. One failure
    /// must not prevent the rest, and doing this again changes nothing.
    fn write_off(&mut self, out: &mut impl Write) {
        if std::mem::take(&mut self.pointer) {
            let _ = out.write_all(b"\x1b]22;<\x1b\\");
        }
        if std::mem::take(&mut self.keyboard) {
            let _ = queue!(out, PopKeyboardEnhancementFlags);
        }
        if std::mem::take(&mut self.mouse) {
            let _ = queue!(out, DisableMouseCapture);
        }
        if std::mem::take(&mut self.screen) {
            let _ = queue!(out, LeaveAlternateScreen, Show);
        }
        let _ = out.flush();
    }
}

/// Runs `action` with stdout locked as well, always in this order: a thread that
/// already has stdout, as in [`end()`], could wait forever otherwise.
fn with_modes<T>(action: impl FnOnce(&mut Modes) -> T) -> T {
    let _out = stdout().lock();
    action(&mut MODES.lock().unwrap_or_else(PoisonError::into_inner))
}

/// Turn on raw mode. Waits forever once [`end()`] is ending the program, so that
/// it cannot undo the cleanup.
fn raw_mode() -> io::Result<()> {
    with_modes(|modes| {
        modes.raw = true;
        enable_raw_mode()
    })
}

/// Put the terminal back as it was.
fn restore() {
    with_modes(|modes| {
        modes.write_off(&mut stdout());
        if std::mem::take(&mut modes.raw) {
            let _ = disable_raw_mode();
        }
        // The prompt has its own raw mode, which only this undoes.
        restore_settings();
    });
}

/// Restores the terminal when dropped, on a panic, or on a signal.
///
/// The signals that the first session of a process handles stay handled after
/// it is dropped, and still end the program: once a signal has a handler, it
/// does not go back to its default action by itself.
#[derive(Debug)]
pub struct Session(());

impl Session {
    /// Watch over a terminal that something else puts into raw mode, such as
    /// the command prompt. Ctrl+C is left to that.
    ///
    /// # Errors
    ///
    /// Returns an error if signals cannot be handled.
    pub fn watch() -> io::Result<Self> {
        Self::start(&[SIGTERM, SIGHUP, SIGQUIT])
    }

    /// Watch over the terminal before wiremix itself changes it.
    ///
    /// # Errors
    ///
    /// Returns an error if signals cannot be handled.
    pub fn new() -> io::Result<Self> {
        Self::start(&[SIGTERM, SIGHUP, SIGQUIT, SIGINT])
    }

    /// Turn on raw mode only, for output that works line by line.
    ///
    /// # Errors
    ///
    /// Returns an error if the terminal cannot be set up.
    pub fn raw() -> io::Result<Self> {
        let session = Self::new()?;
        raw_mode()?;
        Ok(session)
    }

    /// Find out which protocols the terminal supports, unless `overrides`
    /// settles it. A terminal that cannot be asked supports none.
    ///
    /// Must not run while anything else reads from the terminal.
    pub fn detect(&self, overrides: Overrides) -> Protocols {
        let open = overrides.keyboard.is_none() || overrides.pointer.is_none();
        let replies = open.then(ask).and_then(Result::ok).unwrap_or_default();
        Protocols {
            keyboard: Decision::new(overrides.keyboard, replies.keyboard),
            pointer: Decision::new(overrides.pointer, replies.pointer),
            typed: replies.typed,
        }
    }

    /// Turn on everything that the full-screen TUI needs.
    ///
    /// # Errors
    ///
    /// Returns an error if the terminal cannot be set up.
    pub fn full_screen(
        self,
        mouse: bool,
        protocols: &Protocols,
    ) -> io::Result<(Self, DefaultTerminal)> {
        raw_mode()?;
        let mut out = stdout();
        // Each mode is noted first: turning one off that is not on is harmless.
        with_modes(|modes| {
            modes.screen = true;
            execute!(out, EnterAlternateScreen)?;
            if mouse {
                modes.mouse = true;
                execute!(out, EnableMouseCapture)?;
            }
            if protocols.keyboard.on {
                modes.keyboard = true;
                let flags = KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES;
                execute!(out, PushKeyboardEnhancementFlags(flags))?;
            }
            if mouse && protocols.pointer.on {
                modes.pointer = true;
                out.write_all(b"\x1b]22;>default\x1b\\")?;
                out.flush()?;
            }
            io::Result::Ok(())
        })?;
        // `Terminal::clear()` would ask for the cursor position, and fail in a
        // terminal that does not answer. Some do not clear the screen.
        let mut backend = CrosstermBackend::new(out);
        ratatui::backend::Backend::clear(&mut backend)?;
        Ok((self, DefaultTerminal::new(backend)?))
    }

    fn start(signals: &[i32]) -> io::Result<Self> {
        static HOOK: Once = Once::new();
        static HANDLED: Mutex<bool> = Mutex::new(false);
        HOOK.call_once(|| {
            let previous = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |info| {
                restore();
                previous(info);
            }));
        });

        *settings() = tty().and_then(|tty| Ok(tcgetattr(&tty)?)).ok();
        let session = Self(());
        let mut handled =
            HANDLED.lock().unwrap_or_else(PoisonError::into_inner);
        if !*handled {
            let mut signals = Signals::new(signals)?;
            thread::Builder::new().name(String::from("signals")).spawn(
                move || {
                    if let Some(signal) = signals.forever().next() {
                        end(signal);
                    }
                },
            )?;
            *handled = true;
        }
        Ok(session)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        restore();
    }
}

/// End the program because of `signal`, with the terminal restored.
fn end(signal: i32) {
    // Without this thread, only the time limit is lost.
    let _ = thread::Builder::new().spawn(move || {
        thread::sleep(RESTORE_LIMIT);
        restore_settings();
        signal_hook::low_level::exit(128 + signal);
    });
    // Holding on to stdout keeps the TUI from drawing again.
    let _out = stdout().lock();
    restore();
    let _ = signal_hook::low_level::emulate_default_handler(signal);
}

/// Show a hand as the mouse pointer, or an arrow. Does nothing unless the
/// terminal has pointer shapes.
pub fn show_hand(hand: bool) {
    with_modes(|modes| {
        if modes.pointer {
            let name = if hand { "pointer" } else { "default" };
            // Only the look of the pointer is at stake.
            let _ = write!(stdout(), "\x1b]22;{name}\x1b\\");
            let _ = stdout().flush();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn overrides(list: &str) -> Overrides {
        list.parse().unwrap()
    }

    #[test]
    fn keys_with_escape_sequences_are_dropped_whole() {
        // Alt+1, F1, Alt+Up, and Escape as the last key.
        let replies = parse(b"\x1b1a\x1bOPb\x1b\x1b[Ac\x1b");
        let typed: Vec<_> = replies.typed.iter().map(|key| key.code).collect();
        assert_eq!(typed, ['a', 'b', 'c'].map(KeyCode::Char));
    }

    #[test]
    fn later_overrides_win() {
        // Verifies: WMX-SRS-024
        let parsed = overrides("-all, +pointer,-graphics");
        assert_eq!(parsed.keyboard, Some(false));
        assert_eq!(parsed.pointer, Some(true));
        assert_eq!(overrides(""), Overrides::default());
    }

    #[test]
    fn unusable_overrides_are_rejected() {
        for list in ["pointer", "+mouse", "+", "é"] {
            assert!(list.parse::<Overrides>().is_err(), "{list}");
        }
    }

    #[test]
    fn overrides_beat_detection() {
        // Verifies: WMX-SRS-024
        assert!(Decision::new(Some(true), false).on);
        assert!(!Decision::new(Some(false), true).on);
        assert!(Decision::new(None, true).on);
    }

    #[test]
    fn replies_are_told_from_keys() {
        let replies = parse(b"m\x1b[?0u\x1b[Aj\x1b[?62;4;52c");
        assert!(replies.keyboard && replies.complete && !replies.pointer);
        assert_eq!(
            replies.typed,
            [KeyCode::Char('m').into(), KeyCode::Char('j').into()]
        );
    }

    #[test]
    fn a_split_reply_is_not_taken_for_keys() {
        let whole = b"\x1b]22;1\x1b\\\x1b[?62c";
        for end in 0..whole.len() {
            let replies = parse(&whole[..end]);
            assert!(!replies.complete);
            assert!(replies.typed.is_empty(), "{:?}", &whole[..end]);
        }
        assert!(parse(whole).pointer);
    }

    #[test]
    fn an_unknown_pointer_shape_is_unsupported() {
        for reply in [&b"\x1b]22;0\x1b\\"[..], b"\x1b]22;0\x07"] {
            assert!(!parse(reply).pointer);
        }
        assert!(parse(b"\x1b]22;1\x07").pointer);
    }

    #[test]
    fn modes_are_turned_off_once_in_reverse() {
        // Verifies: WMX-SRS-022
        let mut modes = Modes {
            screen: true,
            mouse: true,
            keyboard: true,
            pointer: true,
            ..Modes::default()
        };
        let mut out = Vec::new();
        modes.write_off(&mut out);
        let text = String::from_utf8(out).unwrap();
        let order = ["\x1b]22;<", "\x1b[<1u", "\x1b[?1000l", "\x1b[?1049l"]
            .map(|sequence| text.find(sequence).unwrap());
        assert!(order.is_sorted(), "{text:?}");

        let mut again = Vec::new();
        modes.write_off(&mut again);
        assert!(again.is_empty());
    }
}
