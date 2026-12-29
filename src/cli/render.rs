// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Renders command output as text: tables, field lists, YAML and CSV
//! (CLI Standard §5).
//!
//! These are write-only and work on `serde_json::Value`, so they stay small
//! enough not to need a YAML or CSV dependency.

use std::fmt::Write;

use ratatui::text::Line;
use serde_json::{Map, Value};

/// Words YAML parsers may read as booleans or null when unquoted.
const YAML_RESERVED: &[&str] =
    &["true", "false", "null", "yes", "no", "on", "off", "y", "n"];

/// Scalar and key formatting for [`tree`].
#[derive(Clone, Copy, PartialEq, Eq)]
enum Style {
    /// YAML 1.2: strings are always double-quoted.
    Yaml,
    /// For people: bare strings, and scalar lists on one line.
    Human,
}

/// Escape control characters, so text from other programs cannot send
/// escape sequences to the terminal.
pub fn sanitize(text: &str) -> String {
    text.chars()
        .flat_map(|c| {
            let escaped = c.is_control().then(|| c.escape_default());
            let plain = escaped.is_none().then_some(c);
            escaped.into_iter().flatten().chain(plain)
        })
        .collect()
}

/// Render a value as a YAML 1.2 document.
pub fn yaml(value: &Value) -> String {
    let mut out = String::new();
    tree(value, 0, Style::Yaml, &mut out);
    out
}

/// Render one record as `field: value` lines.
pub fn fields(value: &Value) -> String {
    let mut out = String::new();
    tree(value, 0, Style::Human, &mut out);
    out
}

fn is_container(value: &Value) -> bool {
    match value {
        Value::Object(map) => !map.is_empty(),
        Value::Array(items) => !items.is_empty(),
        _ => false,
    }
}

fn tree(value: &Value, depth: usize, style: Style, out: &mut String) {
    let pad = "  ".repeat(depth);
    match value {
        Value::Object(map) if !map.is_empty() => {
            for (key, child) in map {
                let _ = write!(out, "{pad}{}:", tree_key(key, style));
                if let Some(line) = inline(child, style) {
                    let _ = writeln!(out, " {line}");
                } else {
                    out.push('\n');
                    tree(child, depth + 1, style, out);
                }
            }
        }
        Value::Array(items) if !items.is_empty() => {
            for item in items {
                // The marker is as wide as one level of indentation, so a
                // nested block lines up once its first pad is removed.
                let mut nested = String::new();
                tree(item, depth + 1, style, &mut nested);
                let _ = write!(out, "{pad}- {}", nested.trim_start());
            }
        }
        scalar => {
            let _ = writeln!(out, "{pad}{}", tree_scalar(scalar, style));
        }
    }
}

/// The value's one-line form, or `None` if it needs a nested block.
fn inline(value: &Value, style: Style) -> Option<String> {
    match value {
        Value::Array(items)
            if style == Style::Human
                && !items.is_empty()
                && !items.iter().any(is_container) =>
        {
            let cells: Vec<String> = items.iter().map(human_cell).collect();
            Some(cells.join(", "))
        }
        _ if is_container(value) => None,
        _ => Some(tree_scalar(value, style)),
    }
}

fn tree_scalar(value: &Value, style: Style) -> String {
    match (style, value) {
        (Style::Human, _) => human_cell(value),
        (Style::Yaml, Value::String(text)) => yaml_string(text),
        (Style::Yaml, _) => value.to_string(),
    }
}

fn tree_key(key: &str, style: Style) -> String {
    let identifier = key
        .starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    match style {
        Style::Human => sanitize(key),
        Style::Yaml
            if identifier
                && !YAML_RESERVED
                    .contains(&key.to_ascii_lowercase().as_str()) =>
        {
            key.to_string()
        }
        Style::Yaml => yaml_string(key),
    }
}

/// A double-quoted YAML string. JSON's escapes are valid YAML, but JSON
/// leaves DEL and the C1 controls bare, which YAML forbids.
fn yaml_string(text: &str) -> String {
    let mut out = String::new();
    for c in Value::from(text).to_string().chars() {
        if c.is_control() {
            let _ = write!(out, "\\u{:04x}", u32::from(c));
        } else {
            out.push(c);
        }
    }
    out
}

fn human_cell(value: &Value) -> String {
    match value {
        Value::Null => String::from("-"),
        Value::Bool(true) => String::from("yes"),
        Value::Bool(false) => String::from("no"),
        Value::String(text) => sanitize(text),
        other => sanitize(&other.to_string()),
    }
}

/// Render records as `field: value` lines with a blank line between them. Used
/// in place of a table when the output will be read aloud.
pub fn blocks(records: &[Value], columns: &[&str]) -> String {
    let blocks: Vec<String> = records
        .iter()
        .map(|record| {
            columns
                .iter()
                .map(|column| {
                    let cell =
                        human_cell(record.get(column).unwrap_or(&Value::Null));
                    format!("{}: {cell}\n", column.replace('_', " "))
                })
                .collect()
        })
        .collect();
    if blocks.is_empty() {
        return String::from("no items\n");
    }
    blocks.join("\n")
}

/// Render records as a bordered table with the given columns.
pub fn table(records: &[Value], columns: &[&str]) -> String {
    let header: Vec<String> =
        columns.iter().map(|c| c.replace('_', " ")).collect();
    let rows: Vec<Vec<String>> = records
        .iter()
        .map(|record| {
            columns
                .iter()
                .map(|c| human_cell(record.get(c).unwrap_or(&Value::Null)))
                .collect()
        })
        .collect();

    let width = |text: &str| Line::raw(text).width();
    let widths: Vec<usize> = (0..columns.len())
        .map(|i| {
            rows.iter()
                .map(|row| width(&row[i]))
                .chain([width(&header[i])])
                .max()
                .unwrap_or_default()
        })
        .collect();

    let rule = |left: &str, middle: &str, right: &str| {
        let bars: Vec<String> =
            widths.iter().map(|w| "─".repeat(w + 2)).collect();
        format!("{left}{}{right}\n", bars.join(middle))
    };
    let line = |cells: &[String]| {
        let padded: Vec<String> = cells
            .iter()
            .zip(&widths)
            .map(|(cell, w)| format!(" {cell}{} ", " ".repeat(w - width(cell))))
            .collect();
        format!("│{}│\n", padded.join("│"))
    };

    let mut out = rule("┌", "┬", "┐");
    out += &line(&header);
    out += &rule("├", "┼", "┤");
    for row in &rows {
        out += &line(row);
    }
    out + &rule("└", "┴", "┘")
}

/// Render records as RFC 4180 CSV with a header row. Nested values become
/// JSON text. `columns` sets the order; without it, all fields are included.
///
/// Lines end in LF rather than CRLF so POSIX text tools can read them.
pub fn csv(value: &Value, columns: Option<&[String]>) -> String {
    let records = match value {
        Value::Array(items) => items.as_slice(),
        other => std::slice::from_ref(other),
    };
    let columns = columns.map_or_else(|| all_keys(records), <[_]>::to_vec);

    let mut out = csv_line(columns.iter().map(|c| csv_cell(c)));
    for record in records {
        out += &csv_line(columns.iter().map(|c| match record.get(c) {
            None | Some(Value::Null) => String::new(),
            Some(Value::String(text)) => csv_cell(text),
            Some(other) => csv_cell(&other.to_string()),
        }));
    }
    out
}

/// Every key used by any record. Optional fields may be absent from some.
fn all_keys(records: &[Value]) -> Vec<String> {
    let mut keys = Vec::new();
    for key in records
        .iter()
        .filter_map(Value::as_object)
        .flat_map(Map::keys)
    {
        if !keys.contains(key) {
            keys.push(key.clone());
        }
    }
    keys
}

fn csv_line(cells: impl Iterator<Item = String>) -> String {
    cells.collect::<Vec<_>>().join(",") + "\n"
}

fn csv_cell(text: &str) -> String {
    if text.contains([',', '"', '\r', '\n']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn yaml_nests_and_quotes() {
        let value = json!({
            "data": [{ "id": 1, "name": "a: b" }, { "id": 2, "list": [1, 2] }],
            "empty": [],
            "off": { "0": "x\u{7f}\n" },
        });
        assert_eq!(
            yaml(&value),
            "data:\n  - id: 1\n    name: \"a: b\"\n  - id: 2\n    list:\n\
             \x20     - 1\n      - 2\nempty: []\n\"off\":\n  \
             \"0\": \"x\\u007f\\n\"\n"
        );
    }

    #[test]
    fn csv_quotes_and_fills_missing_fields() {
        let value = json!([
            { "id": 1, "name": "a,\"b\"" },
            { "id": 2, "volumes": [1, 2] },
        ]);
        assert_eq!(
            csv(&value, None),
            "id,name,volumes\n1,\"a,\"\"b\"\"\",\n2,,\"[1,2]\"\n"
        );
        let columns = [String::from("name"), String::from("id")];
        assert!(csv(&value, Some(&columns)).starts_with("name,id\n"));
    }

    #[test]
    fn blocks_separate_records_with_a_blank_line() {
        let rows = [json!({ "id": 1, "is_on": true }), json!({ "id": 2 })];
        assert_eq!(
            blocks(&rows, &["id", "is_on"]),
            "id: 1\nis on: yes\n\nid: 2\nis on: -\n"
        );
    }

    #[test]
    fn table_aligns_wide_characters() {
        let rows = [json!({ "id": 1, "name": "音" }), json!({ "id": 10 })];
        let text = table(&rows, &["id", "name"]);
        let widths: Vec<usize> =
            text.lines().map(|l| Line::raw(l).width()).collect();
        assert!(widths.windows(2).all(|w| w[0] == w[1]), "{text}");
    }

    #[test]
    fn human_output_cannot_emit_escape_sequences() {
        // Verifies: WMX-SRS-017
        let value = json!({ "name": "\u{1b}[31mred", "on": true });
        assert_eq!(fields(&value), "name: \\u{1b}[31mred\non: yes\n");
    }
}
