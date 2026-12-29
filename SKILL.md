---
name: wiremix
description: >-
  Adjust PipeWire audio from the command line or scripts: list and inspect
  nodes/devices/links, set volumes, mute/unmute, set default sink/source, and
  switch device profiles. Dual-mode — interactive TUI for humans, JSON
  noun-verb CLI for agents. Use when a task involves changing or querying
  PipeWire audio state (volume, routing, mute, default device, profile).
license: GPL-3.0-or-later
---

# wiremix

A dual-mode mixer for PipeWire. Humans get an interactive TUI; agents and
scripts get a self-documenting noun-verb CLI with stable JSON output.

## Invocation & modes

- `wiremix` (TTY) → interactive TUI. `wiremix --format explore` forces it.
- `wiremix <noun> <verb> [--json]` → one-shot machine command. Never prompts.
- `wiremix -i` → prompt for humans. Exits with 2 under an agent; do not use it.
- Output auto-detects: piped / `--json` / `AI_AGENT|AGENT|CI` set → JSON;
  TTY → tables. `--format` also takes `yaml`, `csv` and `jsonl`. stdout = data
  only; errors are structured JSON on stderr with a
  runnable `hint`. Exit codes: 0 ok, 1 general, 2 usage, 3 not-found,
  4 permission, 5 conflict.

## Capability surface

| Command | Kind | Effect |
|---------|------|--------|
| `node list [--kind K] [--name T]` | read | List nodes; `K` is playback, recording, output or input |
| `node watch [--kind K] [--name T] --duration S` | read | Nodes, then every change during `S` seconds |
| `node meter <id> --duration S` | read | Peak levels, as amplitude and dB |
| `node get <id>` | read | One node: name, volumes, mute, media class |
| `node set-volume <id> <pct...>` | write | Set volume: one percent for all channels, or one per channel; `--relative` changes it by `pct` |
| `node balance <id> <balance>` | write | Set stereo balance (-1.0 left .. 1.0 right); `--relative` shifts it |
| `node mute <id> [--on\|--off\|--toggle]` | write | Mute/unmute a node |
| `node set-default <id>` | write | Set default sink/source |
| `node set-target <id> <target>` | write | Route a stream to a node id or `default`, or pick a device port; `node get` lists `targets` |
| `device list` / `device get <id>` | read | Devices and their profiles |
| `device watch [--name T] --duration S` | read | Devices, then every change |
| `device set-profile <id> <index>` | write | Switch device profile |
| `link list` | read | PipeWire links (connections) |
| `metadata list` / `metadata get [--name default]` | read | Metadata (e.g. defaults) |
| `server info` | read | Default sink/source, object counts, remote |
| `schema [command]` / `describe` | meta | JSON Schema (Draft 2020-12) / capability manifest |

Wherever a command takes `<id>`, `--name <name>` works instead: a
case-insensitive part of the name, or `@DEFAULT_SINK@` / `@DEFAULT_SOURCE@` for
nodes. Example: `wiremix node set-volume --name @DEFAULT_SINK@ 50`.

Every write supports `--dry-run` (emits the action plan as JSON, no side
effects). Global flags: `--json`, `--format`, `--fields`, `--color`,
`--no-color`, `--quiet`, `--verbose`, `--absolute-time`, `--print0`,
`--yes/--force`, `--accessible/--no-accessible` (no effect on JSON). Get the authoritative, machine-readable contract from
`wiremix schema`; `--format anthropic|openai|gemini|mcp` turns it into tool
definitions.

## Notes for agents

- `watch` and `meter` need `--duration`, except with `--format jsonl`, which runs
  until it is stopped.
- `--relative` is not idempotent: do not retry it blindly.
- Object IDs are PipeWire IDs and are **not stable across restarts**; `list`/
  `get` also surface `serial` and names — re-resolve targets by name when
  an ID misses (exit 3).
- Volumes are percent (`100` = unity gain); the CLI uses the same volume mapping
  as the TUI.
- Requires a running PipeWire session.

---

Maintained by Mohamed Hammad &lt;Mohamed.Hammad@SpacecraftSoftware.org&gt; ·
<https://Wiremix.SpacecraftSoftware.org/>
