// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Commands that keep reporting until they are stopped: `node watch`,
//! `device watch` and `node meter`.
//!
//! In a terminal and as JSON Lines, records are written as they happen. The
//! other formats are single documents, so records are collected and need a
//! `--duration`. Piped output and agents get JSON by default, so neither can
//! end up waiting for a command that never ends.

use std::collections::BTreeMap;
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::{json, Map, Value};
use signal_hook::consts::SIGINT;
use signal_hook::SigId;

use crate::cli::diagnostic::Reporter;
use crate::cli::error::{AppError, ErrorCode};
use crate::cli::oneshot::Connection;
use crate::cli::output::{self, Mode};
use crate::cli::{
    build_view, check_fields, compact, envelope, render, resolve_node, respond,
    GlobalArgs, NodeTarget,
};
use crate::config::Config;
use crate::view::View;
use crate::wirehose::state::CaptureEligibility;
use crate::wirehose::{media_class, ObjectId};

/// How often to check whether to stop while nothing happens.
const TICK: Duration = Duration::from_millis(100);

/// How long the ballistics need to reach the current level.
const SETTLE_TIME: Duration = Duration::from_millis(600);

/// How long to wait for the first peak before reporting an idle node.
const FIRST_PEAK_TIMEOUT: Duration = Duration::from_secs(1);

/// The quietest level shown, as on the TUI's meters.
const MIN_DB: f32 = -60.0;
const MAX_DB: f32 = 6.0;

/// Parse a number of seconds given on the command line.
pub fn parse_seconds(text: &str) -> Result<Duration, String> {
    let seconds: f64 = text
        .parse()
        .map_err(|_| String::from("must be a number of seconds"))?;
    if (0.01..=86_400.0).contains(&seconds) {
        Ok(Duration::from_secs_f64(seconds))
    } else {
        Err(String::from("must be between 0.01 and 86400 seconds"))
    }
}

/// Notes Ctrl+C for as long as it exists, so that a live command can finish
/// its output. A second Ctrl+C ends the program.
#[derive(Debug)]
struct Interrupt {
    flag: Arc<AtomicBool>,
    handlers: Vec<SigId>,
}

impl Interrupt {
    fn new() -> Self {
        let flag = Arc::new(AtomicBool::new(false));
        // Order matters: the first one acts on the previous Ctrl+C. Without
        // handlers, Ctrl+C simply ends the program.
        let handlers = [
            signal_hook::flag::register_conditional_shutdown(
                SIGINT,
                128 + SIGINT,
                Arc::clone(&flag),
            ),
            signal_hook::flag::register(SIGINT, Arc::clone(&flag)),
        ];
        Self {
            flag,
            handlers: handlers.into_iter().flatten().collect(),
        }
    }
}

impl Drop for Interrupt {
    fn drop(&mut self) {
        for handler in self.handlers.drain(..) {
            signal_hook::low_level::unregister(handler);
        }
    }
}

/// Where the records of a live command go, and when it ends.
#[derive(Debug)]
pub struct Stream<'a> {
    reporter: &'a Reporter<'a>,
    global: &'a GlobalArgs,
    duration: Option<Duration>,
    deadline: Option<Instant>,
    interrupt: Interrupt,
    collected: Vec<Value>,
    /// Whether anything was written, and whether it can still be.
    started: bool,
    closed: bool,
    /// Whether the cursor is at the end of a line that is redrawn.
    redrawing: bool,
}

impl<'a> Stream<'a> {
    /// # Errors
    ///
    /// Returns an error if the output format needs a `duration` and there is
    /// none.
    pub fn new(
        reporter: &'a Reporter<'a>,
        global: &'a GlobalArgs,
        duration: Option<Duration>,
    ) -> Result<Self, AppError> {
        let live = matches!(reporter.mode, Mode::Human | Mode::Jsonl);
        if !live && duration.is_none() {
            return Err(AppError::new(
                ErrorCode::MissingArgument,
                "`--duration` is required, except with `--format jsonl` or \
                 in a terminal",
            )
            .with_hint(format!("{} --duration 5 --json", reporter.command)));
        }
        Ok(Self {
            reporter,
            global,
            duration,
            deadline: None,
            interrupt: Interrupt::new(),
            collected: Vec::new(),
            started: false,
            closed: false,
            redrawing: false,
        })
    }

    /// Start counting the duration.
    fn start(&mut self) {
        self.deadline = self.duration.map(|length| Instant::now() + length);
    }

    /// How long to wait at most, or `None` when it is time to stop.
    fn remaining(&self, wait: Duration) -> Option<Duration> {
        if self.closed || self.interrupt.flag.load(Ordering::Relaxed) {
            return None;
        }
        let Some(deadline) = self.deadline else {
            return Some(wait);
        };
        let left = deadline.saturating_duration_since(Instant::now());
        (!left.is_zero()).then_some(left.min(wait))
    }

    /// Report one record. People see `line` instead, unless they asked for
    /// certain fields; `redraw` replaces the previous line.
    fn push(&mut self, mut record: Value, line: &str, redraw: bool) {
        let mode = self.reporter.mode;
        if !matches!(mode, Mode::Human | Mode::Jsonl) {
            self.collected.push(record);
            return;
        }
        let fields = self.global.fields.as_deref();
        if let Some(fields) = fields {
            if !self.started {
                check_fields(&record, fields, self.reporter);
            }
            output::project_fields(&mut record, fields);
        }
        self.started = true;
        self.redrawing = mode == Mode::Human && fields.is_none() && redraw;
        let end = if self.global.print0 { '\0' } else { '\n' };
        let text = match mode {
            Mode::Jsonl => format!("{}{end}", compact(&record)),
            _ if self.redrawing => format!("\r{line}"),
            _ if fields.is_some() => format!("{}{end}", inline(&record)),
            _ => format!("{line}{end}"),
        };
        let mut stdout = std::io::stdout();
        let written = stdout
            .write_all(text.as_bytes())
            .and_then(|()| stdout.flush());
        // Nobody is reading any more, as with `| head`.
        self.closed = written.is_err();
    }

    /// The collected document, or null if everything is already written.
    fn finish(self) -> Result<Value, AppError> {
        if matches!(self.reporter.mode, Mode::Human | Mode::Jsonl) {
            if self.redrawing && !self.closed {
                println!();
            }
            return Ok(Value::Null);
        }
        respond(self.reporter.command, self.collected, false)
    }
}

/// A record as `field value` pairs on one line.
fn inline(record: &Value) -> String {
    let Value::Object(fields) = record else {
        return render::sanitize(&compact(record));
    };
    let pairs: Vec<String> = fields
        .iter()
        .map(|(name, value)| match value {
            Value::String(text) => format!("{name} {text}"),
            other => format!("{name} {other}"),
        })
        .collect();
    render::sanitize(&pairs.join(", "))
}

/// The objects a watch reports on, by id.
type Records = BTreeMap<u32, Map<String, Value>>;

/// Turn a list of data-transfer objects into records.
pub fn records<T: Serialize>(items: Vec<T>, id: fn(&T) -> u32) -> Records {
    items
        .iter()
        .filter_map(|item| match serde_json::to_value(item) {
            Ok(Value::Object(fields)) => Some((id(item), fields)),
            _ => None,
        })
        .collect()
}

/// What happened between two sets of records: the event, the object's fields
/// (the last known ones if it was removed), and the names of those that
/// changed.
fn differences(
    old: &Records,
    new: &Records,
) -> Vec<(&'static str, Map<String, Value>, Vec<String>)> {
    let removed = old
        .iter()
        .filter(|(id, _)| !new.contains_key(id))
        .map(|(_, fields)| ("removed", fields.clone(), Vec::new()));
    let current = new.iter().filter_map(|(id, fields)| {
        let Some(before) = old.get(id) else {
            return Some(("added", fields.clone(), Vec::new()));
        };
        // Empty fields are left out, so a field can also disappear.
        let mut changed: Vec<String> = fields
            .iter()
            .filter(|(name, value)| before.get(*name) != Some(value))
            .map(|(name, _)| name.clone())
            .collect();
        changed.extend(
            before
                .keys()
                .filter(|name| !fields.contains_key(*name))
                .cloned(),
        );
        (!changed.is_empty()).then(|| ("changed", fields.clone(), changed))
    });
    removed.chain(current).collect()
}

/// Describe an event for people: every relevant field of a new object, and
/// only the changes of a known one.
fn describe(
    event: &str,
    fields: &Map<String, Value>,
    changed: &[String],
) -> String {
    const SHOWN: [&str; 5] = [
        "kind",
        "volume_percent",
        "muted",
        "target",
        "active_profile",
    ];
    let details: Map<String, Value> = match event {
        "changed" => changed
            .iter()
            .map(|name| {
                let value = fields.get(name).cloned();
                (name.clone(), value.unwrap_or_else(|| json!("none")))
            })
            .collect(),
        "removed" => Map::new(),
        _ => SHOWN
            .iter()
            .filter_map(|name| {
                Some((String::from(*name), fields.get(*name)?.clone()))
            })
            .collect(),
    };
    let text = |name| fields.get(name).map_or_else(String::new, human);
    let mut line = format!("{event} {}, {}", text("id"), text("title"));
    if !details.is_empty() {
        line.push_str(": ");
        line.push_str(&inline(&Value::Object(details)));
    }
    render::sanitize(&line)
}

fn human(value: &Value) -> String {
    value
        .as_str()
        .map_or_else(|| value.to_string(), String::from)
}

/// Report the current objects, then every change to them.
///
/// # Errors
///
/// Returns an error if PipeWire is or becomes unavailable.
pub fn watch(
    mut stream: Stream,
    config: &Config,
    snapshot: impl Fn(&View) -> Records,
) -> Result<Value, AppError> {
    let mut conn = Connection::open(config.remote.clone())?;
    stream.start();

    let report = |stream: &mut Stream, event, fields, changed: Vec<_>| {
        let line = describe(event, &fields, &changed);
        let mut record = Map::new();
        record.insert(String::from("timestamp"), json!(envelope::now()));
        record.insert(String::from("event"), json!(event));
        record.insert(String::from("changed"), json!(changed));
        record.extend(fields);
        stream.push(Value::Object(record), &line, false);
    };

    let mut known = snapshot(&build_view(&conn, config));
    for fields in known.values() {
        report(&mut stream, "present", fields.clone(), Vec::new());
    }
    while let Some(wait) = stream.remaining(TICK) {
        if conn.poll(wait)?.is_none() {
            continue;
        }
        let current = snapshot(&build_view(&conn, config));
        for (event, fields, changed) in differences(&known, &current) {
            report(&mut stream, event, fields, changed);
        }
        known = current;
    }
    stream.finish()
}

/// Report a node's peak level at regular intervals.
///
/// # Errors
///
/// Returns an error if the node does not exist or disappears, or PipeWire is
/// or becomes unavailable.
pub fn meter(
    mut stream: Stream,
    config: &Config,
    target: &NodeTarget,
    interval: Option<Duration>,
) -> Result<Value, AppError> {
    let mut conn = Connection::open(config.remote.clone())?;
    let id = resolve_node(&build_view(&conn, config), target)?;
    let redraw = !config.accessibility.enabled;
    let interval = interval.unwrap_or(Duration::from_millis(if redraw {
        100
    } else {
        1000
    }));

    start_capture(&conn, id)?;
    let requested = Instant::now();
    while stream.remaining(TICK).is_some() {
        let limit = match peaks(&conn, id)?.is_empty() {
            true => FIRST_PEAK_TIMEOUT,
            false => SETTLE_TIME,
        };
        if requested.elapsed() >= limit {
            break;
        }
        follow_capture(&mut conn, id, TICK)?;
    }

    stream.start();
    let started = Instant::now();
    let mut next = started;
    while let Some(wait) =
        stream.remaining(next.saturating_duration_since(Instant::now()))
    {
        if !wait.is_zero() {
            follow_capture(&mut conn, id, wait.min(TICK))?;
            continue;
        }
        next += interval;
        let peaks = peaks(&conn, id)?;
        let decibels: Vec<f32> = peaks.iter().map(|&p| decibels(p)).collect();
        let record = json!({
            "timestamp": envelope::now(),
            "elapsed": format!("PT{:.2}S", started.elapsed().as_secs_f32()),
            "id": u32::from(id),
            "peaks": peaks.iter().map(|&p| round(p, 4)).collect::<Vec<_>>(),
            "peaks_db": decibels.iter().map(|&d| round(d, 1))
                .collect::<Vec<_>>(),
        });
        stream.push(record, &meter_line(&decibels, redraw), redraw);
    }
    conn.sender().node_capture_stop(id);
    stream.finish()
}

/// Round for output, without the noise of a widened `f32`.
fn round(value: f32, digits: i32) -> f64 {
    let scale = 10_f64.powi(digits);
    (f64::from(value) * scale).round() / scale
}

fn decibels(peak: f32) -> f32 {
    (20.0 * peak.max(f32::MIN_POSITIVE).log10()).clamp(MIN_DB, MAX_DB)
}

/// One reading for people, with a bar per channel if `bars`.
fn meter_line(decibels: &[f32], bars: bool) -> String {
    const WIDTH: usize = 20;
    if decibels.is_empty() && !bars {
        return String::from("no signal");
    }
    if decibels.is_empty() {
        // As wide as a stereo reading, to replace one completely.
        return format!("{:<64}", "no signal");
    }
    let channels: Vec<String> = decibels
        .iter()
        .map(|&level| {
            let text = format!("{level:5.1} dB");
            if !bars {
                return text.trim_start().to_string();
            }
            let part = (level - MIN_DB) / (MAX_DB - MIN_DB);
            let filled = (part * WIDTH as f32).round() as usize;
            let empty = WIDTH.saturating_sub(filled);
            format!("[{}{}] {text}", "█".repeat(filled), "░".repeat(empty))
        })
        .collect();
    channels.join(if bars { "  " } else { ", " })
}

fn peaks(conn: &Connection, id: ObjectId) -> Result<Vec<f32>, AppError> {
    let node = conn.state().nodes.get(&id).ok_or_else(|| {
        AppError::not_found(format!("node {} is gone", u32::from(id)))
    })?;
    let peaks = node.peaks.iter().flat_map(|peaks| peaks.iter());
    Ok(peaks.map(|peak| peak.load()).collect())
}

/// Wait for events, restarting the capture when the node asks for it.
fn follow_capture(
    conn: &mut Connection,
    id: ObjectId,
    wait: Duration,
) -> Result<(), AppError> {
    let captures = conn.poll(wait)?.unwrap_or_default();
    let restart = captures.iter().any(
        |c| matches!(c, CaptureEligibility::NeedsRestart(node) if *node == id),
    );
    if restart {
        start_capture(conn, id)?;
    }
    Ok(())
}

/// Attach a capture stream to a node, as the TUI does for its meters.
fn start_capture(conn: &Connection, id: ObjectId) -> Result<(), AppError> {
    let node = conn.state().nodes.get(&id);
    let Some((node, serial)) =
        node.and_then(|node| Some((node, *node.props.object_serial()?)))
    else {
        return Err(AppError::new(
            ErrorCode::Conflict,
            format!("node {} cannot be metered", u32::from(id)),
        ));
    };
    let capture_sink = node.props.media_class().as_ref().is_some_and(|class| {
        media_class::is_sink(class) || media_class::is_source(class)
    });
    // The same ballistics as the TUI: 300 ms attack and release.
    let ballistics = |new: f32, current: f32, samples: u32, rate: u32| {
        let coefficient = 1.0 - (-(samples as f32) / (0.3 * rate as f32)).exp();
        current + (new - current) * coefficient
    };
    conn.sender().node_capture_start(
        id,
        serial,
        capture_sink,
        Arc::clone(&node.peaks_dirty),
        Some(Arc::new(ballistics)),
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(value: Value) -> Map<String, Value> {
        value.as_object().unwrap().clone()
    }

    #[test]
    fn seconds_are_bounded() {
        assert_eq!(parse_seconds("1.5"), Ok(Duration::from_millis(1500)));
        for text in ["0", "-1", "NaN", "inf", "90000", "soon"] {
            assert!(parse_seconds(text).is_err(), "{text}");
        }
    }

    #[test]
    fn formats_without_streaming_need_a_duration() {
        let global = GlobalArgs::default();
        for (mode, needed) in [
            (Mode::Human, false),
            (Mode::Jsonl, false),
            (Mode::Json, true),
            (Mode::Csv, true),
        ] {
            let reporter = Reporter::new(mode, "wiremix x", &global, None);
            let result = Stream::new(&reporter, &global, None);
            assert_eq!(result.is_err(), needed, "{mode:?}");
            let limit = Some(Duration::from_secs(1));
            assert!(Stream::new(&reporter, &global, limit).is_ok());
        }
    }

    #[test]
    fn differences_name_what_changed() {
        let old = Records::from([
            (
                1,
                record(json!({ "id": 1, "volume_percent": 40, "target": "a" })),
            ),
            (2, record(json!({ "id": 2 }))),
            (3, record(json!({ "id": 3 }))),
        ]);
        let new = Records::from([
            (1, record(json!({ "id": 1, "volume_percent": 50 }))),
            (3, record(json!({ "id": 3 }))),
            (4, record(json!({ "id": 4 }))),
        ]);
        let events: Vec<_> = differences(&old, &new)
            .into_iter()
            .map(|(event, fields, changed)| {
                (event, fields["id"].clone(), changed.join(" "))
            })
            .collect();
        assert_eq!(
            events,
            [
                ("removed", json!(2), String::new()),
                ("changed", json!(1), String::from("volume_percent target")),
                ("added", json!(4), String::new()),
            ]
        );
    }

    #[test]
    fn descriptions_are_short_and_safe() {
        let fields = record(json!({
            "id": 1, "title": "a\u{1b}b", "kind": "output", "muted": false,
            "serial": 9,
        }));
        assert_eq!(
            describe("present", &fields, &[]),
            "present 1, a\\u{1b}b: kind output, muted false"
        );
        assert_eq!(
            describe("changed", &fields, &[String::from("muted")]),
            "changed 1, a\\u{1b}b: muted false"
        );
    }

    #[test]
    fn meter_lines() {
        assert_eq!(decibels(1.0), 0.0);
        assert_eq!(decibels(0.0), MIN_DB);
        assert_eq!(meter_line(&[-6.02, -60.0], false), "-6.0 dB, -60.0 dB");
        let full = meter_line(&[6.0, -60.0], true);
        assert_eq!(full.matches('█').count(), 20);
        assert_eq!(full.chars().count(), meter_line(&[], true).len());
    }
}
