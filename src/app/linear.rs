// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! The line-by-line version of the TUI, for screen readers (Standard
//! §18.2.3).
//!
//! It has the same tabs, items, actions and key bindings as the full-screen
//! TUI, but never repaints: whatever changed is written as new lines. After
//! each event the state is reduced to a [`Snapshot`], and [`describe`] turns
//! the difference between two of them into text.

use std::io::Write;
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

use anyhow::{anyhow, Result};
use crossterm::event::{Event as CrosstermEvent, KeyEventKind};
use ratatui::layout::Rect;

use super::{Action, App, Handle};
use crate::cli::dto::{mean_percent, percent};
use crate::cli::render::sanitize;
use crate::config::TabKind;
use crate::device_kind::DeviceKind;
use crate::event::Event;
use crate::view::{ListKind, Node, Target};
use crate::wirehose::ObjectId;

/// Changes closer together than this are reported once, so that holding a key
/// does not queue up speech.
const REPORT_INTERVAL: Duration = Duration::from_millis(150);

/// Everything the user is told about.
#[derive(Debug, Clone, Default, PartialEq)]
struct Snapshot {
    /// Such as `Playback, 1 of 5`.
    tab: String,
    items: Vec<(ObjectId, String)>,
    selected: Option<usize>,
    /// Properties of the selected item.
    fields: Vec<(&'static str, String)>,
    /// The choices in the open menu, and the current one.
    menu: Option<(usize, Vec<String>)>,
    filter: Option<String>,
    typing_filter: bool,
}

impl Snapshot {
    fn count(&self) -> String {
        match self.items.len() {
            0 => String::from("No items"),
            1 => String::from("1 item"),
            n => format!("{n} items"),
        }
    }

    fn selected_id(&self) -> Option<ObjectId> {
        Some(self.items.get(self.selected?)?.0)
    }

    fn heading(&self) -> Option<String> {
        let index = self.selected?;
        let (_, title) = self.items.get(index)?;
        Some(format!("{} of {}: {title}", index + 1, self.items.len()))
    }

    fn field(&self, name: &str) -> Option<String> {
        let (name, value) = self.fields.iter().find(|(n, _)| *n == name)?;
        Some(format!("{name}: {value}"))
    }

    /// The selected item in full, as its own paragraph.
    fn item(&self) -> Vec<String> {
        let Some(heading) = self.heading() else {
            return Vec::new();
        };
        let fields = self.fields.iter().map(|(n, v)| format!("{n}: {v}"));
        [String::new(), heading].into_iter().chain(fields).collect()
    }

    fn choice(&self) -> Option<String> {
        let (index, choices) = self.menu.as_ref()?;
        let title = choices.get(*index)?;
        Some(format!("{} of {}: {title}", index + 1, choices.len()))
    }
}

/// The lines that tell a listener how `new` differs from `old`.
fn describe(old: &Snapshot, new: &Snapshot) -> Vec<String> {
    let mut lines = Vec::new();

    if new.tab != old.tab {
        lines.push(String::new());
        lines.push(format!("Tab: {}. {}.", new.tab, new.count()));
        lines.extend(new.item());
        return lines;
    }

    let filtering =
        (&new.filter, new.typing_filter) != (&old.filter, old.typing_filter);
    if filtering {
        lines.extend(describe_filter(old, new));
    } else {
        let missing_from = |list: &Snapshot, id| {
            !list.items.iter().any(|(other, _)| *other == id)
        };
        for (id, title) in &old.items {
            if missing_from(new, *id) {
                lines.push(format!("Removed: {title}"));
            }
        }
        for (id, title) in &new.items {
            if missing_from(old, *id) {
                lines.push(format!("Added: {title}"));
            }
        }
        if new.items.is_empty() && !old.items.is_empty() {
            lines.push(new.count());
        }
    }

    let moved = new.selected_id() != old.selected_id();
    if new.typing_filter {
        // Keep it short while the user types.
        if moved {
            lines.extend(new.heading());
        }
    } else if moved || (filtering && old.typing_filter) {
        lines.extend(new.item());
    } else {
        if new.heading() != old.heading() && new.items.len() == old.items.len()
        {
            lines.extend(new.heading());
        }
        for field in &new.fields {
            if !old.fields.contains(field) {
                lines.push(format!("{}: {}", field.0, field.1));
            }
        }
    }

    match (&old.menu, &new.menu) {
        (None, Some((_, choices))) => {
            lines.push(format!("Menu, {} choices.", choices.len()));
            lines.extend(new.choice());
        }
        (Some(_), None) => lines.push(String::from("Menu closed.")),
        (Some(before), Some(after)) if before != after => {
            lines.extend(new.choice());
        }
        _ => {}
    }
    lines
}

fn describe_filter(old: &Snapshot, new: &Snapshot) -> Vec<String> {
    let text = match &new.filter {
        Some(filter) => format!("Filter: {filter}. {}.", new.count()),
        None => format!("No filter. {}.", new.count()),
    };
    if new.typing_filter && !old.typing_filter {
        let help = "Type to filter the list. Enter keeps the filter, Escape \
                    clears it.";
        vec![String::from(help), text]
    } else {
        vec![text]
    }
}

/// The volume in words, naming the channels when they differ.
fn volume(volumes: &[f32]) -> String {
    let mean = mean_percent(volumes);
    let channels: Vec<u32> = volumes.iter().map(|&raw| percent(raw)).collect();
    if channels.iter().all(|&channel| channel == mean) {
        return format!("{mean}%");
    }
    match channels[..] {
        [left, right] => format!("{mean}%, left {left}%, right {right}%"),
        _ => {
            let channels: Vec<String> =
                channels.iter().map(|c| format!("{c}%")).collect();
            format!("{mean}%, channels {}", channels.join(", "))
        }
    }
}

fn yes_no(value: bool) -> String {
    String::from(if value { "yes" } else { "no" })
}

/// Write lines ending in CR LF, because raw mode does not add the CR.
fn say(out: &mut impl Write, lines: &[String]) -> Result<()> {
    for line in lines {
        write!(out, "{}\r\n", sanitize(line))?;
    }
    out.flush()?;
    Ok(())
}

impl App<'_> {
    /// Run the TUI without a screen: read keys, and append what changed to
    /// `out`. The terminal must already be in raw mode.
    ///
    /// # Errors
    ///
    /// Returns an error if `out` cannot be written, or if PipeWire fails.
    pub fn run_linear(mut self, out: &mut impl Write) -> Result<()> {
        say(out, &[String::from("Connecting to PipeWire.")])?;
        while !self.exit && !self.is_ready {
            self.handle_events(None)?;
        }
        say(out, &[self.introduction()])?;

        let mut last = Snapshot::default();
        let mut next_report = Instant::now();
        while !self.exit {
            self.refresh_view();
            let snapshot = self.snapshot();
            let mut wait = None;
            if snapshot != last {
                let now = Instant::now();
                if now >= next_report {
                    say(out, &describe(&last, &snapshot))?;
                    last = snapshot;
                    next_report = now + REPORT_INTERVAL;
                } else {
                    wait = Some(next_report - now);
                }
            }

            let first = match wait {
                None => self.rx.recv()?,
                Some(wait) => match self.rx.recv_timeout(wait) {
                    Ok(event) => event,
                    Err(RecvTimeoutError::Timeout) => continue,
                    Err(e) => return Err(e.into()),
                },
            };
            let mut event = Some(first);
            while let Some(current) = event {
                let reply = self.handle_linear(current)?;
                say(out, &reply)?;
                event = self.rx.try_recv().ok();
            }
        }
        self.error_message.map_or(Ok(()), |s| Err(anyhow!(s)))
    }

    fn introduction(&self) -> String {
        let key = |action: Action| {
            let action = action.to_string();
            let row = self.config.help.rows.iter().find(|r| r[0] == action)?;
            Some(row[1].clone())
        };
        let mut text = String::from("wiremix, accessible mode.");
        if let Some(key) = key(Action::Help) {
            text += &format!(" Press {key} to list the keys.");
        }
        if let Some(key) = key(Action::Exit) {
            text += &format!(" Press {key} to quit.");
        }
        text
    }

    fn tab_kind(&self) -> TabKind {
        self.config.tabs[self.current_tab_index]
    }

    /// Reduce the current state to what the user is told about.
    fn snapshot(&mut self) -> Snapshot {
        let count = self.tabs.len();
        let index = self.current_tab_index;
        let tab = &mut self.tabs[index];
        // Everything is visible, since nothing is drawn.
        tab.list.update(Rect::new(0, 0, 80, u16::MAX), &self.view);
        let list = &mut tab.list;
        // Drawing would normally keep the menu's selection in range.
        if let Some(choice) = list.dropdown_state.selected() {
            let last = list.targets.len().saturating_sub(1);
            list.dropdown_state.select(Some(choice.min(last)));
        }

        let ids = self.view.object_ids(list.list_kind);
        let title = |id: &ObjectId| match list.list_kind {
            ListKind::Node(_) => Some(self.view.nodes.get(id)?.title.clone()),
            ListKind::Device => Some(self.view.devices.get(id)?.title.clone()),
        };
        Snapshot {
            tab: format!("{}, {} of {count}", tab.title, index + 1),
            items: ids
                .iter()
                .filter_map(|id| Some((*id, title(id)?)))
                .collect(),
            selected: list
                .selected
                .and_then(|id| self.view.position(list.list_kind, id)),
            menu: list.dropdown_state.selected().map(|choice| {
                let titles = list.targets.iter().map(|(_, t)| t.clone());
                (choice, titles.collect())
            }),
            fields: list.selected.map_or_else(Vec::new, |id| self.fields(id)),
            filter: self.search.clone().filter(|query| !query.is_empty()),
            typing_filter: self.search_active,
        }
    }

    fn fields(&self, id: ObjectId) -> Vec<(&'static str, String)> {
        let default_kind = match self.tab_kind() {
            TabKind::Configuration => {
                let device = self.view.devices.get(&id);
                return device
                    .map(|device| ("profile", device.target_title.clone()))
                    .into_iter()
                    .collect();
            }
            TabKind::Playback | TabKind::Recording => None,
            TabKind::Output => Some(DeviceKind::Sink),
            TabKind::Input => Some(DeviceKind::Source),
        };
        let Some(node) = self.view.nodes.get(&id) else {
            return Vec::new();
        };
        let mut fields = vec![
            ("volume", volume(&node.volumes)),
            ("muted", yes_no(node.mute)),
        ];
        match default_kind {
            Some(kind) => {
                fields.push(("default", yes_no(is_default(node, kind))));
                fields.push(("port", node.target_title.clone()));
            }
            None if node.target == Some(Target::Default) => fields
                .push(("target", format!("{}, default", node.target_title))),
            None => fields.push(("target", node.target_title.clone())),
        }
        fields
    }

    /// Handle an event. The returned lines answer a key that did nothing a
    /// [`Snapshot`] would show, so that no key is met with silence.
    fn handle_linear(&mut self, event: Event) -> Result<Vec<String>> {
        let action = match &event {
            Event::Input(CrosstermEvent::Key(key))
                if key.kind == KeyEventKind::Press && !self.search_active =>
            {
                self.config.keybindings.get(key).copied()
            }
            _ => None,
        };
        let Some(action) = action else {
            event.handle(self)?;
            return Ok(Vec::new());
        };

        let before = self.snapshot();
        let handled = event.handle(self)?;
        if self.help_position.take().is_some() {
            return Ok(self.help_lines());
        }
        if self.exit || self.snapshot() != before {
            return Ok(Vec::new());
        }
        Ok(self.reply(action, handled, &before).into_iter().collect())
    }

    /// Say why `action` changed nothing.
    fn reply(
        &self,
        action: Action,
        handled: bool,
        now: &Snapshot,
    ) -> Option<String> {
        let text = match action {
            Action::Nothing | Action::CloseDropdown => return None,
            Action::SelectTab(_) | Action::TabLeft | Action::TabRight => {
                format!("Tab: {}.", now.tab)
            }
            _ if now.items.is_empty() => now.count(),
            Action::MoveUp if now.menu.is_some() => {
                String::from("First choice.")
            }
            Action::MoveDown if now.menu.is_some() => {
                String::from("Last choice.")
            }
            Action::MoveUp => String::from("First item."),
            Action::MoveDown => String::from("Last item."),
            Action::ActivateDropdown => String::from("This item has no menu."),
            _ if self.tab_kind() == TabKind::Configuration => {
                String::from("Not available on this tab.")
            }
            Action::SetRelativeVolume(_) | Action::SetAbsoluteVolume(_)
                if !handled =>
            {
                String::from("The volume cannot be changed that far.")
            }
            // PipeWire reports nothing if the volume stays the same.
            Action::SetRelativeVolume(delta)
                if delta < 0.0 && self.volume_is(0.0) =>
            {
                now.field("volume")?
            }
            Action::SetAbsoluteVolume(volume) if self.volume_is(volume) => {
                now.field("volume")?
            }
            Action::SetRelativeBalance(_) if !handled => {
                String::from("This item has no balance.")
            }
            Action::SetDefault => {
                let default = now.field("default");
                let target = now.field("target");
                if default.is_some_and(|field| field.ends_with("yes"))
                    || target.is_some_and(|field| field.ends_with(", default"))
                {
                    String::from("Already the default.")
                } else {
                    return None;
                }
            }
            // The change is on its way and will show up in a snapshot.
            _ => return None,
        };
        Some(text)
    }

    fn volume_is(&self, volume: f32) -> bool {
        self.tabs[self.current_tab_index]
            .list
            .selected
            .and_then(|id| self.view.nodes.get(&id))
            .is_some_and(|node| {
                let wanted = percent(volume.powi(3));
                node.volumes.iter().all(|&raw| percent(raw) == wanted)
            })
    }

    /// One line per action, such as `Toggle mute: m`.
    fn help_lines(&self) -> Vec<String> {
        let mut lines = vec![String::new(), String::from("Keys")];
        for [action, key] in &self.config.help.rows {
            match lines.last_mut() {
                // An empty action means another key for the previous one.
                Some(line) if action.is_empty() => {
                    line.push_str(" or ");
                    line.push_str(key);
                }
                _ => lines.push(format!("{action}: {key}")),
            }
        }
        lines.push(String::new());
        lines
    }
}

fn is_default(node: &Node, kind: DeviceKind) -> bool {
    match kind {
        DeviceKind::Sink => node.is_default_sink,
        DeviceKind::Source => node.is_default_source,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::mock;
    use crate::wirehose::{Event as PipewireEvent, PropertyStore, StateEvent};
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use std::sync::mpsc;

    fn node_events(id: u32, name: &str) -> Vec<Event> {
        let object_id = ObjectId::from_raw_id(id);
        let mut props = PropertyStore::default();
        props.set_node_description(String::from(name));
        props.set_media_class(String::from("Audio/Sink"));
        props.set_node_name(String::from(name));
        props.set_object_serial(u64::from(id));
        [
            StateEvent::NodeProperties { object_id, props },
            StateEvent::NodeVolumes {
                object_id,
                volumes: vec![0.125, 0.125],
            },
            StateEvent::NodeMute {
                object_id,
                mute: false,
            },
        ]
        .map(|event| Event::Pipewire(PipewireEvent::State(event)))
        .into()
    }

    fn key(code: KeyCode) -> Event {
        let key = KeyEvent::new(code, KeyModifiers::NONE);
        Event::Input(CrosstermEvent::Key(key))
    }

    /// Run a session with two outputs, sending `keys` one at a time.
    fn session(config: &str, keys: &[KeyCode]) -> Vec<String> {
        let wirehose = mock::WirehoseHandle::default();
        let (tx, rx) = mpsc::channel();
        for event in node_events(1, "Speakers")
            .into_iter()
            .chain(node_events(2, "Headset"))
            .chain([Event::Pipewire(PipewireEvent::Ready)])
        {
            tx.send(event).unwrap();
        }
        let config =
            Config::from_toml_str(&format!("tab = 'output'\n{config}"));
        let app = App::new(&wirehose, rx, config);
        let keys = keys.to_vec();
        let typist = std::thread::spawn(move || {
            for code in keys.into_iter().chain([KeyCode::Char('q')]) {
                // Longer than the interval, so each key is reported alone.
                std::thread::sleep(REPORT_INTERVAL * 2);
                let _ = tx.send(key(code));
            }
        });
        let mut out = Vec::new();
        app.run_linear(&mut out).unwrap();
        typist.join().unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(!text.contains('\u{1b}'), "escape sequence in {text:?}");
        text.split("\r\n").map(String::from).collect()
    }

    #[test]
    fn describes_the_first_item_and_navigation() {
        let lines = session("", &[KeyCode::Up, KeyCode::Down, KeyCode::Down]);
        let expected = [
            "Connecting to PipeWire.",
            "wiremix, accessible mode. Press ? to list the keys. Press q to \
             quit.",
            "",
            "Tab: Output Devices, 3 of 5. 2 items.",
            "",
            "1 of 2: Speakers",
            "volume: 50%",
            "muted: no",
            "default: no",
            "port: No route selected",
            "First item.",
            "",
            "2 of 2: Headset",
            "volume: 50%",
            "muted: no",
            "default: no",
            "port: No route selected",
            "Last item.",
            "",
        ];
        assert_eq!(lines, expected);
    }

    #[test]
    fn keys_without_an_effect_are_answered() {
        let lines = session(
            "max_volume_percent = 50.0\nenforce_max_volume = true",
            &[
                KeyCode::Char('l'),
                KeyCode::Char('5'),
                KeyCode::Enter,
                KeyCode::Tab,
                KeyCode::Down,
            ],
        );
        let tail = &lines[lines.len() - 7..];
        let expected = [
            "The volume cannot be changed that far.",
            "volume: 50%",
            "This item has no menu.",
            "",
            "Tab: Input Devices, 4 of 5. No items.",
            "No items",
            "",
        ];
        assert_eq!(tail, expected);
    }

    #[test]
    fn help_follows_the_configured_keys() {
        let config = "keybindings = [{ key = 'F1', action = 'Help' }]";
        let config = config.replace("'F1'", "{ F = 1 }");
        let lines = session(&config, &[KeyCode::F(1)]);
        assert!(lines.iter().any(|l| l == "Show/hide help: F1 or ?"));
        assert!(lines.iter().any(|l| l == "Toggle mute: m"), "{lines:?}");
    }

    #[test]
    fn filter_is_described_while_typing() {
        let keys = [KeyCode::Char('/'), KeyCode::Char('h'), KeyCode::Enter];
        let lines = session("", &keys);
        let start = lines.iter().position(|l| l.starts_with("Type to"));
        let expected = [
            "No filter. 2 items.",
            "Filter: h. 1 item.",
            "1 of 1: Headset",
            "Filter: h. 1 item.",
            "",
            "1 of 1: Headset",
            "volume: 50%",
        ];
        assert_eq!(lines[start.unwrap() + 1..][..7], expected);
    }

    #[test]
    fn differences_are_described_once() {
        // Verifies: WMX-SRS-016
        let id = ObjectId::from_raw_id;
        let old = Snapshot {
            tab: String::from("Playback, 1 of 5"),
            items: vec![(id(1), String::from("Music"))],
            selected: Some(0),
            fields: vec![
                ("volume", volume(&[0.125])),
                ("muted", yes_no(false)),
            ],
            ..Default::default()
        };
        assert!(describe(&old, &old).is_empty());

        let mut new = old.clone();
        new.fields[0].1 = volume(&[0.125, 1.0]);
        assert_eq!(describe(&old, &new), ["volume: 83%, left 50%, right 100%"]);

        let mut new = old.clone();
        new.items.push((id(2), String::from("Call")));
        assert_eq!(describe(&old, &new), ["Added: Call"]);
        assert_eq!(describe(&new, &old), ["Removed: Call"]);

        let mut open = old.clone();
        open.menu = Some((1, vec![String::from("A"), String::from("B")]));
        assert_eq!(describe(&old, &open), ["Menu, 2 choices.", "2 of 2: B"]);
        assert_eq!(describe(&open, &old), ["Menu closed."]);
    }
}
