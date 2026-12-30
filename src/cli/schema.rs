// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! `wiremix schema` and `wiremix describe` introspection (CLI Standard §2
//! Rule 4, Agentic CLI §5). Both are generated from one command table so they
//! never drift apart.

use serde_json::{json, Map, Value};

use crate::cli::error::AppError;
use crate::cli::output::Format;
use crate::cli::{DOCS_URL, MAINTAINER, TOOL, VERSION, WEBSITE};
use crate::config::palette;
use crate::terminal::ENV_VAR;

#[derive(Clone, Copy)]
struct Param {
    name: &'static str,
    /// JSON Schema primitive type.
    ty: &'static str,
    required: bool,
    description: &'static str,
}

struct Spec {
    name: &'static str,
    summary: &'static str,
    /// `read` | `write` | `meta`.
    kind: &'static str,
    params: &'static [Param],
    /// A complete, runnable invocation (Agentic CLI §5: examples must be
    /// accurate, not illustrative).
    example: &'static str,
}

const ID_PARAM: Param = Param {
    name: "id",
    ty: "integer",
    required: false,
    description: "PipeWire object id (provide id or --name).",
};
const NAME_PARAM: Param = Param {
    name: "name",
    ty: "string",
    required: false,
    description: "Name substring, or @DEFAULT_SINK@ / @DEFAULT_SOURCE@ \
                  (provide id or --name).",
};
const TARGET_PARAMS: &[Param] = &[ID_PARAM, NAME_PARAM];

const DEVICE_NAME_PARAM: Param = Param {
    name: "name",
    ty: "string",
    required: false,
    description: "Device title substring (provide id or --name).",
};
const DEVICE_TARGET_PARAMS: &[Param] = &[ID_PARAM, DEVICE_NAME_PARAM];

const DURATION_PARAM: Param = Param {
    name: "duration",
    ty: "number",
    required: false,
    description: "Seconds until it stops. Required unless the format is \
                  jsonl.",
};
const NODE_FILTER_PARAMS: [Param; 2] = [
    Param {
        name: "kind",
        ty: "string",
        required: false,
        description: "Only playback, recording, output or input nodes.",
    },
    Param {
        name: "name",
        ty: "string",
        required: false,
        description: "Only nodes with this text in their name or title.",
    },
];
const DEVICE_FILTER_PARAM: Param = Param {
    name: "name",
    ty: "string",
    required: false,
    description: "Only devices with this text in their title.",
};

const COMMANDS: &[Spec] = &[
    Spec {
        name: "node list",
        summary: "List controllable nodes (streams and device endpoints).",
        kind: "read",
        params: &NODE_FILTER_PARAMS,
        example: "wiremix node list --json",
    },
    Spec {
        name: "node watch",
        summary: "List nodes, then report every change as it happens.",
        kind: "read",
        params: &[NODE_FILTER_PARAMS[0], NODE_FILTER_PARAMS[1], DURATION_PARAM],
        example: "wiremix node watch --duration 5 --json",
    },
    Spec {
        name: "node meter",
        summary: "Report a node's peak level at regular intervals.",
        kind: "read",
        params: &[
            ID_PARAM,
            NAME_PARAM,
            DURATION_PARAM,
            Param {
                name: "interval",
                ty: "number",
                required: false,
                description: "Seconds between readings (default 0.1).",
            },
        ],
        example: "wiremix node meter 42 --duration 2 --json",
    },
    Spec {
        name: "node get",
        summary: "Show one node: volumes, mute, default flags, target.",
        kind: "read",
        params: TARGET_PARAMS,
        example: "wiremix node get 42 --json",
    },
    Spec {
        name: "node set-volume",
        summary: "Set a node's volume; one percentage (all channels) or one \
                  per channel.",
        kind: "write",
        params: &[
            ID_PARAM,
            NAME_PARAM,
            Param {
                name: "relative",
                ty: "boolean",
                required: false,
                description:
                    "Change the volume by this many percent, which may be \
                              negative, instead of setting it.",
            },
            Param {
                name: "percent",
                ty: "number",
                required: true,
                description:
                    "One percentage (100 = unity), or one per channel.",
            },
        ],
        example: "wiremix node set-volume 42 50",
    },
    Spec {
        name: "node balance",
        summary: "Set a stereo node's left/right balance.",
        kind: "write",
        params: &[
            ID_PARAM,
            NAME_PARAM,
            Param {
                name: "relative",
                ty: "boolean",
                required: false,
                description:
                    "Shift the balance by this much instead of setting it.",
            },
            Param {
                name: "balance",
                ty: "number",
                required: true,
                description: "-1.0 (left) .. 0 (center) .. 1.0 (right).",
            },
        ],
        example: "wiremix node balance 42 -0.3",
    },
    Spec {
        name: "node mute",
        summary: "Mute, unmute, or toggle a node (default: toggle).",
        kind: "write",
        params: &[
            ID_PARAM,
            NAME_PARAM,
            Param {
                name: "on",
                ty: "boolean",
                required: false,
                description: "Mute the node.",
            },
            Param {
                name: "off",
                ty: "boolean",
                required: false,
                description: "Unmute the node.",
            },
            Param {
                name: "toggle",
                ty: "boolean",
                required: false,
                description: "Toggle mute (the default if none given).",
            },
        ],
        example: "wiremix node mute 42 --toggle",
    },
    Spec {
        name: "node set-default",
        summary: "Set a sink/source node as the default.",
        kind: "write",
        params: TARGET_PARAMS,
        example: "wiremix node set-default 42",
    },
    Spec {
        name: "node set-target",
        summary: "Route a stream to a node, or switch a device node's port.",
        kind: "write",
        params: &[
            ID_PARAM,
            NAME_PARAM,
            Param {
                name: "target",
                ty: "string",
                required: true,
                description: "One of `targets` from `node get`: a node id or \
                              `default` for a stream, or a port index.",
            },
        ],
        example: "wiremix node set-target 42 default",
    },
    Spec {
        name: "device list",
        summary: "List devices with their profiles.",
        kind: "read",
        params: &[DEVICE_FILTER_PARAM],
        example: "wiremix device list --json",
    },
    Spec {
        name: "device watch",
        summary: "List devices, then report every change as it happens.",
        kind: "read",
        params: &[DEVICE_FILTER_PARAM, DURATION_PARAM],
        example: "wiremix device watch --duration 5 --json",
    },
    Spec {
        name: "device get",
        summary: "Show one device: active profile and available profiles.",
        kind: "read",
        params: DEVICE_TARGET_PARAMS,
        example: "wiremix device get 50 --json",
    },
    Spec {
        name: "device set-profile",
        summary: "Switch a device to a profile by index.",
        kind: "write",
        params: &[
            ID_PARAM,
            DEVICE_NAME_PARAM,
            Param {
                name: "profile",
                ty: "integer",
                required: true,
                description: "Profile index (see `device get`).",
            },
        ],
        example: "wiremix device set-profile 50 1",
    },
    Spec {
        name: "link list",
        summary: "List links (connections) between nodes.",
        kind: "read",
        params: &[],
        example: "wiremix link list --json",
    },
    Spec {
        name: "metadata list",
        summary: "List metadata objects and their properties.",
        kind: "read",
        params: &[],
        example: "wiremix metadata list --json",
    },
    Spec {
        name: "metadata get",
        summary: "Show one metadata object by name (e.g. \"default\").",
        kind: "read",
        params: &[Param {
            name: "name",
            ty: "string",
            required: false,
            description: "Metadata name; defaults to \"default\".",
        }],
        example: "wiremix metadata get --name default --json",
    },
    Spec {
        name: "server info",
        summary: "Default sink/source, object counts, and remote.",
        kind: "read",
        params: &[],
        example: "wiremix server info --json",
    },
    Spec {
        name: "schema",
        summary: "Print this JSON Schema of the CLI, or of one command.",
        kind: "meta",
        params: &[Param {
            name: "command",
            ty: "string",
            required: false,
            description: "Limit to one command, such as \"node list\".",
        }],
        example: "wiremix schema node list --json",
    },
    Spec {
        name: "describe",
        summary: "Print a capability manifest of the CLI.",
        kind: "meta",
        params: &[],
        example: "wiremix describe --json",
    },
];

const GLOBAL_FLAGS: &[(&str, &str)] = &[
    ("--json", "Alias for --format json."),
    (
        "--format <json|jsonl|yaml|csv|explore>",
        "Output format (explore = TUI). `schema` also accepts anthropic, \
         openai, gemini and mcp.",
    ),
    (
        "--fields <a,b,...>",
        "Restrict output records to these fields.",
    ),
    (
        "--dry-run",
        "Emit the action plan as JSON; make no changes.",
    ),
    ("--verbose / -v", "Diagnostic output to stderr."),
    ("--quiet / -q", "Suppress non-error stderr."),
    (
        "--color <never|always|auto>",
        "Color control (output is plain text).",
    ),
    ("--no-color", "Disable color."),
    (
        "--absolute-time",
        "Render absolute time (output is always UTC).",
    ),
    ("--print0 / -0", "NUL-terminate output for safe piping."),
    (
        "--interactive / -i",
        "Open a command prompt, or ask for whatever the command needs. Only \
         in a terminal, never for agents.",
    ),
    (
        "--no-interactive",
        "Never ask for anything, and list the nodes instead of starting the \
         TUI.",
    ),
    ("--yes / --force", "Skip confirmation in non-TTY mode."),
    (
        "--accessible / --no-accessible",
        "Accessible mode: line-by-line TUI, lists instead of tables, high \
         contrast. Does not change machine-readable output.",
    ),
];

fn exit_codes() -> Value {
    json!({
        "0": "success",
        "1": "general failure",
        "2": "usage error",
        "3": "not found",
        "4": "permission denied",
        "5": "conflict",
    })
}

fn params_schema(params: &[Param]) -> (Map<String, Value>, Vec<&'static str>) {
    let mut properties = Map::new();
    let mut required = Vec::new();
    for param in params {
        properties.insert(
            param.name.to_string(),
            json!({ "type": param.ty, "description": param.description }),
        );
        if param.required {
            required.push(param.name);
        }
    }
    (properties, required)
}

/// The `wiremix schema` document: a JSON Schema (Draft 2020-12) whose `oneOf`
/// branches describe each command's parameters, keyed by a `command` const.
pub fn schema() -> Value {
    let names: Vec<&str> = COMMANDS.iter().map(|c| c.name).collect();

    let branches: Vec<Value> = COMMANDS
        .iter()
        .map(|spec| {
            let (mut properties, mut required) = params_schema(spec.params);
            // `schema` has a parameter of its own called `command`.
            if spec.name == "schema" {
                if let Some(param) = properties.remove("command") {
                    properties.insert("target_command".to_string(), param);
                }
            }
            properties
                .insert("command".to_string(), json!({ "const": spec.name }));
            required.insert(0, "command");
            json!({
                "title": spec.name,
                "description": spec.summary,
                "type": "object",
                "properties": properties,
                "required": required,
                "additionalProperties": false,
            })
        })
        .collect();

    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "$id": "https://Wiremix.SpacecraftSoftware.org/schema/cli.json",
        "title": "wiremix CLI",
        "description": "Command surface of the wiremix dual-mode PipeWire mixer.",
        "type": "object",
        "required": ["command"],
        "properties": { "command": { "enum": names } },
        "oneOf": branches,
        "x-exit-codes": exit_codes(),
        "x-diagnostic-codes": diagnostic_codes(),
    })
}

/// Codes used in `diagnostic.code` on stderr.
fn diagnostic_codes() -> Value {
    json!({
        "TUI_FALLBACK": "the TUI cannot run here; JSON was printed instead",
        "THEME_IGNORED": "a theme declaration could not be used",
        "THEME": "the theme in use (--verbose)",
        "ACCESSIBILITY_IGNORED": "SPACECRAFT_A11Y has an unusable value",
        "ACCESSIBILITY": "whether accessible mode is on (--verbose)",
        "TERM_PROTOCOLS_IGNORED":
            "SPACECRAFT_TERM_PROTOCOLS has an unusable value",
        "TERM_PROTOCOLS":
            "the terminal protocols that the TUI uses (--verbose)",
        "UNKNOWN_FIELD": "a --fields name matches no record",
        "OUTPUT_MODE": "the output mode in use (--verbose)",
    })
}

/// The output of `wiremix schema`, limited to `command` unless it is empty.
///
/// # Errors
///
/// Returns a not-found error if `command` does not name a command.
pub fn render(
    command: &str,
    format: Option<Format>,
) -> Result<Value, AppError> {
    let specs: Vec<&Spec> = COMMANDS
        .iter()
        .filter(|spec| command.is_empty() || spec.name == command)
        .collect();
    if specs.is_empty() {
        return Err(AppError::not_found(format!(
            "no command named {command:?}"
        ))
        .with_hint("wiremix describe"));
    }
    let tools = |tool: fn(&Spec) -> Value| -> Vec<Value> {
        specs.iter().map(|spec| tool(spec)).collect()
    };
    Ok(match format {
        Some(Format::Anthropic) => json!(tools(|spec| json!({
            "name": tool_name(spec),
            "description": spec.summary,
            "input_schema": input_schema(spec),
        }))),
        Some(Format::Mcp) => json!({ "tools": tools(|spec| json!({
            "name": tool_name(spec),
            "description": spec.summary,
            "inputSchema": input_schema(spec),
        })) }),
        Some(Format::Openai) => json!(tools(openai_tool)),
        Some(Format::Gemini) => json!({
            "function_declarations": tools(gemini_tool),
        }),
        _ if command.is_empty() => schema(),
        _ => {
            let mut one = input_schema(specs[0]);
            one["$schema"] =
                json!("https://json-schema.org/draft/2020-12/schema");
            one["title"] = json!(specs[0].name);
            one["description"] = json!(specs[0].summary);
            one
        }
    })
}

/// The name and summary of every command.
pub fn summaries() -> impl Iterator<Item = (&'static str, &'static str)> {
    COMMANDS.iter().map(|spec| (spec.name, spec.summary))
}

/// `node list` as a tool name: `wiremix_node_list`.
fn tool_name(spec: &Spec) -> String {
    format!("{TOOL}_{}", spec.name.replace([' ', '-'], "_"))
}

fn input_schema(spec: &Spec) -> Value {
    let (properties, required) = params_schema(spec.params);
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": false,
    })
}

/// OpenAI strict mode has no optional parameters: every one is required, and
/// those that may be left out accept null.
fn openai_tool(spec: &Spec) -> Value {
    let mut parameters = input_schema(spec);
    for param in spec.params.iter().filter(|param| !param.required) {
        parameters["properties"][param.name]["type"] =
            json!([param.ty, "null"]);
    }
    let names: Vec<&str> = spec.params.iter().map(|p| p.name).collect();
    parameters["required"] = json!(names);
    json!({
        "type": "function",
        "function": {
            "name": tool_name(spec),
            "description": spec.summary,
            "parameters": parameters,
            "strict": true,
        }
    })
}

/// Gemini wants uppercase type names and has no `additionalProperties`.
fn gemini_tool(spec: &Spec) -> Value {
    let (mut properties, required) = params_schema(spec.params);
    for param in spec.params {
        properties[param.name]["type"] = json!(param.ty.to_uppercase());
    }
    json!({
        "name": tool_name(spec),
        "description": spec.summary,
        "parameters": {
            "type": "OBJECT",
            "properties": properties,
            "required": required,
        }
    })
}

/// Two runnable invocations of a command, at least one in a machine format.
fn examples(spec: &Spec) -> [String; 2] {
    let second = if spec.name == "schema" {
        String::from("wiremix schema --format openai")
    } else if spec.kind == "write" {
        format!("{} --dry-run --json", spec.example)
    } else {
        spec.example.replace("--json", "--format yaml")
    };
    [spec.example.to_string(), second]
}

/// Add examples and the attribution footer to the help of every subcommand.
pub fn with_examples(command: clap::Command) -> clap::Command {
    COMMANDS.iter().fold(command, |command, spec| {
        let [first, second] = examples(spec);
        let help = format!(
            "Examples:\n  {first}\n  {second}\n\nMaintained by \
             {MAINTAINER}\n{WEBSITE}"
        );
        match spec.name.split_once(' ') {
            Some((noun, verb)) => command.mut_subcommand(noun, |noun| {
                noun.mut_subcommand(verb, |verb| verb.after_help(help))
            }),
            None => command.mut_subcommand(spec.name, |c| c.after_help(help)),
        }
    })
}

/// The `wiremix describe` manifest: a human/agent-readable capability surface.
pub fn describe() -> Value {
    let commands: Vec<Value> = COMMANDS
        .iter()
        .map(|spec| {
            let params: Vec<Value> = spec
                .params
                .iter()
                .map(|param| {
                    json!({
                        "name": param.name,
                        "type": param.ty,
                        "required": param.required,
                        "description": param.description,
                    })
                })
                .collect();
            json!({
                "name": spec.name,
                "summary": spec.summary,
                "kind": spec.kind,
                "params": params,
                "example": spec.example,
            })
        })
        .collect();

    let global_flags: Vec<Value> = GLOBAL_FLAGS
        .iter()
        .map(|(flag, description)| json!({ "flag": flag, "description": description }))
        .collect();

    let themes: Vec<&str> = ["default", "nocolor", "plain"]
        .into_iter()
        .chain(palette::slugs())
        .collect();

    json!({
        "tool": TOOL,
        "version": VERSION,
        "maintainer": MAINTAINER,
        "website": WEBSITE,
        "docs_url": DOCS_URL,
        "summary": "Dual-mode (TUI + agent-native CLI) mixer for PipeWire.",
        "global_flags": global_flags,
        "exit_codes": exit_codes(),
        "diagnostic_codes": diagnostic_codes(),
        "themes": themes,
        "terminal_protocols": {
            "used_by": "the TUI, if the terminal supports them",
            "names": ["keyboard", "pointer"],
            "flag": "--term-protocols",
            "variable": ENV_VAR,
            "example": "wiremix --term-protocols=-all,+keyboard",
        },
        "commands": commands,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::usage;

    #[test]
    fn every_example_parses() {
        for example in COMMANDS.iter().flat_map(examples) {
            let args = example.split_whitespace();
            let result = usage::command().try_get_matches_from(args);
            assert!(result.is_ok(), "{example}: {result:?}");
        }
    }

    #[test]
    fn openai_tools_are_strict() {
        let tools = render("", Some(Format::Openai)).unwrap();
        for tool in tools.as_array().unwrap() {
            let parameters = &tool["function"]["parameters"];
            assert_eq!(
                parameters["required"].as_array().unwrap().len(),
                parameters["properties"].as_object().unwrap().len()
            );
            assert_eq!(parameters["additionalProperties"], json!(false));
        }
        let tool = render("node get", Some(Format::Openai)).unwrap();
        let id = &tool[0]["function"]["parameters"]["properties"]["id"];
        assert_eq!(id["type"], json!(["integer", "null"]));
    }

    #[test]
    fn gemini_types_are_uppercase() {
        let value = render("node get", Some(Format::Gemini)).unwrap();
        let tool = &value["function_declarations"][0];
        assert_eq!(tool["name"], "wiremix_node_get");
        assert_eq!(tool["parameters"]["properties"]["id"]["type"], "INTEGER");
    }

    #[test]
    fn unknown_command_is_not_found() {
        assert!(render("node bogus", None).is_err());
    }
}
