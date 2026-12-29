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

## Build / test / lint (run inside `nix develop`)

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
no `tests/` dir). The TUI cannot be tested headless — `App` is tested against a
mock `CommandSender` (`src/lib.rs` `mod mock`).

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

CI (`.github/workflows/ci.yml`) runs all of the above plus `reuse lint` and
`nixfmt -sw 80 --check` on `*.nix`. Clippy, doc, and reuse failures are hard
errors — keep them clean.

Tests are inline `#[cfg(test)] mod tests` blocks (see `src/app.rs`); there is no
`tests/` directory. The CLI itself can't be tested headless — `App` is tested
against a mock `CommandSender` (`src/lib.rs` `mod mock`) fed synthetic
`StateEvent`s.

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

## Claude Code

Load the `spacecraft-steelbore-standard`, `spacecraft-cli-standard`,
`spacecraft-agentic-cli`, and `microsoft-rust-guidelines` skills before working
here.
