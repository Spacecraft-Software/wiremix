# AGENTS.md

Project-specific invariants for AI agents and automated tooling working in this
repository. General Spacecraft Software conventions live in the `spacecraft-*`
skills; this file is only what is special about **wiremix**.

## What this is

A dual-mode PipeWire mixer: an interactive ratatui **TUI** and a machine-readable
**CLI**, plus an optional Slint **desktop GUI** (`wiremix-gui`, `gui` feature).
It is a `GPL-3.0-or-later` fork of upstream `wiremix` (MIT/Apache-2.0,
Thomas Sowell). Rust, MSRV 1.88 (follows upstream), edition 2021; the dev shell
uses the toolchain pinned in `rust-toolchain.toml`.

**Assurance category: C** (Steelbore Standard §19). The needs, the reason for the
category and the clauses we depart from are in `README.md`; the requirements are
under *Requirements* below. Review the category in the same change if wiremix
ever gains a network connection, a privileged operation or stored secrets.

## Build / test / lint (run inside `nix develop`)

**Every check with one command:** `nix develop -c sh scripts/check.sh`. Run it
before you commit. GitHub Actions runs the same checks on pull requests, on
`main` and once a day; merge only when they pass.

The build needs PipeWire dev libraries + `pkg-config` + a bindgen-capable
toolchain. `nix develop` provides them; outside it the build fails at
`libspa-sys`.

```sh
nix develop -c cargo build --locked --all-features --all-targets
nix develop -c cargo test  --locked --all-features --all-targets
nix develop -c cargo clippy --locked --all-features --all-targets -- -D warnings
nix develop -c cargo fmt --all --check          # rustfmt max_width = 80
nix develop -c reuse lint                        # REUSE/SPDX compliance

# Optional desktop GUI (not in default build):
nix develop -c cargo build --locked --features gui --bin wiremix-gui
```

A single test: `cargo test <name>` (tests are inline `#[cfg(test)] mod tests`,
plus `tests/cli.rs` and `tests/terminal.rs`). `App` is tested against a mock
`CommandSender` (`src/lib.rs` `mod mock`), without a terminal.

## Invariants — do not break these

- **`wirehose` is the only code that touches PipeWire.** Everything else
  (TUI, CLI) goes through its public API (`Session`, `CommandSender`, `State`,
  `StateEvent`, `PropertyStore`, `ObjectId`). Do not call `pipewire`/`libspa`
  crates outside `src/wirehose/`.
- **The TUI path stays untouched by CLI work.** The CLI is a separate one-shot
  path under `src/cli/`; `src/app.rs` (the TUI loop) should not gain CLI logic.
- **The GUI is a third frontend, not a fork of the core.** `src/gui/` + `ui/`
  drive the same `wirehose` `Session` and `view::View` as the TUI/CLI (commands
  via `View`/`CommandSender`, never `pipewire`/`libspa` directly). Keep it
  behind the `gui` feature so the default build stays Slint-free; do not let
  GUI logic leak into `src/app.rs` or `src/cli/`.
- **Dual-mode output contract** (the reason this CLI exists — keep it exact):
  - stdout = data only; stderr = logs, progress, diagnostics, structured errors.
    Never mix them. No ANSI escapes in machine mode. UTF-8, no BOM.
  - Every data-returning subcommand supports `--json` and emits the
    `{ metadata, data }` envelope; keys snake_case; null fields omitted.
  - Canonical exit codes (0 ok, 1 general, 2 usage, 3 not-found, 4 perm,
    5 conflict). Non-zero in machine mode → structured error on stderr with a
    **runnable** `hint`.
  - Output mode cascade: explicit `--format`/`--json` → `AI_AGENT`/`AGENT`/`CI`
    → stdout isatty → non-TTY → fallback. `--format explore` is the TUI and must
    NOT activate under `AI_AGENT`/`AGENT`.
  - Timestamps ISO 8601 UTC with `Z`. Durations ISO 8601. Metric/24h only.
- **Accessible mode is off by default and changes nothing when off** (Standard
  §18). `src/config/accessibility.rs` decides it once. The line-by-line TUI
  (`src/app/linear.rs`) reuses the `Action`s and `Handle` of `src/app.rs`: a new
  action needs a line in `Snapshot` or an answer in `reply`, and a CLI command.
- **Everything the TUI can do has a command, and only `-i` asks questions.**
  `src/cli/interactive.rs` fills in a `Command` and hands it to the one-shot
  code, so it needs no features of its own. A new required argument goes into
  `missing` in `src/cli/mod.rs`, not into clap, or the prompt cannot ask for it.
- **Only `src/terminal.rs` changes terminal modes.** It restores them on exit,
  panic and signals, so a new mode goes into its `Modes`. Do not use
  `ratatui::init()`, and do not call `Terminal::clear()` or anything else that
  waits for a reply: some terminals never answer. A late reply is read as keys,
  and digits set the volume, so only ask a terminal that has just answered.
- **Look keys up with `Config::action()`,** not in `keybindings`: the kitty
  keyboard protocol adds Num Lock and keypad flags to them.
- **Never call `pipewire::deinit()`.** It works once per process, and the prompt
  opens a session per command.
- **REUSE/SPDX on every file.** New files: `GPL-3.0-or-later` + Mohamed Hammad
  copyright. Do not strip upstream `MIT OR Apache-2.0` headers from files you
  don't substantially rewrite. `reuse lint` must pass.
- **Commits are signed** (Standard §6.3) — never `--no-gpg-sign`.

## Layout pointers

- `src/wirehose/` — PipeWire wrapper (Session/State/commands/events).
- `src/cli/` — one-shot machine CLI (see *The machine-readable CLI* below).
- `src/app.rs` + widgets — the TUI.
- `src/gui/` + `ui/main.slint` — optional Slint desktop GUI (`gui` feature);
  `build.rs` compiles the `.slint` only when that feature is on.
- `src/terminal.rs` — terminal modes, protocol detection and cleanup;
  `tests/terminal.rs` runs the program in a simulated terminal.
- `src/config/` — TOML config, themes, char-sets, keybinds. `palettes.toml` is
  generated from the `steelbore-color-palette` skill: never type a color in by
  hand. `palette.rs` looks palettes up; `system_theme.rs` picks one (§11.6).
- `wiremix.toml` — bundled example + canonical config reference; keep it in sync.
- `doc/wiremix.texi` — the manual (canonical CLI/option reference).

## Build, test, lint

A C toolchain and PipeWire headers are required (the `pipewire`/`libspa` crates
use bindgen). **Build inside `nix develop`** — it provides `pkg-config`, the
PipeWire libs, and the bindgen hook; outside it the build fails at `libspa-sys`.
MSRV is **1.88.0** for every frontend; the dev shell ships the newer toolchain
pinned in `rust-toolchain.toml`.

```sh
nix develop                  # interactive dev shell (.envrc autoloads via direnv); or prefix one-shot:

nix develop -c cargo build  --locked --all-features --all-targets   # --all-features includes `gui` (Slint)
nix develop -c cargo build  --locked --features gui --bin wiremix-gui # just the optional desktop GUI
nix develop -c cargo test   --locked --all-features --all-targets
nix develop -c cargo test   --locked --all-features --doc        # doc tests, run separately in CI
nix develop -c cargo test   <name>                               # single test, e.g. `cargo test volume_limit_at_max`

nix develop -c cargo fmt --all --check                           # rustfmt.toml sets max_width = 80
nix develop -c cargo clippy --locked --all-features --all-targets -- -D warnings
nix develop -c reuse lint                                        # REUSE/SPDX must pass
RUSTDOCFLAGS=-D warnings nix develop -c cargo doc --locked --no-deps --document-private-items
```

CI (`.github/workflows/ci.yml`) runs the same checks as `scripts/check.sh`; keep
the two in step. `deny.toml` holds the license and advisory rules. An advisory may
be ignored there only with a reason, and never if it is a vulnerability.

Tests are inline `#[cfg(test)] mod tests` blocks (see `src/app.rs`); the CLI's
are in `tests/cli.rs`, and those of the terminal setup in `tests/terminal.rs`.
Nothing that needs PipeWire can be tested headless — `App` is tested against a mock
`CommandSender` (`src/lib.rs` `mod mock`) fed synthetic `StateEvent`s.

### Debugging the PipeWire layer

- `cargo run -- --dump-events` — debug-builds-only flag (`#[cfg(debug_assertions)]`)
  that prints raw PipeWire events instead of starting the UI. The first tool for
  diagnosing monitor/state bugs.
- Debug builds **exit** on any PipeWire error (so you see it); release builds
  silently ignore them (`PipewireError::handle` in `src/app.rs`).
- `--features trace` enables `tracing` logging to `./wiremix.log`, gated on
  `RUST_LOG` (see `src/trace.rs`, `trace_dbg!` macro).

## Architecture

### Threads and channels

Three threads, all wired through `std::sync::mpsc`, set up in `src/main.rs`:

1. **UI thread** — `app::App::run`, the ratatui render + event loop. Owns the
   single `Receiver<event::Event>`.
2. **PipeWire thread** — `wirehose::Session::spawn` runs the PipeWire `MainLoop`.
   Pushes `Event::Pipewire` onto the channel.
3. **Input thread** — `input::spawn`, an async crossterm `EventStream`. Pushes
   `Event::Input`.

`event::Event` is the union (`Input(crossterm) | Pipewire(wirehose)`). Commands
flow the *other* way: `App` holds `&dyn CommandSender` (the `Session`) and sends
`Command`s over a `pipewire::channel` to be run on the PipeWire thread by
`wirehose::execute::execute_command`. Both worker threads are joined on drop of
their handles (`Session`/`InputHandle`); PipeWire shutdown is signaled via an
`EventFd`.

### The `wirehose` module is the only thing that touches PipeWire

`src/wirehose/` is a self-contained, event-based wrapper around `pipewire-rs`.
Everything else in the crate is PipeWire-agnostic and talks to it only through
its public surface (`src/wirehose.rs`): `Session`, `Event`/`StateEvent`/
`PipewireError`, the `CommandSender` trait (exists so the UI can be mocked),
`ObjectId`, `PropertyStore`, `state::State`, `PeakProcessor`.

Internals: per-object-type monitors (`node`, `device`, `link`, `metadata`,
`client`) register listeners on registry globals. Proxies/streams must outlive
their callbacks and **cannot be dropped from inside a PipeWire callback**, so
`proxy_registry`/`stream_registry` defer destruction and trigger collection via
an `EventFd` (`collect_garbage`). `sync_registry` tracks core `done` sequences
to know when the initial enumeration is complete (→ `Event::Ready`).

### State → View → ObjectList → widgets (the render pipeline)

PipeWire data is transformed through three layers, each further from PipeWire
and closer to the screen:

1. `wirehose::state::State` — authoritative model (`nodes`, `devices`, `links`,
   `metadata`, `clients`), mutated only by applying `StateEvent`s.
2. `view::View` — a render-friendly projection built from `State` + config
   `names` + `filters`. Rebuilt lazily, only when `state_dirty` is set (cheap to
   read, expensive to build, but rebuilds are rare after startup).
3. `object_list::ObjectList` — one per tab; the filtered, scrollable, selectable
   slice of the `View` for that tab, plus dropdown state.

Tabs are `config::TabKind` (Playback / Recording / Output / Input /
Configuration); which exist and their order come from `config.tabs`. Leaf
widgets: `node_widget`, `device_widget`, `dropdown_widget`, `meter` (peak
meters), `help`.

### Events and actions

The `Handle` trait in `src/app.rs` is the central dispatch: every event type
(`Event`, crossterm key/mouse, `PipewireEvent`, `StateEvent`, and `Action`
itself) implements `handle(self, &mut App) -> Result<bool>`, where the bool
means "needs redraw". `Action` (in `src/app.rs`) is the UI action vocabulary; it
`Deserialize`s straight from keybinding config. Rendering populates
`mouse_areas` (`Rect` + accepted `MouseEventKind`s + `Action`s); mouse events
are resolved by hit-testing those areas, so mouse and keyboard share one action
path.

### Peak metering and lazy capture

Peak meters require attaching capture streams to nodes. The `PeakProcessor`
callback (defined in `App::new`) applies VU-meter ballistics. Peaks live in
`Arc<[AtomicF32]>` shared directly between `State` and `View` — lock-free,
`Ordering::Relaxed` (`src/atomic_f32.rs`) — so peak updates don't dirty the
view. With `lazy_capture` on, `App` only captures on-screen nodes, tracking
`visible_objects` / `capturable_objects` / `capturing_objects` and reacting to
`CaptureEligibility` events. The `peaks` config is `off` / `mono` / `auto`.

### Configuration

TOML, merged onto built-in defaults. `Config::try_new(path, &opt)` loads the
file then lets CLI `Opt` flags override individual fields. `ConfigFile` uses
`#[serde(deny_unknown_fields)]` and custom `deserialize_with` "merge" functions
(keybindings, char_sets, themes, filters) so a user file only specifies
overrides. Sub-modules under `src/config/` cover char sets, themes, keybindings,
name templates (PipeWire-property templating with `overrides` matched on object
properties — see `matching.rs`/`property_key.rs`), and filters (`MatchCondition`).

**`wiremix.toml` at the repo root is both the bundled example and the canonical
reference** for every option and default. Keep it in sync when adding or
changing config; the README points users to it rather than duplicating docs.

### The machine-readable CLI (`src/cli/`)

A one-shot noun-verb CLI lives **alongside** the TUI, built on the same
`wirehose` layer. `src/main.rs` dispatches: a subcommand → `cli::run` (one-shot,
returns an exit code); no subcommand → the existing TUI (== `--format explore`).
The TUI path is left untouched — CLI logic does not leak into `src/app.rs`.

A CLI command spawns a `Session`, pumps the event channel applying
`State::update` until `PipewireEvent::Ready` (with a timeout → structured
error), snapshots `State`, then either projects it to DTOs (reads) or sends a
`Command` and awaits the confirming `StateEvent` (writes), prints, and drops the
`Session` for clean shutdown. Modules: `output` (mode-detection cascade),
`envelope` (`{metadata,data}`), `error` (`ExitCode` + `AppError` with runnable
`hint`), `dto` (stable snake_case projections of `state` structs), `oneshot`
(Session lifecycle), `schema` (`schema`/`describe` and per-provider tool
definitions), `usage` (argument parsing; turns clap errors into `AppError`),
`diagnostic` (all stderr output and the severity floor), `render` (tables, YAML,
CSV), `live` (`watch` and `meter`, which stream), `interactive` (the `-i`
prompt). Emit messages only through `diagnostic::Reporter`.

This is the project's reason-for-existing contract — see *Invariants* for the
exact output rules (stdout=data only, JSON envelope, exit codes, ISO 8601 UTC,
agent-env detection). Unlike the TUI (which ignores PipeWire errors in release),
the CLI **surfaces** errors with a non-zero exit and a structured stderr object.

### The desktop GUI (`src/gui/` + `ui/`, `gui` feature)

A third frontend, **off by default**. The default `wiremix` build pulls in
neither Slint nor a graphics stack; the `gui` feature gates an extra binary,
`wiremix-gui` (`[[bin]] required-features = ["gui"]`), and `build.rs` compiles
`ui/main.slint` only when the feature is on (`#[cfg(feature = "gui")]`). It is
built on [Slint](https://slint.dev) with the **software renderer + winit
backend** (no GPU). Slint is locked at 1.14.1: newer releases need the
`fontconfig` system library, which the dev shell and packages do not provide.
`vendor/accesskit_unix` is a patched dependency (see `Cargo.toml`), without
which the Orca screen reader ignores the app; drop it when Slint reaches 1.17.

Like the CLI, it drives the same `wirehose` `Session` + `view::View` core and
never touches `pipewire`/`libspa` directly. `src/gui/main.rs` spawns a
`Session`, pumps the `mpsc` event channel from a `slint::Timer` on the UI
thread, applies `State::update`, and on structural change rebuilds a transient
`View` and refills the Slint models (`NodeRow`/`DeviceRow`). High-frequency VU
peaks live in a **separate** `PeakRow` model updated in place each tick, so
meter refreshes never reset the volume sliders. Controls flow out through Slint
`Logic` callbacks carrying the **row index** (mapped back to `ObjectId` via the
lists cached at projection time, so no id round-trips through Slint's 32-bit
`int`), each running a `View` command method against the live session. Capture
streams for metering are started/stopped on `CaptureEligibility` events, exactly
as the TUI does. The TUI (`src/app.rs`) and CLI (`src/cli/`) are left untouched.
The Slint `Theme` global holds the §11.1 role colors, which Rust fills in from the
chosen palette. Do not use `std-widgets` controls: they bring their own colors.
In both UIs, use `accent` and `focus` only for symbols, never for text; the `accessibility` Slint feature is enabled.

## Requirements

Identifiers are permanent and never reused; mark a withdrawn requirement
`withdrawn` and keep its row. Add `// Verifies: WMX-SRS-nnn` to a test that proves
one. `scripts/traceability.sh` fails if a requirement verified by test has no test,
or a test names an unknown requirement.

Priority: M mandatory, E expected. Method: T test, I inspection. `implemented`
means that it works, but no repeatable check proves it: most of these need a live
PipeWire server.

| ID | Requirement | Rationale | Source | Pri | Method | Status |
|---|---|---|---|---|---|---|
| WMX-SRS-001 | When machine output is selected, each command that returns data at once shall write one JSON document with `metadata` and `data`. | One shape serves every caller. | NEED-002 | M | T | verified |
| WMX-SRS-002 | The CLI shall write only result data to stdout. | Messages there break whatever reads it. | NEED-002 | M | T | verified |
| WMX-SRS-003 | The CLI shall exit with the code that the CLI Standard §4 assigns to the outcome. | Scripts branch on the code. | NEED-002 | M | T | verified |
| WMX-SRS-004 | When a command fails in machine mode, the CLI shall write a JSON error with a `hint` to stderr. | The caller learns the next step. | NEED-002 | M | T | verified |
| WMX-SRS-005 | The CLI shall write timestamps in ISO 8601 UTC with `Z`. | Local time is ambiguous. | Standard §14 | M | T | verified |
| WMX-SRS-006 | When `AI_AGENT` or `AGENT` is not empty, the CLI shall not ask questions. | An agent would hang. | NEED-002 | M | T | verified |
| WMX-SRS-007 | `wiremix describe` shall list every command. | Agents learn the interface from it. | NEED-002 | M | T | verified |
| WMX-SRS-008 | When `--dry-run` is given, the CLI shall not change the audio setup. | A preview has to be safe. | NEED-004 | M | T | implemented |
| WMX-SRS-009 | When no PipeWire server can be reached, the CLI shall exit with an error. | Silence would look like success. | NEED-002 | M | T | verified |
| WMX-SRS-010 | While `enforce_max_volume` is on, the TUI shall not raise a volume above the maximum. | It protects ears and speakers. | NEED-004 | M | T | verified |
| WMX-SRS-011 | The TUI shall set volume, mute, balance, route, default device and device profile. | This is what a mixer is for. | NEED-001 | M | T | implemented |
| WMX-SRS-012 | The CLI shall have a command for each change that the TUI can make. | Neither people nor agents lose features. | NEED-002 | M | I | implemented |
| WMX-SRS-013 | When the configuration file has an unknown key, wiremix shall report an error. | A typing mistake does not go unnoticed. | NEED-001 | E | T | verified |
| WMX-SRS-014 | The TUI shall show changes that other programs make. | Old values mislead. | NEED-001 | M | T | implemented |
| WMX-SRS-015 | While nothing turns on accessible mode, wiremix shall leave it off. | The default look stays the same. | Standard §18.1 | M | T | verified |
| WMX-SRS-016 | While accessible mode is on, the TUI shall print only what changed. | A screen reader reads everything again otherwise. | NEED-003 | M | T | verified |
| WMX-SRS-017 | In tables and lists, the CLI shall not write control characters that come from PipeWire. | Another program could control the terminal. | NEED-004 | M | T | verified |
| WMX-SRS-018 | When a name given to a command has control characters, the CLI shall reject it. | They are never meant. | CLI Standard §7 | M | T | verified |
| WMX-SRS-019 | The Steelbore themes shall give text a contrast of at least 4.5:1. | Text has to be readable. | NEED-003 | M | T | verified |
| WMX-SRS-020 | The test build shall have overflow checks on. | Tests miss wrapped arithmetic otherwise. | Standard §3.2.2 | M | T | verified |
| WMX-SRS-021 | wiremix shall not open a network connection. | Privacy. | NEED-004 | M | I | implemented |
| WMX-SRS-022 | When wiremix ends for any reason except `SIGKILL`, it shall leave the terminal as it was. | The shell is unusable otherwise. | NEED-001 | M | T | verified |
| WMX-SRS-023 | When output is not to a terminal, an agent or CI variable is set, or `TERM` is `dumb`, empty or unset, wiremix shall not send terminal requests or change terminal modes, except raw mode for accessible mode. | They would end up in someone's data. | TUI Protocols §2.1 | M | T | verified |
| WMX-SRS-024 | The TUI shall use a terminal protocol only if the terminal reports it or the user turns it on. | Other terminals misread it. | TUI Protocols §2 | M | T | verified |
| WMX-SRS-025 | When an object vanishes while a command starts, the CLI shall carry on. | Audio programs come and go. | NEED-002 | M | T | verified |

## Releases

The releases of this fork start at 0.12.0. The tags up to `v0.11.0` are upstream's.
Check that upstream has not used a version before you choose it.

1. Set the version in `Cargo.toml`, `doc/wiremix.texi` and `CHANGELOG.md`, and
   commit.
2. Run `sh scripts/release-archive.sh`. It builds `dist/wiremix-<version>.tar.gz`
   and writes its checksum into `packaging/`. Commit that too; it does not change
   the archive.
3. Build all three packages (Standard §5.5), and an SBOM: `nix run
   nixpkgs#cargo-cyclonedx -- --all-features --format json`.
4. Tag it, and attach the archive and the SBOM to the GitHub release. The packages
   download the archive from there. Nothing is published to crates.io, where the
   name belongs to upstream.

When `Cargo.lock` changes, run `python3 scripts/guix-crates.py`. After any change
outside `packaging/`, step 2 gives a new checksum.

## Claude Code

Load the `spacecraft-steelbore-standard`, `spacecraft-cli-standard`,
`spacecraft-agentic-cli`, and `microsoft-rust-guidelines` skills before working
here.
