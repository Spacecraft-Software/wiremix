# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.12.1] - 2026-12-30

### Added

- In terminals that support them, the TUI uses the kitty keyboard protocol and
  shows a hand as the mouse pointer over anything you can click.
  `--term-protocols` and `SPACECRAFT_TERM_PROTOCOLS` turn these on or off.

### Changed

- Without `TERM`, wiremix lists the nodes instead of starting the full-screen
  TUI. Accessible mode still works.

### Fixed

- The terminal is restored when wiremix is killed or crashes, or when starting
  the TUI fails. Before, it could be left in raw mode, with mouse reporting on.
- The TUI starts in terminals that do not report the cursor position.
- Commands no longer fail with "no global" when another audio program connects
  or disconnects while they start.

## [0.12.0] - 2026-12-30

The first release of this fork.

### Added

- Optional desktop GUI (`wiremix-gui`), a Slint frontend built with the `gui`
  cargo feature. Drives the same `wirehose`/`View` core as the TUI and CLI:
  tabbed mixer with volume sliders, mute, default selection, routing/profile
  dropdowns, and live peak meters. Not built by default.
- `--format yaml` and `--format csv`.
- `schema` accepts a command name, and `--format anthropic`, `openai`, `gemini`
  or `mcp` for tool definitions.
- `--version --json`, and `-v` for `--verbose`.
- Examples in the help of every subcommand.
- The packages also install the command as `audio-mixer`.
- The Steelbore palette family as built-in themes, including light,
  high-contrast and color-vision-deficiency versions.
- The system theme is followed: `steelbore/theme.toml` for the user and the
  system, and `SPACECRAFT_THEME`. The desktop app also follows the desktop's
  light or dark preference.
- `--color`, `--no-color`, `FORCE_COLOR` and `NO_COLOR` control the color of
  messages and the TUI.
- Themes can style the background with `base`.
- Accessible mode, off by default: `--accessible`, `SPACECRAFT_A11Y` or
  `[accessibility] enabled`. It has a line-by-line TUI for screen readers, lists
  instead of tables, and high-contrast colors.
- `node set-target` routes a stream or switches a device port, and `node get`
  lists the possible `targets`.
- An interactive command prompt, `--interactive` or `-i`, with completion and
  questions for whatever a command lacks. `--no-interactive` rules out both
  questions and the TUI.
- `node watch` and `device watch` report changes as they happen, and `node meter`
  reports peak levels.
- `--relative` for `node set-volume` and `node balance`, and `--kind` and
  `--name` filters for lists.
- The desktop app follows the desktop's high-contrast and reduced-motion
  settings.
- Menus in the desktop app work with the keyboard.
- `SECURITY.md`, an assurance category, a list of requirements, and
  `scripts/check.sh`, which runs every check.
- A Nix package of the desktop app, which finds the libraries it needs.

### Changed

- Package definitions build a release archive of this fork, with its checksum.
- Merged upstream changes up to 2026-10-16, including ratatui 0.30 and
  pipewire 0.10.
- Minimum Rust version raised from 1.74.0 to 1.88.0, following upstream.
- **Breaking:** the `steelbore` theme uses the current Steelbore colors. The
  amber and blue look is now `steelbore-classic`.
- A theme name that does not exist is a warning instead of an error.
- The TUI paints its background across the whole screen.
- The desktop app uses the same palettes as the TUI for all of its controls.
- **Breaking:** `-v` now means `--verbose`. Use `--tab` to choose the initial
  tab.
- **Breaking:** a `--config` file that does not exist is an error instead of
  being ignored.
- Subcommands print tables and `field: value` lines in a terminal instead of
  JSON. Piped output is still JSON.
- Without a subcommand, wiremix prints the node list as JSON, with a warning,
  where the TUI cannot run. It used to crash or print only a notice.
- `--verbose` and `--quiet` can no longer be combined.
- A missing id or value is reported as `MISSING_ARGUMENT` instead of `USAGE`. The
  exit code is still 2.

### Fixed

- Invalid arguments are reported as JSON errors in machine mode, and every
  error has a runnable hint.
- `AI_AGENT` and `AGENT` count as set whatever their value.
- Empty names and names with control characters are rejected, and `--fields`
  warns about fields that do not exist.
- The desktop app no longer meters its own capture streams, which created new
  streams without end.
- The Orca screen reader ignored the desktop app, and could not tell what its
  buttons and menus were set to.
- The list in the desktop app scrolls to the control that has the focus.
- The TUI could miss a change that arrived together with peak levels.
- Dragging a slider in the desktop app is not interrupted by updates.
- `node set-volume`, `node balance` and `device set-profile` crashed in debug
  builds and rejected `--name` in release builds.
- README, manual and `SKILL.md` no longer list commands and output formats that
  do not exist.

### Removed

- The workflow that published to crates.io, where the name belongs to upstream.

### Security

- Updated `zbus` to 5.19.2 and `zvariant` to 5.15.2 in the desktop app
  (RUSTSEC-2026-0740, RUSTSEC-2026-0741), and `rustix` to 1.1.7
  (RUSTSEC-2026-0486).
- Updated `serde_json` to 1.0.157 (RUSTSEC-2026-0649, RUSTSEC-2026-0650,
  RUSTSEC-2026-0659).

## [0.11.0] - 2026-06-04

### Added

- Configure which tabs are present and their order.

### Changed

- No longer exits on PipeWire errors in release builds.

## [0.10.0] - 2026-03-05

### Added

- User-configurable object filtering.

### Changed

- Tags no longer require a type prefix. If there is no prefix, it refers to the
  property on the object itself.
- Name overrides now use PipeWire match rules.
- TOML 1.1 support for wiremix.toml.

### Removed

- "git describe" information from --version string.

### Fixed

- Endpoints with the media.name prop (notably AirPods) were using that instead
  of the proper name templates.

## [0.9.0] - 2026-01-27

### Added

- Optional lazy capturing, to only monitor peak levels of on-screen nodes.

### Changed

- Change default target framerate to 60.
- Optimize redrawing.
- Optimize peak level processing and propagation.

## [0.8.0] - 2025-11-12

### Added

- Desktop entry.

### Fixed

- No longer exits on non-fatal PipeWire "Buffer allocation failed" errors.
- Clear terminal after initialization.
- Fix typos in README, wiremix.toml.

## [0.7.0] - 2025-08-14

### Added

- Arbitrary PipeWire object properties can be used in configuration file.

### Fixed

- Open dropdowns no longer persist after their underlying object is removed.

## [0.6.2] - 2025-07-14

### Fixed

- Prepend "v" to cargo version string.

## [0.6.1] - 2025-07-14

### Fixed

- Fall back to cargo version string for --version when publishing crate.

## [0.6.0] - 2025-07-14

### Added

- "git describe" information in --version output.
- Keybinding help menu.
- max_volume_percent option to set the upper range of volume sliders.
- enforce_max_volume option to prevent increasing volume above
  max_volume_percent.

### Changed

- Command-line help text wraps to terminal size.

### Fixed

- Volume slider rendering when volume slider is full.
- Peak capturing after a node's object id is reused.

## [0.5.0] - 2025-06-26

### Changed

- Get control characters from termios for emulating SIGINT/SIGQUIT/EOF.
- Add client:application.name and client:application.process.binary tags.

## [0.4.0] - 2025-05-18

### Changed

- Combine bindings for opening a dropdown and choosing a dropdown item.

### Fixed

- Fix a problem with ensuring that there is always an object selected.

## [0.3.0] - 2025-05-13

### Added

- Nix package to flake.nix.
- Command-line and configuration file option for setting the initial tab.

### Fixed

- Fix a discrepancy between wiremix.toml char set and real defaults.

## [0.2.0] - 2025-05-05

### Added

- This CHANGELOG file.
- Shift+Tab default keybinding.

### Changed

- Enable LTO and set codegen-units to 1.

## [0.1.1] - 2025-04-30

### Fixed

- Fix typos and outdated information in README and wiremix.toml.

## [0.1.0] - 2025-04-24

### Added

- Initial release of wiremix.
