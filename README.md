# wiremix

wiremix is a simple audio mixer for PipeWire. You can use it to adjust
volumes, route audio between devices and applications, and configure audio
device settings like input/output ports and profiles.

It is **dual-mode**: an interactive TUI for humans and a machine-readable,
agent-native CLI (`--json`, noun-verb subcommands, `schema`/`describe`) for
automation and AI agents. Run `wiremix` for the TUI; run e.g.
`wiremix node list --json` for structured output. An **optional desktop GUI**
(`wiremix-gui`, built with the `gui` feature) is available as a third frontend
— see [Desktop GUI](#desktop-gui).

wiremix's interface is more or less a clone of the wonderful
[ncpamixer](https://github.com/fulhax/ncpamixer) which was itself inspired by
pavucontrol, so users of either should find it familiar.

> **Spacecraft Software fork.** This is a fork of the upstream
> [wiremix](https://github.com/tsowell/wiremix) by Thomas Sowell (dual
> `MIT OR Apache-2.0`), maintained under the Spacecraft Software umbrella and
> relicensed `GPL-3.0-or-later`. The combined work conforms to The Steelbore
> Standard and the Spacecraft Software CLI Standard. See
> [`CREDITS.md`](./CREDITS.md) for upstream attribution and
> [`NOTICE.md`](./NOTICE.md) for posture.

Issues and pull requests are welcome!

<img src="https://github.com/user-attachments/assets/26823e34-3a6f-4a3a-bdb2-cde7f3d4cbe5" width="612">

## Installation

### Package Managers

[![Packaging status](https://repology.org/badge/vertical-allrepos/wiremix.svg?columns=2)](https://repology.org/project/wiremix/versions)

### Manual Installation

wiremix depends on Rust and the PipeWire libraries. To install all
dependencies:

* Ubuntu: `sudo apt install cargo libpipewire-0.3-dev pkg-config clang`
* Debian: `sudo apt install libpipewire-0.3-dev pkg-config clang` (you will
  also need to install a somewhat recent Rust toolchain - rustup is one way)

Then build this fork from a copy of the repository:

```sh
cargo build --release
install -Dm755 target/release/wiremix ~/.local/bin/wiremix
ln -s wiremix ~/.local/bin/audio-mixer  # optional second name
```

The packages above and `cargo install wiremix` give you the upstream version,
without the changes in this fork.

### Packages of this fork

With Nix, run it from a copy of the repository:

```sh
nix run .                               # TUI and commands
nix shell .#wiremix-gui -c wiremix-gui  # with the desktop app
```

`packaging/` has package definitions for Nix, GNU Guix and Arch Linux. They
download the release archive of this fork from GitHub, and do not include the
desktop app. All of them also install the command as `audio-mixer`.

## Quick Start

1. Run `wiremix` to launch with default settings
2. Use mouse and keyboard bindings to operate the mixer
   - ? to display keyboard bindings
   - Arrow keys or hjkl to navigate and adjust volume
   - Tab or HL to change tabs
   - c to open a dropdown to route audio to a different destination
   - m to mute/unmute
   - d set an input or output device as the default source/sink

## Command-line Options

```
Dual-mode (TUI + agent-native CLI) mixer for PipeWire

Usage: wiremix [OPTIONS] [COMMAND]

Options:
  -c, --config <FILE>
          Override default config file path
  -r, --remote <NAME>
          The name of the remote to connect to
  -f, --fps <FPS>
          Target frames per second (or 0 for unlimited)
  -s, --char-set <NAME>
          Character set to use [built-in sets: default, compat, extracompat]
  -t, --theme <NAME>
          Theme to use, such as steelbore, default, nocolor or plain. `wiremix describe` lists them all. Without it, the system theme is used
  -p, --peaks <PEAKS>
          Audio peak meters [possible values: off, mono, auto]
      --no-mouse
          Disable mouse support
      --mouse
          Enable mouse support
      --term-protocols <LIST>
          Terminal features to turn on or off, whatever the terminal says it
          supports, such as -pointer or -all,+keyboard
      --tab <TAB>
          Initial tab view [possible values: playback, recording, output, input,
          configuration]
  -T, --tabs <TABS>...
          Which tabs are present and their order [possible values: playback,
          recording, output, input, configuration]
  -m, --max-volume-percent <PERCENT>
          Maximum volume for volume sliders
      --no-enforce-max-volume
          Allow increasing volume past max-volume-percent
      --enforce-max-volume
          Prevent increasing volume past max-volume-percent
      --no-lazy-capture
          Monitor peak levels of all nodes
      --lazy-capture
          Only monitor peak levels of on-screen nodes (reduces CPU usage, but
          peaks appear with a slight delay)
  -i, --interactive
          Open a command prompt, or ask for whatever the given command needs
      --no-interactive
          Never ask for anything, and list the nodes instead of starting the TUI
      --accessible
          Turn on accessible mode: a line-by-line TUI for screen readers, lists
          instead of tables, and high contrast
      --no-accessible
          Turn off accessible mode, whatever the environment or configuration
          says
  -h, --help
          Print help
  -V, --version
          Print version
```

Command-line options override corresponding settings in the configuration file.
These are the TUI options; see [Machine-readable CLI](#machine-readable-cli) for
the subcommands and their flags.

## Input Bindings

Everything except quitting can also be done with the mouse. Some of the
less-intuitive mouse controls are:

* Click the numeric volume percentage to toggle muting.
* Scroll through lists and dropdowns with the mouse wheel or click on scroll
  buttons (default appearance: `•••`)
* Right-click to set as the default source/sink

### Default Keyboard Bindings

| Input         | Action                  |
| ------------- | ----------------------- |
| q             | Quit                    |
| m             | Toggle mute             |
| d             | Set default source/sink |
| l/Right arrow | Increment volume        |
| h/Left arrow  | Decrement volume        |
| Enter/c       | Open dropdown or choose |
| Esc           | Cancel dropdown         |
| j/Down arrow  | Move down               |
| k/Up arrow    | Move up                 |
| H/Shift+Tab   | Select previous tab     |
| L/Tab         | Select next tab         |
| ` (Backtick)  | Set volume 0%           |
| 1             | Set volume 10%          |
| 2             | Set volume 20%          |
| 3             | Set volume 30%          |
| 4             | Set volume 40%          |
| 5             | Set volume 50%          |
| 6             | Set volume 60%          |
| 7             | Set volume 70%          |
| 8             | Set volume 80%          |
| 9             | Set volume 90%          |
| 0             | Set volume 100%         |
| ?             | Toggle help screen      |
| /             | Search/filter the list  |
| , / .         | Shift balance left/right|

## Configuration

wiremix can be configured through a TOML configuration file.

It searches for the configuration file in these locations (in order of
precedence):

1. Path specified on the command-line via `-c`/`--config`
2. `$XDG_CONFIG_HOME/wiremix/wiremix.toml`
3. `~/.config/wiremix/wiremix.toml`

This README only describes basic capabilities. Please see
[wiremix.toml](./wiremix.toml) in this repository for detailed documentation on
configuring wiremix. It also provides a reference for all of wiremix's
defaults.

The configuration specified in the file is merged with wiremix's defaults, so
it only needs to specify the options that need to be changed. It is recommended
to start with an empty configuration file and use this repository's
[wiremix.toml](./wiremix.toml) as a reference.

### Basic Configuration

Everything that can specified on the command-line has a corresponding option in
the configuration file.

```toml
#remote = "pipewire-0"
#fps = 60.0
mouse = true
peaks = "auto"
char_set = "default"
theme = "steelbore"
tab = "playback"
tabs = [ "playback", "recording", "output", "input", "configuration" ]
max_volume_percent = 150.0
enforce_max_volume = false
lazy_capture = false
```

### Keybindings

The configuration file can customize keyboard controls for all wiremix actions.
See [wiremix.toml](./wiremix.toml) for more details.

#### Examples

```toml
keybindings = [
 # Use ncpamixer-style absolute volume bindings
 { key = { Char = "`" }, action = "Nothing" },
 { key = { Char = "0" }, action = { SetAbsoluteVolume = 0.0 } },
 # Chars 1-9 already work like ncpamixer
]
```

```toml
keybindings = [
 # Use F-keys to select tabs
 { key = { F = 1 }, action = { SelectTab = 0 } },
 { key = { F = 2 }, action = { SelectTab = 1 } },
 { key = { F = 3 }, action = { SelectTab = 2 } },
 { key = { F = 4 }, action = { SelectTab = 3 } },
 { key = { F = 5 }, action = { SelectTab = 4 } },
]
```

### Character Sets

Character sets define the symbols used in the user interface. You can define
multiple character sets and switch between them using the `char_set`
configuration option or the `-s`/`--char-set` command-line argument.

There are three built-in character sets.

1. `default` is the default set. It may contain symbols that can't be rendered
   with your terminal or console.
2. `compat` uses only symbols from
   [cross-platform-terminal-characters](https://github.com/ehmicky/cross-platform-terminal-characters).
3. `extracompat` uses only ASCII symbols.

The configuration file allows for both modifying built-in character sets and
creating custom ones.

See [wiremix.toml](./wiremix.toml) for more details.

### Themes

Themes define colors and other text attributes for UI elements. They are
similar to character sets in that you can define your own themes and switch
between them with the `theme` configuration option or the `-t`/`--theme`
command-line arguments.

The built-in themes are:

1. `steelbore`, the default: light gray text with orange and violet on dark
   blue (Steelbore Standard §11).
2. The rest of the Steelbore palette family, such as `steelbore-blue`,
   `steelbore-green`, `tokyonight` and the light `steelbore-dawn`, with
   high-contrast versions and versions for color-vision deficiency.
   `wiremix describe` lists them all.
3. `steelbore-classic`, the amber and blue look of earlier versions.
4. `default` is the upstream theme, using your terminal's default colors. Select
   it with `theme = "default"` or `-t default`.
5. `nocolor` uses no color, only attributes.
6. `plain` uses only the default style - no colors or attributes.

If you do not choose a theme, wiremix follows the system theme: the shared
declaration in `~/.config/steelbore/theme.toml`, then the `SPACECRAFT_THEME`
variable, then `/etc/steelbore/theme.toml`. `NO_COLOR` turns color off. Run
`wiremix server info --verbose` in a terminal to see which theme is in use and
why.

The configuration file allows for both modifying built-in themes and creating
custom ones.

See [wiremix.toml](./wiremix.toml) for more details.

### Filters

You can filter objects to exclude them from object lists based on their
PipeWire properties.

See [wiremix.toml](./wiremix.toml) for more details.

#### Examples

```toml
[[filters]]
# Hide virtual endpoints
matches = [ { "node.virtual" = "true", "media.class" = "Audio/Sink" } ]
```

### Names

You can customize how streams, endpoints, and devices are displayed in the user
interface using a template system to generate names from PipeWire properties.

It's likely that any particular naming scheme won't work well with 100% of your
software and devices, so you can also specify alternate name templates to use
for PipeWire nodes matching configurable criteria.

See [wiremix.toml](./wiremix.toml) for more details.

#### Examples

The default naming scheme is:

```toml
[names]
stream = [ "{node:node.name}: {node:media.name}" ]
endpoint = [ "{device:device.nick}", "{node:node.description}" ]
device = [ "{device:device.nick}", "{device:device.description}" ]
```

Not all nodes and devices have the same properties present, so if multiple
naming templates are specified, wiremix will try to resolve them in order and
use the first one that works.

For ncpamixer-style names you can use:

```toml
[names]
stream = [ "{node:node.name}: {node:media.name}" ]
endpoint = [ "{node:node.description}" ]
device = [ "{device:device.description}" ]
```

I use these overrides with the default names:

```toml
# This device's device.name is truncated to "USB-C to 3.5mm Headphone Jack
# A". This override makes wiremix use device.description instead, which for
# this device is "USB-C to 3.5mm Headphone Jack Adapter".
[[names.overrides]]
types = [ "endpoint", "device" ]
matches = [ { "device:device.name" = "alsa_card.usb-Apple__Inc._USB-C_to_3.5mm_Headphone_Jack_Adapter_DWH841302FEJKLTA3-00" } ]
templates = [ "{device:device.description}" ]

# The Spotify client's node.name is "spotify", and it also uses "Spotify" for
# media.name. This override makes wiremix use just the node.name, so it shows
# as "spotify" instead of "spotify: Spotify".
[[names.overrides]]
types = [ "stream" ]
matches = [ { "node.name" = "spotify" } ]
templates = [ "{node:node.name}" ]

# mpv is also a bit redundant with the default naming scheme - it suffixes
# media.name with "- mpv". This override makes it show as "foo - mpv" instead
# of "mpv: foo - mpv".
[[names.overrides]]
types = [ "stream" ]
matches = [ { "node.name" = "mpv" } ]
templates = [ "{node:media.name}" ]
```

## Accessibility

`wiremix --accessible` replaces the full-screen TUI with one that works line by
line, for screen readers. It has the same tabs, actions and keybindings, and
prints only what changed. Commands print lists instead of tables, and
high-contrast colors are used. You can also turn it on with `SPACECRAFT_A11Y=1`
or in the configuration file:

```toml
[accessibility]
enabled = true
```

It is off by default. The desktop app works with a screen reader and the
keyboard, and follows the desktop's high-contrast and reduced-motion settings.
The Accessibility chapter of the manual (`doc/wiremix.texi`) has the details.

## Command line

Everything the TUI does can also be done with commands, in two ways:

- **Interactive:** `wiremix -i` opens a prompt with Tab completion. Leave
  something out, and it asks: `node set-volume` lets you pick a node from a list
  and then type the volume. `wiremix -i node set-volume` does that for one
  command.
- **Non-interactive:** `wiremix node set-volume 42 50` runs and exits, and never
  asks. `--no-interactive` also keeps the TUI from starting when there is no
  command.

## Machine-readable CLI

In addition to the TUI, wiremix exposes a noun-verb CLI for scripts and AI
agents. Output mode is auto-detected (TTY → tables; piped, `--json`, or
`AI_AGENT`/`AGENT`/`CI` set → JSON), or forced with `--format
json|jsonl|yaml|csv|explore` (`explore` is the TUI). stdout carries data only;
diagnostics and structured errors go to stderr; timestamps are ISO 8601 UTC.

```sh
wiremix node list --json            # all playback/recording/device nodes
wiremix node get <id> --json        # one node, with volumes and mute
wiremix node list --kind playback --name firefox   # one tab, filtered
wiremix node set-volume <id> 50     # set volume to 50%
wiremix node set-volume <id> --relative -5   # 5% quieter
wiremix node set-volume --name @DEFAULT_SINK@ 50   # target by name
wiremix node balance <id> -0.3      # shift balance to the left
wiremix node mute <id> --toggle
wiremix node set-target <id> default   # route a stream; `node get` lists targets
wiremix node watch --format jsonl   # one line per change, until Ctrl+C
wiremix node meter <id> --duration 2 --json   # peak levels
wiremix device list --json
wiremix server info --json          # default sink/source, counts, remote
wiremix node list --format csv      # also: yaml, jsonl
wiremix schema                      # JSON Schema of the whole CLI
wiremix schema --format openai      # tool definitions: anthropic, openai, gemini, mcp
wiremix describe                    # capability manifest
```

Every write command accepts `--dry-run`; every command accepts the standard
global flags (`--fields`, `--color`, `--quiet`, `--yes`, …). See the manual
(`doc/wiremix.texi`) and `wiremix schema` for the full contract.

## Desktop GUI

`wiremix-gui` is an optional desktop frontend built on
[Slint](https://slint.dev) (software renderer + winit backend, no GPU
required). It drives the same `wirehose`/`View` core as the TUI and CLI, so it
is a true third frontend rather than a separate program: a tabbed mixer
(Playback / Recording / Output / Input / Configuration) with per-node volume
sliders, mute, default-device selection, routing/target dropdowns, device
profile selection, and live VU peak meters, with the same Steelbore palettes as the TUI.

It is **not** built by default — the default `wiremix` binary pulls in neither
Slint nor a graphics stack. Enable it with the `gui` cargo feature:

```sh
cargo build  --release --features gui --bin wiremix-gui
cargo run    --features gui --bin wiremix-gui
```

Built this way, it needs the fontconfig, xkbcommon and X11 or Wayland libraries
where the system can find them. The Nix package takes care of that.

The `gui` feature has the same minimum as the TUI and CLI: **Rust ≥ 1.88**.

## Project Posture

wiremix is a **personal hobby project** under the Spacecraft Software umbrella
(Standard §5.1) — developed at hobby pace, provided **AS IS** with no warranty
and no liability, and **not** declared general-use. Contributions are welcome
but accepted at the maintainer's sole discretion; forking under
GPL-3.0-or-later is encouraged. See [`NOTICE.md`](./NOTICE.md) and
[`CONTRIBUTING.md`](./CONTRIBUTING.md).

Only the latest release gets fixes, as time allows. Report security problems as
described in [`SECURITY.md`](./SECURITY.md).

**Assurance category: C (standard).** When wiremix fails, the effect can be seen
and heard, touches only the audio setup, and is undone by setting it again.

### Needs

- **WMX-NEED-001:** A person at a Linux computer can see and change volumes,
  routing, default devices and device profiles from a terminal.
- **WMX-NEED-002:** Scripts and AI agents can do the same without a person, and
  can tell success from failure.
- **WMX-NEED-003:** People who use a screen reader, high contrast or only the
  keyboard can do the same.
- **WMX-NEED-004:** wiremix changes nothing that it was not asked to change, and
  sends nothing over the network.

The requirements that follow from these are in [`AGENTS.md`](./AGENTS.md).

### Compliance

Conforms to The Steelbore Standard v2.26 — Category C, tailored (see the table).

| Clause | Status | Reason | Date |
| ------ | ------ | ------ | ---- |
| §5.5 Packages | tailored | The packages install the TUI and CLI. Only the Nix flake packages the desktop app. | 2026-12-30 |
| §10 Key bindings | tailored | The TUI's keys can be changed. The desktop app uses only the usual keys for its controls, and they are fixed. | 2026-12-30 |
| §12 Fonts | tailored | The desktop app uses the system's font, and a terminal chooses its own. | 2026-12-30 |
| §13 Component system | tailored | The desktop app draws its own few controls, because the ones that come with Slint bring their own colors. | 2026-12-30 |
| §19.2 Declaration | tailored | The category is declared here and in `AGENTS.md`, but not yet in the umbrella's `PROJECTS.md`. | 2026-12-30 |
| §22 Budgets | tailored | None are set. Nobody has reported wiremix as slow or large. | 2026-12-30 |
| §23.2 Interface control document | tailored | The manual describes the commands and `wiremix schema` prints their schema. There is no separate document with versions. | 2026-12-30 |
| §24.3, §25.3 SBOM and release manifest | tailored | GitHub Actions is off, so the maintainer's computer makes the SBOM and runs the checks. The release notes serve as the manifest. | 2026-12-30 |

## Maintainer

Maintained by Mohamed Hammad &lt;Mohamed.Hammad@SpacecraftSoftware.org&gt;
Copyright (C) 2026 Mohamed Hammad & Spacecraft Software — License: GPL-3.0-or-later
<https://Wiremix.SpacecraftSoftware.org/>

Forked from upstream [wiremix](https://github.com/tsowell/wiremix) by Thomas
Sowell; see [`CREDITS.md`](./CREDITS.md).
